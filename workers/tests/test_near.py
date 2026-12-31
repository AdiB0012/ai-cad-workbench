"""The distance between triangles and exact shapes (F-109, F-704), against
the kernel's own."""

from __future__ import annotations

import math

import numpy as np
import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeSphere
from OCP.gp import gp_Pnt
from test_blends import chamfer, edge
from test_closer import in_a_dent, leaning
from test_facets import square
from test_loft import built, through
from test_profiles import arc, circle, line

from acw_geometry import near


def random_pairs(seed: int, count: int = 300) -> tuple[near.Floats, near.Floats]:
    rng = np.random.default_rng(seed)
    a = rng.uniform(-1, 1, (count, 3, 3))
    b = rng.uniform(-1, 1, (count, 3, 3)) + rng.uniform(-1.5, 1.5, (count, 1, 3))
    return a, b


def by_kernel(a: near.Floats, b: near.Floats) -> list[float]:
    return [BRepExtrema_DistShapeShape(near._shape_of(x), near._shape_of(y)).Value()
            for x, y in zip(a, b, strict=True)]


@pytest.mark.parametrize("flatten", ["triangles", "segments", "points"])
def test_each_pair_is_as_far_apart_as_the_kernel_says(flatten: str) -> None:
    a, b = random_pairs(1)
    if flatten == "segments":
        a[:, 2] = a[:, 1]
    elif flatten == "points":
        a[:] = a[:, :1]
    assert near._apart(a, b) == pytest.approx(by_kernel(a, b), abs=1e-12)


def test_the_nearest_of_many_is_found() -> None:
    a, b = random_pairs(2)
    b = b + (0.0, 0.0, 4.0)
    every = near._apart(np.repeat(a, len(b), axis=0), np.tile(b, (len(a), 1, 1)))
    assert near.between(a, b) == pytest.approx(every.min(), abs=1e-12)
    best, close = near.nearest(a, b, 0.5)
    each = every.reshape(len(a), len(b)).min(axis=1)
    assert sorted(close) == np.flatnonzero(each <= best + 0.5).tolist()
    assert (np.diff(each[close]) >= 0).all()


def ball(x: float, radius: float) -> near.Floats:
    return near._standing_for(BRepPrimAPI_MakeSphere(gp_Pnt(x, 1, 2), radius).Shape())


def test_two_balls_are_as_far_apart_as_their_middles_say() -> None:
    gap = 17.0 - 15.0
    assert near.between(ball(0, 10), ball(17, 5)) == pytest.approx(gap, abs=2 * near.STRAY_MM)
    exact = BRepPrimAPI_MakeSphere(gp_Pnt(17, 1, 2), 5).Face()
    # One side is exact now, so only the other one's triangles stray.
    assert near.to_shape(ball(0, 10), exact) == pytest.approx(gap, abs=near.STRAY_MM)


def test_what_is_nearest_to_a_leaning_loft_is_found_over_a_dent_of_the_mesh() -> None:
    # One point 0.3 mm over the side and one 0.6 mm beside the rim below. Seen
    # from the kernel's own mesh the second one was nearer (ACW-262).
    foot, out, _ = in_a_dent()
    points = np.stack([foot + 0.3 * out, np.array([-26.6 / 2 - 0.6, 0.0, 0.0])])
    alone = np.repeat(points[:, None], 3, axis=1)
    assert near.to_shape(alone, leaning()) == pytest.approx(0.3, abs=1e-6)
    assert near.to_shape(alone[1:], leaning()) > 0.5


def test_what_is_nearest_to_a_rough_corner_is_found() -> None:
    # The kernel joins this chamfer to the faces beside it with a gap of 2 mm at
    # one corner, and lays its mesh across it. No split mends that, so one point
    # 0.2 mm beside the corner seemed farther than one 0.9 mm over the top.
    oval = [line("s", [-4, -8], [4, -8]), arc("e", [4, -8], [12, 0], [4, 8]),
            line("n", [4, 8], [-4, 8]), arc("w", [-4, 8], [-12, 0], [-4, -8])]
    shape = built([
        *through([square(20), [circle("c", [0, 0], 20)], oval], 10.0, ruled=True),
        chamfer("r", [edge("a", ["l.end", "l.side[e_front]"], "all"),
                      edge("c", ["l.side[e_front]", "l.side[e_right]"], "all")], 2.0)]).shape
    assert near.rough_mm(shape) > 1.0
    points = np.array([[7.03, -9.95, 11.54], [0.0, 0.0, 20.9]])
    alone = np.repeat(points[:, None], 3, axis=1)
    exact = [BRepExtrema_DistShapeShape(near._shape_of(point), shape).Value() for point in alone]
    assert exact[0] < 0.3 and exact[1] == pytest.approx(0.9)
    assert near.to_shape(alone, shape) == pytest.approx(exact[0], abs=1e-6)


def test_surfaces_that_cross_have_no_gap() -> None:
    assert near.between(ball(0, 10), ball(12, 5)) == 0.0


def test_an_edge_counts_as_a_shape() -> None:
    top = near._standing_for(BRepPrimAPI_MakeBox(gp_Pnt(0, 0, 0), gp_Pnt(10, 10, 2)).Shape())
    line = BRepBuilderAPI_MakeEdge(gp_Pnt(-5, 5, 6), gp_Pnt(15, 5, 6)).Edge()
    assert near.to_shape(top, line) == pytest.approx(4.0, abs=1e-9)


def test_the_distance_from_a_point_and_the_area() -> None:
    a, _ = random_pairs(3)
    at = [2.0, 0.5, -1.0]
    points = np.broadcast_to(np.array(at), (len(a), 3, 3))
    assert near.from_point(at, a) == pytest.approx(near._apart(points, a), abs=1e-12)
    assert near.area(ball(0, 10)) == pytest.approx(4 * math.pi * 100, rel=0.01)
