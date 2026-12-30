"""The thin place under the bottom of a sharp groove (F-504, `grooves.py`)."""

from __future__ import annotations

import math
from typing import Any

import pytest

from acw_geometry import checks, grooves
from test_checks import lean, outline, standing, walls
from test_profiles import revolve
from test_rebuild import extrude, rect, sketch

Points = list[tuple[float, float]]


def seen_from_above(points: Points, height: float = 10.0) -> dict[str, Any]:
    """The wall answers of `points`, drawn on XY and extruded."""
    return walls([sketch("s", outline("w", points)), extrude("bar", "s", height)])


def turned(points: Points, degrees: float) -> Points:
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return [(c * x - s * y, s * x + c * y) for x, y in points]


def notched(neck: float, side_deg: float) -> Points:
    """A wall 60 mm long and 5 mm thick with a V groove that leaves `neck`,
    whose sides stand `side_deg` off the groove's middle."""
    aside = lean(side_deg, 5 - neck)
    return [(-30, 0), (30, 0), (30, 5), (aside, 5), (0, neck), (-aside, 5), (-30, 5)]


def wall() -> list[dict[str, Any]]:
    """A wall 30 mm long, 5 mm thick and 20 mm high."""
    return [sketch("s", rect("e", -15, 0, 15, 5)), extrude("wall", "s", 20.0)]


def groove(name: str, slope_deg: float, side_deg: float, neck: float, front: bool = False,
           deeper_deg: float = 0.0) -> list[dict[str, Any]]:
    """A V groove across the back of `wall`, or its front, that leaves `neck`
    in the middle of it. It runs at `slope_deg` from level, and gets deeper on
    the way by `deeper_deg`."""
    c, s = math.cos(math.radians(slope_deg)), math.sin(math.radians(slope_deg))
    down, flat = math.sin(math.radians(deeper_deg)), math.cos(math.radians(deeper_deg))
    out, at = (-1.0, 5 - neck) if front else (1.0, neck)
    along = [c * flat, -out * down, s * flat]
    frame = {"origin_mm": [-60 * along[0], at - 60 * along[1], 10 - 60 * along[2]],
             "x": [c * down, out * flat, s * down], "normal": along}
    side = lean(side_deg, 8)
    return [{"id": f"{name}_sketch", "type": "sketch", "on": {"frame": frame},
             "entities": outline("v", [(0, 0), (8, -side), (8, side)])},
            extrude(name, f"{name}_sketch", 120.0, "cut")]


@pytest.mark.parametrize(("side", "way"), [(10, 0), (30, 0), (30, 33), (44, 0), (45, 0), (45, 33), (50, 0), (80, 0)])
def test_a_v_groove_in_a_wall_is_measured_at_its_bottom(side: float, way: float) -> None:
    answer = seen_from_above(turned(notched(0.3, side), way))
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)
    assert answer["smallest_feature"]["faces"] == ["bar.side[w0]", "bar.side[w3]", "bar.side[w4]"]
    assert seen_from_above(turned(notched(0.9, side), way))["min_wall"]["faces"] == []


@pytest.mark.parametrize("side", [20, 25, 30, 44, 60, 75])
def test_two_grooves_from_both_sides_are_measured_between_their_bottoms(side: float) -> None:
    wide = 0.15 + lean(side, 5)
    hourglass = [(0.15, 5), (wide, 10), (wide, 12), (-wide, 12), (-wide, 10), (-0.15, 5), (-wide, 0), (-wide, -2),
                 (wide, -2), (wide, 0)]
    faces = [f"bar.side[w{i}]" for i in (0, 4, 5, 9)]
    for answer in (seen_from_above(hourglass), seen_from_above(turned(hourglass, 20)), standing(hourglass)):
        assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)
        assert answer["smallest_feature"]["faces"] == faces


def test_two_grooves_out_of_line_are_measured_level() -> None:
    # Their bottoms lie 0.1 mm apart along the wall. Seen from above the way
    # from one to the other is level; standing, each layer is measured by
    # itself.
    aside = lean(30, 5)
    points = [(-aside, 0.1), (aside, 0), (0.15, 5), (aside, 10), (-aside, 10.1), (-0.15, 5.1)]
    assert seen_from_above(points)["min_wall"]["thinnest_mm"] == pytest.approx(math.hypot(0.3, 0.1), abs=0.002)
    side = (aside - 0.15) / 5
    assert standing(points)["min_wall"]["thinnest_mm"] == pytest.approx(0.3 + 0.1 * side, abs=0.002)


@pytest.mark.parametrize(("slope", "side"),
                         [(0, 30), (0, 60), (20, 30), (44, 30), (46, 30), (46, 60), (70, 30), (90, 30)])
def test_a_groove_is_measured_whichever_way_it_runs(slope: float, side: float) -> None:
    answer = walls([*wall(), *groove("cut", slope, side, 0.3)])
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)
    assert answer["smallest_feature"]["faces"] == ["cut.side[v0]", "cut.side[v2]", "wall.side[e_front]"]


@pytest.mark.parametrize(("one", "other"), [(0, 90), (30, -30), (60, -60), (20, 70)])
@pytest.mark.parametrize("side", [30, 50])
def test_grooves_that_cross_leave_a_thin_spot(one: float, other: float, side: float) -> None:
    # Each is 2.3 mm deep, so 0.4 mm of the 5 are left where they pass.
    answer = walls([*wall(), *groove("back", one, side, 2.7), *groove("front", other, side, 2.7, front=True)])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.4, abs=0.002)
    assert answer["min_wall"]["faces"] == ["back.side[v0]", "back.side[v2]", "front.side[v0]", "front.side[v2]"]


def test_a_groove_that_gets_deeper_is_measured_at_its_deepest() -> None:
    # 1.5 mm are left in the middle of the wall's 20, and 10 mm on, at its
    # foot, what 5 degrees take off that.
    answer = walls([*wall(), *groove("cut", -90, 30, 1.5, deeper_deg=5.0)])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(1.5 - lean(5, 10), abs=0.003)


@pytest.mark.parametrize(("plane", "axis"), [("XZ", "X"), ("XY", "X"), ("XY", "Y"), ("YZ", "Y"), ("XZ", "Z")])
@pytest.mark.parametrize("angle", [360.0, 100.0])
def test_a_groove_round_a_tube_is_measured_wherever_its_circle_starts(plane: str, axis: str,
                                                                      angle: float) -> None:
    # The circle starts at the top or the bottom of a lying tube, where it runs
    # level, or at its side. 100 degrees of it always reach a side.
    points = [(x, y + 20) for x, y in notched(0.3, 30)]
    if axis != plane[0]:
        points = [(y, x) for x, y in points]
    tube = revolve("tube", "s", {"axis": axis, "reverse": False}, angle)
    answer = walls([sketch("s", outline("w", points), plane=plane), tube])
    assert answer["smallest_feature"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)
    assert answer["smallest_feature"]["faces"] == ["tube.side[w0]", "tube.side[w3]", "tube.side[w4]"]


def test_a_groove_in_a_large_part_is_measured_as_closely(monkeypatch: pytest.MonkeyPatch) -> None:
    # The points on a large part's walls lie far apart, those along its grooves
    # do not: the thinnest place is at the side of this tube alone.
    monkeypatch.setattr(checks, "MAX_SAMPLES", 300)
    points = [(x, y + 5) for x, y in notched(0.3, 30)]
    answer = walls([sketch("s", outline("w", points), plane="XZ"),
                    revolve("tube", "s", {"axis": "X", "reverse": False}, 150.0)])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)


def test_a_groove_round_a_shaft_is_measured_across_it() -> None:
    aside = lean(30, 3.7)
    shaft = [(0, 0), (4, 0), (4, 8 - aside), (0.3, 8), (4, 8 + aside), (4, 16), (0, 16)]
    answer = walls([sketch("s", outline("w", shaft), plane="XZ"),
                    revolve("shaft", "s", {"axis": "Z", "reverse": False})])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.6, abs=0.002)
    assert answer["min_wall"]["faces"] == ["shaft.side[w2]", "shaft.side[w3]"]


@pytest.mark.parametrize("off", [0.02, 0.3])
def test_two_pockets_that_only_near_each_other_at_a_corner(off: float) -> None:
    # No side of one faces a side of the other. The thin place lies between
    # their corners, all but straight ahead or at 45 degrees.
    answer = walls([
        sketch("s", rect("e", 0, 0, 40, 30)), extrude("block", "s", 10.0),
        sketch("a", rect("a", 5, 5, 20, 15), offset_mm=2.0), extrude("one", "a", 10.0, "cut"),
        sketch("b", rect("b", 20.3, 15 + off, 35, 25), offset_mm=2.0), extrude("two", "b", 10.0, "cut"),
    ])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(math.hypot(0.3, off), abs=0.002)
    assert answer["min_wall"]["faces"] == ["one.side[a_back]", "one.side[a_right]", "two.side[b_front]",
                                           "two.side[b_left]"]


def pointed(left_deg: float, right_deg: float) -> Points:
    """A bar with a point 10 mm long, whose sides lean by so much."""
    left, right = -lean(left_deg, 10), lean(right_deg, 10)
    return [(left, 0), (left, -12), (right, -12), (right, 0), (0, 10)]


@pytest.mark.parametrize("sides", [(0, 45), (22.5, 22.5), (10, 35), (20, 25)])
@pytest.mark.parametrize("way", [0, 7, 90])
def test_a_corner_of_45_degrees_is_a_thin_detail_however_it_is_turned(sides: tuple[float, float], way: float) -> None:
    sharp = seen_from_above(turned(pointed(*sides), way))
    assert sharp["smallest_feature"]["thinnest_mm"] == pytest.approx(0.01, abs=0.001)
    assert sharp["smallest_feature"]["faces"] == ["bar.side[w3]", "bar.side[w4]"]


@pytest.mark.parametrize("sides", [(0, 46), (23, 23), (30, 30)])
@pytest.mark.parametrize("way", [0, 7])
def test_a_blunter_corner_is_none_however_it_is_turned(sides: tuple[float, float], way: float) -> None:
    blunt = seen_from_above(turned(pointed(*sides), way))
    assert blunt["min_wall"]["thinnest_mm"] > 5.0
    assert blunt["min_wall"]["faces"] == []


def test_a_groove_that_runs_out_at_a_gentle_roof_is_no_thinner_there() -> None:
    # The groove leaves 2 mm. Its bottom ends at a roof that leans 70 degrees
    # from the vertical, and the level way from there to the roof gets as short
    # as one likes: that is the tip of a blunt corner.
    points = notched(2.0, 30)
    slope = math.radians(20)
    roof = {"id": "r", "type": "sketch", "entities": rect("r", -80, -80, 80, 80),
            "on": {"frame": {"origin_mm": [0.0, 0.0, 8.0], "x": [1.0, 0.0, 0.0],
                             "normal": [0.0, math.sin(slope), math.cos(slope)]}}}
    answer = walls([sketch("s", outline("w", points)), extrude("bar", "s", 30.0), roof,
                    extrude("above", "r", 100.0, "cut")])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(2.0, abs=0.002)


def test_a_step_near_a_blunt_corner_makes_no_thin_wall() -> None:
    # A lip of 60 degrees juts out 0.5 mm from under a step. The way from the
    # step's foot gets shorter toward the lip's tip, and no neck lies between.
    tip = lean(30, 10)
    points = [(0, 0), (0.5, 0), (0.5 - tip, -10), (-15, -10), (-15, 8), (-3, 8)]
    answer = seen_from_above(points, height=30.0)
    assert answer["smallest_feature"]["faces"] == []
    assert answer["min_wall"]["faces"] == []


def test_pockets_and_steps_with_thick_walls_take_nothing_from_their_corners() -> None:
    answer = walls([
        sketch("s", rect("e", 0, 0, 40, 30)), extrude("block", "s", 10.0),
        sketch("a", rect("a", 5, 5, 35, 25), offset_mm=2.0), extrude("pocket", "a", 10.0, "cut"),
        sketch("b", rect("b", 15, 10, 25, 20), offset_mm=2.0), extrude("boss", "b", 4.0, "add"),
    ])
    assert answer["min_wall"] == {"thinnest_mm": pytest.approx(5.0), "faces": [], "unnamed": 0}


def test_a_part_with_long_grooves_spreads_its_points(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(grooves, "MAX_POINTS", 4)
    assert seen_from_above(notched(0.3, 30))["min_wall"]["thinnest_mm"] == pytest.approx(0.3, abs=0.002)
    crossed = [*wall(), *groove("back", 30, 30, 2.7), *groove("front", -30, 30, 2.7, front=True)]
    assert walls(crossed)["min_wall"]["thinnest_mm"] == pytest.approx(0.4, abs=0.002)
