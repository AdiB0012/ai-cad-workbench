"""How far a smooth loft swings out between its profiles (F-101, F-201).

A cubic spline bends as little as it can overall, so where the profiles turn
sharply, or stand far apart beside two that stand close, it swings out
beside the turn: a wave nobody drew. Neither the volume nor the size of the
part shows it (ACW-188).

The distance to the straight line between two profiles does not tell it
either: a tube bent round a quarter circle through four profiles strays from
that line as far as a wave does. So the surface is held against a calm one
through the same profiles, whose direction at a profile depends on the two
gaps on either side of it alone. That is Akima's curve: H. Akima, "A New
Method of Interpolation and Smooth Curve Fitting Based on Local Procedures",
Journal of the ACM 17 (4), 1970. It keeps a straight run straight up to the
profile where the turn starts. On a gentle bend the two are the same.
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
# The part of the mean speed each side of a profile has a say with, however
# straight the other side runs. Without it a corner between two straight runs
# would turn on rounding.
FLOOR = 0.05


@dataclass
class Swing:
    """Where a loft swings out most for its thickness: between profile `gap`
    and the next, counted from 0. `mm` is how far the surface leaves the calm
    one there, and `stray_mm` how far it leaves the straight sides between
    the two profiles, which is what a user sees of it. `thickness_mm` is that
    of the thicker of the two: four times its area over its outline, the
    diameter of a circle and twice the thickness of a thin plate."""

    gap: int
    mm: float
    stray_mm: float
    thickness_mm: float


def calm_slopes(at: Floats, points: Floats) -> Floats:
    """The slope of Akima's curve at each profile, for tracks of points.

    `points[i, j]` is where track j passes profile i, at the parameter
    `at[i]`. At the two ends the curve goes on as the parabola with the slope
    of the profile beside them.
    """
    slope = np.diff(points, axis=0) / np.diff(at)[:, None, None]
    # One gap further at each end, turned as much as the last two (Akima).
    run = np.concatenate([[2 * slope[0] - slope[1]], slope, [2 * slope[-1] - slope[-2]]])
    turn = np.linalg.norm(np.diff(run, axis=0), axis=2)
    speed = np.linalg.norm(slope, axis=2)
    out = np.empty_like(points)
    for i in range(1, len(at) - 1):
        # The side that runs straighter further on has more say.
        floor = FLOOR * (speed[i - 1] + speed[i]) / 2
        before, after = turn[i + 1] + floor, turn[i - 1] + floor
        whole = before + after
        before = np.divide(before, whole, out=np.full_like(whole, 0.5), where=whole > 0)[:, None]
        out[i] = before * slope[i - 1] + (1 - before) * slope[i]
    out[0] = 2 * slope[0] - out[1]
    out[-1] = 2 * slope[-1] - out[-2]
    return out


def _thickness(ring: Floats) -> float:
    """Four times the area of a flat ring of points over its length."""
    following = np.roll(ring, -1, axis=0)
    middle = ring.mean(axis=0)
    area = np.linalg.norm(np.cross(ring - middle, following - middle).sum(axis=0)) / 2
    return float(4 * area / np.linalg.norm(following - ring, axis=1).sum())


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

    def leaves_by(other: Floats) -> Floats:
        """How far the surface leaves `other` in each gap. Along the normal
        alone: a point that only runs ahead on the surface changes nothing of
        the shape. Less than a micrometre is rounding."""
        along = np.abs(((surface_points - other) * facing).sum(axis=3))
        return np.round(along.max(axis=(1, 2)), 3)

    off, stray = leaves_by(calm), leaves_by((1 - s) * a + s * b)
    thickness = np.array([_thickness(ring) for ring in points])
    thickness = np.maximum(thickness[:-1], thickness[1:])
    gap = int(np.argmax(off / thickness))
    return Swing(gap, float(off[gap]), float(stray[gap]), float(thickness[gap]))
