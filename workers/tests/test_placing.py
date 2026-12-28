"""The planes and axes of named faces, by which a part is placed (F-111)."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCone,
    BRepPrimAPI_MakeSphere,
)
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from test_holes_patterns import hole
from test_rebuild import extrude, part, plate, rect, sketch
from test_standard import M3_COUNTERSUNK, standard

from acw_geometry.naming import faces_of
from acw_geometry.placing import _axis_way, _frame
from acw_geometry.rebuild import rebuild_part


def frames(*features: dict[str, Any]) -> dict[str, Any]:
    result = rebuild_part(part(*features))
    return result["bodies"]["main"]["frames"]


def assert_place(got: dict[str, Any], kind: str, point: list[float], way: list[float]) -> None:
    assert got["kind"] == kind
    assert got["point"] == pytest.approx(point, abs=1e-9)
    assert got["direction"] == pytest.approx(way, abs=1e-9)


def test_a_flat_face_gives_its_plane_and_the_way_it_looks() -> None:
    # The 40 x 20 x 6 mm plate: each point is the plane's nearest to the
    # part's origin, not the middle of the face.
    got = frames(*plate())
    assert_place(got["plate.end"], "plane", [0, 0, 6], [0, 0, 1])
    assert_place(got["plate.start"], "plane", [0, 0, 0], [0, 0, -1])
    assert_place(got["plate.side[e_front]"], "plane", [0, -10, 0], [0, -1, 0])
    assert_place(got["plate.side[e_right]"], "plane", [20, 0, 0], [1, 0, 0])
    assert all(not str(c).startswith("-0") for f in got.values()
               for c in (*f["point"], *f["direction"]) if c == 0)


def test_a_face_that_only_grows_keeps_its_place() -> None:
    small = frames(*plate())
    wide = frames(sketch("s", rect("e", -30, -10, 60, 20)),
                  extrude("plate", "s", 6))
    assert small["plate.end"] == wide["plate.end"]


def test_a_hole_gives_its_axis() -> None:
    got = frames(*plate(), hole("h", [("a", -10.0, 3.0)], 4.0))
    # The hole runs down from the top; its axis still runs the positive way.
    assert_place(got["h[a].wall"], "axis", [-10, 3, 0], [0, 0, 1])


def test_a_round_face_says_from_where_to_where_it_goes() -> None:
    # Through the 6 mm plate, and 4 mm down from its top.
    got = frames(*plate(), hole("h", [("a", -10.0, 3.0)], 4.0),
                 hole("blind", [("a", 10.0, 3.0)], 4.0, 4.0))
    assert got["h[a].wall"]["along_mm"] == pytest.approx([0, 6])
    assert got["blind[a].wall"]["along_mm"] == pytest.approx([2, 6])
    assert "along_mm" not in got["plate.end"]


def test_a_cone_goes_as_far_along_its_axis_as_it_is_deep() -> None:
    cone = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(1, 2, -3), gp_Dir(0, 0, -1)), 5, 2, 4).Shape()
    [frame] = [f for f in map(_frame, ([face] for face in faces_of(cone)))
               if f is not None and f["kind"] == "axis"]
    assert_place(frame, "axis", [1, 2, 0], [0, 0, 1])
    assert frame["along_mm"] == pytest.approx([-7, -3])


def test_a_ball_gives_its_middle() -> None:
    [ball] = faces_of(BRepPrimAPI_MakeSphere(gp_Pnt(4, -2, 7), 3).Shape())
    [twin] = faces_of(BRepPrimAPI_MakeSphere(gp_Pnt(4, -2, 7), 5).Shape())
    [other] = faces_of(BRepPrimAPI_MakeSphere(gp_Pnt(4, -2, 8), 3).Shape())
    assert _frame([ball]) == {"kind": "point", "point": pytest.approx([4, -2, 7])}
    assert _frame([ball, twin]) == _frame([ball])
    assert _frame([ball, other]) is None
    [flat, *_] = faces_of(BRepPrimAPI_MakeBox(3, 3, 3).Shape())
    assert _frame([ball, flat]) is None
    assert _frame([flat, ball]) is None


def test_pieces_on_one_plane_are_one_place() -> None:
    # Two bosses of one sketch: their tops are two faces with one name.
    twin = sketch("t", rect("a", -18, -8, -12, -2) + rect("b", 12, -8, 18, -2), face="plate.end")
    features = [*plate(), twin, extrude("boss", "t", 4, operation="add")]
    result = rebuild_part(part(*features))
    body = result["bodies"]["main"]
    assert body["names"]["boss.end"] == 2
    assert_place(body["frames"]["boss.end"], "plane", [0, 0, 10], [0, 0, 1])


def test_faces_on_no_one_plane_or_axis_are_left_out() -> None:
    # A countersunk screw: its socket is six flats and a floor, its head a
    # cone and its shank a cylinder.
    result = rebuild_part(part(*plate(), standard("screw", "screw", M3_COUNTERSUNK,
                                                  [("a", 5.0, 2.0)], on={"face": "plate.end"},
                                                  style="countersunk")))
    [solid] = result["standard_parts"].values()
    assert solid["names"]["screw[a].socket"] == 7
    assert "screw[a].socket" not in solid["frames"]
    for role in ("head", "shank"):
        assert_place(solid["frames"][f"screw[a].{role}"], "axis", [5, 2, 0], [0, 0, 1])


@pytest.mark.parametrize(("way", "want"), [
    ((0.0, 0.0, -1.0), (0.0, 0.0, 1.0)),
    ((0.6, 0.0, -0.8), (-0.6, 0.0, 0.8)),
    ((-0.8, 0.0, 0.6), (0.8, 0.0, -0.6)),
    # As large, but for the last bit: the earlier of X, Y and Z decides.
    ((-math.sqrt(0.5), math.sqrt(0.5) + 1e-16, 0.0), (math.sqrt(0.5), -math.sqrt(0.5), 0.0)),
    ((-math.sqrt(0.5) - 1e-16, math.sqrt(0.5), 0.0), (math.sqrt(0.5), -math.sqrt(0.5), 0.0)),
])
def test_an_axis_runs_the_way_of_its_largest_part(
        way: tuple[float, float, float], want: tuple[float, float, float]) -> None:
    assert _axis_way(way) == pytest.approx(want)
