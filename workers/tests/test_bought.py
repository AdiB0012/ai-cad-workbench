"""A maker's STEP file measured for a component's spec (F-403): a component's
own solid comes back with the numbers it was drawn with, wherever the file has
it, and a part drawn as makers draw them is not misread."""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import pytest
from build123d import (
    Align,
    Axis,
    Box,
    Compound,
    Cylinder,
    Part,
    Pos,
    Rot,
    chamfer,
    fillet,
)
from OCP.BRepBuilderAPI import BRepBuilderAPI_NurbsConvert, BRepBuilderAPI_Transform
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopoDS import TopoDS_Shape
from test_component import MOTOR, SERVO, WHEEL
from test_imported import step_of_motor

from acw_geometry import bought, imported
from acw_geometry.component import build

UP = (Align.CENTER, Align.CENTER, Align.MIN)
DOWN = (Align.CENTER, Align.CENTER, Align.MAX)
REQUESTS = Path(__file__).parents[2] / "golden" / "components" / "requests"


def sides(shape: TopoDS_Shape, tmp_path: Path) -> list[dict[str, Any]]:
    """What is measured after a round trip through a STEP file."""
    data = step_of_motor(tmp_path, shape=shape)
    return bought.measure(imported._read(data, "step", 1.0))["sides"]


def as_is(shape: TopoDS_Shape) -> TopoDS_Shape:
    return shape


def askew(shape: TopoDS_Shape) -> TopoDS_Shape:
    """Somewhere else and turned about no axis of the frame."""
    turn, shift = gp_Trsf(), gp_Trsf()
    turn.SetRotation(gp_Ax1(gp_Pnt(3, 4, 5), gp_Dir(1, 2, 3)), 1.1)
    shift.SetTranslation(gp_Vec(100, -40, 7))
    return BRepBuilderAPI_Transform(shape, shift * turn, True).Shape()


def free(shape: TopoDS_Shape) -> TopoDS_Shape:
    """Every face as a free surface, which is how some programs write them."""
    return BRepBuilderAPI_NurbsConvert(shape, True).Shape()


def cylinder(d: float, height: float, x: float = 0, y: float = 0, z: float = 0,
             align: tuple[Align, Align, Align] = UP) -> Part:
    return Pos(x, y, z) * Cylinder(d / 2, height, align=align)


# ---- What a component's own solid measures ----------------------------------


@pytest.mark.parametrize("drawn", [as_is, askew, free])
def test_a_motor_comes_back_with_its_hole_circle_and_shaft(drawn: Any, tmp_path: Path) -> None:
    assert sides(drawn(build(MOTOR).shape), tmp_path)[0] == {
        "body": {"shape": "cylinder", "diameter_mm": 28.0, "length_mm": 30.0},
        "boss": {"diameter_mm": 8.0, "height_mm": 2.0},
        "shaft": {"diameter_mm": 4.0, "length_mm": 14.0, "side": "mount", "flat_mm": 3.5,
                  "flat_length_mm": 10.0},
        "holes": [{"d_mm": 3.0, "depth_mm": 5.0, "through": False, "pitch_circle_mm": 16.0,
                   "count": 4}],
    }


@pytest.mark.parametrize("drawn", [as_is, askew])
def test_a_servo_hangs_by_its_ears(drawn: Any, tmp_path: Path) -> None:
    found = sides(drawn(build(SERVO).shape), tmp_path)
    assert found[0] == {
        "body": {"shape": "box", "length_mm": 40.0, "width_mm": 20.0, "height_mm": 37.0,
                 "sinks_mm": 27.0},
        "ears": {"length_mm": 54.0, "width_mm": 18.0, "thickness_mm": 2.5},
        "shaft": {"diameter_mm": 6.0, "length_mm": 4.0, "side": "away", "offset_mm": 10.0},
        "holes": [{"d_mm": 4.5, "depth_mm": 2.5, "through": True, "spacing_x_mm": 47.0}],
    }
    # It can be screwed on from the shaft's side too.
    assert found[1]["shaft"]["side"] == "mount"
    assert found[1]["body"]["sinks_mm"] == 7.5


def test_a_wheel_has_a_bore(tmp_path: Path) -> None:
    assert sides(build(WHEEL).shape, tmp_path) == [{
        "body": {"shape": "cylinder", "diameter_mm": 60.0, "length_mm": 26.0},
        "bore": {"diameter_mm": 12.0}, "holes": []}]


@pytest.mark.parametrize("request_file", sorted(REQUESTS.glob("*.json")), ids=lambda p: p.stem)
def test_the_golden_components_come_back(request_file: Path, tmp_path: Path) -> None:
    solids = [f["solid"] for f in json.loads(request_file.read_text())["features"]
              if f["type"] == "component"]
    assert solids
    for solid in solids:
        side = sides(askew(build(solid).shape), tmp_path)[0]
        body = solid["body"]
        size = [body["d_mm"]] if "d_mm" in body else body["size_mm"]
        told = side["body"]
        assert [told[k] for k in ("diameter_mm", "length_mm", "width_mm") if k in told][:len(size)] \
            == pytest.approx(size)
        ways = [(abs(h.get("spacing_x_mm", 0)), abs(h.get("spacing_y_mm", 0)),
                 h.get("pitch_circle_mm", 0) / 2, h["d_mm"]) for h in side["holes"]]
        held = sum(h.get("count") or (4 if {"spacing_x_mm", "spacing_y_mm"} <= h.keys() else 2)
                   for h in side["holes"])
        assert held == len(solid["holes"]), ways
        for hole in solid["holes"]:
            x, y = map(abs, hole["at_mm"])
            assert any(math.isclose(d, hole["d_mm"], abs_tol=1e-3)
                       and (math.isclose(math.hypot(x, y), circle, abs_tol=2e-3)
                            or math.isclose(2 * x, a, abs_tol=2e-3)
                            and math.isclose(2 * y, b, abs_tol=2e-3))
                       for a, b, circle, d in ways), (hole, ways)


# ---- Parts as makers draw them -----------------------------------------------


def test_a_square_stepper_with_a_pilot_boss(tmp_path: Path) -> None:
    body = chamfer(Box(42.3, 42.3, 38, align=UP).edges().filter_by(Axis.Z), 4)
    motor = body + cylinder(22, 2, align=DOWN) + cylinder(5, 24, align=DOWN)
    motor -= Pos(4.5, 0, -24) * Box(5, 10, 20, align=UP)
    for x in (-15.5, 15.5):
        for y in (-15.5, 15.5):
            motor -= cylinder(3, 4.5, x, y)
    assert sides(motor.wrapped, tmp_path)[0] == {
        "body": {"shape": "box", "length_mm": 42.3, "width_mm": 42.3, "height_mm": 38.0},
        "boss": {"diameter_mm": 22.0, "height_mm": 2.0},
        "shaft": {"diameter_mm": 5.0, "length_mm": 24.0, "side": "mount", "flat_mm": 4.5,
                  "flat_length_mm": 20.0},
        "holes": [{"d_mm": 3.0, "depth_mm": 4.5, "through": False, "spacing_x_mm": 31.0,
                   "spacing_y_mm": 31.0}],
    }


def can() -> Part:
    """A brushless inrunner: two pairs of holes on two circles, a rear stub of
    the shaft, chamfered holes, a rounded rim and three cables."""
    motor = fillet(cylinder(36, 50).edges().filter_by(Axis.Z, reverse=True), 1)
    motor += cylinder(5, 15, align=DOWN) + cylinder(13, 1.5, align=DOWN)
    motor += cylinder(5, 3, z=50)
    for angle, reach in ((0, 12.5), (180, 12.5), (90, 9.5), (270, 9.5)):
        x, y = (reach * f(math.radians(angle)) for f in (math.cos, math.sin))
        motor -= cylinder(2.5, 6, x, y)
        motor -= Pos(x, y, 0.25) * chamfer(
            Cylinder(1.75, 0.5).edges().group_by(Axis.Z)[-1], 0.499)
    return motor


@pytest.mark.parametrize("drawn", [as_is, askew])
def test_a_can_with_cables_and_two_hole_circles(drawn: Any, tmp_path: Path) -> None:
    motor = can()
    cables = [Pos(6 * i, 0, 45) * Rot(0, 90, 0) * Cylinder(1.5, 60, align=UP) for i in (-1, 0, 1)]
    whole = Compound([motor, *(Pos(0, 6 * i, 0) * c for i, c in zip((-1, 0, 1), cables,
                                                                    strict=True))])
    side = sides(drawn(whole.wrapped), tmp_path)[0]
    assert side["body"] == {"shape": "cylinder", "diameter_mm": 36.0, "length_mm": 50.0}
    assert side["shaft"] == {"diameter_mm": 5.0, "length_mm": 15.0, "side": "mount"}
    assert side["boss"] == {"diameter_mm": 13.0, "height_mm": 1.5}
    assert [(h["pitch_circle_mm"], h["count"], h["d_mm"]) for h in side["holes"]] == [
        (19.0, 2, 2.5), (25.0, 2, 2.5)]


def test_a_moulded_servo_with_leaning_sides_and_open_holes(tmp_path: Path) -> None:
    from build123d import BuildPart, BuildSketch, Plane, Rectangle, extrude

    # Half a degree of draft, both ways from the ears, as a mould leaves it.
    with BuildPart() as case:
        for plane, tall in ((Plane.XY, 7.0), (Plane.XY.reverse(), 16.0)):
            with BuildSketch(plane):
                Rectangle(23, 12)
            extrude(amount=tall, taper=0.5)
    servo = case.part + Box(32.5, 11.8, 2.3, align=UP)
    servo += cylinder(11.8, 11, 5.3) + cylinder(4.8, 14, 5.3)
    for sign in (1, -1):
        # A keyhole: round, with a slot out to the end of the ear.
        servo -= cylinder(2.2, 2.3, sign * 13.9)
        servo -= Pos(sign * 15.5, 0, 0) * Box(3, 1, 2.3, align=UP)
    # A cable that hangs before one of the holes.
    cable = Pos(8, 0, -13) * Rot(0, 90, 0) * Cylinder(0.5, 20, align=UP)
    side = sides(askew(Compound([servo, cable]).wrapped), tmp_path)[0]
    assert side["ears"] == {"length_mm": 32.5, "width_mm": 11.8, "thickness_mm": 2.3}
    assert side["holes"] == [{"d_mm": 2.2, "depth_mm": 2.3, "through": True,
                              "spacing_x_mm": 27.8}]
    assert side["body"]["length_mm"] == pytest.approx(23.0, abs=0.01)
    assert side["body"]["width_mm"] == pytest.approx(12.0, abs=0.01)
    assert side["body"]["sinks_mm"] == 16.0
    assert side["shaft"] == {"diameter_mm": 4.8, "length_mm": pytest.approx(7.0),
                             "side": "away", "offset_mm": 5.3}


def test_a_splined_shaft_is_as_wide_as_its_teeth(tmp_path: Path) -> None:
    servo = build(SERVO | {"shaft": {"d_mm": 5.0, "x_mm": 10.0, "from_mm": 10.0,
                                     "to_mm": 14.0}}).shape
    teeth = cylinder(5.4, 4, 10, 0, 10)
    for i in range(20):
        teeth += Pos(10, 0, 10) * Rot(0, 0, 18 * i) * Pos(2.8, 0, 0) * Box(0.4, 0.3, 4, align=UP)
    teeth -= cylinder(5.4, 4, 10, 0, 10) - cylinder(5.39, 4, 10, 0, 10)
    whole = Compound([Part(servo), teeth]).wrapped
    shaft = sides(whole, tmp_path)[0]["shaft"]
    assert shaft["side"] == "away"
    assert shaft["offset_mm"] == pytest.approx(10.0, abs=0.05)
    assert 5.0 <= shaft["diameter_mm"] <= 6.0


def test_a_counterbore_is_not_the_hole_and_a_tap_drill_is_not_the_thread(tmp_path: Path) -> None:
    plate = Box(60, 40, 12, align=UP)
    for sign in (1, -1):
        # Sunk for the head, from the mounting face.
        plate -= cylinder(6, 3, sign * 24) + cylinder(3.4, 12, sign * 24)
        # Drawn as thread and drill.
        plate -= cylinder(3, 6, sign * 12) + cylinder(2.5, 8, sign * 12)
    holes = sides(plate.wrapped, tmp_path)[0]["holes"]
    assert holes == [
        {"d_mm": 3.0, "depth_mm": 6.0, "through": False, "spacing_x_mm": 24.0},
        {"d_mm": 3.4, "depth_mm": 12.0, "through": True, "spacing_x_mm": 48.0}]


def test_a_hole_no_spec_can_say_is_counted_not_guessed(tmp_path: Path) -> None:
    motor = Part(build(MOTOR).shape) - cylinder(2, 4, 11, 3)
    side = sides(motor.wrapped, tmp_path)[0]
    assert side["odd_holes"] == 1
    assert [h["pitch_circle_mm"] for h in side["holes"]] == [16.0]


def test_a_hole_inside_the_case_is_none_to_mount_by(tmp_path: Path) -> None:
    box = Box(60, 40, 20, align=UP) - Pos(0, 0, 2) * Box(56, 36, 16, align=UP)
    for x in (-20, 20):
        for y in (-10, 10):
            box -= cylinder(3, 1.9, x, y, 0.1)
    # The lid of the inside is closed: nothing reaches these holes.
    assert all(not side["holes"] or side["body"]["height_mm"] <= 20
               for side in sides(box.wrapped, tmp_path))


def test_a_battery_lies_flat(tmp_path: Path) -> None:
    pack = fillet(Box(105, 34, 25, align=UP).edges().filter_by(Axis.X), 2)
    assert sides(pack.wrapped, tmp_path)[0] == {
        "body": {"shape": "box", "length_mm": 105.0, "width_mm": 34.0, "height_mm": 25.0},
        "holes": []}


def test_a_board_is_its_outline(tmp_path: Path) -> None:
    board = Compound([Box(29, 22, 1.6, align=UP), Pos(3, 0, 1.6) * Box(14, 14, 5, align=UP),
                      Pos(-10, 4, 1.6) * Box(5, 7, 3, align=UP),
                      Pos(0, 0, 0) * Box(9, 9, 2, align=DOWN)])
    assert sides(board.wrapped, tmp_path)[0]["body"] == {
        "shape": "box", "length_mm": 29.0, "width_mm": 22.0, "height_mm": 8.6}


def test_the_same_file_gives_the_same_answer(tmp_path: Path) -> None:
    whole = askew(can().wrapped)
    assert sides(whole, tmp_path) == sides(whole, tmp_path)
