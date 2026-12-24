"""`query`: `measure@1` on the kernel's shapes of named faces and edges (F-109)."""

from __future__ import annotations

import io
import json
import math
from typing import Any

import pytest

from acw_geometry import frame
from acw_geometry.errors import RebuildError
from acw_geometry.query import QueryError, Ref, _angle, check, query
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, serve
from test_holes_patterns import circle, hole, linear
from acw_geometry.rebuild import replay
from test_rebuild import extrude, part, plate, rect, sketch


def measured(what: str, *refs: dict[str, Any], features: list[dict[str, Any]] | None = None
             ) -> dict[str, Any]:
    params = part(*(features or plate()))
    params["measure"] = {"what": what, "refs": list(refs)} if refs else {"what": what}
    assert check(params["measure"]) is None
    return query(params)


def refused(what: str, *refs: dict[str, Any], features: list[dict[str, Any]] | None = None
            ) -> QueryError | RebuildError:
    with pytest.raises((QueryError, RebuildError)) as stopped:
        measured(what, *refs, features=features)
    return stopped.value


def face(name: str, expect: str | None = None) -> dict[str, Any]:
    return {"face": name, **({"expect": expect} if expect else {})}


def drilled() -> list[dict[str, Any]]:
    """The 40 × 20 × 6 mm plate with a 4 mm hole through it at (-10, 0)."""
    return [*plate(), hole("h", [("a", -10.0, 0.0)], 4.0)]


def test_the_box_of_the_part_and_of_a_face() -> None:
    whole = measured("bbox")["bbox_mm"]
    assert whole["min"] == pytest.approx([-20, -10, 0])
    assert whole["size"] == pytest.approx([40, 20, 6])
    top = measured("bbox", face("plate.end"))["bbox_mm"]
    assert top["min"] == pytest.approx([-20, -10, 6])
    assert top["size"] == pytest.approx([40, 20, 0], abs=1e-6)


def test_the_area_of_a_face_and_of_the_part() -> None:
    assert measured("area", face("plate.end"))["area_mm2"] == pytest.approx(800)
    assert measured("area")["area_mm2"] == pytest.approx(2 * 800 + 2 * (40 + 20) * 6)
    assert refused("area", {"edge": ["plate.end", "plate.side[e_front]"]}).code == "INVALID_INPUT"


def test_the_distance_between_two_faces_and_to_an_edge() -> None:
    assert measured("distance", face("plate.start"), face("plate.end"))["distance_mm"] \
        == pytest.approx(6)
    assert measured("distance", face("plate.side[e_left]"), face("plate.side[e_right]")
                    )["distance_mm"] == pytest.approx(40)
    edge = {"edge": ["plate.end", "plate.side[e_front]"]}
    assert measured("distance", edge, face("plate.side[e_back]"))["distance_mm"] \
        == pytest.approx(20)


def test_angles_between_faces_and_edges() -> None:
    # Outward normals: the top and bottom face opposite ways.
    assert measured("angle", face("plate.start"), face("plate.end"))["angle_deg"] \
        == pytest.approx(180)
    assert measured("angle", face("plate.end"), face("plate.side[e_front]"))["angle_deg"] \
        == pytest.approx(90)
    front = {"edge": ["plate.end", "plate.side[e_front]"]}
    left = {"edge": ["plate.end", "plate.side[e_left]"]}
    assert measured("angle", front, left)["angle_deg"] == pytest.approx(90)
    # An edge of the top lies in the top's plane.
    assert measured("angle", front, face("plate.start"))["angle_deg"] == pytest.approx(0, abs=1e-9)
    stopped = refused("angle", face("h[a].wall"), face("plate.end"), features=drilled())
    assert (stopped.code, stopped.reference) == ("INVALID_INPUT", "h[a].wall")


def test_the_radius_of_a_hole_wall_and_of_its_edge() -> None:
    assert measured("radius", face("h[a].wall"), features=drilled())["radius_mm"] \
        == pytest.approx(2)
    assert measured("radius", {"edge": ["plate.end", "h[a].wall"]}, features=drilled()
                    )["radius_mm"] == pytest.approx(2)
    assert refused("radius", face("plate.end")).code == "INVALID_INPUT"


def test_the_thickness_under_a_face_and_the_thinnest_wall() -> None:
    assert measured("thickness", face("plate.end"))["thickness_mm"] == pytest.approx(6)
    # A 3 mm step on one half: the thinnest wall is under the step's top.
    stepped = [
        *plate(),
        sketch("step_sketch", rect("s", 0, -10, 20, 10), face="plate.end"),
        extrude("step", "step_sketch", 3.0, "cut", "reverse"),
    ]
    assert measured("thickness", face("step.end"), features=stepped)["thickness_mm"] \
        == pytest.approx(3)
    assert measured("thickness", features=stepped)["thickness_mm"] == pytest.approx(3)
    # The wall of a hole is curved: there is no straight way in.
    assert refused("thickness", face("h[a].wall"), features=drilled()).code == "INVALID_INPUT"


def test_a_name_with_several_faces_needs_expect_all() -> None:
    split = [
        *plate(),
        sketch("slot_sketch", rect("g", -2, -10, 2, 10), face="plate.end"),
        extrude("slot", "slot_sketch", 2.0, "cut", "reverse"),
    ]
    # The slot splits the top in two pieces that keep its name.
    assert refused("area", face("plate.end"), features=split).code == "REF_AMBIGUOUS"
    area = measured("area", face("plate.end", "all"), features=split)["area_mm2"]
    assert area == pytest.approx(800 - 4 * 20)
    assert measured("angle", face("plate.end", "all"), face("plate.start"), features=split
                    )["angle_deg"] == pytest.approx(180)


def test_a_name_no_feature_made_is_not_found() -> None:
    stopped = refused("area", face("plate.nowhere"))
    assert isinstance(stopped, QueryError)
    assert (stopped.code, stopped.reference) == ("REF_NOT_FOUND", "plate.nowhere")
    assert stopped.data()["feature"] is None


@pytest.mark.parametrize(("spec", "why"), [
    (None, "measure takes"),
    ({"what": "volume"}, "measure takes"),
    ({"what": "distance", "refs": [{"face": "a"}]}, "takes 2 references"),
    ({"what": "radius"}, "takes 1 references"),
    ({"what": "area", "refs": [{"face": 3}]}, "a reference is"),
    ({"what": "area", "refs": [{"edge": ["a"]}]}, "a reference is"),
    ({"what": "faces", "refs": []}, "faces takes only near_mm"),
    ({"what": "faces", "near_mm": [0, 0]}, "near_mm is a point"),
    ({"what": "faces", "near_mm": [0, 0, float("nan")]}, "near_mm is a point"),
    ({"what": "faces", "near_mm": [0, True, 0]}, "near_mm is a point"),
])
def test_a_measure_the_tool_does_not_take_is_refused(spec: Any, why: str) -> None:
    reason = check(spec)
    assert reason is not None
    assert why in reason


def _ask(method: str, params: Any) -> dict[str, Any]:
    inp, out = io.BytesIO(), io.BytesIO()
    frame.write(inp, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    inp.seek(0)
    kernel = Kernel()
    kernel.start()
    assert serve(inp, out, kernel) == 0
    out.seek(0)
    body = frame.read_body(out)
    assert body is not None
    reply: dict[str, Any] = json.loads(body)
    return reply


def test_the_server_answers_a_query_and_names_why_one_stops() -> None:
    params = part(*plate())
    params["measure"] = {"what": "distance", "refs": [face("plate.start"), face("plate.end")]}
    assert _ask("query", params)["result"] == {"distance_mm": pytest.approx(6)}
    params["measure"] = {"what": "radius", "refs": [face("plate.end")]}
    reply = _ask("query", params)
    assert reply["error"]["code"] == REBUILD_FAILED
    assert reply["error"]["data"]["code"] == "INVALID_INPUT"
    assert reply["error"]["data"]["reference"] == "plate.end"
    params["measure"] = {"what": "radius"}
    assert _ask("query", params)["error"]["code"] == INVALID_PARAMS
    assert _ask("query", {"part": "p"})["error"]["code"] == INVALID_PARAMS
    assert math.isfinite(_ask("query", {**part(*plate()), "measure": {"what": "area"}}
                              )["result"]["area_mm2"])


def centred(operation: str, depth_mm: float) -> list[dict[str, Any]]:
    """The plate with a 6 mm round cut at its middle, `depth_mm` deep from the top."""
    return [
        *plate(),
        sketch("c_sketch", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 6.0}}],
               face="plate.end"),
        extrude("c", "c_sketch", depth_mm, operation, "reverse"),
    ]


def test_a_hole_at_the_middle_of_a_face_does_not_hide_its_thickness() -> None:
    # The top's centre of area is in the hole, or on the pocket's floor.
    through = centred("cut", 6.0)
    assert measured("thickness", face("plate.end"), features=through)["thickness_mm"] \
        == pytest.approx(6)
    pocket = centred("cut", 2.0)
    assert measured("thickness", face("plate.end"), features=pocket)["thickness_mm"] \
        == pytest.approx(6)
    # The thinnest wall is under the pocket's floor.
    assert measured("thickness", features=pocket)["thickness_mm"] == pytest.approx(4)


def two_bodies() -> list[dict[str, Any]]:
    """The plate, and a 10 × 10 × 3 mm block of its own 10 mm to its right."""
    return [
        *plate(),
        sketch("block_sketch", rect("k", 30, -5, 40, 5)),
        extrude("block", "block_sketch", 3.0, body="block"),
    ]


def test_a_part_of_two_bodies_is_measured_whole_and_across_them() -> None:
    parts = two_bodies()
    whole = measured("bbox", features=parts)["bbox_mm"]
    assert whole["min"] == pytest.approx([-20, -10, 0])
    assert whole["max"] == pytest.approx([40, 10, 6])
    plate_area = 2 * 800 + 2 * (40 + 20) * 6
    block_area = 2 * 100 + 4 * 10 * 3
    assert measured("area", features=parts)["area_mm2"] == pytest.approx(plate_area + block_area)
    assert measured("distance", face("plate.side[e_right]"), face("block.side[k_left]"),
                    features=parts)["distance_mm"] == pytest.approx(10)
    assert measured("thickness", features=parts)["thickness_mm"] == pytest.approx(3)
    assert measured("thickness", face("plate.end"), features=parts)["thickness_mm"] \
        == pytest.approx(6)


def test_the_angle_between_an_edge_and_a_face_it_does_not_lie_in() -> None:
    front = {"edge": ["plate.end", "plate.side[e_front]"]}
    # The front edge runs along X: it lies in the front face's plane and
    # crosses the left face's.
    assert measured("angle", front, face("plate.side[e_left]"))["angle_deg"] == pytest.approx(90)
    assert measured("angle", front, face("plate.side[e_front]"))["angle_deg"] \
        == pytest.approx(0, abs=1e-9)


def test_faces_measured_together_need_one_direction_for_an_angle() -> None:
    pieces = [
        *plate(),
        sketch("slot_sketch", rect("g", -2, -10, 2, 10), face="plate.end"),
        extrude("slot", "slot_sketch", 2.0, "cut", "reverse"),
    ]
    # Both pieces of the split top still face up: one direction.
    assert measured("angle", face("plate.end", "all"), face("plate.start"),
                    features=pieces)["angle_deg"] == pytest.approx(180)
    # Faces that point different ways have none.
    state, _ = replay(part(*plate()))
    faces = state.faces("plate.end", "one", "t") + state.faces("plate.side[e_front]", "one", "t")
    both = Ref("both", faces, [], [state.bodies["main"].shape] * 2)
    bottom = Ref("plate.start", state.faces("plate.start", "one", "t"), [], [])
    with pytest.raises(QueryError) as stopped:
        _angle(both, bottom)
    assert (stopped.value.code, stopped.value.reference) == ("INVALID_INPUT", "both")


def test_a_name_whose_faces_were_cut_away_says_so_without_a_feature() -> None:
    gone = [
        *plate(),
        sketch("boss_sketch", rect("b", -5, -5, 5, 5), face="plate.end"),
        extrude("boss", "boss_sketch", 4.0, "add"),
        sketch("trim_sketch", rect("t", -6, -6, 6, 6), face="boss.end"),
        extrude("trim", "trim_sketch", 4.0, "cut", "reverse"),
    ]
    stopped = refused("area", face("boss.end"), features=gone)
    assert isinstance(stopped, QueryError)
    assert stopped.code == "REF_NOT_FOUND"
    assert "removed by feature 'trim'" in stopped.detail
    assert stopped.data()["feature"] is None
    assert stopped.data()["reference"] == "boss.end"


def listed(features: list[dict[str, Any]], near: list[float] | None = None
           ) -> dict[str, dict[str, Any]]:
    """The `faces` query of `find_faces@1`, by name."""
    spec: dict[str, Any] = {"what": "faces"}
    if near is not None:
        spec["near_mm"] = near
    params = part(*features)
    params["measure"] = spec
    assert check(spec) is None
    faces = query(params)["faces"]
    names = [f["name"] for f in faces]
    assert names == sorted(names)
    return {f.pop("name"): f for f in faces}


def test_the_faces_of_a_drilled_plate_are_listed_by_name() -> None:
    faces = listed(drilled())
    assert sorted(faces) == [
        "h[a].wall", "plate.end", "plate.side[e_back]", "plate.side[e_front]",
        "plate.side[e_left]", "plate.side[e_right]", "plate.start",
    ]
    top = faces["plate.end"]
    assert top["faces"] == 1 and top["kind"] == "plane"
    assert top["facing"] == pytest.approx([0, 0, 1])
    assert top["area_mm2"] == pytest.approx(800 - math.pi * 4)
    assert faces["plate.start"]["facing"] == pytest.approx([0, 0, -1])
    wall = faces["h[a].wall"]
    assert wall["kind"] == "cylinder" and "facing" not in wall
    assert wall["area_mm2"] == pytest.approx(math.pi * 4 * 6)
    assert all("distance_mm" not in f for f in faces.values())


def test_faces_near_a_point_say_how_far_they_lie() -> None:
    faces = listed(drilled(), near=[0.0, 0.0, 6.0])
    assert faces["plate.end"]["distance_mm"] == pytest.approx(0, abs=1e-6)
    assert faces["h[a].wall"]["distance_mm"] == pytest.approx(8)
    assert faces["plate.start"]["distance_mm"] == pytest.approx(6)
    # At the hole's centre the top is as far as the hole's rim.
    faces = listed(drilled(), near=[-10.0, 0.0, 6.0])
    assert faces["plate.end"]["distance_mm"] == pytest.approx(2)
    assert faces["h[a].wall"]["distance_mm"] == pytest.approx(2)


def test_a_split_face_is_one_name_of_several_faces() -> None:
    # A groove across the whole plate splits its top in two (Appendix B, 5.4).
    groove = [*plate(),
              sketch("g", rect("g", -2, -10, 2, 10), face="plate.end"),
              extrude("cut", "g", 2.0, "cut", "reverse")]
    top = listed(groove)["plate.end"]
    assert top["faces"] == 2 and top["kind"] == "plane"
    assert top["facing"] == pytest.approx([0, 0, 1])
    assert top["area_mm2"] == pytest.approx(800 - 4 * 20)


def test_a_part_with_no_body_lists_no_faces() -> None:
    assert listed([sketch("outline", rect("e", -20, -10, 20, 10))]) == {}


def test_the_server_lists_faces_and_refuses_a_bad_point() -> None:
    params = {**part(*plate()), "measure": {"what": "faces"}}
    names = [f["name"] for f in _ask("query", params)["result"]["faces"]]
    assert "plate.end" in names
    params["measure"] = {"what": "faces", "near_mm": [0, 0]}
    assert _ask("query", params)["error"]["code"] == INVALID_PARAMS


def beside(features: list[dict[str, Any]], feature: str) -> dict[str, tuple[list[str], int]]:
    params = part(*features)
    params["measure"] = {"what": "beside", "feature": feature}
    assert check(params["measure"]) is None
    answer = query(params)["beside"]
    assert list(answer) == sorted(answer)
    return {piece: (meets["faces"], meets["borders"]) for piece, meets in answer.items()}


def test_beside_says_what_each_hole_and_each_copy_of_it_meets() -> None:
    # The hole runs from the top to the underside and touches no side.
    through = (["plate.end", "plate.start"], 2)
    assert beside(drilled(), "h") == {"h[a]": through}
    row = [*drilled(), linear("row", ["h"], 2, 8.0)]
    assert beside(row, "h") == {"h[a]": through, "row[1]/h[a]": through}
    # A counterbore's wall and floor are one piece. The hole it stands on
    # meets it and the underside.
    bore = [*drilled(), hole("bore", [("b", -10.0, 0.0)], 9.0, 2.0, on="plate.end")]
    assert beside(bore, "bore") == {"bore[b]": (["h[a]", "plate.end"], 2)}
    assert beside(bore, "h") == {"h[a]": (["bore[b]", "plate.start"], 2)}


def test_beside_takes_the_faces_of_a_profile_one_by_one() -> None:
    # A pocket in from the edge x = -20 opens there and in the top.
    pocket = [*plate(),
              sketch("p", rect("p", -20, -4, -10, 4), face="plate.end"),
              extrude("cut", "p", 2.0, "cut", "reverse")]
    found = beside(pocket, "cut")
    assert found["cut.end"] == (["cut.side[p_back]", "cut.side[p_front]", "cut.side[p_right]",
                                 "plate.side[e_left]"], 1)
    # A feature whose id only starts alike is another one.
    assert beside(pocket, "cu") == {}
    # A shell's inner faces hold the names of others in theirs.
    hollow = [*drilled(), {"id": "tub", "type": "shell", "body": "main",
                           "open": [{"face": "plate.end"}], "thickness_mm": 1.0}]
    assert all(name.startswith("h[a]") for name in beside(hollow, "h"))


def test_a_hole_that_breaks_out_through_a_face_it_ran_through_has_other_borders() -> None:
    """A round knob, drilled across near its top: the hole leaves through the
    face it came in by. One that is too high cuts that face open."""
    def drilled_at(height: float) -> dict[str, tuple[list[str], int]]:
        knob = [sketch("s", [circle("rim", 0.0, 0.0, 40.0)], plane="XZ"),
                extrude("knob", "s", 20.0),
                sketch("c", [circle("across", -10.0, height, 8.0)], plane="YZ"),
                {**extrude("cut", "c", 80.0, "cut"), "direction": "symmetric"}]
        return beside(knob, "cut")
    assert drilled_at(10.0) == {"cut.side[across]": (["knob.side[rim]"], 2)}
    assert drilled_at(17.0) == {"cut.side[across]": (["knob.side[rim]"], 1)}


@pytest.mark.parametrize("spec", [{"what": "beside"}, {"what": "beside", "feature": 1},
                                  {"what": "beside", "feature": "h", "refs": []}])
def test_beside_takes_one_feature(spec: dict[str, Any]) -> None:
    assert check(spec) == "beside takes the id of one feature"
