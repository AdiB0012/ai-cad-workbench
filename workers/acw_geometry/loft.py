"""The surface of a smooth loft through three or more sections (F-101).

The kernel's own smooth loft, `BRepOffsetAPI_ThruSections`, lays one
polynomial through up to nine sections, of degree 2 for three sections and
8 for nine, and swings at its ends as such polynomials do (Runge's
phenomenon). From ten sections on it guesses the slopes at the two ends,
which can bulge the first and the last gap. Either way one section out of
line shows at the far end of the loft (ACW-187).

This is the skinned surface of Piegl and Tiller, The NURBS Book, section
10.3, instead: the sections get one common form, and a cubic spline runs
through each of their control points along the loft. A cubic spline has no
such swing. What one section does to the shape falls to about a quarter with
each section further on. The surface runs through every section and keeps its
curvature continuous across them.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
from OCP.BRepFill import BRepFill_CompatibleWires
from OCP.BRepGProp import BRepGProp
from OCP.BRepTools import BRepTools_WireExplorer
from OCP.collections import (
    Array1_double,
    Array1_gp_Pnt,
    Array1_int,
    Array2_gp_Pnt,
    Sequence_TopoDS_Shape,
)
from OCP.Geom import (
    Geom_BSplineCurve,
    Geom_BSplineSurface,
    Geom_Conic,
    Geom_TrimmedCurve,
)
from OCP.Geom2d import Geom2d_Line
from OCP.GeomAbs import GeomAbs_C1
from OCP.GeomConvert import GeomConvert, GeomConvert_ApproxCurve
from OCP.GeomFill import GeomFill_Profiler
from OCP.gp import gp_Dir2d, gp_Pln, gp_Pnt, gp_Pnt2d, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FORWARD, TopAbs_Orientation, TopAbs_REVERSED
from OCP.TopoDS import (
    TopoDS,
    TopoDS_Edge,
    TopoDS_Face,
    TopoDS_Shell,
    TopoDS_Solid,
    TopoDS_Vertex,
    TopoDS_Wire,
)

from acw_geometry.naming import subshapes
from acw_geometry.swing import Swing, worst_swing

# The kernel's confusion tolerance (mm).
TOLERANCE_MM = 1e-7
# How many points on each curve of a section say how far apart two sections lie.
SPREAD = 16


class LoftError(Exception):
    """The kernel could not match the sections, or not close the loft."""


class SamePlace(LoftError):
    """Section `gap` and the one after it, counted from 0, lie in one place."""

    def __init__(self, gap: int) -> None:
        super().__init__("two sections in a row lie in one place")
        self.gap = gap


class DoublesBack(LoftError):
    """Sections `before` and `after`, counted from 0, lie on the same side of
    section `at`, which stands between them in the loft."""

    def __init__(self, before: int, at: int, after: int) -> None:
        super().__init__("the sections run back past each other")
        self.before, self.at, self.after = before, at, after


@dataclass
class Loft:
    """The solid, its two caps, the faces each edge of the first section
    made, in the order the edges were asked for, and where the surface swings
    out most between two sections."""

    solid: TopoDS_Solid
    start: TopoDS_Face
    end: TopoDS_Face
    sides: list[list[TopoDS_Face]]
    swing: Swing


def spline_rows(at: Sequence[float]) -> list[list[float]]:
    """The cubic spline through values at the parameters `at`, as a matrix.

    Row j, times the values, gives control point j of the spline whose knots
    are `at`, the first and the last one four times. The spline has a
    continuous second derivative. At each end it leaves with the slope of the
    parabola through the three nearest values (de Boor, A Practical Guide to
    Splines, chapter IV), so three values give that parabola.
    """
    n = len(at)
    h = [b - a for a, b in zip(at, at[1:], strict=False)]
    # Each slope as a row of weights of the values, from a tridiagonal system.
    lower, diagonal, upper = [0.0] * n, [1.0] * n, [0.0] * n
    slopes = [[0.0] * n for _ in range(n)]

    def add(row: list[float], i: int, weight: float) -> None:
        """Add `weight` times the slope of the line over gap `i`."""
        row[i] -= weight / h[i]
        row[i + 1] += weight / h[i]

    add(slopes[0], 0, (2 * h[0] + h[1]) / (h[0] + h[1]))
    add(slopes[0], 1, -h[0] / (h[0] + h[1]))
    add(slopes[-1], n - 2, (2 * h[-1] + h[-2]) / (h[-1] + h[-2]))
    add(slopes[-1], n - 3, -h[-1] / (h[-1] + h[-2]))
    for i in range(1, n - 1):
        lower[i], diagonal[i], upper[i] = h[i], 2 * (h[i - 1] + h[i]), h[i - 1]
        add(slopes[i], i - 1, 3 * h[i])
        add(slopes[i], i, 3 * h[i - 1])
    for i in range(1, n):
        factor = lower[i] / diagonal[i - 1]
        diagonal[i] -= factor * upper[i - 1]
        slopes[i] = [a - factor * b for a, b in zip(slopes[i], slopes[i - 1], strict=True)]
    slopes[-1] = [a / diagonal[-1] for a in slopes[-1]]
    for i in range(n - 2, -1, -1):
        slopes[i] = [(a - upper[i] * b) / diagonal[i]
                     for a, b in zip(slopes[i], slopes[i + 1], strict=True)]

    # Control point j is the blossom, or polar form, of the cubic at the
    # three knots after knot j. Any gap between knots j and j + 4 may give
    # it; each point is taken from the gap in the middle.
    knots = [at[0]] * 3 + list(at) + [at[-1]] * 3
    rows = []
    for j in range(n + 2):
        i = min(max(j - 1, 0), n - 2)
        x, y, z = (knots[j + k] - at[i] for k in (1, 2, 3))
        # The cubic over gap i: value, slope, and the two higher terms.
        step = [0.0] * n
        add(step, i, 1.0)
        first, last = slopes[i], slopes[i + 1]
        second = [(3 * s - 2 * a - b) / h[i] for s, a, b in zip(step, first, last, strict=True)]
        third = [(a + b - 2 * s) / h[i] ** 2 for s, a, b in zip(step, first, last, strict=True)]
        row = [a * (x + y + z) / 3 + b * (x * y + y * z + z * x) / 3 + c * x * y * z
               for a, b, c in zip(first, second, third, strict=True)]
        row[i] += 1.0
        rows.append(row)
    return rows


def _curve(edge: TopoDS_Edge) -> Geom_BSplineCurve:
    """The edge's curve as a polynomial B-spline, along the wire.

    A conic is approximated within the tolerance: its exact form has weights,
    and a spline through the weights of the sections could reach zero.
    """
    span = BRepAdaptor_Curve(edge)
    curve = BRep_Tool.Curve_s(edge, 0.0, 0.0)
    trimmed = Geom_TrimmedCurve(curve, span.FirstParameter(), span.LastParameter())
    if isinstance(curve, Geom_Conic):
        approximation = GeomConvert_ApproxCurve(trimmed, TOLERANCE_MM, GeomAbs_C1, 16, 14)
        if not approximation.HasResult():
            raise LoftError("a round edge could not be approximated")
        made = approximation.Curve()
    else:
        made = GeomConvert.CurveToBSplineCurve_s(trimmed)
    if edge.Orientation() == TopAbs_REVERSED:
        made.Reverse()
    return made


def _edges(wire: TopoDS_Wire) -> list[TopoDS_Edge]:
    out = []
    walk = BRepTools_WireExplorer(wire)
    while walk.More():
        out.append(TopoDS.Edge(walk.Current()))
        walk.Next()
    return out


def _outline(edges: Sequence[TopoDS_Edge]) -> tuple[gp_Vec, gp_Vec]:
    """The middle of a flat ring of edges, and its area as a vector along the
    normal that the ring runs round counterclockwise. Both are taken from a
    polygon, close enough to tell the two sides of a section apart."""
    points = []
    for edge in edges:
        curve = BRepAdaptor_Curve(edge)
        first, last = curve.FirstParameter(), curve.LastParameter()
        if edge.Orientation() == TopAbs_REVERSED:
            first, last = last, first
        points += [gp_Vec(curve.Value(first + (last - first) * i / 16).XYZ()) for i in range(16)]
    base = points[0]
    spokes = [p - base for p in points[1:]]
    halves = [(a.Crossed(b) * 0.5, (a + b) / 3) for a, b in zip(spokes, spokes[1:], strict=False)]
    area = sum((half for half, _ in halves), gp_Vec())
    middle = sum((m * half.Dot(area) for half, m in halves), gp_Vec()) / area.SquareMagnitude()
    return base + middle, area


def _senses(matched: Sequence[Sequence[TopoDS_Edge]]) -> list[int]:
    """Which way round each section runs: 1 when its area points along the
    loft, -1 when it points back, 0 when every section lies in its plane.

    The loft passes through each section, from the side of the section before
    it to the side of the one after. Where both lie on one side, it would run
    back through itself. A neighbour in the section's own plane does not tell,
    so the next one along the loft that lies off it does.
    """
    outlines = [_outline(edges) for edges in matched]
    senses = []
    for i, (middle, area) in enumerate(outlines):
        sides = [(other - middle).Dot(area) / area.Magnitude() for other, _ in outlines]
        off = [j for j, side in enumerate(sides) if abs(side) > TOLERANCE_MM]
        before = max((j for j in off if j < i), default=None)
        after = min((j for j in off if j > i), default=None)
        if before is not None and after is not None and sides[before] * sides[after] > 0:
            raise DoublesBack(before, i, after)
        if after is not None:
            senses.append(1 if sides[after] > 0 else -1)
        elif before is not None:
            senses.append(1 if sides[before] < 0 else -1)
        else:
            senses.append(0)
    return senses


def _common(curves: list[Geom_BSplineCurve]) -> list[Geom_BSplineCurve]:
    """The curves raised to one degree and one row of knots."""
    profiler = GeomFill_Profiler()
    for curve in curves:
        profiler.AddCurve(curve)
    profiler.Perform(1e-9)
    return [profiler.Curve(i) for i in range(1, len(curves) + 1)]


def _points(curve: Geom_BSplineCurve) -> list[gp_Pnt]:
    return [curve.Pole(i) for i in range(1, curve.NbPoles() + 1)]


def _spread(curve: Geom_BSplineCurve) -> list[gp_Pnt]:
    """Points spread evenly over the curve. Its end is the start of the next."""
    first, last = curve.FirstParameter(), curve.LastParameter()
    return [curve.Value(first + (last - first) * i / SPREAD) for i in range(SPREAD)]


def _parameters(sections: Sequence[Sequence[gp_Pnt]]) -> list[float]:
    """Where each section lies along the loft, from 0 to 1.

    The distances the points travel from one section to the next, as shares
    of each point's whole way, averaged over the points (The NURBS Book,
    equation 10.8). The book takes the control points. A round section has
    more of them the larger it is, and in other places, so a loft made
    larger would change its shape. Points on the sections do not (ACW-188).
    A point that never moves has no say.
    """
    totals = [0.0] * (len(sections) - 1)
    for track in zip(*sections, strict=True):
        steps = [a.Distance(b) for a, b in zip(track, track[1:], strict=False)]
        way = sum(steps)
        if way > TOLERANCE_MM:
            totals = [t + s / way for t, s in zip(totals, steps, strict=True)]
    whole = sum(totals)
    for gap, total in enumerate(totals):
        if total <= 1e-9 * whole:
            raise SamePlace(gap)
    at = [0.0]
    for t in totals:
        at.append(at[-1] + t / whole)
    at[-1] = 1.0
    return at


def _blend(rows: list[list[float]], track: Sequence[gp_Pnt]) -> list[gp_Pnt]:
    """The control points of the spline through one track of points."""
    return [gp_Pnt(sum(w * p.X() for w, p in zip(row, track, strict=True)),
                   sum(w * p.Y() for w, p in zip(row, track, strict=True)),
                   sum(w * p.Z() for w, p in zip(row, track, strict=True))) for row in rows]


def _doubles(values: Sequence[float]) -> Array1_double:
    out = Array1_double(1, len(values))
    for i, value in enumerate(values, 1):
        out.SetValue(i, value)
    return out


def _row(points: Sequence[gp_Pnt]) -> Array1_gp_Pnt:
    out = Array1_gp_Pnt(1, len(points))
    for i, point in enumerate(points, 1):
        out.SetValue(i, point)
    return out


def _net(lines: Sequence[Sequence[gp_Pnt]]) -> Array2_gp_Pnt:
    out = Array2_gp_Pnt(1, len(lines), 1, len(lines[0]))
    for i, line in enumerate(lines, 1):
        for j, point in enumerate(line, 1):
            out.SetValue(i, j, point)
    return out


def _ints(values: Sequence[int]) -> Array1_int:
    out = Array1_int(1, len(values))
    for i, value in enumerate(values, 1):
        out.SetValue(i, value)
    return out


def _straight(u: float, v: float, du: float, dv: float) -> Geom2d_Line:
    return Geom2d_Line(gp_Pnt2d(u, v), gp_Dir2d(du, dv))


def _corner(point: gp_Pnt) -> TopoDS_Vertex:
    vertex = TopoDS_Vertex()
    BRep_Builder().MakeVertex(vertex, point, TOLERANCE_MM)
    return vertex


def _edge(curve: Geom_BSplineCurve, a: TopoDS_Vertex, b: TopoDS_Vertex) -> TopoDS_Edge:
    build, edge = BRep_Builder(), TopoDS_Edge()
    build.MakeEdge(edge, curve, TOLERANCE_MM)
    build.Add(edge, a.Oriented(TopAbs_FORWARD))
    build.Add(edge, b.Oriented(TopAbs_REVERSED))
    build.Range(edge, curve.FirstParameter(), curve.LastParameter())
    return edge


def _side(surface: Geom_BSplineSurface, low: TopoDS_Edge, high: TopoDS_Edge,
          near: TopoDS_Edge, far: TopoDS_Edge) -> TopoDS_Face:
    """The whole of `surface` as a face. `low` and `high` run along the first
    and the last section, `near` and `far` along the loft from one to the
    other. On a surface closed on itself, `near` and `far` are one edge."""
    build, face = BRep_Builder(), TopoDS_Face()
    build.MakeFace(face, surface, TOLERANCE_MM)
    first, last = (surface.UKnot(i) for i in (1, surface.NbUKnots()))
    build.UpdateEdge(low, _straight(0, 0, 1, 0), face, TOLERANCE_MM)
    build.UpdateEdge(high, _straight(0, 1, 1, 0), face, TOLERANCE_MM)
    if near.IsSame(far):
        build.UpdateEdge(near, _straight(last, 0, 0, 1), _straight(first, 0, 0, 1), face,
                         TOLERANCE_MM)
    else:
        build.UpdateEdge(near, _straight(first, 0, 0, 1), face, TOLERANCE_MM)
        build.UpdateEdge(far, _straight(last, 0, 0, 1), face, TOLERANCE_MM)
    wire = TopoDS_Wire()
    build.MakeWire(wire)
    for edge, sense in ((low, TopAbs_FORWARD), (far, TopAbs_FORWARD),
                        (high, TopAbs_REVERSED), (near, TopAbs_REVERSED)):
        build.Add(wire, edge.Oriented(sense))
    wire.Closed(True)
    build.Add(face, wire)
    return face


def _cap(plane: gp_Pln, ring: Sequence[TopoDS_Edge], sense: TopAbs_Orientation) -> TopoDS_Face:
    """The flat face inside `ring`, turned so that it uses the edges in
    `sense`: the other way than their side faces do."""
    wire = BRepBuilderAPI_MakeWire()
    for edge in ring:
        wire.Add(edge)
    if not wire.IsDone():
        raise LoftError("an end could not be closed")
    made = BRepBuilderAPI_MakeFace(plane, wire.Wire(), True)
    if not made.IsDone():
        raise LoftError("an end could not be closed")
    face = made.Face()
    used = next(e for e in subshapes(face, TopAbs_EDGE) if e.IsSame(ring[0]))
    return face if used.Orientation() == sense else TopoDS.Face(face.Reversed())


def _solid(faces: Sequence[TopoDS_Face]) -> TopoDS_Solid:
    build = BRep_Builder()
    shell, solid = TopoDS_Shell(), TopoDS_Solid()
    build.MakeShell(shell)
    for face in faces:
        build.Add(shell, face)
    shell.Closed(True)
    build.MakeSolid(solid)
    build.Add(solid, shell)
    return solid


def _volume(solid: TopoDS_Solid) -> float:
    """The volume the faces enclose, negative when they face inward."""
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(solid, props)
    return float(props.Mass())


def _strips(matched: list[list[TopoDS_Edge]]) -> list[list[Geom_BSplineCurve]]:
    """The curves of the sections, one strip for each side face: strip k
    holds edge k of every section, in one common form."""
    strips = [_common([_curve(edge) for edge in track]) for track in zip(*matched, strict=True)]
    # Curves that meet in a corner end in the same point to the last digit,
    # so the faces on either side of a corner share its edge.
    for k, strip in enumerate(strips):
        for before, curve in zip(strips[k - 1], strip, strict=True):
            curve.SetPole(1, before.Pole(before.NbPoles()))
    return strips


def smooth_loft(wires: Sequence[TopoDS_Wire], start: gp_Pln, end: gp_Pln,
                asked: Sequence[TopoDS_Edge]) -> Loft:
    """The smooth loft through closed wires, with a flat cap at each end.

    `start` and `end` are the planes of the first and the last wire, and
    `asked` the edges of the first wire whose side faces the caller names.
    """
    # The kernel gives every wire the same number of edges and matching starts.
    sequence = Sequence_TopoDS_Shape()
    for wire in wires:
        sequence.Append(wire)
    compatible = BRepFill_CompatibleWires(sequence)
    compatible.Perform(True)
    if not compatible.IsDone():
        raise LoftError("the sections could not be matched to each other")
    matched = [_edges(TopoDS.Wire(shape)) for shape in compatible.Shape()]
    count = len(matched[0])
    if any(len(edges) != count for edges in matched):
        raise LoftError("the sections could not be matched to each other")
    # It can turn some of the wires round, which would twist the loft through
    # itself. Those are turned back, each from the same start.
    senses = _senses(matched)
    matched = [edges if sense == senses[0]
               else [TopoDS.Edge(edge.Reversed()) for edge in reversed(edges)]
               for edges, sense in zip(matched, senses, strict=True)]

    strips = _strips(matched)
    at = _parameters([[p for strip in strips for p in _spread(strip[i])]
                      for i in range(len(wires))])
    rows = spline_rows(at)
    knots, mults = _doubles(at), _ints([4] + [1] * (len(at) - 2) + [4])

    # `nets[k][i]` holds the control points along the loft that start at
    # control point i of strip k's section curve.
    nets = [[_blend(rows, track) for track in zip(*map(_points, strip), strict=True)]
            for strip in strips]
    low = [_corner(net[0][0]) for net in nets]
    high = [_corner(net[0][-1]) for net in nets]
    rails = [_edge(Geom_BSplineCurve(_row(net[0]), knots, mults, 3), a, b)
             for net, a, b in zip(nets, low, high, strict=True)]
    firsts = [_edge(strip[0], low[k], low[(k + 1) % count]) for k, strip in enumerate(strips)]
    lasts = [_edge(strip[-1], high[k], high[(k + 1) % count]) for k, strip in enumerate(strips)]
    faces, surfaces = [], []
    for k, (strip, net) in enumerate(zip(strips, nets, strict=True)):
        section = strip[0]
        across = range(1, section.NbKnots() + 1)
        surface = Geom_BSplineSurface(
            _net(net), _doubles([section.Knot(i) for i in across]), knots,
            _ints([section.Multiplicity(i) for i in across]), mults, section.Degree(), 3)
        surfaces.append(surface)
        faces.append(_side(surface, firsts[k], lasts[k], rails[k], rails[(k + 1) % count]))

    caps = [_cap(start, firsts, TopAbs_REVERSED), _cap(end, lasts, TopAbs_FORWARD)]
    solid = _solid([*faces, *caps])
    if _volume(solid) < 0:
        # Inside out, as when the loft runs against the first section's
        # normal. Each face is turned, not the shell: the kernel's fillet
        # makes invalid shapes from a solid with a reversed shell.
        faces = [TopoDS.Face(face.Reversed()) for face in faces]
        caps = [TopoDS.Face(face.Reversed()) for face in caps]
        solid = _solid([*faces, *caps])

    sides = []
    for edge in asked:
        # An edge the kernel split has its pieces; one it kept is itself.
        pieces = list(compatible.GeneratedShapes(edge)) or [edge]
        sides.append([face for face, one in zip(faces, matched[0], strict=True)
                      if any(piece.IsSame(one) for piece in pieces)])
    return Loft(solid, caps[0], caps[1], sides, worst_swing(surfaces, at))
