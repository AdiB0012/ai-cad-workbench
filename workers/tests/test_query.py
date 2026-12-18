"""`query`: `measure@1` on the kernel's shapes of named faces and edges (F-109)."""

from __future__ import annotations

import io
import json
import math
from typing import Any

import pytest

from acw_geometry import frame
from acw_geometry.errors import RebuildError
from acw_geometry.query import QueryError, check, query
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, serve
from test_holes_patterns import hole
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
    assert isinstance(stopped, RebuildError)
    assert (stopped.code, stopped.reference) == ("REF_NOT_FOUND", "plate.nowhere")


@pytest.mark.parametrize(("spec", "why"), [
    (None, "measure takes"),
    ({"what": "volume"}, "measure takes"),
    ({"what": "distance", "refs": [{"face": "a"}]}, "takes 2 references"),
    ({"what": "radius"}, "takes 1 references"),
    ({"what": "area", "refs": [{"face": 3}]}, "a reference is"),
    ({"what": "area", "refs": [{"edge": ["a"]}]}, "a reference is"),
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
