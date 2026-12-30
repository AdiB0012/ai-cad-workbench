"""A loft that follows lines along it (F-101, ACW-148). How far it lies from
them is measured here on cuts through the finished solid, not with the worker's
own arithmetic."""

from __future__ import annotations

import copy
import math
from typing import Any

import numpy as np
import pytest
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt
from OCP.TopoDS import TopoDS_Shape
from scipy.interpolate import BSpline, make_interp_spline

from acw_geometry.kept import KEPT
from acw_geometry.naming import edges_of
from acw_geometry.rebuild import rebuild_part, replay

from test_profiles import circle, line, loft
from test_rebuild import main, part, sketch, stops

Points = list[list[float]]

# The nose of an invented car, along X: its upper and lower edge in the side
# view, and its left edge in the top view, blunt at the front.
TOP: Points = [[0, 14], [2, 19], [8, 24], [25, 30], [60, 38], [110, 50], [160, 60], [200, 63]]
BOTTOM: Points = [[0, 14], [2, 10.5], [8, 8.5], [25, 7], [60, 8], [110, 10], [160, 10], [200, 10]]
SIDE: Points = [[0, 0], [1.5, 9], [6, 15], [20, 20], [60, 25], [110, 34], [160, 45], [200, 55]]
END = 200.0


def spline(eid: str, points: Points, *, upright: bool = False) -> dict[str, Any]:
    """An open spline through `points`, as the core writes it. `upright` lets
    it leave its first point along +y and reach the last along -y."""
    way = np.array(points, float)
    gaps = np.sqrt(np.linalg.norm(np.diff(way, axis=0), axis=1))
    knots = np.concatenate([[0.0], np.cumsum(gaps)])
    ends = ([(1, [0.0, gaps[0]])], [(1, [0.0, -gaps[-1]])]) if upright else "natural"
    curve = make_interp_spline(knots, way, k=3, bc_type=ends)
    return {"id": eid, "spline": {"knots": knots.tolist(), "poles_mm": curve.c.tolist(),
                                  "closed": False}}


def ring(eid: str, points: Points) -> dict[str, Any]:
    """A closed spline through `points`, evenly from one to the next."""
    count = len(points)
    through = np.zeros((count, count))
    for i in range(count):
        for k, weight in enumerate((1, 4, 1)):
            through[i, (i + k) % count] = weight / 6
    poles = np.linalg.solve(through, np.array(points, float))
    return {"id": eid, "spline": {"knots": [float(k) for k in range(count + 1)],
                                  "poles_mm": poles.tolist(), "closed": True}}


def reach(points: Points, at: float) -> float:
    """How far across the line through `points` lies at `at`."""
    held = spline("l", points)["spline"]
    knots = held["knots"]
    curve = BSpline(np.r_[[knots[0]] * 3, knots, [knots[-1]] * 3], np.array(held["poles_mm"]), 3)
    way = curve(np.linspace(knots[0], knots[-1], 20001))
    return float(np.interp(at, way[:, 0], way[:, 1]))


def around(half: float, low: float, high: float, power: float, turn: float) -> list[float]:
    """The point of a superellipse at `turn`."""
    c, s = math.cos(turn), math.sin(turn)
    return [half * math.copysign(abs(c) ** (2 / power), c),
            (low + high) / 2 + (high - low) / 2 * math.copysign(abs(s) ** (2 / power), s)]


def oval(half: float, low: float, high: float, power: float) -> list[dict[str, Any]]:
    return [ring("skin", [around(half, low, high, power, 2 * math.pi * k / 16)
                          for k in range(16)])]


def dome(half: float, low: float, high: float, power: float) -> list[dict[str, Any]]:
    """The upper half of a superellipse on a flat underside."""
    points = [around(half, 2 * low - high, high, power, math.pi * k / 12) for k in range(13)]
    points[0][1] = points[-1][1] = low
    return [spline("skin", points, upright=True), line("under", points[-1], points[0])]


LINES = [sketch("top", [spline("l", TOP)], plane="XZ"),
         sketch("bottom", [spline("l", BOTTOM)], plane="XZ"),
         sketch("side", [spline("l", SIDE)], plane="XY")]
GUIDES = [{"line": "top", "side": "+Z"}, {"line": "bottom", "side": "-Z"},
          {"line": "side", "side": "+Y", "mirrored": True}]


def nose(sections: list[tuple[float, float]], *, wall_mm: float | None = None,
         guides: list[dict[str, Any]] | None = None) -> dict[str, Any]:
    """The nose through sections at a place each, as round as the second number
    says: 2 is an oval, 4 nearly a box."""
    ids = [f"s{i}" for i in range(len(sections))]
    features = [*LINES,
                *(sketch(sid, oval(reach(SIDE, at), reach(BOTTOM, at), reach(TOP, at), power),
                         plane="YZ", offset_mm=at)
                  for sid, (at, power) in zip(ids, sections, strict=True)),
                {**loft("nose", ids), "guides": GUIDES if guides is None else guides}]
    if wall_mm is not None:
        features.append(shell(wall_mm))
    return part(*copy.deepcopy(features))


def shell(wall_mm: float) -> dict[str, Any]:
    return {"id": "hollow", "type": "shell", "body": "main", "open": [{"face": "nose.end"}],
            "thickness_mm": wall_mm, "direction": "inward"}


def cut(shape: TopoDS_Shape, at: float) -> np.ndarray[Any, Any]:
    """Points on the outline of the cut through `shape` at X = `at`."""
    made = BRepAlgoAPI_Section(shape, gp_Pln(gp_Pnt(at, 0, 0), gp_Dir(1, 0, 0))).Shape()
    curves = [BRepAdaptor_Curve(edge) for edge in edges_of(made)]
    return np.array([curve.Value(float(t)).Coord() for curve in curves
                     for t in np.linspace(curve.FirstParameter(), curve.LastParameter(), 600)])


def strays(shape: TopoDS_Shape, first: float) -> dict[str, float]:
    """How far the solid lies from each traced line at most, across the car."""
    out = {"top": 0.0, "bottom": 0.0, "left": 0.0, "right": 0.0}
    for at in np.linspace(first + 0.05, END - 0.05, 40):
        points = cut(shape, float(at))
        found = {"top": points[:, 2].max() - reach(TOP, at),
                 "bottom": points[:, 2].min() - reach(BOTTOM, at),
                 "left": points[:, 1].max() - reach(SIDE, at),
                 "right": points[:, 1].min() + reach(SIDE, at)}
        out = {name: max(out[name], abs(float(off))) for name, off in found.items()}
    return out


# ---- What it follows -----------------------------------------------------


@pytest.mark.parametrize("sections", [
    [(1.0, 2.0), (200.0, 4.0)],
    [(1.0, 2.0), (60.0, 2.5), (120.0, 4.0), (200.0, 4.0)],
])
def test_a_nose_stays_on_the_traced_lines(sections: list[tuple[float, float]]) -> None:
    state, _ = replay(nose(sections))
    # The ticket allows 0.5 mm.
    off = strays(state.bodies["main"].shape, sections[0][0])
    assert max(off.values()) < 0.05, off


def test_without_its_guides_it_does_not() -> None:
    # What the lines are for: the same sections alone cut the corners.
    asked = nose([(1.0, 2.0), (60.0, 2.5), (120.0, 4.0), (200.0, 4.0)])
    del asked["features"][-1]["guides"]
    state, _ = replay(asked)
    assert max(strays(state.bodies["main"].shape, 1.0).values()) > 1.0


def test_the_result_says_how_near_it_stays() -> None:
    made = rebuild_part(nose([(1.0, 2.0), (200.0, 4.0)]))["features"][-1]
    assert [(g["line"], g["side"]) for g in made["guides"]] == [
        ("top", "+Z"), ("bottom", "-Z"), ("side", "+Y")]
    assert all(0 <= g["mm"] < 0.05 and 1 <= g["at_mm"] <= 200 for g in made["guides"])
    # Guides draw what lies between the profiles, so nothing swings out there.
    assert "swing" not in made


def test_it_takes_a_shell_of_a_printed_wall() -> None:
    solid = main(rebuild_part(nose([(1.0, 2.0), (60.0, 2.5), (200.0, 4.0)])))
    hollow = main(rebuild_part(nose([(1.0, 2.0), (60.0, 2.5), (200.0, 4.0)], wall_mm=1.2)))
    assert hollow["solids"] == 1
    assert hollow["bbox_mm"]["size"] == pytest.approx(solid["bbox_mm"]["size"], abs=0.01)
    # A skin of 1.2 mm: what is gone is most of it.
    assert 0.05 < hollow["volume_mm3"] / solid["volume_mm3"] < 0.2


def test_a_flat_underside_stays_flat() -> None:
    ids = [(3.0, 2.0), (100.0, 4.0), (200.0, 3.0)]
    asked = part(
        LINES[0], LINES[2],
        *(sketch(f"s{i}", dome(reach(SIDE, at), 5.0, reach(TOP, at), power), plane="YZ",
                 offset_mm=at) for i, (at, power) in enumerate(ids)),
        {**loft("nose", ["s0", "s1", "s2"]), "guides": [GUIDES[0], GUIDES[2]]}, shell(1.2))
    state, _ = replay(copy.deepcopy(asked))
    assert state.bodies["main"].names.resolve("nose.side[under]", "one", "t")
    for at in (10.0, 80.0, 150.0):
        points = cut(state.bodies["main"].shape, at)
        assert points[:, 2].min() == pytest.approx(5.0, abs=1e-3)
        assert points[:, 2].max() == pytest.approx(reach(TOP, at), abs=0.05)


def test_the_sides_run_straight_back() -> None:
    # No twist: the line down the middle of the top stays in the middle, and
    # each cut is the same on both sides.
    state, _ = replay(nose([(1.0, 2.0), (60.0, 2.5), (120.0, 4.0), (200.0, 4.0)]))
    shape = state.bodies["main"].shape
    for at in np.linspace(5, 195, 20):
        points = cut(shape, float(at))
        points = points[np.argsort(points[:, 2])]
        levels = np.linspace(points[0, 2] + 1, points[-1, 2] - 1, 9)
        left, right = (np.interp(levels, half[:, 2], np.abs(half[:, 1]))
                       for half in (points[points[:, 1] > 0], points[points[:, 1] < 0]))
        assert left == pytest.approx(right, abs=0.02)


def test_the_profiles_may_stand_from_the_back_to_the_front() -> None:
    there = main(rebuild_part(nose([(1.0, 2.0), (90.0, 3.0), (200.0, 4.0)])))
    asked = nose([(200.0, 4.0), (90.0, 3.0), (1.0, 2.0)])
    back = rebuild_part(asked)
    assert main(back)["volume_mm3"] == pytest.approx(there["volume_mm3"], rel=1e-3)
    assert max(g["mm"] for g in back["features"][-1]["guides"]) < 0.05


def test_a_side_without_a_line_goes_over_from_profile_to_profile() -> None:
    # Only the upper edge is drawn: the width goes over between the two
    # profiles and never past them.
    asked = part(LINES[0], sketch("s0", [circle("c", [0.0, 15.0], 20.0)], plane="YZ",
                                  offset_mm=10.0),
                 sketch("s1", [circle("c", [0.0, 25.0], 40.0)], plane="YZ", offset_mm=190.0),
                 {**loft("nose", ["s0", "s1"]), "guides": [GUIDES[0]]})
    state, _ = replay(asked)
    widths = [np.ptp(cut(state.bodies["main"].shape, at)[:, 1]) for at in range(12, 189, 8)]
    assert widths == sorted(widths)
    assert 20 <= widths[0] and widths[-1] <= 40


def test_a_loft_without_guides_is_the_one_it_was() -> None:
    asked = nose([(1.0, 2.0), (60.0, 2.5), (200.0, 4.0)], guides=[])
    bare = nose([(1.0, 2.0), (60.0, 2.5), (200.0, 4.0)])
    del bare["features"][-1]["guides"]
    assert main(rebuild_part(asked))["volume_mm3"] == main(rebuild_part(bare))["volume_mm3"]


def test_a_kept_loft_still_says_how_near_it_is() -> None:
    KEPT.forget()
    asked = nose([(1.0, 2.0), (200.0, 4.0)])
    first = rebuild_part(asked)["features"][-1]
    again = rebuild_part(asked)["features"][-1]
    assert again == first


# ---- What it refuses -----------------------------------------------------


def refused(asked: dict[str, Any]) -> str:
    error = stops(asked)
    assert (error.code, error.feature) == ("INVALID_INPUT", "nose"), error
    return str(error)


def with_line(sid: str, points: Points, plane: str = "XZ", **guide: Any) -> dict[str, Any]:
    """The nose along one line of its own."""
    asked = nose([(1.0, 2.0), (200.0, 4.0)], guides=[{"line": sid, "side": "+Z", **guide}])
    asked["features"].insert(0, sketch(sid, [spline("l", points)], plane=plane))
    return asked


def test_a_line_that_runs_back_is_named_with_the_place() -> None:
    said = refused(with_line("hook", [[0, 10], [120, 30], [90, 40], [200, 50]]))
    assert "'hook' runs back at X " in said


def test_a_line_that_ends_too_soon_says_from_where_to_where() -> None:
    said = refused(with_line("short", [[0, 20], [60, 30], [150, 40]]))
    assert "'short'" in said and "from 0.00 to 150.00 mm" in said


def test_a_line_in_the_wrong_plane_says_which_plane_it_needs() -> None:
    assert "plane along X and Z" in refused(with_line("flat", TOP, plane="XY"))


def test_a_side_along_the_loft_is_none() -> None:
    assert "cannot be its +X side" in refused(with_line("line", TOP, side="+X"))


def test_lines_that_meet_leave_nothing_between_them() -> None:
    said = refused(with_line("low", [[0, 20], [100, 8.0], [200, 20]]))
    assert "its sides meet at" in said


def test_profiles_that_lean_take_no_guide() -> None:
    asked = nose([(1.0, 2.0), (200.0, 4.0)])
    asked["features"][4]["on"] = {"plane": "XY", "offset_mm": 300.0}
    assert "square to" in refused(asked)
