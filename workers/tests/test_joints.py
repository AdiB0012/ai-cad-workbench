"""`rebuild_part` with pins, alignment pins and dovetails (F-503): shapes,
names, errors, and their copies in patterns and mirrors."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Cone, GeomAbs_Cylinder, GeomAbs_Plane
from test_holes_patterns import PLATE_MM3, linear, mirror, where
from test_rebuild import main, part, plate, stops

from acw_geometry.rebuild import rebuild_part, replay


def pin(fid: str, end: str, at: list[tuple[str, float, float]], d_mm: float, length_mm: float,
        chamfer_mm: float | None = None, kind: str = "pin",
        on: str = "plate.end") -> dict[str, Any]:
    """One end of a pin joint at listed points (id, u, v), with the numbers
    the core would send."""
    out: dict[str, Any] = {"id": fid, "type": kind, "body": "main",
                           "on": {"face": on, "expect": "one"}, "end": end,
                           "diameter_mm": d_mm, "length_mm": length_mm,
                           "points": [{"id": pid, "at_mm": [u, v]} for pid, u, v in at]}
    if chamfer_mm is not None:
        out["chamfer_mm"] = chamfer_mm
    return out


def dovetail(fid: str, end: str, start: tuple[float, float], stop: tuple[float, float],
             neck_mm: float, wide_mm: float, depth_mm: float, extend_mm: float = 0.0,
             on: str = "plate.end") -> dict[str, Any]:
    return {"id": fid, "type": "dovetail", "body": "main", "on": {"face": on, "expect": "one"},
            "end": end, "from_mm": list(start), "to_mm": list(stop), "neck_mm": neck_mm,
            "wide_mm": wide_mm, "depth_mm": depth_mm, "extend_mm": extend_mm}


def kind(params: dict[str, Any], name: str) -> Any:
    state, _ = replay(params)
    faces = state.bodies["main"].names.faces[name]
    assert len(faces) == 1, name
    return BRepAdaptor_Surface(faces[0]).GetType()


def radius(params: dict[str, Any], name: str) -> float:
    state, _ = replay(params)
    return float(BRepAdaptor_Surface(state.bodies["main"].names.faces[name][0]).Cylinder()
                 .Radius())


def cylinder(r_mm: float, h_mm: float) -> float:
    return math.pi * r_mm * r_mm * h_mm


def frustum(r1_mm: float, r2_mm: float, h_mm: float) -> float:
    return math.pi * h_mm * (r1_mm * r1_mm + r1_mm * r2_mm + r2_mm * r2_mm) / 3


def trapezoid(neck_mm: float, wide_mm: float, depth_mm: float) -> float:
    return (neck_mm + wide_mm) / 2 * depth_mm


# ---- Pins ------------------------------------------------------------------


def test_a_pin_stands_out_of_its_face_named_after_its_point() -> None:
    params = part(*plate(), pin("p", "pin", [("a", -10.0, 0.0), ("b", 10.0, 0.0)], 4.0, 5.0))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 2 * cylinder(2, 5))
    assert body["bbox_mm"]["max"][2] == pytest.approx(11.0)
    assert result["features"][-1] == {
        "id": "p", "faces_made": ["p[a].outer", "p[a].top", "p[b].outer", "p[b].top"]}
    assert kind(params, "p[a].outer") == GeomAbs_Cylinder
    assert radius(params, "p[a].outer") == pytest.approx(2.0)
    assert where(params, "p[b].top") == pytest.approx((10.0, 0.0, 11.0))
    # The pin's base merges with the plate's top: one solid, one top face.
    assert body["solids"] == 1
    assert body["names"]["plate.end"] == 1


def test_a_pins_hole_is_cut_to_the_length_sent() -> None:
    params = part(*plate(), pin("p", "hole", [("a", -10.0, 0.0)], 4.4, 4.2))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - cylinder(2.2, 4.2))
    assert result["features"][-1] == {"id": "p", "faces_made": ["p[a].floor", "p[a].wall"]}
    assert radius(params, "p[a].wall") == pytest.approx(2.2)
    assert where(params, "p[a].floor") == pytest.approx((-10.0, 0.0, 1.8))


def test_an_alignment_pin_is_chamfered_at_its_tip() -> None:
    params = part(*plate(),
                  pin("p", "pin", [("a", 0.0, 0.0)], 4.0, 5.0, 0.63, kind="alignment_pin"))
    body = main(rebuild_part(params))
    expected = cylinder(2, 5 - 0.63) + frustum(2, 2 - 0.63, 0.63)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + expected)
    assert kind(params, "p[a].chamfer") == GeomAbs_Cone
    assert kind(params, "p[a].top") == GeomAbs_Plane
    assert where(params, "p[a].top") == pytest.approx((0.0, 0.0, 11.0))


def test_an_alignment_pins_hole_is_chamfered_at_its_mouth() -> None:
    params = part(*plate(),
                  pin("p", "hole", [("a", 0.0, 0.0)], 4.4, 4.2, 0.63, kind="alignment_pin"))
    body = main(rebuild_part(params))
    expected = cylinder(2.2, 4.2 - 0.63) + frustum(2.2 + 0.63, 2.2, 0.63)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - expected)
    assert kind(params, "p[a].chamfer") == GeomAbs_Cone
    assert radius(params, "p[a].wall") == pytest.approx(2.2)


def test_a_pins_hole_deeper_than_the_part_is_refused() -> None:
    stopped = stops(part(*plate(), pin("p", "hole", [("a", 0.0, 0.0)], 4.4, 6.2)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "p"
    assert stopped.detail.startswith(
        "hole p[a] runs out of the part: the part is thinner there than the pin's hole")


@pytest.mark.parametrize("end", ["pin", "hole"])
def test_a_pin_off_its_face_is_refused(end: str) -> None:
    stopped = stops(part(*plate(), pin("p", end, [("a", 30.0, 0.0)], 4.0, 3.0)))
    assert stopped.code == "INVALID_INPUT"
    assert "point 'a' at (30, 0, 6) mm lies off the face" in stopped.detail


def test_a_pins_numbers_are_checked() -> None:
    wrong_end = stops(part(*plate(), pin("p", "peg", [("a", 0.0, 0.0)], 4.0, 3.0)))
    assert "a pin's end is one of pin, hole, not 'peg'" in wrong_end.detail
    too_big = stops(part(*plate(), pin("p", "pin", [("a", 0.0, 0.0)], 4.0, 3.0, 2.0)))
    assert "the chamfer must be smaller than the pin's radius" in too_big.detail


def test_a_pattern_and_a_mirror_copy_pins_and_their_holes() -> None:
    params = part(*plate(), pin("p", "pin", [("a", -15.0, 0.0)], 3.0, 4.0, 0.5,
                                kind="alignment_pin"),
                  linear("row", ["p"], 3, 5.0),
                  pin("h", "hole", [("a", -15.0, 5.0)], 3.4, 3.0),
                  mirror("m", ["h"], {"plane": "XZ", "offset_mm": 0.0}))
    result = rebuild_part(params)
    body = main(result)
    pins = 3 * (cylinder(1.5, 3.5) + frustum(1.5, 1.0, 0.5))
    holes = 2 * cylinder(1.7, 3.0)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + pins - holes)
    assert body["names"]["row[2]/p[a].chamfer"] == 1
    assert where(params, "row[2]/p[a].top") == pytest.approx((-5.0, 0.0, 10.0))
    assert where(params, "m[1]/h[a].floor") == pytest.approx((-15.0, -5.0, 3.0))


def test_a_copied_pin_off_every_face_is_refused() -> None:
    stopped = stops(part(*plate(), pin("p", "pin", [("a", 15.0, 0.0)], 3.0, 4.0),
                         linear("row", ["p"], 2, 10.0)))
    assert "copy row[1]/p[a] lands at (25, 0, 6) mm, outside every face" in stopped.detail


# ---- Dovetails ---------------------------------------------------------------


def test_a_tail_stands_on_its_face_widest_at_its_top() -> None:
    params = part(*plate(), dovetail("d", "tail", (-20.0, 0.0), (20.0, 0.0), 8.0, 10.309, 2.0))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + trapezoid(8.0, 10.309, 2.0) * 40)
    assert result["features"][-1] == {
        "id": "d",
        "faces_made": ["d.end", "d.side[left]", "d.side[right]", "d.start", "d.top"]}
    assert where(params, "d.top") == pytest.approx((0.0, 0.0, 8.0))
    # Walking along +X with the top's normal up, left is +Y.
    left = where(params, "d.side[left]")
    assert left[1] > 4.0 and left[2] == pytest.approx(7.0)
    assert where(params, "d.start")[0] == pytest.approx(-20.0)
    assert body["solids"] == 1


def test_a_slot_is_cut_widest_at_its_floor_and_runs_past_its_ends() -> None:
    params = part(*plate(),
                  dovetail("d", "slot", (-20.0, 0.0), (20.0, 0.0), 8.462, 11.233, 2.2, 0.2))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - trapezoid(8.462, 11.233, 2.2) * 40)
    # The slot runs out at both ends, so it has no start and no end.
    assert result["features"][-1] == {
        "id": "d", "faces_made": ["d.floor", "d.side[left]", "d.side[right]"]}
    assert where(params, "d.floor") == pytest.approx((0.0, 0.0, 3.8))
    assert where(params, "d.side[left]")[1] > 4.0


def test_a_slot_that_stops_inside_the_part_has_ends() -> None:
    params = part(*plate(), dovetail("d", "slot", (-10.0, 0.0), (10.0, 0.0), 6.0, 8.0, 2.0, 0.2))
    result = rebuild_part(params)
    assert result["features"][-1]["faces_made"] == [
        "d.end", "d.floor", "d.side[left]", "d.side[right]", "d.start"]
    assert where(params, "d.end")[0] == pytest.approx(10.2)


def leaning(feature: dict[str, Any], end: str, past_mm: float) -> dict[str, Any]:
    """`feature` with the end `end` at 45 degrees, `past_mm` past the run's
    end at the face."""
    return {**feature, "sloped": end,
            "slope": {"extend_mm": past_mm + 1.0,
                      "planes": [{"past_mm": past_mm, "falls": [0.0, 1.0]}]}}


@pytest.mark.parametrize("end, sign", [("start", -1.0), ("end", 1.0)])
def test_a_dovetail_that_stops_inside_the_part_may_lean_at_its_stop(
        end: str, sign: float) -> None:
    run = ((-10.0, 0.0), (10.0, 0.0))
    # A tail 6 to 8 mm wide and 2 mm high, and its slot 0.2 mm around it.
    tail = part(*plate(), leaning(dovetail("d", "tail", *run, 6.0, 8.0, 2.0), end, 0.0))
    gap = 0.2 * math.sqrt(2.0)
    slot = part(*plate(), leaning(dovetail("d", "slot", *run, 6.4, 8.6, 2.2, 0.2), end, gap))
    built, cut = rebuild_part(tail), rebuild_part(slot)
    # The slope takes the last 2 mm of the run off, half of it.
    whole = trapezoid(6.0, 8.0, 2.0) * 20.0
    lost = main(built)["volume_mm3"] - PLATE_MM3 - whole
    assert -lost == pytest.approx(2.0 * (6.0 / 2.0 + 2.0 / 3.0) * 2.0)
    assert built["features"][-1]["faces_made"] == [
        "d.end", "d.side[left]", "d.side[right]", "d.start", "d.top"]
    assert cut["features"][-1]["faces_made"] == [
        "d.end", "d.floor", "d.side[left]", "d.side[right]", "d.start"]
    # At the face the tail ends where the run does, and the slot stops 0.2 mm
    # further, square to its slope.
    other = "start" if end == "end" else "end"
    for params, at in ((tail, 10.0), (slot, 10.2)):
        assert sign * where(params, f"d.{other}")[0] == pytest.approx(-at)
    for params, name, normal in ((tail, "top", 1.0), (slot, "floor", -1.0)):
        state, _ = replay(params)
        plane = BRepAdaptor_Surface(state.bodies["main"].names.faces[f"d.{end}"][0]).Plane()
        way = plane.Axis().Direction()
        assert abs(way.X()) == pytest.approx(math.sqrt(0.5))
        assert abs(way.Z()) == pytest.approx(math.sqrt(0.5))
        # Past the run's end at the face, and short of it at the top or floor.
        x = plane.Location().X() + (plane.Location().Z() - 6.0) * normal
        assert sign * x == pytest.approx(10.0 if normal > 0 else 10.0 + gap)
        assert where(params, f"d.{name}")[0] * sign < 0.0


def test_a_slot_deeper_than_the_part_is_refused() -> None:
    stopped = stops(part(*plate(), dovetail("d", "slot", (-20.0, 0.0), (20.0, 0.0), 6.0, 8.0,
                                            6.5)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.detail.startswith(
        "slot d runs out of the part: the part is thinner there than the slot")


def test_a_dovetails_layout_is_checked() -> None:
    same = stops(part(*plate(), dovetail("d", "tail", (0.0, 0.0), (0.0, 0.0), 6.0, 8.0, 2.0)))
    assert "from and to are the same point" in same.detail
    off = stops(part(*plate(), dovetail("d", "tail", (30.0, 0.0), (40.0, 0.0), 6.0, 8.0, 2.0)))
    assert "the middle of the dovetail, at (35, 0, 6) mm, lies off the face" in off.detail
    wrong = stops(part(*plate(), dovetail("d", "rail", (0.0, 0.0), (5.0, 0.0), 6.0, 8.0, 2.0)))
    assert "a dovetail's end is one of tail, slot, not 'rail'" in wrong.detail


def test_a_mirror_copies_a_tail() -> None:
    params = part(*plate(), dovetail("d", "tail", (-20.0, 5.0), (20.0, 5.0), 3.0, 4.0, 1.0),
                  mirror("m", ["d"], {"plane": "XZ", "offset_mm": 0.0}))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 2 * trapezoid(3.0, 4.0, 1.0) * 40)
    assert where(params, "m[1]/d.top") == pytest.approx((0.0, -5.0, 7.0))
