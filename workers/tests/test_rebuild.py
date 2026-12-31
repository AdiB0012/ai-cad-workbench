"""`rebuild_part` with sketches and extrusions: shapes, names and errors."""

from __future__ import annotations

import json
import math
from typing import Any

import pytest
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps

from acw_geometry.errors import RebuildError
from acw_geometry.rebuild import measure, rebuild_part, replay


def rect(prefix: str, x0: float, y0: float, x1: float, y1: float) -> list[dict[str, Any]]:
    """A rectangle as four lines named <prefix>_front, _right, _back, _left."""
    pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    names = ["front", "right", "back", "left"]
    return [
        {"id": f"{prefix}_{n}", "line": {"from_mm": list(pts[i]), "to_mm": list(pts[(i + 1) % 4])}}
        for i, n in enumerate(names)
    ]


def sketch(fid: str, entities: list[dict[str, Any]], *, plane: str = "XY",
           offset_mm: float = 0.0, face: str | None = None,
           expect: str = "one") -> dict[str, Any]:
    on: dict[str, Any] = ({"face": face, "expect": expect} if face
                          else {"plane": plane, "offset_mm": offset_mm})
    return {"id": fid, "type": "sketch", "on": on, "entities": entities}


def extrude(fid: str, profile: str, distance_mm: float, operation: str = "new",
            direction: str = "normal", body: str = "main") -> dict[str, Any]:
    return {"id": fid, "type": "extrude", "profile": profile, "distance_mm": distance_mm,
            "direction": direction, "operation": operation, "body": body}


def part(*features: dict[str, Any]) -> dict[str, Any]:
    return {"part": "test", "features": list(features)}


def plate() -> list[dict[str, Any]]:
    """A 40 × 20 × 6 mm plate on XY."""
    return [sketch("outline", rect("e", -20, -10, 20, 10)), extrude("plate", "outline", 6.0)]


def main(result: dict[str, Any]) -> dict[str, Any]:
    return result["bodies"]["main"]


def centre(face: Any) -> tuple[float, float, float]:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    c = props.CentreOfMass()
    return (round(c.X(), 6), round(c.Y(), 6), round(c.Z(), 6))


def stops(params: dict[str, Any]) -> RebuildError:
    with pytest.raises(RebuildError) as stopped:
        rebuild_part(params)
    return stopped.value


# ---- Shapes and names ----------------------------------------------------


def test_a_cut_that_takes_nothing_away_says_so() -> None:
    """A sketch on a face looks out of the part, so a cut that runs forward
    from it misses; so does one beside the part (ACW-270)."""
    def hole(x: float) -> dict[str, Any]:
        return sketch("round", [{"id": "c", "circle": {"centre_mm": [x, 0.0], "d_mm": 4.0}}],
                      face="plate.end")

    def nothing(*features: dict[str, Any]) -> list[str]:
        made = rebuild_part(part(*plate(), *features))["features"]
        return [f["id"] for f in made if f.get("cuts_nothing")]

    assert nothing(hole(0.0), extrude("slot", "round", 3.0, "cut")) == ["slot"]
    assert nothing(hole(40.0), extrude("slot", "round", 3.0, "cut", "reverse")) == ["slot"]
    assert nothing(hole(0.0), extrude("slot", "round", 3.0, "cut", "reverse")) == []
    # It adds no face, and yet the plate is shorter.
    end = sketch("end", rect("r", 15, -20, 30, 20))
    assert nothing(end, extrude("trim", "end", 10.0, "cut")) == []
    # What a cut left as it was is still as it was for the ones after it.
    assert nothing(end, extrude("trim", "end", 10.0, "cut"),
                   extrude("again", "end", 10.0, "cut")) == ["again"]


def test_a_plate_with_a_pocket_and_a_boss() -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("pocket_sketch", [{"id": "c", "circle": {"centre_mm": [5.0, 0.0], "d_mm": 8.0}}],
               face="plate.end"),
        extrude("pocket", "pocket_sketch", 3.0, "cut", "reverse"),
        sketch("boss_sketch", rect("b", -15, -5, -5, 5), face="plate.end"),
        extrude("boss", "boss_sketch", 4.0, "add"),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(40 * 20 * 6 - math.pi * 16 * 3 + 10 * 10 * 4)
    assert body["bbox_mm"]["size"] == pytest.approx([40, 20, 10])
    assert (body["solids"], body["faces"]) == (1, 13)
    # The pocket's start cap lay on the top face and is gone; the boss's
    # start cap is inside the plate.
    assert body["names"] == {
        "boss.end": 1, "boss.side[b_back]": 1, "boss.side[b_front]": 1,
        "boss.side[b_left]": 1, "boss.side[b_right]": 1,
        "plate.end": 1, "plate.side[e_back]": 1, "plate.side[e_front]": 1,
        "plate.side[e_left]": 1, "plate.side[e_right]": 1, "plate.start": 1,
        "pocket.end": 1, "pocket.side[c]": 1,
    }
    made = {f["id"]: f["faces_made"] for f in result["features"]}
    assert made["outline"] == []
    assert made["pocket"] == ["pocket.end", "pocket.side[c]"]


def test_caps_follow_the_direction() -> None:
    # normal and reverse start on the sketch plane; symmetric starts on the
    # reverse side and is centred on the plane (Appendix B, 4.3).
    for direction, start_z, end_z in [("normal", 0, 6), ("reverse", 0, -6),
                                      ("symmetric", -3, 3)]:
        state, _ = replay(part(sketch("s", rect("e", 0, 0, 10, 10)),
                               extrude("x", "s", 6.0, direction=direction)))
        names = state.bodies["main"].names
        [start] = names.resolve("x.start", "one", "t")
        [end] = names.resolve("x.end", "one", "t")
        assert centre(start)[2] == pytest.approx(start_z), direction
        assert centre(end)[2] == pytest.approx(end_z), direction
        box = measure(state.bodies["main"].shape)["bbox_mm"]
        assert [box["min"][2], box["max"][2]] == pytest.approx(sorted([start_z, end_z])), \
            direction


def cut_through(profile: str, direction: str = "normal", **kw: Any) -> dict[str, Any]:
    return {"id": "slit", "type": "extrude", "body": "main", "profile": profile, "through": True,
            "direction": direction, "operation": "cut", **kw}


def test_a_cut_through_the_body_leaves_no_floor() -> None:
    # Appendix B, 4.3: from the top face against its normal, past the whole
    # body, however high it is.
    result = rebuild_part(part(
        *plate(),
        sketch("boss_sketch", rect("b", -15, -5, -5, 5), face="plate.end"),
        extrude("boss", "boss_sketch", 90.0, "add"),
        sketch("slit_sketch", rect("s", -12, -2, -8, 2), face="boss.end"),
        cut_through("slit_sketch", "reverse"),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(40 * 20 * 6 + 10 * 10 * 90 - 4 * 4 * 96)
    made = {f["id"]: f["faces_made"] for f in result["features"]}
    assert made["slit"] == [f"slit.side[s_{side}]" for side in ("back", "front", "left", "right")]


@pytest.mark.parametrize(("direction", "left"), [
    # The sketch lies in the middle of the plate: one side of it is cut, the
    # other, or both.
    ("normal", 40 * 20 * 6 - 10 * 10 * 4),
    ("reverse", 40 * 20 * 6 - 10 * 10 * 2),
    ("symmetric", 40 * 20 * 6 - 10 * 10 * 6),
])
def test_a_cut_through_runs_the_way_its_direction_says(direction: str, left: float) -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("slit_sketch", rect("s", 0, 0, 10, 10), offset_mm=2.0),
        cut_through("slit_sketch", direction),
    ))
    assert main(result)["volume_mm3"] == pytest.approx(left)
    made = {f["id"]: f["faces_made"] for f in result["features"]}
    # It starts on the sketch's plane, which a symmetric one does not.
    assert ("slit.start" in made["slit"]) == (direction != "symmetric")
    assert "slit.end" not in made["slit"]


def test_a_cut_through_away_from_the_body_cuts_nothing() -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("slit_sketch", rect("s", 0, 0, 10, 10), face="plate.end"),
        cut_through("slit_sketch"),
    ))
    assert main(result)["volume_mm3"] == pytest.approx(40 * 20 * 6)


@pytest.mark.parametrize(("plane", "lo", "hi"), [
    # The normal is the cross product of the plane's two letters.
    ("XY", [0, 0, 2], [10, 5, 6]),
    ("XZ", [0, -6, 0], [10, -2, 5]),
    ("YZ", [2, 0, 0], [6, 10, 5]),
])
def test_base_plane_frames_and_offsets(plane: str, lo: list[float], hi: list[float]) -> None:
    body = main(rebuild_part(part(sketch("s", rect("e", 0, 0, 10, 5), plane=plane, offset_mm=2.0),
                                  extrude("x", "s", 4.0))))
    assert body["bbox_mm"]["min"] == pytest.approx(lo, abs=1e-9)
    assert body["bbox_mm"]["max"] == pytest.approx(hi, abs=1e-9)


def test_a_sketch_on_a_side_face_uses_the_projected_axes() -> None:
    # plate.side[e_front] faces −Y. Its first axis is X, its second
    # n × x = +Z, and its origin the part origin projected: (0, −10, 0).
    body = main(rebuild_part(part(
        *plate(),
        sketch("tab_sketch", rect("t", -2, 1, 2, 3), face="plate.side[e_front]"),
        extrude("tab", "tab_sketch", 2.0, "add"),
    )))
    assert body["bbox_mm"]["min"] == pytest.approx([-20, -12, 0])
    assert body["volume_mm3"] == pytest.approx(40 * 20 * 6 + 4 * 2 * 2)


def test_on_a_face_normal_to_x_the_first_axis_is_y() -> None:
    # plate.side[e_right] faces +X, so X is normal to it: the first axis is
    # Y and the second X × Y = Z. A tab at u in [4, 6] sits at y 4..6.
    state, _ = replay(part(
        *plate(),
        sketch("tab_sketch", rect("t", 4, 1, 6, 3), face="plate.side[e_right]"),
        extrude("tab", "tab_sketch", 2.0, "add"),
    ))
    [end] = state.bodies["main"].names.resolve("tab.end", "one", "t")
    assert centre(end) == pytest.approx((22, 5, 2))


def test_arcs_and_lines_make_a_slot() -> None:
    slot = [
        {"id": "low", "line": {"from_mm": [0, -2], "to_mm": [10, -2]}},
        {"id": "right", "arc": {"from_mm": [10, -2], "through_mm": [12, 0], "to_mm": [10, 2]}},
        {"id": "high", "line": {"from_mm": [10, 2], "to_mm": [0, 2]}},
        {"id": "left", "arc": {"from_mm": [0, 2], "through_mm": [-2, 0], "to_mm": [0, -2]}},
    ]
    body = main(rebuild_part(part(sketch("s", slot), extrude("x", "s", 3.0))))
    assert body["volume_mm3"] == pytest.approx((10 * 4 + math.pi * 4) * 3)
    assert set(body["names"]) == {"x.start", "x.end", "x.side[low]", "x.side[right]",
                                  "x.side[high]", "x.side[left]"}


def test_a_loop_inside_a_loop_is_a_hole_and_one_inside_that_a_new_solid() -> None:
    entities = [
        *rect("o", -10, -10, 10, 10),
        {"id": "ring", "circle": {"centre_mm": [0, 0], "d_mm": 12}},
        *rect("i", -2, -2, 2, 2),
    ]
    body = main(rebuild_part(part(sketch("s", entities), extrude("x", "s", 2.0))))
    assert body["solids"] == 2
    assert body["volume_mm3"] == pytest.approx((400 - math.pi * 36 + 16) * 2)
    assert body["names"]["x.side[ring]"] == 1
    assert body["names"]["x.start"] == 2  # one cap per solid


@pytest.mark.parametrize("entities", [
    # Two circles that overlap.
    [{"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 10}},
     {"id": "b", "circle": {"centre_mm": [5, 0], "d_mm": 10}}],
    # A circle across a rectangle's edge.
    [*rect("r", 0, 0, 10, 10), {"id": "c", "circle": {"centre_mm": [5, 10], "d_mm": 10}}],
    # The same circle twice.
    [{"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 10}},
     {"id": "b", "circle": {"centre_mm": [0, 0], "d_mm": 10}}],
])
def test_loops_that_cross_are_refused(entities: list[dict[str, Any]]) -> None:
    err = stops(part(sketch("s", entities), extrude("x", "s", 5.0)))
    assert (err.code, err.feature, err.reference) == ("INVALID_INPUT", "x", None)
    assert "cross; loops lie apart" in err.detail


def test_loops_side_by_side_make_one_solid_each() -> None:
    entities = [{"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 10}},
                {"id": "b", "circle": {"centre_mm": [20, 0], "d_mm": 10}}]
    body = main(rebuild_part(part(sketch("s", entities), extrude("x", "s", 5.0))))
    assert body["solids"] == 2
    assert body["volume_mm3"] == pytest.approx(2 * math.pi * 25 * 5)


def test_point_entities_take_no_part_in_a_profile() -> None:
    entities = [*rect("e", 0, 0, 4, 4), {"id": "p", "point": {"at_mm": [1, 1]}}]
    body = main(rebuild_part(part(sketch("s", entities), extrude("x", "s", 1.0))))
    assert body["volume_mm3"] == pytest.approx(16)


def test_faces_in_one_plane_merge_and_answer_to_both_names() -> None:
    body = main(rebuild_part(part(
        *plate(),
        sketch("s2", rect("f", 20, -10, 30, 10)),
        extrude("wing", "s2", 6.0, "add"),
    )))
    assert body["faces"] == 6
    assert body["names"]["plate.end"] == 1 and body["names"]["wing.end"] == 1


def test_intersect_keeps_the_common_part() -> None:
    body = main(rebuild_part(part(
        *plate(),
        sketch("s2", [{"id": "c", "circle": {"centre_mm": [20, 0], "d_mm": 20}}]),
        extrude("keep", "s2", 10.0, "intersect"),
    )))
    assert body["volume_mm3"] == pytest.approx(math.pi * 100 / 2 * 6)


def test_a_second_body_stays_apart() -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("s2", rect("c", 0, 0, 5, 5), offset_mm=10.0),
        extrude("cutter", "s2", 2.0, body="cutter"),
    ))
    assert set(result["bodies"]) == {"cutter", "main"}
    assert result["bodies"]["cutter"]["volume_mm3"] == pytest.approx(50)


def test_the_same_request_gives_the_same_result() -> None:
    request = part(*plate(), sketch("s2", rect("b", -5, -5, 5, 5), face="plate.end"),
                   extrude("boss", "s2", 3.0, "add"))
    assert json.dumps(rebuild_part(request)) == json.dumps(rebuild_part(request))


# ---- Where a rebuild stops --------------------------------------------------


def test_a_removed_face_names_the_feature_that_removed_it() -> None:
    err = stops(part(
        *plate(),
        sketch("s2", [{"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 4}}], face="plate.end"),
        extrude("pocket", "s2", 2.0, "cut", "reverse"),
        sketch("s3", [{"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 2}}],
               face="pocket.start"),
    ))
    assert (err.code, err.feature, err.reference) == ("REF_NOT_FOUND", "s3", "pocket.start")
    assert "removed by feature 'pocket'" in err.detail


def test_an_unknown_name_is_not_found() -> None:
    err = stops(part(*plate(), sketch("s2", rect("b", 0, 0, 1, 1), face="plate.top")))
    assert (err.code, err.reference) == ("REF_NOT_FOUND", "plate.top")
    assert "no feature made" in err.detail


def test_a_split_face_is_ambiguous_for_a_sketch() -> None:
    err = stops(part(
        *plate(),
        sketch("s2", rect("g", -1, -11, 1, 11), face="plate.end"),
        extrude("groove", "s2", 6.0, "cut", "reverse"),
        sketch("s3", rect("b", 5, -2, 7, 2), face="plate.end"),
    ))
    assert (err.code, err.feature, err.reference) == ("REF_AMBIGUOUS", "s3", "plate.end")
    assert "2 pieces" in err.detail


def test_every_piece_of_a_split_face_gives_one_frame() -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("s2", rect("g", -1, -11, 1, 11), face="plate.end"),
        extrude("groove", "s2", 6.0, "cut", "reverse"),
        sketch("s3", rect("b", 5, -2, 7, 2), face="plate.end", expect="all"),
        extrude("boss", "s3", 2.0, "add"),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(40 * 20 * 6 - 2 * 20 * 6 + 2 * 4 * 2)
    assert body["bbox_mm"]["max"] == pytest.approx([20, 10, 8])


def test_frames_on_one_plane_match_and_others_do_not() -> None:
    from acw_geometry.sketch import base_frame

    assert base_frame("XY", 6.0).same_plane(base_frame("XY", 6.0))
    assert not base_frame("XY", 6.0).same_plane(base_frame("XY", 5.0))
    assert not base_frame("XY", 0.0).same_plane(base_frame("XZ", 0.0))


def test_a_sketch_needs_a_planar_face() -> None:
    err = stops(part(
        *plate(),
        sketch("s2", [{"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 4}}], face="plate.end"),
        extrude("pocket", "s2", 2.0, "cut", "reverse"),
        sketch("s3", rect("b", 0, 0, 1, 1), face="pocket.side[c]"),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "s3")


def test_an_open_profile_says_where() -> None:
    entities = rect("e", 0, 0, 10, 10)[:3]
    err = stops(part(sketch("s", entities), extrude("x", "s", 1.0)))
    assert (err.code, err.feature) == ("INVALID_INPUT", "x")
    assert "not closed" in err.detail and "e_front" in err.detail


@pytest.mark.parametrize(("entity", "says"), [
    ({"id": "l", "line": {"from_mm": [1, 1], "to_mm": [1, 1]}}, "no length"),
    ({"id": "a", "arc": {"from_mm": [0, 0], "through_mm": [1, 0], "to_mm": [2, 0]}}, "one line"),
    ({"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 0}}, "no size"),
])
def test_degenerate_entities_are_refused(entity: dict[str, Any], says: str) -> None:
    err = stops(part(sketch("s", [entity])))
    assert (err.code, err.feature) == ("INVALID_INPUT", "s")
    assert says in err.detail


def test_a_feature_that_is_not_an_object_is_refused() -> None:
    err = stops({"part": "p", "features": ["x"]})
    assert (err.code, err.feature) == ("INVALID_INPUT", "features[0]")


@pytest.mark.parametrize(("feature", "says"), [
    (extrude("x", "s", 1.0, direction="sideways"), "unknown direction 'sideways'"),
    ({**sketch("t", rect("f", 0, 0, 1, 1)), "on": {"plane": "XW"}}, "unknown base plane 'XW'"),
    (sketch("t", rect("f", 0, 0, 1, 1), face="x.end", expect="some"), "not 'some'"),
])
def test_unknown_values_are_named(feature: dict[str, Any], says: str) -> None:
    err = stops(part(sketch("s", rect("e", 0, 0, 5, 5)), extrude("x", "s", 1.0), feature)
                if feature["id"] == "t" else part(sketch("s", rect("e", 0, 0, 5, 5)), feature))
    assert err.code == "INVALID_INPUT"
    assert says in err.detail


@pytest.mark.parametrize(("features", "says"), [
    ([*plate(), extrude("again", "outline", 1.0)], "exists already"),
    ([sketch("s", rect("e", 0, 0, 1, 1)), extrude("x", "s", 1.0, "add")], "does not exist"),
    ([extrude("x", "nowhere", 1.0)], "no earlier sketch"),
    ([sketch("s", rect("e", 0, 0, 1, 1)), cut_through("s", operation="new")],
     "only a cut runs through"),
    ([sketch("s", rect("e", 0, 0, 1, 1)), extrude("x", "s", 0.0)], "above zero"),
    ([{"id": "f", "type": "script"}], "does not replay 'script'"),
])
def test_requests_the_core_would_never_send_are_refused(
    features: list[dict[str, Any]], says: str,
) -> None:
    err = stops(part(*features))
    assert err.code == "INVALID_INPUT"
    assert says in err.detail
