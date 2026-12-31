"""Which point of a loft's profile goes to which point of the next one (F-101).

A loft needs profiles with the same number of curves, each beside its partner
in the next profile. The kernel cuts them that way
(`BRepFill_CompatibleWires`), and between profiles with corners it mostly does
so well. On a round one and on a flat one it does not, for two reasons
(ACW-226, ACW-229):

- It takes a cut within a tenth of an edge of a corner for the corner itself,
  and the seam of a circle for a corner. So a corner of a rectangle whose place
  on the circle lies near the seam goes to the seam, and the loft leans to that
  side. Elsewhere the seam makes a side of its own. The corners of a flat
  rectangle lie close together as seen from its middle, so two of them end up
  at one point of a round profile, and it gives up.
- It tells which way round an edge runs from two points near its ends, by the
  way they lie from the middle. On a flat profile that way hardly tells, so
  it gives up, or turns the profile round and the loft twists through itself.

So its match counts only when it is whole and every profile runs the same way
round. The profiles are matched here too, by the length of their outlines: a
point goes to the one at the same share of the way round. That holds for any
profile, however flat, and for one that is not convex, where lines from the
middle would cross the outline more than once. A corner goes to the corner that
is clearly beside it, else a new cut meets it. The seam of a circle is no
corner, so nothing is cut there.

Where one of the profiles is such a closed curve, this match goes first: the
loft is as even as its profiles are, with one side for each corner. Between
profiles that all have corners the kernel's goes first, since it takes each
corner to a corner however far they lie apart, as from a rectangle that lies to
one that stands. The other match is there where the first does not count, or
where the loft would run through itself on it (ACW-228).
"""

from __future__ import annotations

import math
from collections.abc import Iterator, Sequence
from dataclasses import dataclass

import numpy as np
from numpy.typing import NDArray
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepFill import BRepFill_CompatibleWires
from OCP.BRepTools import BRepTools_WireExplorer
from OCP.collections import Sequence_TopoDS_Shape
from OCP.GCPnts import GCPnts_AbscissaPoint
from OCP.Geom import Geom_BSplineCurve, Geom_Curve, Geom_TrimmedCurve
from OCP.GeomConvert import GeomConvert
from OCP.gp import gp_Pnt, gp_Quaternion, gp_Vec
from OCP.TopAbs import TopAbs_FORWARD, TopAbs_OUT, TopAbs_REVERSED
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Vertex, TopoDS_Wire

from acw_geometry.naming import listed
from acw_geometry.stitch import TOLERANCE_MM, corner

Floats = NDArray[np.float64]

# Points on each edge that say how a profile lies about its middle.
AROUND_EDGE = 16
# How far apart, in turns, two corners may lie and still be one: 10 degrees.
BESIDE = 1 / 36
# How far each corner may move, in turns, where two profiles have as many
# corners as each other and are joined corner to corner: 45 degrees.
TWIST = 1 / 8
# Points on each edge that say how a profile lies to a plane.
ALONG_EDGE = 8
# A cut nearer to an end of an edge than this share of it is at that end.
AT_END = 1e-9


@dataclass
class Matched:
    """The profiles cut into the same number of edges, one ring for each, all
    the same way round: edge k of every ring belongs to one side of the loft.
    `sources[k]` is the edge of the first wire that edge k was cut from."""

    rings: list[list[TopoDS_Edge]]
    sources: list[TopoDS_Edge]


def matches(wires: Sequence[TopoDS_Wire]) -> Iterator[Matched]:
    """The ways to match closed flat wires that a loft runs through in this
    order, the one to take first."""
    seam = any(_endless(edges_round(wire)) for wire in wires)
    if seam:
        yield _by_length(wires)
    if (kernels := _by_kernel(wires)) is not None:
        yield kernels
    if not seam:
        yield _by_length(wires)


def edges_round(wire: TopoDS_Wire) -> list[TopoDS_Edge]:
    """The edges of a wire in their order, each turned the way it is run."""
    out = []
    walk = BRepTools_WireExplorer(wire)
    while walk.More():
        out.append(TopoDS.Edge(walk.Current()))
        walk.Next()
    return out


def _endless(edges: Sequence[TopoDS_Edge]) -> bool:
    """Whether a profile is one closed curve that can start anywhere, such as
    a circle: its seam is no corner."""
    return len(edges) == 1 and BRep_Tool.Curve_s(edges[0], 0.0, 0.0).IsPeriodic()


def outline(edges: Sequence[TopoDS_Edge]) -> tuple[gp_Vec, gp_Vec]:
    """The middle of a flat ring of edges, and its area as a vector along the
    normal that the ring runs round counterclockwise. Both are taken from a
    polygon, close enough to tell the two sides of a profile apart."""
    points = []
    for edge in edges:
        curve = BRepAdaptor_Curve(edge)
        first, last = _ends(edge, curve)
        points += [gp_Vec(curve.Value(first + (last - first) * i / 16).XYZ()) for i in range(16)]
    base = points[0]
    spokes = [p - base for p in points[1:]]
    halves = [(a.Crossed(b) * 0.5, (a + b) / 3) for a, b in zip(spokes, spokes[1:], strict=False)]
    area = sum((half for half, _ in halves), gp_Vec())
    middle = sum((m * half.Dot(area) for half, m in halves), gp_Vec()) / area.SquareMagnitude()
    return base + middle, area


def _ends(edge: TopoDS_Edge, curve: BRepAdaptor_Curve) -> tuple[float, float]:
    """The parameters where the edge starts and ends, the way it is run."""
    first, last = curve.FirstParameter(), curve.LastParameter()
    return (last, first) if edge.Orientation() == TopAbs_REVERSED else (first, last)


# ---- The kernel's match ---------------------------------------------------


def _by_kernel(wires: Sequence[TopoDS_Wire]) -> Matched | None:
    """The kernel's match, or None where it has none that can be used."""
    sequence = Sequence_TopoDS_Shape()
    for wire in wires:
        sequence.Append(wire)
    compatible = BRepFill_CompatibleWires(sequence)
    try:
        compatible.Perform(True)
    except MemoryError:
        raise
    except Exception:  # noqa: BLE001 - some profiles make it look up what it never stored
        return None
    if not compatible.IsDone():
        return None
    rings = [edges_round(TopoDS.Wire(shape)) for shape in compatible.Shape()]
    if len({len(ring) for ring in rings}) != 1 or -1 in _senses(rings):
        return None
    sources = []
    for one in rings[0]:
        # An edge the kernel split has its pieces; one it kept is itself.
        source = next((edge for edge in edges_round(wires[0])
                       if any(piece.IsSame(one)
                              for piece in listed(compatible.GeneratedShapes(edge)) or [edge])), None)
        if source is None:
            return None
        sources.append(source)
    return Matched(rings, sources)


def _senses(rings: Sequence[Sequence[TopoDS_Edge]]) -> list[int]:
    """Whether each ring runs the same way round as the one before it, seen
    along the loft: 1, or -1 when it runs the other way.

    The loft leaves a profile through one side of its plane and comes to the
    next one through a side of that plane. Two profiles in one plane, or one
    that the loft runs along, are compared by the way they face.
    """
    senses = [1]
    facing = [(middle, area.Normalized()) for middle, area in map(outline, rings)]
    for (here, one), (there, other) in zip(facing, facing[1:], strict=False):
        leaves, arrives = (there - here).Dot(one), (there - here).Dot(other)
        tells = min(abs(leaves), abs(arrives)) > TOLERANCE_MM
        same = leaves * arrives if tells else one.Dot(other)
        senses.append(-1 if same < -TOLERANCE_MM else 1)
    return senses


# ---- The match by length --------------------------------------------------


@dataclass
class _Ring:
    """A profile as places round it, in turns from 0 to 1, where one place
    lies the same way from the middle on every profile, or nearly so.

    `ends[k]` is the share of the outline's length up to edge k, and `start`
    the place where the outline starts. A place is the start and a share."""

    edges: list[TopoDS_Edge]
    ends: list[float]
    start: float

    @property
    def corners(self) -> list[float]:
        return [] if _endless(self.edges) else [(self.start + end) % 1 for end in self.ends[:-1]]


def _by_length(wires: Sequence[TopoDS_Wire]) -> Matched:
    rings = _rings([edges_round(wire) for wire in wires])
    corners = [ring.corners for ring in rings]
    if not any(corners):
        # Closed curves alone still need a place to start.
        corners[0] = [rings[0].start]
    pieces = [_cut(ring, places) for ring, places in zip(rings, _places(corners), strict=True)]
    return Matched([[piece for piece, _ in ring] for ring in pieces],
                   [source for _, source in pieces[0]])


def _rings(rings: list[list[TopoDS_Edge]]) -> list[_Ring]:
    """The profiles, all run the same way round as the first."""
    out = []
    right = facing = gp_Vec()
    sense = 1
    for edges, change in zip(rings, _senses(rings), strict=True):
        sense *= change
        if sense < 0:
            edges = [TopoDS.Edge(edge.Reversed()) for edge in reversed(edges)]
        middle, area = outline(edges)
        before, facing = facing, area.Normalized()
        if out:
            # The next profile is turned onto this one the shortest way.
            right = gp_Quaternion(before, facing).Multiply(right)
        else:
            right = gp_Vec(1, 0, 0) if abs(facing.X()) < 0.9 else gp_Vec(0, 1, 0)
            right = (right - facing * right.Dot(facing)).Normalized()
        out.append(_ring(edges, middle, right, facing.Crossed(right)))
    return out


def _ring(edges: list[TopoDS_Edge], middle: gp_Vec, right: gp_Vec, up: gp_Vec) -> _Ring:
    """Lay the places round a profile: where its points lie from the middle,
    less their share of the way round, on average. That is the angle by which
    the profile is turned."""
    lengths = [GCPnts_AbscissaPoint.Length_s(BRepAdaptor_Curve(edge)) for edge in edges]
    ends = [0.0]
    for length in lengths:
        ends.append(ends[-1] + length / sum(lengths))
    ends[-1] = 1.0
    x = y = 0.0
    for edge, near, far in zip(edges, ends, ends[1:], strict=False):
        curve = BRepAdaptor_Curve(edge)
        for i in range(AROUND_EDGE):
            share = (i + 0.5) / AROUND_EDGE
            point = gp_Vec(curve.Value(_parameter(edge, share)).XYZ()) - middle
            turn = (math.atan2(point.Dot(up), point.Dot(right))
                    - 2 * math.pi * (near + share * (far - near)))
            x += (far - near) * math.cos(turn)
            y += (far - near) * math.sin(turn)
    return _Ring(edges, ends, math.atan2(y, x) / (2 * math.pi))


def _parameter(edge: TopoDS_Edge, share: float) -> float:
    """The parameter at a share of the edge's length, the way it is run."""
    curve = BRepAdaptor_Curve(edge)
    first, last = _ends(edge, curve)
    way = GCPnts_AbscissaPoint.Length_s(curve) * share
    return GCPnts_AbscissaPoint(curve, way if last > first else -way, first).Parameter()


def _apart(a: float, b: float) -> float:
    """The way from place a to place b, the shorter way round."""
    return (b - a + 0.5) % 1 - 0.5


def _carried(place: float, here: Sequence[float], there: Sequence[float]) -> float:
    """Where a place on one profile lies on another, when the places `here`,
    in their order round it, lie at the places `there`. Between two of them it
    keeps its share of the way."""
    if not here:
        return place
    k = min(range(len(here)), key=lambda i: (place - here[i]) % 1)
    after = (k + 1) % len(here)
    # One place alone has the whole way round between it and itself.
    way, onto = (((row[after] - row[k]) % 1) or 1.0 for row in (here, there))
    return (there[k] + (place - here[k]) % 1 / way * onto) % 1


def _beside(place: float, others: Sequence[float]) -> int | None:
    """The one of `others` that is clearly the nearest to a place, or None:
    it lies near, and the second nearest at least twice as far away. A corner
    in the middle between two others belongs to neither."""
    near = sorted((abs(_apart(place, other)), i) for i, other in enumerate(others))
    if not near or near[0][0] > BESIDE or (len(near) > 1 and near[0][0] > near[1][0] / 2):
        return None
    return near[0][1]


def _in_turn(cuts: Sequence[float], last: Sequence[int],
             corners: Sequence[float]) -> dict[int, int]:
    """Which cut meets which corner of the next profile when each corner of
    the last one, `last` among the cuts, goes to one of the next, in their
    order and turned as little as can be. So a blade that twists along the
    loft keeps its edges. Empty when they are not as many, or turn too far."""
    count = len(corners)
    if not count or len(last) != count:
        return {}
    order = sorted(last, key=lambda cut: cuts[cut])
    turns = [[_apart(cuts[cut], corners[(k + shift) % count]) for k, cut in enumerate(order)]
             for shift in range(count)]
    shift = min(range(count), key=lambda s: round(sum(t * t for t in turns[s]), 9))
    if max(map(abs, turns[shift])) > TWIST + 1e-9:
        return {}
    return {cut: (k + shift) % count for k, cut in enumerate(order)}


def _side_by_side(cuts: Sequence[float], corners: Sequence[float]) -> dict[int, int]:
    """Which cut meets which corner because each is clearly beside the other."""
    out = {}
    for i, place in enumerate(corners):
        cut = _beside(place, cuts)
        if cut is not None and _beside(cuts[cut], corners) == i:
            out[cut] = i
    return out


def _moved(cuts: Sequence[float], joined: dict[int, int], corners: Sequence[float]) -> list[float]:
    """The places of the cuts on the next profile: the corner a cut meets,
    and between those the same share of the way."""
    met = sorted(joined, key=lambda cut: cuts[cut])
    here, there = [cuts[cut] for cut in met], [corners[joined[cut]] for cut in met]
    return [corners[joined[cut]] if cut in joined else _carried(place, here, there)
            for cut, place in enumerate(cuts)]


def _places(corners: Sequence[Sequence[float]]) -> list[list[float]]:
    """The places of the cuts on every profile, from the places of each
    profile's corners in their order round it. Cut k of one profile meets cut
    k of the next, the cuts are in one order round all of them, and every
    corner is a cut."""
    rows: list[list[float]] = []
    last: list[int] = []
    for own in corners:
        row = rows[-1] if rows else []
        joined = _in_turn(row, last, own)
        row = _moved(row, joined, own)
        # Each corner that meets a cut moves the cuts between them, which can
        # bring others beside a corner.
        while len(more := _side_by_side(row, own)) > len(joined):
            joined, row = more, _moved(row, more, own)
        # A corner that meets no cut is a new one, on the profiles before too.
        new = [k for k in range(len(own)) if k not in joined.values()]
        order = sorted(range(len(row)), key=lambda cut: row[cut])
        now = [row[cut] for cut in order]
        for earlier in rows:
            then = [earlier[cut] for cut in order]
            earlier += [_carried(own[k], now, then) for k in new]
        if own:
            last = [*joined, *range(len(row), len(row) + len(new))]
        rows.append(row + [own[k] for k in new])
    order = sorted(range(len(rows[0])), key=lambda cut: rows[0][cut])
    return [[row[cut] for cut in order] for row in rows]


def _cut(ring: _Ring, places: Sequence[float]) -> list[tuple[TopoDS_Edge, TopoDS_Edge]]:
    """The ring cut at places in their order round it, from the first one on:
    each piece with the edge it comes from."""
    edges = ring.edges
    shares = [(place - ring.start) % 1 for place in places]
    if _endless(edges):
        # Its one curve starts at the first cut.
        edges = [_started(edges[0], shares[0])]
        shares = [(share - shares[0]) % 1 for share in shares]
    # Rounding can put the first corner a last digit before the start.
    shares = [0.0 if share > 1 - AT_END else share for share in shares]
    out = []
    for edge, source, near, far in zip(edges, ring.edges, ring.ends, ring.ends[1:], strict=False):
        within = sorted((share - near) / (far - near) for share in shares)
        # A cut at an end of the edge is the corner there.
        inside = [share for share in within if AT_END < share < 1 - AT_END]
        out += [(piece, source) for piece in _pieces(edge, inside)]
    # The pieces start where the ring does, and the cuts somewhere on it.
    first = min(range(len(shares)), key=lambda k: shares[k])
    return out[len(out) - first:] + out[:len(out) - first]


def _started(edge: TopoDS_Edge, share: float) -> TopoDS_Edge:
    """A closed edge that starts at a share of its length."""
    if not AT_END < share < 1 - AT_END:
        # Rounding can put a start a last digit before itself.
        return edge
    curve = BRepAdaptor_Curve(edge)
    first, last = _ends(edge, curve)
    at = _parameter(edge, share)
    vertex = corner(curve.Value(at))
    spline = BRep_Tool.Curve_s(edge, 0.0, 0.0)
    if isinstance(spline, Geom_BSplineCurve):
        # Past its own seam a spline makes a face the kernel measures wrong,
        # so it becomes a spline from the new start on.
        low = min(at, at + last - first)
        spline = GeomConvert.CurveToBSplineCurve_s(
            Geom_TrimmedCurve(spline, low, low + abs(last - first)))
        low, high = spline.FirstParameter(), spline.LastParameter()
        start, end = (low, high) if last > first else (high, low)
    else:
        start, end = at, at + last - first
    return _along(edge, spline, (start, vertex), (end, vertex))


def _pieces(edge: TopoDS_Edge, shares: Sequence[float]) -> list[TopoDS_Edge]:
    """The edge cut at shares of its length, in the order it is run."""
    if not shares:
        return [edge]
    curve = BRepAdaptor_Curve(edge)
    first, last = _ends(edge, curve)
    cuts = [(first, TopExp.FirstVertex_s(edge, True))]
    for share in shares:
        at = _parameter(edge, share)
        cuts.append((at, corner(curve.Value(at))))
    cuts.append((last, TopExp.LastVertex_s(edge, True)))
    return [_piece(edge, a, b) for a, b in zip(cuts, cuts[1:], strict=False)]


def _piece(edge: TopoDS_Edge, start: tuple[float, TopoDS_Vertex],
           end: tuple[float, TopoDS_Vertex]) -> TopoDS_Edge:
    """The piece of the edge's curve from one parameter to another, each with
    its corner. It runs the way the edge does."""
    return _along(edge, BRep_Tool.Curve_s(edge, 0.0, 0.0), start, end)


def _along(edge: TopoDS_Edge, curve: Geom_Curve, start: tuple[float, TopoDS_Vertex],
           end: tuple[float, TopoDS_Vertex]) -> TopoDS_Edge:
    """`_piece`, on another curve than the edge's own."""
    low, high = (start, end) if start[0] < end[0] else (end, start)
    build, piece = BRep_Builder(), TopoDS_Edge()
    build.MakeEdge(piece, curve, TOLERANCE_MM)
    build.Add(piece, low[1].Oriented(TopAbs_FORWARD))
    build.Add(piece, high[1].Oriented(TopAbs_REVERSED))
    build.Range(piece, low[0], high[0])
    return TopoDS.Edge(piece.Oriented(edge.Orientation()))


# ---- Points on the profiles -------------------------------------------------


def points_on(ring: Sequence[TopoDS_Edge], count: int) -> Floats:
    """`count` points on each edge of a ring, from its start on. The end of an
    edge is the start of the next."""
    out = []
    for edge in ring:
        curve = BRepAdaptor_Curve(edge)
        first, last = _ends(edge, curve)
        for i in range(count):
            point = curve.Value(first + (last - first) * i / count)
            out.append((point.X(), point.Y(), point.Z()))
    return np.array(out)


def side_by_side(wires: Sequence[TopoDS_Wire]) -> int | None:
    """The first wire, counted from 0, that lies in one plane with the next one
    though neither surrounds the other, or None. Straight sides between such a
    pair lie on each other and enclose nothing. Where one surrounds the other
    they are a rim, as at the top of a cup."""
    for gap, (one, other) in enumerate(zip(wires, wires[1:], strict=False)):
        middle, area = outline(edges_round(one))
        base, way = ([v.X(), v.Y(), v.Z()] for v in (middle, area.Normalized()))
        off = (points_on(edges_round(other), ALONG_EDGE) - base) @ way
        if (abs(off).max() < TOLERANCE_MM
                and not (_surrounds(one, other) or _surrounds(other, one))):
            return gap
    return None


def _surrounds(outer: TopoDS_Wire, inner: TopoDS_Wire) -> bool:
    """Whether no point of `inner` lies outside `outer`, in the same plane."""
    face = BRepBuilderAPI_MakeFace(outer, True).Face()
    points = points_on(edges_round(inner), ALONG_EDGE)
    return all(BRepClass_FaceClassifier(face, gp_Pnt(*map(float, point)), TOLERANCE_MM).State()
               != TopAbs_OUT for point in points)


def cut_through(wires: Sequence[TopoDS_Wire]) -> tuple[int, int] | None:
    """A wire, counted from 0, and the neighbour of it whose plane cuts through
    it, or None. Straight sides between two profiles without notches run
    through each other only where there is such a pair."""
    rings = [edges_round(wire) for wire in wires]
    for gap in range(len(rings) - 1):
        for cut, by in ((gap, gap + 1), (gap + 1, gap)):
            middle, area = outline(rings[by])
            normal = area.Normalized()
            base, way = ([v.X(), v.Y(), v.Z()] for v in (middle, normal))
            off = (points_on(rings[cut], ALONG_EDGE) - base) @ way
            if off.min() < -TOLERANCE_MM and off.max() > TOLERANCE_MM:
                return cut, by
    return None
