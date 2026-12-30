"""How far a body reaches along the axes of the model (F-101).

The kernel's own box is exact for flat and round sides. Of a spline surface,
the side of a loft or of a smooth curve, it takes the whole of what the face
was cut from: a tube cut across came out up to 18 mm longer than it is. And it
looks for the highest place at a few points, so a bulge can stick out of the
box by 0.2 mm (ACW-189). This module looks at every bit of such a side.

A piece of a spline stays among its control points, and halving it brings them
closer to it. So a piece whose control points all lie lower than a place
already found is done with, and so is one that rises or falls all the way,
since its highest place lies on the piece beside it or on the rim of the face.
What is left closes in on the places where the side is level: they count when
the face has them, and not when they were cut away.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from dataclasses import dataclass
from functools import partial
from typing import cast

import numpy as np
from numpy.typing import NDArray
from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepTools import BRepTools
from OCP.Geom import Geom_BSplineCurve, Geom_BSplineSurface
from OCP.GeomAbs import GeomAbs_BSplineCurve, GeomAbs_BSplineSurface, GeomAbs_Plane
from OCP.gp import gp_Pnt, gp_Pnt2d
from OCP.IntTools import IntTools_FClass2d
from OCP.TopAbs import TopAbs_IN
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import edges_of, faces_of

# How near a side of the box comes to the body, in mm: the kernel's own measure
# for two points in one place.
NEAR_MM = 1e-7
# How often a piece is halved at most. Some twelve times along each way make a
# piece of 100 mm flat to within NEAR_MM; the rest is room for a side with
# control points in odd places.
HALVINGS = 60
# A piece rises only when each control point lies this much above the one
# before, in mm. A crest can run along the line where two pieces meet, level to
# the last bit that rounding leaves: neither of them may be left out for it.
RISE_MM = 1e-10

Floats = NDArray[np.float64]


def box_of(shapes: Iterable[TopoDS_Shape]) -> Bnd_Box:
    """The box around `shapes`."""
    box = Bnd_Box()
    for shape in shapes:
        # Without its limits, which take the kernel longer to find than the box.
        faces = [(face, BRepAdaptor_Surface(face, False)) for face in faces_of(shape)]
        if all(surface.GetType() != GeomAbs_BSplineSurface for _, surface in faces):
            BRepBndLib.AddOptimal_s(shape, box, False, False)
            continue
        smooth: list[tuple[TopoDS_Shape, Callable[[], list[_Spline]]]] = []
        for edge in edges_of(shape):
            curve = BRepAdaptor_Curve(edge)
            if curve.GetType() == GeomAbs_BSplineCurve:
                smooth.append((edge, partial(_of_edge, curve)))
            else:
                BRepBndLib.AddOptimal_s(edge, box, False, False)
        for face, surface in faces:
            if surface.GetType() == GeomAbs_BSplineSurface:
                smooth.append((face, partial(_of_face, face, surface)))
            # A flat face reaches no further than its edges.
            elif surface.GetType() != GeomAbs_Plane:
                BRepBndLib.AddOptimal_s(face, box, False, False)
        for piece, splines in smooth:
            if _holds(box, piece):
                continue
            try:
                _add(splines(), box)
            except Exception:  # noqa: BLE001 - the kernel's exceptions share no class
                # A spline from a file may be too broken to be cut in pieces.
                BRepBndLib.AddOptimal_s(piece, box, False, False)
    return box


def _holds(box: Bnd_Box, piece: TopoDS_Shape) -> bool:
    """Whether the control points of `piece`, an edge or a face, all lie in
    `box`, so that nothing of it can stick out."""
    around = Bnd_Box()
    BRepBndLib.Add_s(piece, around, False)
    around.SetGap(0.0)
    if box.IsVoid() or around.IsVoid():
        return False
    low, high, a, b = box.CornerMin(), box.CornerMax(), around.CornerMin(), around.CornerMax()
    return (a.X() >= low.X() - NEAR_MM and a.Y() >= low.Y() - NEAR_MM and a.Z() >= low.Z() - NEAR_MM
            and b.X() <= high.X() + NEAR_MM and b.Y() <= high.Y() + NEAR_MM
            and b.Z() <= high.Z() + NEAR_MM)


@dataclass(frozen=True)
class _Spline:
    """An edge, a face, or a line on a face, in polynomial pieces."""

    # The control points of piece (i, j) along each axis, times their weight:
    # rows (3, pieces, points along u, points along v), and the weights
    # without the first index. An edge has one point along v.
    poles: Floats
    weights: Floats
    # Where each piece lies on the surface: u from, u to, v from, v to.
    where: Floats
    # Whether the face has the point (u, v); None when all of it counts.
    has: Callable[[float, float], bool] | None


def _of_edge(curve: BRepAdaptor_Curve) -> list[_Spline]:
    spline = cast(Geom_BSplineCurve, curve.BSpline().Copy())
    spline.Segment(*_on(curve.FirstParameter(), curve.LastParameter(), spline.FirstParameter(),
                        spline.LastParameter(), spline.IsPeriodic()))
    if spline.IsPeriodic():
        spline.SetNotPeriodic()
    degree = spline.Degree()
    knots = [spline.Knot(i) for i in range(1, spline.NbKnots() + 1)]
    spline.IncreaseMultiplicity(1, spline.NbKnots(), degree)
    points = [spline.Pole(i) for i in range(1, spline.NbPoles() + 1)]
    weights = [spline.Weight(i) for i in range(1, spline.NbPoles() + 1)]
    return [_pieces(_grid([[p] for p in points], [[w] for w in weights]), (degree, 0),
                    (knots, [0.0, 0.0]), None)]


def _of_face(face: TopoDS_Face, surface: BRepAdaptor_Surface) -> list[_Spline]:
    """The face, and each line on it where its surface may have a crease: the
    highest place can lie there though both sides rise all the way to it."""
    spline = cast(Geom_BSplineSurface, surface.BSpline().Copy())
    u, u_end, v, v_end = BRepTools.UVBounds_s(face)
    first, last, low, high = spline.Bounds()
    spline.Segment(*_on(u, u_end, first, last, spline.IsUPeriodic()),
                   *_on(v, v_end, low, high, spline.IsVPeriodic()))
    if spline.IsUPeriodic():
        spline.SetUNotPeriodic()
    if spline.IsVPeriodic():
        spline.SetVNotPeriodic()
    us = [spline.UKnot(i) for i in range(1, spline.NbUKnots() + 1)]
    vs = [spline.VKnot(i) for i in range(1, spline.NbVKnots() + 1)]
    p, q = spline.UDegree(), spline.VDegree()
    across = [i for i in range(1, len(us) - 1) if spline.UMultiplicity(i + 1) >= p]
    along = [j for j in range(1, len(vs) - 1) if spline.VMultiplicity(j + 1) >= q]
    spline.IncreaseUMultiplicity(1, len(us), p)
    spline.IncreaseVMultiplicity(1, len(vs), q)
    rows, columns = range(1, spline.NbUPoles() + 1), range(1, spline.NbVPoles() + 1)
    held = _grid([[spline.Pole(i, j) for j in columns] for i in rows],
                 [[spline.Weight(i, j) for j in columns] for i in rows])
    inside = IntTools_FClass2d(face, NEAR_MM)

    def has(u: float, v: float) -> bool:
        # Not on the rim: the edges say how far that reaches, and more exactly.
        return bool(inside.Perform(gp_Pnt2d(u, v)) == TopAbs_IN)

    return [_pieces(held, (p, q), (us, vs), has),
            *(_pieces(held[:, i * p:i * p + 1], (0, q), ([us[i]] * 2, vs), has) for i in across),
            *(_pieces(held[:, :, j * q:j * q + 1], (p, 0), (us, [vs[j]] * 2), has) for j in along)]


def _on(start: float, end: float, first: float, last: float, round_about: bool) -> tuple[float, float]:
    """`start` to `end`, as far as a spline from `first` to `last` has it: a
    face from a file may reach a hair past the surface it lies on."""
    if round_about:
        return start, min(end, start + last - first)
    return max(start, first), min(end, last)


def _grid(points: list[list[gp_Pnt]], weights: list[list[float]]) -> Floats:
    """The control points as (axis, along u, along v), times their weights,
    with the weights as a fourth axis."""
    at = np.array([[(p.X(), p.Y(), p.Z(), 1.0) for p in row] for row in points])
    return np.moveaxis(at * np.array(weights)[:, :, None], 2, 0)


def _pieces(held: Floats, degrees: tuple[int, int], knots: tuple[list[float], list[float]],
            has: Callable[[float, float], bool] | None) -> _Spline:
    """The pieces between the knots, each of which now has all its control
    points for itself but for the ones on its border."""
    p, q = degrees
    us, vs = knots
    cut = [(i, j) for i in range(len(us) - 1) for j in range(len(vs) - 1)]
    pieces = np.stack([held[:, i * p:i * p + p + 1, j * q:j * q + q + 1] for i, j in cut], axis=1)
    where = np.array([(us[i], us[i + 1], vs[j], vs[j + 1]) for i, j in cut])
    return _Spline(pieces[:3], pieces[3], where, has)


def _add(splines: list[_Spline], box: Bnd_Box) -> None:
    """Makes `box` as large as it has to be for `splines` too."""
    if box.IsVoid():
        low, high = [np.inf] * 3, [-np.inf] * 3
    else:
        a, b = box.CornerMin(), box.CornerMax()
        low, high = [a.X(), a.Y(), a.Z()], [b.X(), b.Y(), b.Z()]
    for axis in range(3):
        for spline in splines:
            high[axis] = _highest(spline, spline.poles[axis], high[axis])
            low[axis] = -_highest(spline, -spline.poles[axis], -low[axis])
    box.Add(gp_Pnt(*low))
    box.Add(gp_Pnt(*high))


def _highest(spline: _Spline, poles: Floats, found: float) -> float:
    """The highest place of `spline` along the axis of `poles`, or `found`
    when none is higher."""
    x, w, where = poles, spline.weights, spline.where
    for _ in range(HALVINGS):
        value = x / w
        top = value.max(axis=(1, 2))
        # The corners of a piece are points of the surface.
        corners = value[:, ::max(1, value.shape[1] - 1), ::max(1, value.shape[2] - 1)]
        for at in np.argsort(-corners, axis=None, kind="stable"):
            piece, i, j = np.unravel_index(at, corners.shape)
            if corners[piece, i, j] <= found:
                break
            if _has(spline, where[piece, i], where[piece, 2 + j]):
                found = float(corners[piece, i, j])
                break
        left = (top > found + NEAR_MM) & ~_one_way(x, w, 1) & ~_one_way(x, w, 2)
        level = left & (top - value.min(axis=(1, 2)) <= NEAR_MM)
        for piece in np.flatnonzero(level):
            u, v = (where[piece, 0] + where[piece, 1]) / 2, (where[piece, 2] + where[piece, 3]) / 2
            if top[piece] > found and _has(spline, u, v):
                found = float(top[piece])
        left &= ~level
        if not left.any():
            break
        x, w, where = _halved(x[left], w[left], where[left])
    return found


def _has(spline: _Spline, u: float, v: float) -> bool:
    return spline.has is None or spline.has(float(u), float(v))


def _one_way(x: Floats, w: Floats, along: int) -> NDArray[np.bool_]:
    """Which pieces rise all the way, or fall all the way, along u (1) or v
    (2), so that no place in them is level."""
    if x.shape[along] == 1:
        return np.zeros(len(x), dtype=bool)
    # The slope of x / w has the sign of x' w - x w', whatever is taken off x
    # as a share of w. With the middle taken off, x' w tells by itself.
    middle = (x / w).mean(axis=(1, 2), keepdims=True)
    x = x - middle * w
    dx, dw = np.diff(x, axis=along), np.diff(w, axis=along)
    least = w.min(axis=(1, 2))
    off = np.abs(x).max(axis=(1, 2)) * np.abs(dw).max(axis=(1, 2)) + RISE_MM * least**2
    rises = dx.min(axis=(1, 2)) * least > off
    falls = -dx.max(axis=(1, 2)) * least > off
    return np.asarray(rises | falls)


def _halved(x: Floats, w: Floats, where: Floats) -> tuple[Floats, Floats, Floats]:
    """Each piece in two halves, along the way it changes more: the crest of a
    long bulge is as high all along, and cutting it there would bring
    nothing but more pieces."""
    value = x / w
    steps = [np.abs(np.diff(value, axis=along)).max(axis=(1, 2)) if x.shape[along] > 1
             else np.full(len(x), -1.0) for along in (1, 2)]
    made = []
    for along, some in ((1, steps[0] >= steps[1]), (2, steps[0] < steps[1])):
        if not some.any():
            continue
        first, second = where[some], where[some]
        at = 2 * (along - 1)
        first[:, at + 1] = second[:, at] = (first[:, at] + first[:, at + 1]) / 2
        made += zip(_halves(x[some], along), _halves(w[some], along), (first, second), strict=True)
    xs, ws, wheres = zip(*made, strict=True)
    return np.concatenate(xs), np.concatenate(ws), np.concatenate(wheres)


def _halves(x: Floats, along: int) -> tuple[Floats, Floats]:
    """The control points of the two halves (de Casteljau)."""
    row = np.moveaxis(x, along, 0)
    first, second = [row[0]], [row[-1]]
    while len(row) > 1:
        row = (row[:-1] + row[1:]) / 2
        first.append(row[0])
        second.append(row[-1])
    return np.moveaxis(np.array(first), 0, along), np.moveaxis(np.array(second[::-1]), 0, along)
