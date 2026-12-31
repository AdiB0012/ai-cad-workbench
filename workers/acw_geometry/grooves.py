"""How thick a part is under the bottom of a sharp groove (F-504).

The wall checks measure from the faces of a part, straight into the material.
Neither side of a V groove faces what lies behind the groove's bottom, so no
such ray measures the thin place there. A round groove has no such gap: its
bottom faces every way between its two sides.

So a sharp inside edge is measured as a rounding of no size. From points along
it, rays go into the material every way between those its two faces look. Where
the material ends nearest, with more of it on either hand, the part has a neck:
across from a flat side, or between two inside edges. Where the way only gets
shorter up to the last one, two faces run together to the tip of a corner, and
no neck lies there.

An edge that runs up is looked at level, as a nozzle draws the wall. From one
that runs level only a single way is level. There the upright cut across the
edge shows whether it is a neck: from level on, the way gets shorter up to a
place where it gets longer again. The thickness is still that of the level way.

Two grooves that cross on opposite sides of a wall leave a thin spot that no
such cut shows. It is measured from where the one edge passes the other.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Iterator
from itertools import pairwise
from typing import NamedTuple

import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d
from OCP.BRepGProp import BRepGProp_Face
from OCP.GCPnts import GCPnts_AbscissaPoint
from OCP.GeomAbs import GeomAbs_Line
from OCP.gp import gp_Dir, gp_Pnt, gp_Vec
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face

from acw_geometry.mesh import edges_between

Vec = tuple[float, float, float]
# Where a ray leaves the body: how far along, through which face, and where on
# that face.
Exit = tuple[float, int, float, float]
Ray = tuple[gp_Pnt, gp_Dir]
# Where each ray leaves the body.
First = Callable[[list[Ray]], Iterator[Exit | None]]
# How a face looks at a place on it.
Outward = Callable[[int, float, float], gp_Dir | None]
# A way from an edge, as degrees from the first one, and where it leaves.
Way = tuple[float, Exit | None]

UP: Vec = (0.0, 0.0, 1.0)
# An edge or a face within this of upright, in degrees, runs up.
STEEP_DEG = 45.0

# The ways from an edge that runs up lie at most this far apart, in degrees.
# Where the surface turns by less, a face beside the edge measures the same.
STEP_DEG = 10.0
# The ways off level in the cut across a level edge, in degrees: close by, since
# the part may be far lower than it is wide there, and up to a step past the 45
# that count.
OFF_LEVEL_DEG = (1.0, 3.0, 10.0, 20.0, 30.0, 40.0, 55.0)
# How often the gaps beside the shortest way are halved, so that a neck between
# two inside edges is met to a third of a degree.
HALVINGS = 4
# A level way this close to the way a face beside the edge looks, in degrees,
# is measured from that face.
BESIDE_DEG = 0.5
# A ray starts this far from the edge, in mm, past what an edge may lie off its
# faces. Two edges that come closer than this meet.
INSET_MM = 0.01
# A next way longer than the shortest by this factor goes past the end of the
# face that one meets.
PAST = 1.5
# A part with more points than this along its inside edges spreads them out, so
# they take no longer than the rays from its walls.
MAX_POINTS = 1_000
# Where an edge is looked at to tell whether a neck may start from it at all, as
# shares of it. A curved one runs up in some places and level in others, so it
# takes more: a whole circle runs up on two quarters of it.
PLACES = (0.5, 0.02, 0.98)
CURVE_PLACES = (*PLACES, *(k / 16 for k in range(1, 16) if k != 8))
# What a length or a cosine may be off by rounding.
TINY = 1e-9


class Neck(NamedTuple):
    """How thick a part is between an inside edge, where the faces `beside`
    meet, and the faces `across`."""

    thickness: float
    beside: tuple[int, ...]
    across: tuple[int, ...]


class _Place(NamedTuple):
    """A point of an inside edge: the way the edge runs there, and how its two
    faces look."""

    at: Vec
    along: Vec
    sides: tuple[Vec, Vec]
    faces: tuple[int, int]

    def beside(self) -> tuple[int, ...]:
        """The faces that stand there. A floor beside a wall is no side of a
        neck, but one between two floors has no others."""
        steep = math.sin(math.radians(STEEP_DEG)) + TINY
        return tuple(i for i, n in zip(self.faces, self.sides, strict=True) if abs(n[2]) <= steep) or self.faces

    def facing(self, way: Vec) -> Vec | None:
        """How the edge looks against `way`: square to itself, as a rounding
        would, or None when that is not between its two faces."""
        look = _unit(_sum(self.along, _dot(way, self.along), way, -1.0))
        if look is None:
            return None
        one, other = self.sides
        turn = _cross(one, other)
        between = min(_dot(_cross(one, look), turn), _dot(_cross(look, other), turn)) >= -TINY
        return look if between and _dot(look, _sum(one, 1.0, other, 1.0)) > 0.0 else None


class _Look(NamedTuple):
    """The ways looked at from a place: `turns` degrees from `first` toward
    `then`, which is square to it, in the cut whose normal is `cut`. For an edge
    that runs level, `level` is the place of the level way among `turns`."""

    place: _Place
    cut: Vec
    first: Vec
    then: Vec
    turns: list[float]
    level: int | None

    def way(self, turn: float) -> Vec:
        a = math.radians(turn)
        return _sum(self.first, math.cos(a), self.then, math.sin(a))


class _Shortest(NamedTuple):
    """The shortest way of some neighbours, at `place` in `row`: in the middle
    of three, or at an end of two when no way lies beyond it."""

    look: _Look
    row: list[Way]
    place: int

    def between(self) -> list[float]:
        return [(a[0] + b[0]) / 2.0 for a, b in pairwise(self.row)]

    def closer(self, exits: Iterator[Exit | None]) -> _Shortest:
        """The same with the ways `between` measured."""
        fine: list[Way] = [self.row[0]]
        for turn, way in zip(self.between(), self.row[1:], strict=True):
            fine += [(turn, next(exits)), way]
        middle = 2 * self.place
        best = min(range(max(middle - 1, 0), min(middle + 2, len(fine))), key=lambda i: _far(fine[i]))
        return _Shortest(self.look, fine[max(best - 1, 0):best + 2], min(best, 1))


def necks(faces: list[TopoDS_Face], left_out: set[int], spacing: float, facing_min: float,
          first: First, outward: Outward) -> list[Neck]:
    """The necks of a body between an inside edge and what lies across from it.
    Two sides of a neck face each other when the cosine between them is at least
    `facing_min`. Edges of the faces `left_out` are not looked at."""
    edges = _inside_edges(faces, left_out)
    if not edges:
        return []
    count = sum(math.ceil(edge.length / spacing) + 1 for edge in edges)
    spacing *= max(1.0, count / MAX_POINTS)
    shares = [edge.shares(spacing) for edge in edges]
    looks = [look for edge, places in zip(edges, shares, strict=True) for share in places
             if (place := edge.place(share)) is not None and (look := _look(place)) is not None]
    return [*_across(looks, facing_min, first, outward), *_crossing(edges, shares, facing_min, first)]


def _across(looks: list[_Look], facing_min: float, first: First, outward: Outward) -> Iterator[Neck]:
    """The necks that show in the cut of one of `looks`."""
    exits = first([_ray(look.place.at, look.way(turn)) for look in looks for turn in look.turns])
    found: list[_Shortest] = []
    levels: list[Exit | None] = []
    for look in looks:
        ways = [(turn, next(exits)) for turn in look.turns]
        for i in _starts(look, ways, facing_min, outward):
            found.append(_Shortest(look, ways[max(i - 1, 0):i + 2], min(i, 1)))
            levels.append(None if look.level is None else ways[look.level][1])
    for _ in range(HALVINGS):
        exits = first([_ray(one.look.place.at, one.look.way(turn)) for one in found for turn in one.between()])
        found = [one.closer(exits) for one in found]
    for one, level in zip(found, levels, strict=True):
        met = one.row[one.place][1] if level is None else level
        if len(one.row) == 3 and met is not None and _is_neck(one, met, facing_min, outward):
            yield Neck(INSET_MM + met[0], one.look.place.beside(), (met[1],))


def _crossing(edges: list[_Edge], shares: list[list[float]], facing_min: float, first: First) -> Iterator[Neck]:
    """The necks where two of `edges` pass each other, looked at level."""
    pairs = []
    for (a, s), (b, t) in _passing(edges, shares):
        one, other = edges[a].place(s), edges[b].place(t)
        if one is None or other is None:
            continue
        gap = _sum(other.at, 1.0, one.at, -1.0)
        way, apart = _unit((gap[0], gap[1], 0.0)), math.hypot(gap[0], gap[1])
        if way is None or apart <= INSET_MM:
            continue
        look, back = one.facing(way), other.facing(_sum(way, -1.0, way, 0.0))
        if look is not None and back is not None \
                and min(-_dot(look, way), _dot(back, way), -_dot(look, back)) >= facing_min:
            pairs.append((one, other, way, apart))
    exits = first([_ray(one.at, way) for one, _, way, _ in pairs])
    for (one, other, _, apart), met in zip(pairs, exits, strict=True):
        # What ends the material sooner is measured by itself.
        if met is None or INSET_MM + met[0] >= apart - INSET_MM:
            yield Neck(apart, one.beside(), other.beside())


def _passing(edges: list[_Edge], shares: list[list[float]]) -> Iterator[tuple[tuple[int, float], tuple[int, float]]]:
    """Where each two edges come nearest to each other at one height, as their
    places in `edges` and the share along them. Edges side by side, which do so
    all along, are left to `_across`."""
    # The edges as straight pieces from one point to the next.
    pieces = [(i, s, t) for i, places in enumerate(shares) for s, t in pairwise(places)]
    if not pieces:
        return
    ends = [{share: edge.point(share) for share in places} for edge, places in zip(edges, shares, strict=True)]
    start = np.array([ends[i][s] for i, s, _ in pieces])
    run = np.array([ends[i][t] for i, _, t in pieces]) - start
    of = np.array([i for i, _, _ in pieces])
    rises = np.abs(run[:, 2]) > TINY
    for a in range(len(pieces)):
        # Pairs of two rising pieces once, and a level one with each rising one.
        b = np.flatnonzero(rises & ((of > of[a]) if rises[a] else (of != of[a])))
        if not len(b):
            continue
        # Per mm of height, how far aside the pieces run.
        aside = run[b, :2] / run[b, 2:]
        if rises[a]:
            drift = aside - run[a, :2] / run[a, 2]
            gap = start[b, :2] - start[a, :2] - aside * (start[b, 2:] - start[a, 2])
            square = (drift * drift).sum(axis=1)
            height = -(gap * drift).sum(axis=1) / np.where(square > TINY, square, 1.0)
            on_a = np.where(square > TINY, height / run[a, 2], -1.0)
        else:
            height = np.zeros(len(b))
            place = start[b, :2] + aside * (start[a, 2] - start[b, 2:])
            on_a = ((place - start[a, :2]) * run[a, :2]).sum(axis=1) / (run[a, :2] ** 2).sum()
        on_b = (start[a, 2] + height - start[b, 2]) / run[b, 2]
        for k in np.flatnonzero((on_a >= 0.0) & (on_a <= 1.0) & (on_b >= 0.0) & (on_b <= 1.0)).tolist():
            (i, s, t), (j, v, w) = pieces[a], pieces[int(b[k])]
            yield (i, s + (t - s) * float(on_a[k])), (j, v + (w - v) * float(on_b[k]))


class _Edge:
    """An edge between two faces."""

    def __init__(self, edge: TopoDS_Edge, faces: tuple[int, int],
                 sides: list[tuple[TopoDS_Face, BRepGProp_Face]]) -> None:
        self.faces = faces
        self.curve = BRepAdaptor_Curve(edge)
        self.turned = edge.Orientation() == TopAbs_REVERSED
        self.sides = [(BRepAdaptor_Curve2d(edge, face), surface) for face, surface in sides]
        self.length = GCPnts_AbscissaPoint.Length_s(self.curve)

    def shares(self, spacing: float) -> list[float]:
        """Places along the edge from 0 to 1, the first and the last just off
        its ends, where a groove that gets deeper is deepest. A short edge takes
        its middle alone."""
        if self.length <= spacing:
            return [0.5]
        off = INSET_MM / self.length
        n = math.ceil(self.length / spacing)
        return [off + (1.0 - 2.0 * off) * k / n for k in range(n + 1)]

    def point(self, share: float) -> Vec:
        at = self.curve.Value(self._parameter(share))
        return at.X(), at.Y(), at.Z()

    def place(self, share: float) -> _Place | None:
        """The point at `share` of the edge, or None where the part does not go
        round the edge there."""
        t = self._parameter(share)
        at, tangent, normals = gp_Pnt(), gp_Vec(), []
        self.curve.D1(t, at, tangent)
        for line, surface in self.sides:
            uv, normal = line.Value(t), gp_Vec()
            surface.Normal(uv.X(), uv.Y(), gp_Pnt(), normal)
            normals.append(_unit((normal.X(), normal.Y(), normal.Z())))
        along = _unit((tangent.X(), tangent.Y(), tangent.Z()))
        one, other = normals
        if along is None or one is None or other is None:
            return None
        # A face lies to the left of its edge. At an inside edge it lies in
        # front of the other one.
        if (_dot(_cross(one, along), other) > 0.0) == self.turned:
            return None
        return _Place((at.X(), at.Y(), at.Z()), along, (one, other), self.faces)

    def _parameter(self, share: float) -> float:
        start, end = self.curve.FirstParameter(), self.curve.LastParameter()
        return start + (end - start) * share


def _inside_edges(faces: list[TopoDS_Face], left_out: set[int]) -> list[_Edge]:
    """The edges a neck may start from."""
    found = []
    # A face with many edges takes long to look up, so each is once.
    sides = [(face, BRepGProp_Face(face)) for face in faces]
    for edge, i, j in edges_between(faces):
        if i == j or i in left_out or j in left_out:
            continue
        one = _Edge(edge, (i, j), [sides[i], sides[j]])
        shares = PLACES if one.curve.GetType() == GeomAbs_Line else CURVE_PLACES
        places = (one.place(share) for share in shares)
        if any(place is not None and _look(place) is not None for place in places):
            found.append(one)
    return found


def _look(place: _Place) -> _Look | None:
    """The ways to look from `place`, or None where a face beside the edge
    measures all there is."""
    along, sides = place.along, place.sides
    steep = abs(along[2]) >= math.cos(math.radians(STEEP_DEG))
    cut = UP if steep else _unit((along[0], along[1], 0.0))
    if cut is None:
        return None
    first, last = (_unit(_sum(cut, _dot(n, cut), n, -1.0)) for n in sides)
    if first is None or last is None:
        return None
    then = _unit(_sum(last, 1.0, first, -_dot(last, first)))
    if then is None:
        return None
    whole = math.degrees(math.atan2(_dot(last, then), _dot(last, first)))
    if steep:
        n = math.ceil(whole / STEP_DEG)
        return None if n < 2 else _Look(place, cut, first, then, [whole * k / n for k in range(n + 1)], None)
    level = math.degrees(math.atan2(-first[2], then[2])) % 180.0
    if not BESIDE_DEG < level < whole - BESIDE_DEG:
        return None
    turns = sorted({level, *(min(max(level + side * off, 0.0), whole)
                             for off in OFF_LEVEL_DEG for side in (-1.0, 1.0))})
    return _Look(place, cut, first, then, turns, turns.index(level))


def _starts(look: _Look, ways: list[Way], facing_min: float, outward: Outward) -> list[int]:
    """The places in `ways` round which a neck may lie."""
    last = len(ways) - 1
    if look.level is not None:
        i = look.level
        while True:
            near = min((k for k in (i - 1, i + 1) if 0 <= k <= last), key=lambda k: _far(ways[k]))
            if _far(ways[near]) >= _far(ways[i]):
                break
            i = near
        found = [i]
    else:
        found = [i for i in range(last + 1)
                 if (i == 0 or _far(ways[i]) < _far(ways[i - 1])) and (i == last or _far(ways[i]) <= _far(ways[i + 1]))]
    kept = []
    for i in found:
        met = ways[i][1]
        if met is None:
            continue
        # The first and the last way are those of the faces beside the edge.
        # What looks the same way there is a wall, which those faces measure.
        if i in (0, last):
            leaving = _normal(met, outward)
            if leaving is None or _dot(leaving, look.way(ways[i][0])) >= facing_min:
                continue
        kept.append(i)
    return kept


def _is_neck(one: _Shortest, met: Exit, facing_min: float, outward: Outward) -> bool:
    """Whether the two sides of the material face each other where it ends
    nearest, so that it is no tip of a corner. The level way leaves at `met`."""
    look, (turn, nearest) = one.look, one.row[1]
    way = look.way(turn)
    level = way if look.level is None else look.way(look.turns[look.level])
    if nearest is None:
        return False
    leaving, there = _normal(met, outward), _normal(nearest, outward)
    # A ray that starts beside the material enters it.
    if leaving is None or there is None or _dot(leaving, level) <= 0.0 or _dot(there, way) <= 0.0:
        return False
    edge = _edge_met(one, there, nearest[0], outward)
    if edge is not None:
        # An inside edge looks every way square to it.
        square = _unit(_sum(way, 1.0, edge, -_dot(way, edge)))
        if square is None:
            return False
        there = square
    along = look.place.along
    back = _unit(_sum(level, 1.0, along, -_dot(level, along)))
    return back is not None and min(_dot(there, level), _dot(there, back)) >= facing_min


def _edge_met(one: _Shortest, there: Vec, far: float, outward: Outward) -> Vec | None:
    """The way the inside edge runs that the shortest way of `one` meets, or
    None when it meets a face that goes on smoothly. `there` is how that face
    looks, `far` away."""
    left, _, right = one.row
    if max(_far(left), _far(right)) > PAST * far:
        # Only one side of the edge can be seen: take it to run up that side
        # as straight as it can.
        return _unit(_cross(there, _cross(one.look.cut, there)))
    normals = [_normal(way[1], outward) for way in (left, right) if way[1] is not None]
    if len(normals) < 2 or normals[0] is None or normals[1] is None:
        return None
    if _dot(normals[0], normals[1]) >= math.cos(math.radians(STEP_DEG)):
        return None
    return _unit(_cross(normals[0], normals[1]))


def _ray(at: Vec, way: Vec) -> Ray:
    return gp_Pnt(*_sum(at, 1.0, way, INSET_MM)), gp_Dir(*way)


def _normal(met: Exit, outward: Outward) -> Vec | None:
    normal = outward(met[1], met[2], met[3])
    return None if normal is None else (normal.X(), normal.Y(), normal.Z())


def _far(way: Way) -> float:
    return math.inf if way[1] is None else way[1][0]


def _dot(a: Vec, b: Vec) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a: Vec, b: Vec) -> Vec:
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _sum(a: Vec, x: float, b: Vec, y: float) -> Vec:
    return (a[0] * x + b[0] * y, a[1] * x + b[1] * y, a[2] * x + b[2] * y)


def _unit(a: Vec) -> Vec | None:
    """`a` with a length of 1, or None where it has no direction."""
    length = math.sqrt(_dot(a, a))
    return None if length < TINY else (a[0] / length, a[1] / length, a[2] / length)
