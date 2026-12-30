"""The solid of a loft through closed sections (F-101).

One with straight sides from each section to the next is the kernel's. The
surface of a smooth one, through three or more sections, is made here.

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

import traceback
from collections.abc import Sequence
from dataclasses import dataclass, field

import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeWire
from OCP.BRepGProp import BRepGProp
from OCP.BRepOffsetAPI import BRepOffsetAPI_ThruSections
from OCP.Geom import (
    Geom_BSplineCurve,
    Geom_BSplineSurface,
    Geom_Conic,
    Geom_TrimmedCurve,
)
from OCP.GeomAbs import GeomAbs_C1
from OCP.GeomConvert import GeomConvert, GeomConvert_ApproxCurve
from OCP.GeomFill import GeomFill_Profiler
from OCP.gp import gp_Pln, gp_Pnt
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_FORWARD, TopAbs_REVERSED
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape, TopoDS_Solid, TopoDS_Wire

from acw_geometry import stitch
from acw_geometry.crossing import Floats, Net, crossing
from acw_geometry.guided import Followed, Guide, follow
from acw_geometry.match import (
    Matched,
    edges_round,
    matches,
    outline,
    points_on,
    side_by_side,
)
from acw_geometry.stitch import TOLERANCE_MM
from acw_geometry.swing import Swing, worst_swing

# How many points on each curve of a section say how far apart two sections lie.
SPREAD = 16


class LoftError(Exception):
    """The loft could not be made."""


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


class RunsThroughItself(LoftError):
    """The sides from section `first` to the next run through those from section
    `second` to the next, counted from 0: the same two sections where one
    stretch crosses itself. `straight` says that straight sides would not."""

    def __init__(self, first: int, second: int, straight: bool) -> None:
        super().__init__("the loft runs through itself")
        self.first, self.second, self.straight = first, second, straight


@dataclass
class Loft:
    """The solid, its two caps, the faces each edge of the first section
    made, in the order the edges were asked for, and where a smooth surface
    swings out most between two sections, or None for a loft with straight
    sides and where that could not be measured. `followed` says for each guide
    how near the loft stays to it."""

    solid: TopoDS_Shape
    start: TopoDS_Face
    end: TopoDS_Face
    sides: list[list[TopoDS_Face]]
    swing: Swing | None
    followed: list[Followed] = field(default_factory=list)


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


def _in_order(wires: Sequence[TopoDS_Wire]) -> None:
    """Refuse sections that run back past each other.

    The loft passes through each section, from the side of the section before
    it to the side of the one after. Where both lie on one side, it would run
    back through itself. A neighbour in the section's own plane does not tell,
    so the next one along the loft that lies off it does.
    """
    outlines = [outline(edges_round(wire)) for wire in wires]
    for i, (middle, area) in enumerate(outlines):
        sides = [(other - middle).Dot(area) / area.Magnitude() for other, _ in outlines]
        off = [j for j, side in enumerate(sides) if abs(side) > TOLERANCE_MM]
        before = max((j for j in off if j < i), default=None)
        after = min((j for j in off if j > i), default=None)
        if before is not None and after is not None and sides[before] * sides[after] > 0:
            raise DoublesBack(before, i, after)


def _common(curves: list[Geom_BSplineCurve]) -> list[Geom_BSplineCurve]:
    """The curves raised to one degree and one row of knots."""
    profiler = GeomFill_Profiler()
    for curve in curves:
        profiler.AddCurve(curve)
    profiler.Perform(1e-9)
    return [profiler.Curve(i) for i in range(1, len(curves) + 1)]


def _points(curve: Geom_BSplineCurve) -> list[gp_Pnt]:
    return [curve.Pole(i) for i in range(1, curve.NbPoles() + 1)]


def _spread(curve: Geom_BSplineCurve, count: int) -> list[gp_Pnt]:
    """Points spread evenly over the curve. Its end is the start of the next."""
    first, last = curve.FirstParameter(), curve.LastParameter()
    return [curve.Value(first + (last - first) * i / count) for i in range(count)]


def _parameters(sections: Sequence[Sequence[gp_Pnt]]) -> list[float]:
    """Where each section lies along the loft, from 0 to 1.

    The distances the points travel from one section to the next, as shares
    of each point's whole way, averaged over the points (The NURBS Book,
    equation 10.8). The book takes the control points. A round section has
    more of them the larger it is, and in other places, so a loft made
    larger would change its shape. Points on the sections do not (ACW-188).
    A point that never moves has no say.
    """
    return _shares([[a.Distance(b) for a, b in zip(near, far, strict=True)]
                    for near, far in zip(sections, sections[1:], strict=False)])


def _shares(steps: Sequence[Sequence[float]] | Floats) -> list[float]:
    """`_parameters`, from how far each point travels over each gap."""
    totals = [0.0] * len(steps)
    for track in zip(*steps, strict=True):
        way = sum(track)
        if way > TOLERANCE_MM:
            totals = [t + s / way for t, s in zip(totals, track, strict=True)]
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


def _swing(surfaces: Sequence[Geom_BSplineSurface], at: Sequence[float]) -> Swing | None:
    """Where the loft swings out most. The measure only warns, so one that
    fails stops no loft (AD-17): it says why in the log."""
    try:
        return worst_swing(surfaces, at)
    except MemoryError:
        raise
    except Exception as err:  # noqa: BLE001 - a measure never stops a loft
        traceback.print_exception(err)
        return None


@dataclass(frozen=True)
class Guides:
    """The lines a loft along the base axis `axis` follows."""

    axis: int
    lines: Sequence[Guide]


def _through(sections: Floats, count: int) -> Floats:
    """The spline that `smooth_loft` lays through sections with the places
    `sections` spread over them, as `spline_weights` gives it."""
    at = _shares(np.linalg.norm(np.diff(sections, axis=0), axis=2))
    return spline_weights(at, spline_rows(at), count)


def _straight_net(matched: Matched) -> Net:
    """The net over the straight sides between matched sections."""
    def net(points: int, rings: int) -> Floats:
        sections = np.array([points_on(ring, points) for ring in matched.rings])
        near, far = sections[:-1, None], sections[1:, None]
        shares = np.arange(rings)[None, :, None, None] / rings
        between = (near + (far - near) * shares).reshape(-1, *sections.shape[1:])
        return np.concatenate([between, sections[-1:]])
    return net


def _smooth_net(strips: Sequence[Sequence[Geom_BSplineCurve]], at: Sequence[float],
                rows: Sequence[Sequence[float]]) -> Net:
    """The net over the smooth surface through `strips`. A line along the loft
    is the spline through its points on the sections, as the control points
    are, so no surface has to be asked."""
    def net(points: int, rings: int) -> Floats:
        sections = np.array([[(p.X(), p.Y(), p.Z()) for strip in strips
                              for p in _spread(strip[i], points)] for i in range(len(at))])
        return np.tensordot(spline_weights(at, rows, rings), sections, axes=1)
    return net


def spline_weights(at: Sequence[float], rows: Sequence[Sequence[float]], count: int) -> Floats:
    """The spline of `spline_rows`, `rows`, as weights of the values: one row for
    each of `count` places in every gap, from its start on, and one for the end
    (de Boor's algorithm)."""
    knots = [at[0]] * 3 + list(at) + [at[-1]] * 3
    out = []
    for gap, (near, far) in enumerate(zip(at, at[1:], strict=False)):
        last = gap == len(at) - 2
        t = near + (far - near) * np.arange(count + last)[:, None] / count
        points = [np.array(row) for row in rows[gap:gap + 4]]
        for step in (1, 2, 3):
            for j in range(3, step - 1, -1):
                low, high = knots[gap + j], knots[gap + j + 4 - step]
                share = (t - low) / (high - low)
                points[j] = (1 - share) * points[j - 1] + share * points[j]
        out.append(points[3])
    return np.concatenate(out)


def straight_loft(wires: Sequence[TopoDS_Wire], asked: Sequence[TopoDS_Edge]) -> Loft:
    """The kernel's loft through closed wires, with straight sides from each
    one to the next and a flat cap at each end. `asked` as in `smooth_loft`."""
    if (beside := side_by_side(wires)) is not None:
        raise RunsThroughItself(beside, beside, straight=False)
    for matched in matches(wires):
        crossed = crossing(_straight_net(matched), len(matched.sources))
        if crossed is None:
            break
    else:
        raise RunsThroughItself(*crossed, straight=False)
    builder = BRepOffsetAPI_ThruSections(True, True)
    # The kernel would match the wires again.
    builder.CheckCompatibility(False)
    for ring in matched.rings:
        wire = BRepBuilderAPI_MakeWire()
        for edge in ring:
            wire.Add(edge)
        builder.AddWire(wire.Wire())
    builder.Build()
    if not builder.IsDone():
        raise LoftError("the kernel could not join the profiles with straight sides")
    # Every ring but the last has a row of faces, one from each of its edges.
    rows = [[TopoDS.Face(builder.GeneratedFace(edge)) for edge in ring]
            for ring in matched.rings[:-1]]
    return Loft(builder.Shape(), TopoDS.Face(builder.FirstShape()),
                TopoDS.Face(builder.LastShape()), _sides(matched, rows, asked), None)


def _sides(matched: Matched, rows: Sequence[Sequence[TopoDS_Face]],
           asked: Sequence[TopoDS_Edge]) -> list[list[TopoDS_Face]]:
    """The side faces that each asked edge of the first wire made, from the
    rows of faces round the loft."""
    return [[face for row in rows
             for face, source in zip(row, matched.sources, strict=True) if source.IsSame(edge)]
            for edge in asked]


def smooth_loft(wires: Sequence[TopoDS_Wire], start: gp_Pln, end: gp_Pln,
                asked: Sequence[TopoDS_Edge], guides: Guides | None = None) -> Loft:
    """The smooth loft through closed wires, with a flat cap at each end.

    `start` and `end` are the planes of the first and the last wire, and
    `asked` the edges of the first wire whose side faces the caller names. With
    `guides` it reaches as far as they say (`acw_geometry.guided`).
    """
    _in_order(wires)
    # Whether straight sides work instead, on any of the matches.
    straight = False
    for matched in matches(wires):
        count = len(matched.sources)
        strips = _strips(matched.rings)
        # The profile each section stands at or follows.
        profiles = list(range(len(wires)))
        followed: list[Followed] = []
        if guides is not None:
            guided = follow(strips, guides.axis, guides.lines, _through)
            strips, profiles, followed = guided.strips, guided.profiles, guided.followed
        at = _parameters([[p for strip in strips for p in _spread(strip[i], SPREAD)]
                          for i in range(len(strips[0]))])
        rows = spline_rows(at)
        crossed = crossing(_smooth_net(strips, at, rows), count)
        if crossed is None:
            break
        crossed = profiles[crossed[0]], profiles[crossed[1]]
        # Straight sides follow no guide.
        straight = straight or (guides is None
                                and crossing(_straight_net(matched), count) is None)
    else:
        raise RunsThroughItself(*crossed, straight=straight and side_by_side(wires) is None)
    knots, mults = stitch.doubles(at), stitch.ints([4] + [1] * (len(at) - 2) + [4])

    # `nets[k][i]` holds the control points along the loft that start at
    # control point i of strip k's section curve.
    nets = [[_blend(rows, track) for track in zip(*map(_points, strip), strict=True)]
            for strip in strips]
    low = [stitch.corner(net[0][0]) for net in nets]
    high = [stitch.corner(net[0][-1]) for net in nets]
    rails = [stitch.edge(Geom_BSplineCurve(stitch.row(net[0]), knots, mults, 3), a, b)
             for net, a, b in zip(nets, low, high, strict=True)]
    firsts, lasts = ([stitch.edge(strip[i], ring[k], ring[(k + 1) % count])
                      for k, strip in enumerate(strips)] for i, ring in ((0, low), (-1, high)))
    faces, surfaces = [], []
    for k, (strip, net) in enumerate(zip(strips, nets, strict=True)):
        section = strip[0]
        across = range(1, section.NbKnots() + 1)
        surface = Geom_BSplineSurface(
            stitch.net(net), stitch.doubles([section.Knot(i) for i in across]), knots,
            stitch.ints([section.Multiplicity(i) for i in across]), mults, section.Degree(), 3)
        surfaces.append(surface)
        faces.append(stitch.side(surface, firsts[k], lasts[k], rails[k], rails[(k + 1) % count]))

    try:
        caps = [stitch.cap(start, firsts, TopAbs_REVERSED), stitch.cap(end, lasts, TopAbs_FORWARD)]
    except stitch.NotClosed as err:
        raise LoftError(str(err)) from err
    solid = stitch.solid([*faces, *caps])
    if _volume(solid) < 0:
        # Inside out, as when the loft runs against the first section's
        # normal. Each face is turned, not the shell: the kernel's fillet
        # makes invalid shapes from a solid with a reversed shell.
        faces = [TopoDS.Face(face.Reversed()) for face in faces]
        caps = [TopoDS.Face(face.Reversed()) for face in caps]
        solid = stitch.solid([*faces, *caps])

    # What lies between the profiles of a guided loft is what its guides draw.
    swing = _swing(surfaces, at) if guides is None else None
    return Loft(solid, caps[0], caps[1], _sides(matched, [faces], asked), swing, followed)
