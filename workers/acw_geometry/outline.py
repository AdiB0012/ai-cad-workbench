"""The outline of a flat face as a drawing: DXF for a laser cutter or a
milling service, SVG for everything else (F-703; architecture, "Worker API").

The outline is the border of the face with that of every hole in it, in
millimetres, seen from outside the part. Its lowest left corner is the
drawing's origin. A straight edge is a line and a round one an arc, so a hole
is a circle of its exact diameter. Any other curve is followed by arcs that
stay within `CLOSE_MM` of it (`drawing_fit.py`), since many machines take no
free curves. `outline_file.py` writes the file.

A drawing says nothing of what lies under the face. A pocket or a countersink
in it is a line like a hole, and a service cuts it all the way through. So the
result says how thick the body is only where it is the same all the way down:
where each of its faces lies on this plane, or on the one across, or stands
upright between the two.
"""

from __future__ import annotations

import cmath
import math
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from itertools import pairwise
from typing import Any

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp_Face
from OCP.BRepTools import BRepTools, BRepTools_WireExplorer
from OCP.collections import Array1_double
from OCP.GeomAbs import GeomAbs_C1, GeomAbs_Circle, GeomAbs_Line
from OCP.gp import gp, gp_Pnt, gp_Vec
from OCP.TopAbs import TopAbs_REVERSED, TopAbs_WIRE
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape, TopoDS_Wire

from acw_geometry.drawing_curves import Arc, Cubic, Curve, Line, Simple, back
from acw_geometry.drawing_fit import FIT, fitted
from acw_geometry.errors import RebuildError
from acw_geometry.flat import plane_of
from acw_geometry.naming import faces_of, subshapes
from acw_geometry.outline_file import rounded
from acw_geometry.rebuild import Replay, planar_frame
from acw_geometry.sketch import Frame

# How far an arc may lie off a free curve, in mm: a tenth of what a laser
# cutter holds.
CLOSE_MM = 0.005
# `drawing_fit` takes its limits as shares of a drawing's size. This size gives
# the one above at any size of the face.
FIT_SIZE = CLOSE_MM / FIT
# How far a cubic piece may lie off the curve it stands for before arcs follow
# it, in mm, and how often a curve is halved for it at most.
PIECE_MM = CLOSE_MM / 20
HALVINGS = 12
# Two ends this near each other are one point, in mm. The kernel's own edges
# meet within 1e-4 or so where a free-form face was cut.
MEET_MM = 1e-2

# The angle within which a face stands upright, in radians: a draft of half a
# degree is a hundred times as much.
UPRIGHT_RAD = 1e-4
# Two heights this near are one, in mm.
LEVEL_MM = 1e-6
# At how many places along each way a free-form side is looked at.
LOOKS = 7


@dataclass(frozen=True)
class Outline:
    """The closed curves of a face with its lowest left corner at zero, the
    border of each of its pieces followed by the holes in it."""

    loops: list[list[Simple]]
    size_mm: tuple[float, float]
    holes: int
    # None for a body that is not the same all the way through.
    thickness_mm: float | None

    def described(self) -> dict[str, Any]:
        """What the reply says beside the file."""
        said: dict[str, Any] = {"size_mm": list(self.size_mm), "holes": self.holes}
        if self.thickness_mm is not None:
            said["thickness_mm"] = self.thickness_mm
        return said


# ---- From the face -------------------------------------------------------


def outline(state: Replay, name: str) -> Outline:
    """The outline of the face `name` of the part, or of all its pieces when
    a cut split it. Raises `RebuildError` without a feature for a name that is
    not there, is not flat, or is a face of something the part is not made
    of."""
    try:
        faces = state.faces(name, "all", "export")
        if any(plane_of(face) is None for face in faces):
            raise RebuildError("INVALID_INPUT", None, "only a flat face has an outline to export")
        frame = planar_frame(faces, "export", name)
    except RebuildError as err:
        raise RebuildError(err.code, None, err.detail, reference=name) from err
    body = next((body.shape for body in state.bodies.values() if name in body.names.faces), None)
    if body is None:
        raise RebuildError("INVALID_INPUT", None,
                           "only a face of the part's own body has an outline to export, not one"
                           " of a bought part or an imported file", reference=name)
    loops: list[list[Simple]] = []
    for face in faces:
        outer = BRepTools.OuterWire_s(face)
        wires = [TopoDS.Wire(wire) for wire in subshapes(face, TopAbs_WIRE)]
        for wire in [outer, *(wire for wire in wires if not wire.IsSame(outer))]:
            loops.append(_loop(wire, face, frame, name))
    low, high = _box(loops)
    size = high - low
    return Outline(
        loops=[[_shifted(curve, -low) for curve in loop] for loop in loops],
        size_mm=(rounded(size.real), rounded(size.imag)),
        holes=len(loops) - len(faces),
        thickness_mm=_thickness(body, faces, frame))


def _loop(wire: TopoDS_Wire, face: TopoDS_Face, frame: Frame, name: str) -> list[Simple]:
    """The lines and arcs of a border in the frame of its face."""
    curves: list[Curve] = []
    explorer = BRepTools_WireExplorer(wire, face)
    while explorer.More():
        edge = explorer.Current()
        explorer.Next()
        if BRep_Tool.Degenerated_s(edge):
            continue
        along = _curves(edge, frame)
        if edge.Orientation() == TopAbs_REVERSED:
            along = [back(curve) for curve in reversed(along)]
        curves += along
    ends = zip(curves, [*curves[1:], *curves[:1]], strict=True)
    if not curves or any(abs(a.end - b.start) > MEET_MM for a, b in ends):
        raise RebuildError("KERNEL_FAILED", None, "the border of this face does not close",
                           reference=name)
    loop = fitted(curves, FIT_SIZE, closed=True)
    if not loop:
        raise RebuildError("KERNEL_FAILED", None, "the border of this face is only a point",
                           reference=name)
    return loop


def _curves(edge: TopoDS_Edge, frame: Frame) -> list[Curve]:
    """The curves that `edge` is in `frame`, in the direction of its own
    curve."""
    curve = BRepAdaptor_Curve(edge)
    first, last = curve.FirstParameter(), curve.LastParameter()
    start, end = (_flat(curve.Value(t), frame) for t in (first, last))
    kind = curve.GetType()
    if kind == GeomAbs_Line:
        return [Line(start, end)]
    if kind == GeomAbs_Circle:
        circle = curve.Circle()
        axis = circle.Axis().Direction()
        way = sum(a * b for a, b in zip((axis.X(), axis.Y(), axis.Z()), frame.normal, strict=True))
        turn = math.copysign(last - first, way)
        return [Arc(start, end, _flat(circle.Location(), frame), turn)]
    # A free curve in its smooth stretches: no cubic goes round a corner.
    stretches = Array1_double(1, curve.NbIntervals(GeomAbs_C1) + 1)
    curve.Intervals(stretches, GeomAbs_C1)
    knots = [stretches.Value(i) for i in range(1, stretches.Length() + 1)]
    return [piece for a, b in pairwise(knots)
            for piece in _pieces(curve, frame, a, b, HALVINGS)]


def _pieces(curve: BRepAdaptor_Curve, frame: Frame, a: float, b: float,
            halvings: int) -> Iterator[Cubic]:
    """The stretch of `curve` from `a` to `b` as cubic curves that have its
    ends and its directions there."""
    points, ways = [], []
    for t in (a, b):
        point, way = gp_Pnt(), gp_Vec()
        curve.D1(t, point, way)
        points.append(_flat(point, frame))
        ways.append(_along(way, frame) * (b - a) / 3)
    piece = Cubic(points[0], points[0] + ways[0], points[1] - ways[1], points[1])
    if halvings > 0 and any(
            abs(_on(piece, share) - _flat(curve.Value(a + (b - a) * share), frame)) > PIECE_MM
            for share in (0.25, 0.5, 0.75)):
        middle = (a + b) / 2
        yield from _pieces(curve, frame, a, middle, halvings - 1)
        yield from _pieces(curve, frame, middle, b, halvings - 1)
    else:
        yield piece


def _on(piece: Cubic, at: float) -> complex:
    rest = 1 - at
    return (rest**3 * piece.start + 3 * rest**2 * at * piece.first
            + 3 * rest * at**2 * piece.second + at**3 * piece.end)


def _flat(point: gp_Pnt, frame: Frame) -> complex:
    """Where `point` lies in the plane of `frame`."""
    ox, oy, oz = frame.origin
    return _along(gp_Vec(point.X() - ox, point.Y() - oy, point.Z() - oz), frame)


def _along(way: gp_Vec, frame: Frame) -> complex:
    u, v = (way.X() * axis[0] + way.Y() * axis[1] + way.Z() * axis[2]
            for axis in (frame.x, frame.y))
    return complex(u, v)


def _shifted(curve: Simple, by: complex) -> Simple:
    if isinstance(curve, Line):
        return Line(curve.start + by, curve.end + by)
    return Arc(curve.start + by, curve.end + by, curve.centre + by, curve.turn)


def _box(loops: Sequence[Sequence[Simple]]) -> tuple[complex, complex]:
    """The lowest and the highest corner of the box round `loops`."""
    points = [point for loop in loops for curve in loop for point in _reach(curve)]
    xs, ys = [p.real for p in points], [p.imag for p in points]
    return complex(min(xs), min(ys)), complex(max(xs), max(ys))


def _reach(curve: Simple) -> Iterator[complex]:
    """Its ends, and the points of an arc that lie furthest along each axis."""
    yield curve.start
    yield curve.end
    if isinstance(curve, Arc):
        starts = cmath.phase(curve.start - curve.centre)
        for quarter in range(4):
            at = quarter * math.pi / 2
            passed = (at - starts if curve.turn > 0 else starts - at) % math.tau
            if passed < abs(curve.turn):
                yield curve.centre + cmath.rect(curve.radius, at)


# ---- What lies under it ------------------------------------------------------


def _thickness(body: TopoDS_Shape, outlined: list[TopoDS_Face], frame: Frame) -> float | None:
    """How thick `body` is under the faces `outlined`, which lie on `frame`,
    when it is the same all the way through, else None."""
    depth: float | None = None
    for face in faces_of(body):
        if any(face.IsSame(mine) for mine in outlined):
            continue
        looked = [_seen(point, normal, frame) for point, normal in _samples(face)]
        if all(abs(facing) < UPRIGHT_RAD for facing, _ in looked):
            continue
        # A flat face that looks the other way, as deep as every other one.
        under = looked[0][1]
        if any(abs(f + 1) > UPRIGHT_RAD or abs(u - under) > LEVEL_MM for f, u in looked):
            return None
        if under <= LEVEL_MM or (depth is not None and abs(under - depth) > LEVEL_MM):
            return None
        depth = under
    return None if depth is None else rounded(depth)


def _seen(point: gp_Pnt, normal: gp_Vec, frame: Frame) -> tuple[float, float]:
    """How much a face looks the way of the frame at `point`, from 1 to -1,
    and how deep under the frame that lies."""
    n, (ox, oy, oz) = frame.normal, frame.origin
    facing = (normal.X() * n[0] + normal.Y() * n[1] + normal.Z() * n[2]) / normal.Magnitude()
    height = (point.X() - ox) * n[0] + (point.Y() - oy) * n[1] + (point.Z() - oz) * n[2]
    return facing, -height


def _samples(face: TopoDS_Face) -> list[tuple[gp_Pnt, gp_Vec]]:
    """Points spread over the surface of `face`, each with the way out of the
    body there. A point where the surface has none, such as the tip of a cone,
    is left out."""
    surface = BRepAdaptor_Surface(face)
    seen = BRepGProp_Face(face)
    found = []
    for i in range(LOOKS):
        for j in range(LOOKS):
            u = _between(surface.FirstUParameter(), surface.LastUParameter(), i)
            v = _between(surface.FirstVParameter(), surface.LastVParameter(), j)
            point, normal = gp_Pnt(), gp_Vec()
            seen.Normal(u, v, point, normal)
            if normal.Magnitude() > gp.Resolution_s():
                found.append((point, normal))
    return found


def _between(first: float, last: float, step: int) -> float:
    return first + (last - first) * (step + 0.5) / LOOKS
