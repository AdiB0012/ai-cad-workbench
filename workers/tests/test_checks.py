"""`check`: printability checks on the kernel's shapes (F-504)."""

from __future__ import annotations

import io
import json
import math
from typing import Any

import pytest

from acw_geometry import frame
from acw_geometry.checks import check, check_request
from acw_geometry.query import QueryError
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, printability, serve
from test_blends import FRONT, chamfer, edge, fillet, shell
from test_rebuild import extrude, part, plate, rect, sketch

# What the checks of what hangs over take, as the core sends it for a
# 0.4 mm nozzle.
HANG = {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08}


def checked(features: list[dict[str, Any]], max_deg: float = 45.0) -> dict[str, Any]:
    params = part(*features)
    params["checks"] = {"overhang": {**HANG, "max_deg": max_deg}}
    assert check_request(params["checks"]) is None
    answer = check(params)
    assert answer["part"] == "test"
    result: dict[str, Any] = answer["overhang"]
    return result


def outline(prefix: str, points: list[tuple[float, float]]) -> list[dict[str, Any]]:
    """A closed polygon of lines named <prefix>0, <prefix>1, ..."""
    return [
        {"id": f"{prefix}{i}", "line": {"from_mm": list(a), "to_mm": list(points[(i + 1) % len(points)])}}
        for i, a in enumerate(points)
    ]


def widening(angle_deg: float) -> list[dict[str, Any]]:
    """A bar 10 mm high whose right side leans out by `angle_deg` from the
    vertical as it rises, drawn on XZ and extruded 4 mm along -Y."""
    lean = 10.0 * math.tan(math.radians(angle_deg))
    points = [(0.0, 0.0), (10.0, 0.0), (10.0 + lean, 10.0), (0.0, 10.0)]
    return [sketch("s", outline("e", points), plane="XZ"), extrude("bar", "s", 4.0)]


def ledge() -> list[dict[str, Any]]:
    """The 40 × 20 × 6 mm plate with a 60 × 20 × 4 mm slab on top: the slab
    juts out 10 mm on either side over nothing."""
    return [*plate(),
            sketch("top", rect("t", -30, -10, 30, 10), offset_mm=6.0),
            extrude("slab", "top", 4.0, operation="add")]


def test_a_plate_on_the_plate_has_no_overhang() -> None:
    assert checked(plate()) == {"angle_deg": 0.0, "faces": [], "unnamed": 0}


def test_a_face_that_juts_out_over_nothing_overhangs_by_90_degrees() -> None:
    result = checked(ledge())
    assert result["angle_deg"] == pytest.approx(90.0)
    assert result["faces"] == ["slab.start"]
    assert result["unnamed"] == 0


def test_a_side_is_measured_from_the_vertical_against_the_limit() -> None:
    # 45 degrees prints at a 45 degree limit; 60 does not.
    at_limit = checked(widening(45.0))
    assert at_limit["angle_deg"] == pytest.approx(45.0)
    assert at_limit["faces"] == []
    steep = checked(widening(60.0))
    assert steep["angle_deg"] == pytest.approx(60.0)
    assert steep["faces"] == ["bar.side[e1]"]
    # The limit is the core's: a tighter one finds the 45 degree side.
    assert checked(widening(45.0), max_deg=40.0)["faces"] == ["bar.side[e1]"]


def test_a_side_that_leans_in_does_not_overhang() -> None:
    assert checked(widening(-30.0))["faces"] == []
    assert checked(widening(-30.0))["angle_deg"] == pytest.approx(0.0)


# The front edge along the plate's bottom face.
BOTTOM_FRONT = ["plate.start", "plate.side[e_front]"]


def test_a_fillet_on_the_bottom_edge_overhangs_and_a_chamfer_does_not() -> None:
    # On the top edge a fillet looks up and overhangs nothing.
    assert checked([*plate(), fillet("round", [edge("e", FRONT)], 2.0)])["faces"] == []
    rounded = checked([*plate(), fillet("round", [edge("e", BOTTOM_FRONT)], 2.0)])
    assert rounded["angle_deg"] == pytest.approx(90.0, abs=1e-6)
    # Its face carries two names that one face each carries: the first.
    assert rounded["faces"] == ["round.face"]
    bevelled = checked([*plate(), chamfer("bevel", [edge("e", BOTTOM_FRONT)], 2.0)])
    assert bevelled["angle_deg"] == pytest.approx(45.0)
    assert bevelled["faces"] == []


def test_the_answer_is_the_same_each_time() -> None:
    features = [*ledge(), fillet("round", [edge("e", ["slab.end", "slab.side[t_front]"])], 1.0)]
    first = checked(features)
    assert checked(features) == first


def test_a_part_with_no_body_cannot_be_checked() -> None:
    params = part(sketch("s", rect("e", 0, 0, 10, 10)))
    params["checks"] = {"overhang": HANG}
    with pytest.raises(QueryError) as stopped:
        check(params)
    assert stopped.value.code == "INVALID_INPUT"


WALLS = {"min_wall": {"min_mm": 0.84, "max_lean_deg": 45.0},
         "smallest_feature": {"min_mm": 0.4, "max_lean_deg": 45.0}}


def walls(features: list[dict[str, Any]]) -> dict[str, Any]:
    params = part(*features)
    params["checks"] = WALLS
    return check(params)


def fin(thickness: float) -> list[dict[str, Any]]:
    """A fin `thickness` thick, 40 mm long and 10 mm tall, standing on XY."""
    return [sketch("s", rect("e", 0, 0, 40, thickness)), extrude("fin", "s", 10.0)]


def test_a_block_has_no_thin_wall() -> None:
    answer = walls(plate())
    # Level rays cross the plate; its top and bottom are no walls.
    assert answer["min_wall"] == {"thinnest_mm": pytest.approx(20.0), "faces": [], "unnamed": 0}
    assert answer["smallest_feature"]["faces"] == []


def test_a_thin_fin_is_listed_against_each_limit_it_is_under() -> None:
    weak = walls(fin(0.6))
    assert weak["min_wall"]["thinnest_mm"] == pytest.approx(0.6)
    assert weak["min_wall"]["faces"] == ["fin.side[e_back]", "fin.side[e_front]"]
    assert weak["smallest_feature"]["faces"] == []
    too_thin = walls(fin(0.3))
    assert too_thin["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3)
    assert too_thin["smallest_feature"]["faces"] == ["fin.side[e_back]", "fin.side[e_front]"]


def test_a_wall_at_the_limit_passes() -> None:
    assert walls(fin(0.84))["min_wall"]["faces"] == []


def test_a_sheet_lying_flat_is_no_wall() -> None:
    # 0.3 mm thick, but printed as layers: its level rays cross it lengthwise.
    sheet = [sketch("s", rect("e", 0, 0, 40, 30)), extrude("sheet", "s", 0.3)]
    assert walls(sheet)["min_wall"] == {"thinnest_mm": pytest.approx(30.0), "faces": [],
                                        "unnamed": 0}


def test_a_thin_wall_names_the_faces_on_both_its_sides() -> None:
    # A tray of 0.6 mm walls: each ray from a wall's inside meets its outside.
    tray = [*plate(), shell("tray", ["plate.end"], 0.6)]
    answer = walls(tray)
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.6)
    faces = answer["min_wall"]["faces"]
    assert "plate.side[e_front]" in faces
    assert any(name.startswith("tray.") for name in faces), faces
    assert answer["smallest_feature"]["faces"] == []


def test_a_round_wall_is_measured_on_its_exact_surface() -> None:
    tube = [
        sketch("s", [{"id": "o", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 10.0}},
                     {"id": "i", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 9.2}}]),
        extrude("tube", "s", 20.0),
    ]
    answer = walls(tube)
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.4, abs=1e-6)
    assert answer["smallest_feature"]["faces"] == []


def test_a_wall_that_tapers_is_measured_where_it_is_thinnest() -> None:
    # 0.1 mm thick at one end and 3 mm at the other: a flat face's mesh
    # takes two triangles, so their middles alone would read about 1 mm.
    wedge = [sketch("s", outline("w", [(0, 0), (40, 0), (40, 3), (0, 0.1)])), extrude("wedge", "s", 10.0)]
    answer = walls(wedge)
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.1, abs=0.01)
    assert "wedge.side[w0]" in answer["smallest_feature"]["faces"]
    assert "wedge.side[w2]" in answer["smallest_feature"]["faces"]


def test_a_short_thin_stretch_between_two_faces_is_found() -> None:
    # Two slots that overlap for 4 mm of their 20 and 40, 0.2 mm apart.
    slots = [
        sketch("s", rect("e", 0, 0, 60, 10)), extrude("block", "s", 10.0),
        sketch("a", rect("a", 2, -1, 22, 5.1)), extrude("slot_a", "a", 10.0, "cut"),
        sketch("b", rect("b", 18, 5.3, 58, 11)), extrude("slot_b", "b", 10.0, "cut"),
    ]
    answer = walls(slots)
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.2, abs=1e-6)
    assert answer["smallest_feature"]["faces"] == ["slot_a.side[a_back]", "slot_b.side[b_front]"]


def test_a_corner_sharper_than_45_degrees_is_a_thin_detail_and_a_blunter_one_is_not() -> None:
    def triangle(apex_deg: float) -> list[dict[str, Any]]:
        height = 10.0 / math.tan(math.radians(apex_deg / 2))
        return [sketch("s", outline("w", [(0, 0), (20, 0), (10, height)])), extrude("prism", "s", 10.0)]

    sharp = walls(triangle(30.0))
    assert sharp["smallest_feature"]["faces"] == ["prism.side[w1]", "prism.side[w2]"]
    # Each ray of an equilateral prism leaves through a side turned 60
    # degrees from it: those measure corners, so no wall is thin.
    blunt = walls(triangle(60.0))
    assert blunt["min_wall"] == {"thinnest_mm": None, "faces": [], "unnamed": 0}
    assert blunt["smallest_feature"] == {"thinnest_mm": None, "faces": [], "unnamed": 0}


def standing(points: list[tuple[float, float]]) -> dict[str, Any]:
    """The wall answers of `points`, drawn on XZ and extruded 10 mm."""
    return walls([sketch("s", outline("w", points), plane="XZ"), extrude("bar", "s", 10.0)])


def lean(degrees: float, height: float) -> float:
    """How far aside a line goes that leans by `degrees` over `height`."""
    return height * math.tan(math.radians(degrees))


def ridge(left_deg: float, right_deg: float) -> dict[str, Any]:
    """A roof 10 mm high whose sides lean by so much from the vertical."""
    return standing([(-lean(left_deg, 10), 0), (lean(right_deg, 10), 0), (0, 10)])


@pytest.mark.parametrize(("left", "right"), [(25, 25), (30, 30), (44, 44), (5, 45), (20, 45)])
def test_the_ridge_of_a_roof_is_a_corner_and_no_thin_wall(left: float, right: float) -> None:
    # Both sides are walls, and a level ray leaves each within 45 degrees of
    # facing it, but the two stand at more than that to each other. What is
    # left are the rays from one gable to the other.
    answer = ridge(left, right)
    assert answer["min_wall"] == {"thinnest_mm": pytest.approx(10.0), "faces": [], "unnamed": 0}
    assert answer["smallest_feature"]["faces"] == []


@pytest.mark.parametrize(("left", "right"), [(15, 15), (0, 30), (0, 45), (20, 25), (-20, 45)])
def test_a_ridge_of_45_degrees_or_less_is_a_thin_detail(left: float, right: float) -> None:
    answer = ridge(left, right)
    assert answer["smallest_feature"]["thinnest_mm"] < 0.01
    assert answer["smallest_feature"]["faces"] == ["bar.side[w1]", "bar.side[w2]"]


@pytest.mark.parametrize(("top", "thinnest"), [(0.6, 0.6), (0.3, 0.3), (3.0, 2.0)])
def test_a_wall_that_leans_is_measured_as_one_that_stands(top: float, thinnest: float) -> None:
    # 2 mm thick at its foot, or as even as it is thin.
    foot = 0.6 if top == 0.6 else 2.0
    aside = lean(40, 20)
    answer = standing([(0, 0), (foot, 0), (aside + top, 20), (aside, 20)])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(thinnest, abs=0.002)
    assert answer["min_wall"]["faces"] == ([] if thinnest == 2.0 else ["bar.side[w1]", "bar.side[w3]"])


def test_a_neck_between_leaning_faces_is_measured() -> None:
    # Two grooves of 60 degrees, one from each side, leave 0.3 mm between
    # them. The faces stand as those of a ridge do, but the part goes on.
    wide = 0.15 + lean(30, 5)
    answer = standing([(-wide, 0), (wide, 0), (0.15, 5), (wide, 10), (-wide, 10), (-0.15, 5)])
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.02)
    assert answer["smallest_feature"]["faces"] == [f"bar.side[w{i}]" for i in (1, 2, 4, 5)]


@pytest.mark.parametrize("plate", [0.05, 0.2, 5.0])
def test_a_neck_under_a_plate_is_measured_however_thin_the_plate(plate: float) -> None:
    wide, top = 0.15 + lean(30, 5), 5 + plate
    answer = standing([(-wide, 0), (wide, 0), (0.15, 5), (3, 5), (3, top), (-3, top), (-3, 5), (-0.15, 5)])
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.02)
    assert answer["smallest_feature"]["faces"] == ["bar.side[w1]", "bar.side[w7]"]


def test_a_rod_on_its_side_is_as_thick_as_its_middle() -> None:
    # Its top is round: the sides of a layer near it lean as a ridge's do.
    def rod(d: float) -> dict[str, Any]:
        return walls([sketch("s", [{"id": "o", "circle": {"centre_mm": [0, 0], "d_mm": d}}], plane="XZ"),
                      extrude("rod", "s", 10.0)])

    assert rod(1.1)["min_wall"]["faces"] == []
    assert rod(0.4)["smallest_feature"]["faces"] == ["rod.side[o]"]


def test_a_large_part_spreads_its_points_to_stay_within_the_limit() -> None:
    # 250 × 250 × 200 mm of walls would take about 1.6 million points at
    # 0.5 mm; spread out, the walls are still measured whole.
    box = [sketch("s", rect("e", 0, 0, 250, 250)), extrude("box", "s", 200.0)]
    answer = walls(box)
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(250.0)


def test_the_wall_answer_is_the_same_each_time() -> None:
    tray = [*plate(), shell("tray", ["plate.end"], 0.6)]
    assert walls(tray) == walls(tray)


@pytest.mark.parametrize(("spec", "why"), [
    ({"min_wall": {"min_mm": 0.84}}, "takes min_mm, max_lean_deg"),
    ({"smallest_feature": {"min_mm": -1, "max_lean_deg": 45}}, "finite number"),
    (None, "at least one check"),
    ({}, "at least one check"),
    ({"bridges": {"max_mm": 5}}, "not 'bridges'"),
    ({"overhang": {}}, "takes max_deg, max_ledge_mm, max_rim_mm, min_gap_mm"),
    ({"overhang": {**HANG, "min_deg": 0}}, "takes max_deg"),
    ({"overhang": {**HANG, "max_deg": "45"}}, "finite number"),
    ({"overhang": {**HANG, "max_deg": True}}, "finite number"),
    ({"overhang": {**HANG, "max_deg": -1}}, "finite number"),
    ({"overhang": {**HANG, "max_deg": math.nan}}, "finite number"),
    ({"horizontal_hole": HANG}, "takes max_deg, max_ledge_mm, max_rim_mm, min_gap_mm, max_d_mm"),
    ({"bridge": {**HANG, "max_span_mm": math.inf}}, "finite number"),
    ({"sharp_corner": {"load": "+Z", "max_turn_deg": 45}}, "one of X, Y, Z"),
    ({"sharp_corner": {"load": ["Z"], "max_turn_deg": 45}}, "one of X, Y, Z"),
])
def test_checks_the_worker_does_not_take_are_refused(spec: Any, why: str) -> None:
    reason = check_request(spec)
    assert reason is not None
    assert why in reason


def _ask(params: Any) -> dict[str, Any]:
    inp, out = io.BytesIO(), io.BytesIO()
    frame.write(inp, {"jsonrpc": "2.0", "id": 1, "method": "check", "params": params})
    inp.seek(0)
    kernel = Kernel()
    kernel.start()
    assert serve(inp, out, kernel) == 0
    out.seek(0)
    body = frame.read_body(out)
    assert body is not None
    reply: dict[str, Any] = json.loads(body)
    return reply


def test_the_server_answers_a_check_and_names_why_one_stops() -> None:
    params = {**part(*ledge()), "checks": {"overhang": HANG}}
    assert _ask(params)["result"]["overhang"]["faces"] == ["slab.start"]
    assert _ask({**params, "checks": {"overhang": {}}})["error"]["code"] == INVALID_PARAMS
    assert _ask({"part": "p", "checks": params["checks"]})["error"]["code"] == INVALID_PARAMS
    broken = {**part(sketch("s", rect("e", 0, 0, 10, 10)), extrude("x", "nothing", 4.0)),
              "checks": params["checks"]}
    reply = _ask(broken)
    assert reply["error"]["code"] == REBUILD_FAILED
    assert reply["error"]["data"]["feature"] == "x"


def test_a_kernel_that_did_not_load_is_the_worker_s_failure_not_the_check_s() -> None:
    kernel = Kernel()
    kernel._status = ("failed", "ImportError: no OCP")
    kernel._ready.set()
    params = {**part(*ledge()), "checks": {"overhang": HANG}}
    error = printability(1, params, kernel)["error"]
    assert error["code"] == REBUILD_FAILED
    assert error["data"]["code"] == "WORKER_CRASHED"
    assert error["data"]["feature"] is None
    assert "ImportError: no OCP" in error["data"]["message"]


def test_a_worker_out_of_memory_is_its_own_failure(monkeypatch: pytest.MonkeyPatch) -> None:
    def short(_params: Any) -> dict[str, Any]:
        raise MemoryError

    # The server imports `check` from its module on each call.
    monkeypatch.setattr("acw_geometry.checks.check", short)
    kernel = Kernel()
    kernel._status = ("ready", None)
    kernel._ready.set()
    params = {**part(*ledge()), "checks": {"overhang": HANG}}
    error = printability(1, params, kernel)["error"]
    assert error["data"]["code"] == "WORKER_CRASHED"
