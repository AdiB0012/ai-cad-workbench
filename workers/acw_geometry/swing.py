"""How far a smooth loft swings out between its profiles (F-101, F-201).

A cubic spline bends as little as it can overall, so where the profiles turn
sharply, or stand far apart beside two that stand close, it swings out
beside the turn: a wave nobody drew. Neither the volume nor the size of the
part shows it (ACW-188).

The distance to the straight line between two profiles does not tell it
either: a tube bent round a quarter circle through four profiles strays from
that line as far as a wave does. So the surface is held against a calm one
through the same profiles, which goes past none of them: where a run stays
level, or turns back, at a profile, the calm surface is level there. That is
the monotone cubic of F. N. Fritsch and J. Butland, "A Method for Constructing
Local Monotone Piecewise Cubic Interpolants", SIAM Journal on Scientific and
Statistical Computing 5 (2), 1984. Their slope for even gaps, the harmonic
mean of the two beside a point, is taken here for directions in space: in the
plane of each profile and across it. So a tube whose profiles stand across
its bend is calm however far apart they are, and a straight run stays
straight up to the profile where the turn starts.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.Geom import Geom_BSplineSurface
from OCP.gp import gp_Pnt, gp_Vec

Floats = NDArray[np.float64]

# Points round a profile, over all its side faces, and at least on each one.
AROUND = 32
AROUND_FACE = 4
# Where the surface is held against the calm one, as shares of a gap. The two
# meet at each profile and are cubics between: a swing to one side is
# furthest off between a third and two thirds of the way.
ALONG = np.linspace(1 / 3, 2 / 3, 5)


@dataclass
class Swing:
    """Where a loft swings out most for its thickness: between profile `gap`
    and the next, counted from 0, and by how much it leaves the calm surface
    there. `thickness_mm` is that of the thicker of the two: four times its
    area over its outline, the diameter of a circle and twice the thickness
    of a thin plate."""

    gap: int
    mm: float
    thickness_mm: float


def _between(before: Floats, after: Floats) -> Floats:
    """The harmonic mean of two slopes for each track: zero when they point
    apart or one is zero, and their mean when they are equally steep."""
    b = np.linalg.norm(before, axis=1)[:, None]
    a = np.linalg.norm(after, axis=1)[:, None]
    both = b + a
    return np.divide(before * a + after * b, both, out=np.zeros_like(before), where=both > 0)


def calm_slopes(at: Floats, points: Floats) -> Floats:
    """The slope of the calm surface at each profile, for tracks of points.

    `points[i, j]` is where track j passes profile i, at the parameter
    `at[i]`, with the tracks in their order round the loft. At the two ends
    the surface goes on as the parabola with the slope of the profile beside
    them, which goes past neither.
    """
    slope = np.diff(points, axis=0) / np.diff(at)[:, None, None]
    out = np.empty_like(points)
    for i in range(1, len(at) - 1):
        facing = _area(points[i])
        size = np.linalg.norm(facing)
        # A profile that shrinks to a point has no plane.
        facing = facing / size if size > 0 else facing
        before, after = slope[i - 1], slope[i]
        through = [(s @ facing)[:, None] * facing for s in (before, after)]
        out[i] = (_between(before - through[0], after - through[1])
                  + _between(through[0], through[1]))
    out[0] = 2 * slope[0] - out[1]
    out[-1] = 2 * slope[-1] - out[-2]
    return out


def _area(ring: Floats) -> Floats:
    """The area of a flat ring of points, as a vector across its plane."""
    around = ring - ring.mean(axis=0)
    area: Floats = np.cross(around, np.roll(around, -1, axis=0)).sum(axis=0) / 2
    return area


def _thickness(ring: Floats) -> float:
    """Four times the area of a flat ring of points over its length."""
    length = np.linalg.norm(np.roll(ring, -1, axis=0) - ring, axis=1).sum()
    return float(4 * np.linalg.norm(_area(ring)) / length)


def _looked_at(surface: Geom_BSplineSurface, across: Sequence[float],
               along: Sequence[float]) -> tuple[Floats, Floats]:
    """The points of `surface`, and its normals, by `along` and `across`. A
    place without a normal, as at a tip, has the normal 0."""
    points = np.empty((len(along), len(across), 3))
    normals = np.empty_like(points)
    p, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    for i, v in enumerate(along):
        for j, u in enumerate(across):
            surface.D1(u, v, p, du, dv)
            points[i, j] = p.X(), p.Y(), p.Z()
            normal = du.Crossed(dv)
            size = normal.Magnitude()
            normals[i, j] = ((normal.X() / size, normal.Y() / size, normal.Z() / size)
                             if size > 1e-12 else (0.0, 0.0, 0.0))
    return points, normals


def worst_swing(surfaces: Sequence[Geom_BSplineSurface], at: Sequence[float]) -> Swing:
    """The worst swing of the loft whose side faces lie on `surfaces`, one
    beside the other round the loft, with its profiles at `at` along them."""
    here = np.asarray(at)
    gaps = np.diff(here)
    between = (here[:-1, None] + gaps[:, None] * ALONG).ravel()
    count = max(AROUND_FACE, AROUND // len(surfaces))
    rings, inner, normals = [], [], []
    for surface in surfaces:
        first, last = surface.UKnot(1), surface.UKnot(surface.NbUKnots())
        # The last point of a face is the first one of the next.
        across = [first + (last - first) * k / count for k in range(count)]
        rings.append(_looked_at(surface, across, list(at))[0])
        found = _looked_at(surface, across, between.tolist())
        inner.append(found[0])
        normals.append(found[1])
    points = np.concatenate(rings, axis=1)
    shape = (len(gaps), len(ALONG), points.shape[1], 3)
    surface_points = np.concatenate(inner, axis=1).reshape(shape)
    facing = np.concatenate(normals, axis=1).reshape(shape)

    slopes = calm_slopes(here, points)
    s = ALONG[None, :, None, None]
    h = gaps[:, None, None, None]

    def ends(values: Floats) -> tuple[Any, Any]:
        """The values at the near and at the far profile of each gap."""
        return values[:-1, None], values[1:, None]

    (a, b), (leaves, arrives) = ends(points), ends(slopes)
    calm = ((2 * s**3 - 3 * s**2 + 1) * a + (s**3 - 2 * s**2 + s) * h * leaves
            + (3 * s**2 - 2 * s**3) * b + (s**3 - s**2) * h * arrives)
    # Along the normal alone: a point that only runs ahead on the surface
    # changes nothing of the shape. Less than a micrometre is rounding.
    off = np.abs(((surface_points - calm) * facing).sum(axis=3)).max(axis=(1, 2))
    off = np.round(off, 3)
    thickness = np.array([_thickness(ring) for ring in points])
    thickness = np.maximum(thickness[:-1], thickness[1:])
    gap = int(np.argmax(off / thickness))
    return Swing(gap, float(off[gap]), float(thickness[gap]))
