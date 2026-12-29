"""An even wall for a body that runs from one flat end to another (F-101).

The kernel's own shell, `BRepOffsetAPI_MakeThickSolid`, fails on most lofts
with rounded corners. At times it reports a valid solid whose edges lie
millimetres from their faces, which it hides behind a tolerance as wide
(ACW-200).

A loft, a sweep and an extrusion have a simple form, though: a ring of side
faces, or several rings one after the other, between two flat ends. This
module lays the far side of the wall itself. Each side face gives a grid of
points moved along the face's normal by the wall. Where two faces meet, the
point is moved until it keeps the wall to both, and at an open end until it
lies in the plane of that end. A cubic spline surface runs through each grid,
and neighbours share the points along their common edge, so the faces close
without a gap and no surfaces have to be intersected.

One flat side may be opened too, as the underside of a car body is (ACW-240).
It has no wall: the hollow ends in its own plane, and the walls beside it run
down to there.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from typing import Any

import numpy as np
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.BRepTools import BRepTools_WireExplorer
from OCP.Geom import Geom_BSplineCurve, Geom_BSplineSurface, Geom_Plane
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt, gp_Vec
from OCP.TopAbs import (
    TopAbs_FORWARD,
    TopAbs_Orientation,
    TopAbs_REVERSED,
    TopAbs_VERTEX,
    TopAbs_WIRE,
)
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Solid, TopoDS_Vertex

from acw_geometry import stitch
from acw_geometry.flat import plane_of
from acw_geometry.naming import ShapeSet, edges_of, faces_of, subshapes
from acw_geometry.wall import slack

Array = np.ndarray
# A curve in the parameters of a face, by a share from 0 to 1.
Curve = Callable[[float], Array]


class NoWall(Exception):
    """The wall finds no room in the body. The text says why."""


class NoTube(NoWall):
    """The body does not run from one flat end to another."""


@dataclass
class Side:
    """One side face, with its four edges as curves in the face's own
    parameters. Each takes a share from 0 to 1: round the ring for the edges
    below and above, and up the side for the two beside it. A place on the
    side is two such shares, `s` round and `w` up. They may lie a little
    beyond the edges, where the surface runs on."""

    face: TopoDS_Face
    surface: BRepAdaptor_Surface
    # 1 where the surface's own normal points out of the body, -1 where in.
    turn: float
    low: Curve
    high: Curve
    near: Curve
    far: Curve
    # The same four edges of the body: low, far, high and near.
    edges: list[TopoDS_Edge]
    # Whether the shell opens this side: it then has no wall.
    opened: bool = False

    def __post_init__(self) -> None:
        self.corners = np.array([[self.low(0.0), self.high(0.0)], [self.low(1.0), self.high(1.0)]])
        thirds = (1 / 3, 2 / 3)
        self.even = all(
            np.allclose(curve(x), curve(0.0) + x * (curve(1.0) - curve(0.0)), atol=1e-9)
            for curve in (self.low, self.high, self.near, self.far) for x in thirds)

    def wall(self, wall: float) -> float:
        """How thick this side's wall is where the others have `wall`."""
        return 0.0 if self.opened else wall

    def parameters(self, places: Array) -> Array:
        """The surface's parameters at each of `places`."""
        s, w = places[:, :1], places[:, 1:]
        c = self.corners
        straight = ((1 - s) * (1 - w) * c[0, 0] + s * (1 - w) * c[1, 0]
                    + (1 - s) * w * c[0, 1] + s * w * c[1, 1])
        if self.even:
            return straight
        low, high, near, far = (
            np.array([curve(float(x)) for x in shares[:, 0]])
            for curve, shares in ((self.low, s), (self.high, s), (self.near, w), (self.far, w)))
        return (1 - w) * low + w * high + (1 - s) * near + s * far - straight

    def points(self, places: Array) -> tuple[Array, Array]:
        """The points at `places`, and the normals there, out of the body."""
        p, a, b = gp_Pnt(), gp_Vec(), gp_Vec()
        rows = []
        for u, v in self.parameters(places).tolist():
            self.surface.D1(u, v, p, a, b)
            rows.append((p.X(), p.Y(), p.Z(), a.X(), a.Y(), a.Z(), b.X(), b.Y(), b.Z()))
        found = np.array(rows)
        # `np.cross` takes several times as long for a few rows.
        ax, ay, az, bx, by, bz = found[:, 3:].T
        normals = np.column_stack([ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx])
        sizes = np.linalg.norm(normals, axis=1, keepdims=True)
        if sizes.min() < 1e-12:
            raise NoWall("a side runs to a point")
        return found[:, :3], normals * (self.turn / sizes)

    def toward(self, places: Array, targets: Array, wall: float,
               seen: tuple[Array, Array] | None = None) -> tuple[Array, float]:
        """The places moved by one step of Newton's method, until the far side
        lies at `targets` over them, and the longest way it moved (mm). `seen`
        are the points and normals at `places`, where they are known."""
        here, normals = seen or self.points(places)
        ahead = [self.points(places + step) for step in ((TINY, 0.0), (0.0, TINY))]
        wall = self.wall(wall)
        # The ways along the side, as long as they are on its near side, so
        # that a corner whose far side shrinks to nearly nothing stands out.
        long = np.stack([np.linalg.norm(p - here, axis=1) for p, _ in ahead], axis=1)
        ways = np.stack([p - here - wall * (n - normals) for p, n in ahead], axis=2)
        ways = ways / long[:, None]
        moves = np.einsum("nij,nj->ni", np.linalg.pinv(ways, rcond=0.02),
                          targets - here + wall * normals)
        far = np.linalg.norm(np.einsum("nij,nj->ni", ways, moves), axis=1)
        return places + moves / long * TINY, float(far.max())


@dataclass
class End:
    face: TopoDS_Face
    normal: Array
    level: float
    opened: bool


@dataclass
class Tube:
    ends: tuple[End, End]
    rows: list[list[Side]] = field(default_factory=list)


def _pcurve(edge: TopoDS_Edge, face: TopoDS_Face, forward: bool) -> Curve:
    curve = BRepAdaptor_Curve2d(edge, face)
    first, last = curve.FirstParameter(), curve.LastParameter()
    if (edge.Orientation() == TopAbs_REVERSED) == forward:
        first, last = last, first

    def at(share: float) -> Array:
        p = curve.Value(first + (last - first) * share)
        return np.array([p.X(), p.Y()])

    return at


def _ring(face: TopoDS_Face) -> list[TopoDS_Edge]:
    """The edges of a face's one loop, in order, each as the loop uses it."""
    wires = subshapes(face, TopAbs_WIRE)
    if len(wires) != 1:
        raise NoTube("a face has a hole")
    walk = BRepTools_WireExplorer(TopoDS.Wire(wires[0]), face)
    out = []
    while walk.More():
        out.append(TopoDS.Edge(walk.Current()))
        walk.Next()
    return out


def _end(face: TopoDS_Face, opened: bool) -> End:
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Plane:
        raise NoTube("an end is not flat")
    plane = surface.Plane()
    d = plane.Axis().Direction()
    normal = np.array([d.X(), d.Y(), d.Z()])
    if plane.Direct() == (face.Orientation() == TopAbs_REVERSED):
        normal = -normal
    p = plane.Location()
    return End(face, normal, float(normal @ [p.X(), p.Y(), p.Z()]), opened)


def tube(shape: object, opened: Sequence[TopoDS_Face]) -> Tube:
    """The rings of side faces between two flat ends, at least one of the
    faces an open one: an end, or one flat side of a single ring."""
    faces = faces_of(shape)
    beside = ShapeSet()
    users: list[list[tuple[TopoDS_Face, list[TopoDS_Edge], int]]] = []
    first = ShapeSet(edges_of(opened[0]))
    starts = [next(f for f in faces if f.IsSame(o)) for o in opened]
    for face in faces:
        ring = _ring(face)
        for i, edge in enumerate(ring):
            if beside.add(edge):
                users.append([])
            users[beside.index(edge)].append((face, ring, i))
        # Where a side is opened and both ends stay closed, an end beside it
        # is where the ring starts.
        if any(first.find(e) is not None for e in ring) and not any(face.IsSame(s) for s in starts):
            starts.append(face)
    why: NoTube | None = None
    for start in starts:
        try:
            return _tube_from(start, faces, beside, users, opened)
        except NoTube as err:
            why = why or err
    raise why or NoTube("no face is opened")


def _tube_from(start: TopoDS_Face, faces: Sequence[TopoDS_Face], beside: ShapeSet,
               users: list[list[tuple[TopoDS_Face, list[TopoDS_Edge], int]]],
               opened: Sequence[TopoDS_Face]) -> Tube:
    """The tube that begins at the face `start`."""
    used = ShapeSet([start])
    # A face uses its edges the other way round than its neighbour does, so
    # the ring goes on in the sense in which the side faces use it.
    ring = [TopoDS.Edge(e.Reversed()) for e in reversed(_ring(start))]
    rows: list[list[Side]] = []
    lids = [o for o in opened if not o.IsSame(start)]
    while True:
        nexts = [[u for u in users[beside.index(e)] if used.find(u[0]) is None] for e in ring]
        if any(len(n) != 1 for n in nexts):
            raise NoTube("the sides do not run from end to end")
        found = [n[0] for n in nexts]
        if all(face.IsSame(found[0][0]) for face, _, _ in found) and len(found[0][1]) == len(ring) \
                and used.add(found[0][0]):
            if len(used.items) != len(faces):
                raise NoTube("the body has more faces than one tube")
            last = found[0][0]
            break
        row, tops, rails = [], [], []
        for face, loop, i in found:
            if len(loop) != 4 or not used.add(face):
                raise NoTube("a side has more or fewer than four edges")
            low, far, high, near = (loop[(i + k) % 4] for k in range(4))
            surface = BRepAdaptor_Surface(face, False)
            row.append(Side(face, surface, -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0,
                            _pcurve(low, face, True), _pcurve(high, face, False),
                            _pcurve(near, face, False), _pcurve(far, face, True),
                            [low, far, high, near], any(face.IsSame(o) for o in lids)))
            tops.append(TopoDS.Edge(high.Reversed()))
            rails.append((near, far))
        if any(not far.IsSame(rails[(k + 1) % len(rails)][0]) for k, (_, far) in enumerate(rails)):
            raise NoTube("the sides do not meet edge to edge")
        rows.append(row)
        ring = tops
    ends = (_end(start, any(start.IsSame(o) for o in opened)),
            _end(last, any(last.IsSame(o) for o in opened)))
    open_sides = [side for row in rows for side in row if side.opened]
    if len(open_sides) > 1 or (open_sides and (len(rows) > 1 or len(rows[0]) < 2)):
        raise NoTube("more than one side is opened")
    if any(plane_of(side.face) is None for side in open_sides):
        raise NoTube("an opened side is not flat")
    if not (open_sides or ends[0].opened or ends[1].opened):
        raise NoTube("no face of it is opened")
    return Tube(ends, rows)


# How closely a surface through half the points of a grid must follow the other
# half (mm). The surface through all of them follows its true place about ten
# times as closely.
HALF_MM = 5e-3
# The number of steps of a grid in each stretch of a side, first and at most.
FEWEST, MOST = 8, 64
# A rounded corner whose far side is narrower than this everywhere is left out:
# the wall is as thick as the corner's radius, or thicker (mm).
VANISHED_MM = 0.02
# How far a step of the far side may run back (mm): it folds over itself where
# the body curves more tightly than the wall is thick.
FOLD_MM = 1e-3
# An edge up the sides is gentle while their normals are less than 25 degrees
# apart all along it.
GENTLE = math.cos(math.radians(25))
# How often a point is moved until it keeps the wall to all its faces, and how
# little it moves at last (mm).
STEPS, SETTLED_MM = 60, 1e-5
# A step of a share, to take a slope from.
TINY = 1e-5

# Places on a side, one a row.
On = tuple[Side, Array]


def _level(end: End, wall: float) -> float:
    return end.level - (0.0 if end.opened else wall)


def _settle(sides: Sequence[On], origin: Array, ends: Sequence[End], wall: float
            ) -> tuple[Array, list[Array]]:
    """The points that keep `wall` to each of `sides` and to a closed end, and
    lie in the plane of an open one, with the places of the wall's feet. Of
    all such points each is the one nearest to its `origin`. `wall` is
    negative for a wall that grows outward."""
    fixed = [(np.broadcast_to(end.normal, origin.shape), _level(end, wall) - origin @ end.normal)
             for end in ends]
    walls = [side.wall(wall) for side, _ in sides]
    held = [places for _, places in sides]
    for _ in range(STEPS):
        seen = [side.points(places) for (side, _), places in zip(sides, held, strict=True)]
        # The planes that touch the far side of each wall where it lies now.
        planes = [(n, np.sum(n * (p - origin), axis=1) - deep)
                  for (p, n), deep in zip(seen, walls, strict=True)]
        normals, levels = zip(*planes, *fixed, strict=True)
        points = origin + np.einsum(
            "nij,nj->ni", np.linalg.pinv(np.stack(normals, axis=1), rcond=1e-5),
            np.stack(levels, axis=1))
        moved = [side.toward(places, points, wall, known)
                 for (side, _), places, known in zip(sides, held, seen, strict=True)]
        held = [places for places, _ in moved]
        far = max(way for _, way in moved)
        if not far < 1e3:
            break
        if far < SETTLED_MM:
            off = np.einsum("nij,nj->ni", np.stack(normals, axis=1), points - origin)
            if np.abs(off - np.stack(levels, axis=1)).max() > slack(wall):
                raise NoWall("the walls of two steps do not meet at a corner")
            return points, held
    raise NoWall("the wall finds no place where two sides meet")


def _slide(sides: Sequence[On], ends: Sequence[End], wall: float) -> tuple[Array, list[Array]]:
    """The points that keep `wall` to one side, or to two that meet at a
    gentle edge. At an end, the feet slide up or down the sides until the
    points lie at the end's level."""
    def over(up: Array) -> tuple[Array, list[Array]]:
        moved = [places + np.column_stack([np.zeros_like(up), up]) for _, places in sides]
        (p, n), *more = (side.points(places)
                         for (side, _), places in zip(sides, moved, strict=True))
        for _, m in more:
            n = (n + m) / (1 + np.sum(n * m, axis=1, keepdims=True))
        return p - sides[0][0].wall(wall) * n, moved

    up = np.zeros(len(sides[0][1]))
    for end in ends:
        def off(at: Array, normal: Array = end.normal, goal: float = _level(end, wall)) -> Array:
            return over(at)[0] @ normal - goal

        for _ in range(STEPS):
            here = off(up)
            if np.abs(here).max() < SETTLED_MM / 1000:
                break
            with np.errstate(divide="ignore", invalid="ignore"):
                up = up - here * TINY / (off(up + TINY) - here)
            if not np.abs(up).max() < 1:
                raise NoWall("a side leans too far at an end")
        else:
            raise NoWall("a side leans too far at an end")
    points, places = over(up)
    if len(sides) > 1:
        places = [side.toward(at, points, wall)[0]
                  for (side, _), at in zip(sides, places, strict=True)]
    return points, places


def _place(rows: list[list[On]], ends: Sequence[End], wall: float, sharp: bool
           ) -> tuple[Array, list[list[Array]]]:
    """The points of the far side over places on the sides of one row, or of
    the two that meet there. Each row gives one side, or the two on either
    side of an edge. With the feet by row and side.

    At a `sharp` edge the far sides of both walls are run on until they meet.
    Where the edge is gentle, that place moves a long way for a small change
    of the angle, and there is none beside a corner rounded about as tightly
    as the wall is thick. The point then lies as far in as if both sides were
    flat, which is the same to a few hundredths of a millimetre at most.
    """
    if not sharp and len(rows) == 1:
        points, held = _slide(rows[0], ends, wall)
        return points, [held]
    flat = [on for row in rows for on in row]
    origin = np.mean([side.points(places)[0] for side, places in flat], axis=0)
    if sharp:
        points, held = _settle(flat, origin, ends, wall)
        feet = iter(held)
        return points, [[next(feet) for _ in row] for row in rows]
    # Where two rows meet, each side goes with the one above it.
    found = [_settle([row[i] for row in rows], origin, ends, wall) for i in range(len(rows[0]))]
    return (np.mean([points for points, _ in found], axis=0),
            [[held[r] for _, held in found] for r in range(len(rows))])


def _sharp(row: list[Side], c: int) -> bool:
    """Whether column `c` of a row meets the next one at a sharp edge."""
    up = np.linspace(0, 1, 9)
    n, m = (side.points(np.column_stack([np.full(len(up), s), up]))[1]
            for side, s in ((row[c], 1.0), (row[(c + 1) % len(row)], 0.0)))
    return bool(np.sum(n * m, axis=1).min() < GENTLE)


def _breaks(side: Side) -> tuple[set[float], set[float]]:
    """Where the side's surface goes from one stretch to the next, as shares
    round the ring and up the side."""
    out: tuple[set[float], set[float]] = ({0.0, 1.0}, {0.0, 1.0})
    if side.surface.GetType() != GeomAbs_BSplineSurface or not side.even:
        return out
    surface = side.surface.BSpline()
    knots = ([surface.UKnot(i) for i in range(1, surface.NbUKnots() + 1)],
             [surface.VKnot(i) for i in range(1, surface.NbVKnots() + 1)])
    c = side.corners
    for shares, first, last in zip(out, (c[0, 0], c[0, 0]), (c[1, 0], c[0, 1]), strict=True):
        along = int(abs(last - first)[1] > abs(last - first)[0])
        for knot in knots[along]:
            share = round(float((knot - first[along]) / (last - first)[along]), 9)
            if 1e-3 < share < 1 - 1e-3:
                shares.add(share)
    return out


def _shares(breaks: set[float], steps: int) -> Array:
    stops = sorted(breaks)
    # Stretches of one curve as good as in one place are one.
    stops = [x for x, after in zip(stops, [*stops[1:], 2.0], strict=True)
             if x == 0 or after - x > 1e-3]
    return np.array([a + (b - a) * i / steps for a, b in zip(stops, stops[1:], strict=False)
                     for i in range(steps)] + [1.0])


def _between(first: Array, last: Array, shares: Array) -> Array:
    return first + (last - first) * shares[:, None]


def _coons(low: Array, high: Array, near: Array, far: Array, s: Array, w: Array) -> Array:
    """The surface between four curves of points, by shares `s` and `w`."""
    s, w = s[:, None, None], w[None, :, None]
    return ((1 - w) * low[:, None] + w * high[:, None] + (1 - s) * near[None] + s * far[None]
            - (1 - s) * (1 - w) * low[0] - s * (1 - w) * low[-1]
            - (1 - s) * w * high[0] - s * w * high[-1])


def _grids(tube: Tube, columns: list[int], wall: float, ss: list[Array], ws: list[Array]
           ) -> tuple[list[list[Array]], list[list[Array]]]:
    """The points of the wall's far side: `grids[r][c][i, j]` is the point of
    row r and column c at share `ss[c][i]` round the ring and `ws[r][j]` up.
    Then, in the same order, the normals of the side across from them."""
    rows, count, top = tube.rows, len(columns), len(tube.rows)
    # Each border's points, and their feet, by row, column and border.
    points: dict[tuple[int, int, str], Array] = {}
    feet: dict[tuple[int, int, str], Array] = {}

    def ends(level: int) -> list[End]:
        return [e for e, at in zip(tube.ends, (0, top), strict=True) if at == level]

    def beside(level: int) -> list[tuple[int, str]]:
        """The rows that meet at `level`, and which of their borders does."""
        return [(r, name) for r, name in ((level - 1, "high"), (level, "low")) if 0 <= r < top]

    def pair(r: int, c: int) -> tuple[Side, Side]:
        """The two sides of row `r` that meet after column `c`."""
        return rows[r][columns[c]], rows[r][columns[(c + 1) % count]]

    sharp = [any(_sharp([row[k] for k in columns], c) for row in rows) for c in range(count)]
    for c in range(count):
        if not sharp[c] and any(side.opened for r in range(top) for side in pair(r, c)):
            raise NoWall("the opened side runs smoothly into the one beside it")
    # The corners first. A foot of theirs lies a little off the corner of its
    # side, and the lines between two corners start and end there.
    corner: dict[tuple[int, int], Array] = {}
    foot: dict[tuple[int, int, str, int], Array] = {}
    for level in range(top + 1):
        for c in range(count):
            at = beside(level)
            found, feet_by_row = _place(
                [[(side, np.array([[s, float(name == "high")]]))
                  for side, s in zip(pair(r, c), (1.0, 0.0), strict=True)] for r, name in at],
                ends(level), wall, sharp[c])
            corner[level, c] = found[0]
            for (r, name), held in zip(at, feet_by_row, strict=True):
                for i in (0, 1):
                    foot[r, (c + i) % count, name, 1 - i] = held[i][0]
    for r in range(top):
        for c in range(count):
            borders = ((c, 1, "far"), ((c + 1) % count, 0, "near"))
            starts = [_between(foot[r, k, "low", s], foot[r, k, "high", s], ws[r][1:-1])
                      for k, s, _ in borders]
            found, (held,) = _place([list(zip(pair(r, c), starts, strict=True))], [], wall,
                                    sharp[c])
            here = np.vstack([corner[r, c], found, corner[r + 1, c]])
            for (k, s, name), places in zip(borders, held, strict=True):
                points[r, k, name] = here
                feet[r, k, name] = np.vstack([foot[r, k, "low", s], places,
                                              foot[r, k, "high", s]])
    for level in range(top + 1):
        at = beside(level)
        for c, k in enumerate(columns):
            found, feet_by_row = _place(
                [[(rows[r][k], _between(foot[r, c, name, 0], foot[r, c, name, 1], ss[c][1:-1]))]
                 for r, name in at], ends(level), wall, False)
            here = np.vstack([corner[level, (c - 1) % count], found, corner[level, c]])
            for (r, name), (places,) in zip(at, feet_by_row, strict=True):
                points[r, c, name] = here
                feet[r, c, name] = np.vstack([foot[r, c, name, 0], places, foot[r, c, name, 1]])
    grids: list[list[Array]] = [[] for _ in rows]
    normals: list[list[Array]] = [[] for _ in rows]
    for r, row in enumerate(rows):
        for c, k in enumerate(columns):
            low, high, near, far = (feet[r, c, name] for name in ("low", "high", "near", "far"))
            places = _coons(low, high, near, far, ss[c], ws[r])
            p, n = row[k].points(places.reshape(-1, 2))
            grid = (p - row[k].wall(wall) * n).reshape(*places.shape[:2], 3)
            grid[:, 0], grid[:, -1] = points[r, c, "low"], points[r, c, "high"]
            grid[0], grid[-1] = points[r, c, "near"], points[r, c, "far"]
            grids[r].append(grid)
            normals[r].append(n.reshape(grid.shape))
    return grids, normals


def _evened(grid: Array, s: Array, w: Array) -> Array:
    """`grid` without a step beside its borders.

    Where two steps of a loft meet at a corner, the walls of four sides meet,
    and only nearly in one point. The lines and the inside of the grid then
    miss that point by a few hundredths of a millimetre. A surface through a
    step like that swings, so the step is spread over the whole line instead,
    as the cube of the share that is left.
    """
    def spread(line: Array, at: Array) -> Array:
        # The gap between an end and where the cubic through the next four
        # points would have it.
        gaps = [end - 4 * a + 6 * b - 4 * c + d
                for end, a, b, c, d in (line[:5], line[:-6:-1])]
        left = at.reshape(-1, *[1] * (line.ndim - 1))
        moved = line + (1 - left) ** 3 * gaps[0] + left ** 3 * gaps[1]
        moved[0], moved[-1] = line[0], line[-1]
        return moved

    out = grid.copy()
    # Two sides that share a border move it alike, for each has the same line.
    for i in (0, -1):
        out[i], out[:, i] = spread(grid[i], w), spread(grid[:, i], s)
    out[:, 1:-1] = spread(out[:, 1:-1], s)
    out[1:-1] = spread(out[1:-1].swapaxes(0, 1), w).swapaxes(0, 1)
    return out


def _knots(at: Array) -> Array:
    """The knots of the cubic spline through values at `at`: all but the
    second and the last but one, so that the first two gaps share one cubic
    and the last two do. No slope has to be guessed at an end (de Boor, A
    Practical Guide to Splines, chapter IV)."""
    return np.array([at[0], *at[2:-2], at[-1]])


def _basis(knots: Array, shares: Array) -> Array:
    """The value of each cubic B-spline over `knots` at each share."""
    row = np.concatenate([knots[:1].repeat(3), knots, knots[-1:].repeat(3)])
    x = shares[:, None]
    spans = np.clip(np.searchsorted(knots, shares, side="right") - 1, 0, len(knots) - 2) + 3
    held = (np.arange(len(row) - 1)[None] == spans[:, None]).astype(float)
    for degree in (1, 2, 3):
        a, b, c, d = row[:-degree - 1], row[degree:-1], row[1:-degree], row[degree + 1:]
        up = np.divide(x - a, b - a, out=np.zeros((len(x), len(a))), where=b > a)
        down = np.divide(d - x, d - c, out=np.zeros((len(x), len(a))), where=d > c)
        held = up * held[:, :-1] + down * held[:, 1:]
    return held


def _net(grid: Array, s: Array, w: Array) -> Array:
    """The control points of the spline surface through the points of `grid`."""
    a, b = (np.linalg.inv(_basis(_knots(at), at)) for at in (s, w))
    return np.tensordot(a, np.einsum("jq,pqx->pjx", b, grid), 1)


def _astray(grid: Array, at: Array) -> float:
    """How far the splines through every second row of `grid` stray from the
    rows between them (mm)."""
    knots = _knots(at[::2])
    laid = np.tensordot(_basis(knots, at) @ np.linalg.inv(_basis(knots, at[::2])), grid[::2], 1)
    return float(np.linalg.norm(laid - grid, axis=2).max())


def _steps(grid: Array, source: Array) -> Array:
    """The length of each step of a grid along its first axis, less than zero
    where the far side runs the other way than the side it belongs to."""
    steps = np.diff(grid, axis=0)
    ahead = np.sign(np.sum(np.diff(source, axis=0) * steps, axis=2))
    return ahead * np.linalg.norm(steps, axis=2)


@dataclass
class Hollow:
    """The solid, and what became of the old faces: `offsets` pairs each side
    and closed end with the face of the wall's far side across from it, and
    `rims` each opened face with what is left of it: one face, or one on each
    side of the gap where the opening runs from end to end."""

    solid: TopoDS_Solid
    offsets: list[tuple[TopoDS_Face, TopoDS_Face]]
    rims: list[tuple[TopoDS_Face, TopoDS_Face]]


def _pnt(p: Array) -> gp_Pnt:
    return gp_Pnt(float(p[0]), float(p[1]), float(p[2]))


def _rows(at: Array) -> tuple[Any, Any]:
    knots = _knots(at).tolist()
    return stitch.doubles(knots), stitch.ints([4] + [1] * (len(knots) - 2) + [4])


def _curve(points: Array, at: Array) -> Geom_BSplineCurve:
    return Geom_BSplineCurve(stitch.row([_pnt(p) for p in points]), *_rows(at), 3)


def _flat(end: End, wall: float) -> gp_Pln:
    at = end.normal * _level(end, wall)
    return gp_Pln(_pnt(at), gp_Dir(*map(float, end.normal)))


def hollow(shape: object, opened: Sequence[TopoDS_Face], wall: float, outward: bool) -> Hollow:
    """`shape` hollowed to an even wall, open at the flat ends `opened`. The
    wall lies inside the shape, or with `outward` around it."""
    form = tube(shape, opened)
    if outward:
        wall = -wall
    rows = form.rows
    columns = list(range(len(rows[0])))
    round_it = [set().union(*(_breaks(row[k])[0] for row in rows)) for k in columns]
    up_it = [set().union(*(_breaks(side)[1] for side in row)) for row in rows]
    # How many steps a column or a row has in each stretch once it needed more
    # than the fewest, by its place among those that are left.
    steps: dict[tuple[str, int], int] = {}
    before: dict[tuple[str, int], float] = {}
    while True:
        ss = [_shares(round_it[k], steps.get(("column", c), FEWEST))
              for c, k in enumerate(columns)]
        ws = [_shares(stops, steps.get(("row", r), FEWEST)) for r, stops in enumerate(up_it)]
        try:
            grids, normals = _grids(form, columns, wall, ss, ws)
        except np.linalg.LinAlgError as err:
            raise NoWall("the wall finds no place where two sides meet") from err
        left = _left(form, columns, ss, ws, grids)
        # A side closed on itself, as a loft through circles has, is a ring
        # of one.
        if len(left) < min(2, len(columns)) or any(
                rows[0][k].opened for k in columns if k not in left):
            raise NoWall("there is no room for a hollow")
        if len(left) < len(columns):
            columns, steps, before = left, {}, {}
            continue
        strays = _strays(grids, ss, ws)
        rough = [at for at, off in strays.items() if off > HALF_MM]
        if any(strays[at] > before[at] / 4 for at in rough if at in before):
            # Twice as many steps follow a smooth line about 16 times as closely,
            # but not a step in it, as where two steps of a loft meet at a corner.
            even = [[_evened(grid, ss[c], ws[r]) for c, grid in enumerate(row)]
                    for r, row in enumerate(grids)]
            off = max(float(np.abs(np.sum((a - b) * n, axis=2)).max())
                      for row in zip(even, grids, normals, strict=True)
                      for a, b, n in zip(*row, strict=True))
            if off < slack(wall) and max(_strays(even, ss, ws).values()) <= HALF_MM:
                grids, rough = even, []
        if not rough:
            break
        finer = {at: min(MOST, 2 * steps.get(at, FEWEST)) for at in rough}
        if all(steps.get(at) == n for at, n in finer.items()):
            raise NoWall("the far side of the wall is too wavy")
        steps |= finer
        before = strays
    try:
        return _assemble(form, columns, wall, ss, ws, grids)
    except stitch.NotClosed as err:
        raise NoWall("the hollow has no closed end") from err


def _strays(grids: list[list[Array]], ss: list[Array], ws: list[Array]
            ) -> dict[tuple[str, int], float]:
    """How far a surface through half the points of the grids strays from the
    others, for each column round the ring and each row up the sides (mm)."""
    strays = {("column", c): max(_astray(row[c], at) for row in grids)
              for c, at in enumerate(ss)}
    strays |= {("row", r): max(_astray(grid.swapaxes(0, 1), at) for grid in grids[r])
               for r, at in enumerate(ws)}
    return strays


def _left(form: Tube, columns: list[int], ss: list[Array], ws: list[Array],
          grids: list[list[Array]]) -> list[int]:
    """The columns whose far side has a width. A corner rounded more tightly
    than the wall is thick leaves none: its neighbours meet beyond it. A
    corner that does so along a part of its length only has no such form."""
    left, folded, narrow = [], False, False
    for c, k in enumerate(columns):
        widths: list[float] = []
        for r, row in enumerate(form.rows):
            grid = grids[r][c]
            places = np.stack(np.meshgrid(ss[c], ws[r], indexing="ij"), axis=2)
            source = row[k].points(places.reshape(-1, 2))[0].reshape(grid.shape)
            across = _steps(grid, source)
            along = _steps(grid.swapaxes(0, 1), source.swapaxes(0, 1))
            widths += across.sum(axis=0).tolist()
            folded |= min(float(across.min()), float(along.min())) < -FOLD_MM
        if max(widths) > VANISHED_MM:
            left.append(k)
            narrow |= min(widths) < VANISHED_MM
    if len(left) == len(columns) and folded:
        raise NoWall("the body curves about as tightly as the wall is thick")
    if len(left) == len(columns) and narrow:
        raise NoWall("the hollow gets too narrow")
    return left


def _assemble(form: Tube, columns: list[int], wall: float, ss: list[Array],
              ws: list[Array], grids: list[list[Array]]) -> Hollow:
    rows, count = form.rows, len(columns)
    nets = [[_net(grid, ss[c], ws[r]) for c, grid in enumerate(row)]
            for r, row in enumerate(grids)]

    def levels(of: list[list[Array]]) -> list[list[Array]]:
        """The line of each column at each level: the ends of the tube, and
        where two rows meet."""
        return [[grid[:, 0] for grid in row] for row in of] + [[grid[:, -1] for grid in of[-1]]]

    corners = [[stitch.corner(_pnt(line[0])) for line in level] for level in levels(grids)]
    rings = [[stitch.edge(_curve(line, ss[c]), at[c], at[(c + 1) % count])
              for c, line in enumerate(level)]
             for level, at in zip(levels(nets), corners, strict=True)]
    # Round the ring and then up, a side's far side faces out of the hollow.
    # Inside a part the wall's faces look into the hollow.
    sense = TopAbs_REVERSED if wall > 0 else TopAbs_FORWARD
    offsets, faces = [], []
    for r, row in enumerate(rows):
        rails = [stitch.edge(_curve(nets[r][c][0], ws[r]), corners[r][c], corners[r + 1][c])
                 for c in range(count)]
        for c, k in enumerate(columns):
            if row[k].opened:
                inner = [rings[0][c], rails[(c + 1) % count], rings[1][c], rails[c]]
                continue
            (knots_s, mults_s), (knots_w, mults_w) = _rows(ss[c]), _rows(ws[r])
            surface = Geom_BSplineSurface(
                stitch.net([[_pnt(p) for p in line] for line in nets[r][c]]),
                knots_s, knots_w, mults_s, mults_w, 3, 3)
            face = stitch.side(surface, rings[r][c], rings[r + 1][c], rails[c],
                              rails[(c + 1) % count])
            face = TopoDS.Face(face.Oriented(sense))
            offsets.append((row[k].face, face))
            faces.append(face)
    rims = []
    back = TopAbs_FORWARD if sense == TopAbs_REVERSED else TopAbs_REVERSED
    lid = next((c for c, k in enumerate(columns) if rows[0][k].opened), None)
    gaps: list[list[TopoDS_Edge]] = [[], []]
    for at, (end, ring) in enumerate(zip(form.ends, (rings[0], rings[-1]), strict=True)):
        # The sides use the first ring's edges in their own sense and the last
        # ring's the other way round; what closes the end uses them against that.
        use = sense if at else back
        if end.opened and lid is not None:
            # The two openings run into each other: what is left of the end
            # goes round the hollow from one side of the gap to the other.
            old, k = [side.edges[2 * at] for side in rows[0]], columns[lid]
            corners_at = corners[at]
            gaps[at] = [_joined(old[k], old[k - 1], corners_at[lid]),
                        _joined(old[k], old[(k + 1) % len(old)], corners_at[(lid + 1) % count])]
            round_it = [ring[(lid + i) % count] for i in range(1, count)]
            over = [old[k - i] for i in range(1, len(old))]
            rim = stitch.cap(_flat(end, wall), [*round_it, gaps[at][0], *over, gaps[at][1]], use)
            rims.append((end.face, rim))
            faces.append(rim)
            continue
        cap = stitch.cap(_flat(end, wall), ring, use)
        if not end.opened:
            offsets.append((end.face, cap))
            faces.append(cap)
            continue
        rim = _rim(end.face, cap, wall > 0)
        rims.append((end.face, rim))
        faces.append(rim)
    if lid is not None:
        opened = rows[0][columns[lid]]
        for rim in _side_rims(opened, inner, gaps, (sense, back), wall > 0):
            rims.append((opened.face, rim))
            faces.append(rim)
    # Every face that stays keeps its place: outside an inward wall, and
    # inside an outward one, where it looks the other way.
    kept = [side.face for row in rows for side in row if not side.opened]
    kept += [e.face for e in form.ends if not e.opened]
    faces += kept if wall > 0 else [TopoDS.Face(f.Reversed()) for f in kept]
    return Hollow(stitch.solid(faces), offsets, rims)


def _joined(a: TopoDS_Edge, b: TopoDS_Edge, to: TopoDS_Vertex) -> TopoDS_Edge:
    """The straight edge to `to` from the corner where `a` and `b` meet. Two
    edges that share both ends, as an arch and the line under it do, meet at
    the end that lies nearer."""
    ends = [TopoDS.Vertex(v) for v in subshapes(a, TopAbs_VERTEX)
            if any(v.IsSame(w) for w in subshapes(b, TopAbs_VERTEX))]
    there = BRep_Tool.Pnt_s(to)
    corner = min(ends, key=lambda v: BRep_Tool.Pnt_s(v).Distance(there))
    return TopoDS.Edge(BRepBuilderAPI_MakeEdge(corner, to).Edge())


def _side_rims(side: Side, inner: Sequence[TopoDS_Edge], gaps: Sequence[Sequence[TopoDS_Edge]],
               senses: tuple[TopAbs_Orientation, TopAbs_Orientation], inward: bool
               ) -> list[TopoDS_Face]:
    """What a hollow leaves of the opened side. `inner` are the far sides of
    the walls round it: at the low end, far along the ring, at the high end
    and near. `gaps` are the pieces of its low and its high edge that an
    opened end leaves, near and far, or none where the end is closed."""
    plane = plane_of(side.face)
    assert plane is not None  # noqa: S101 - `tube` opens a flat side only
    low, far, high, near = side.edges
    in_low, in_far, in_high, in_near = inner
    sense, back = senses
    if not gaps[0] and not gaps[1]:
        return [_rim(side.face, stitch.cap(plane, inner, sense), inward)]
    if gaps[0] and gaps[1]:
        strips = [([in_near, gaps[1][0], near, gaps[0][0]], back),
                  ([in_far, gaps[1][1], far, gaps[0][1]], sense)]
    elif gaps[0]:
        strips = [([in_near, in_high, in_far, gaps[0][1], far, high, near, gaps[0][0]], back)]
    else:
        strips = [([in_near, in_low, in_far, gaps[1][1], far, low, near, gaps[1][0]], back)]
    return [stitch.cap(plane, strip, use) for strip, use in strips]


def _rim(opened: TopoDS_Face, cap: TopoDS_Face, inward: bool) -> TopoDS_Face:
    """What a hollow leaves of an opened face whose neighbours all stay: the
    flat ring between its old outline and the outline of the wall's far side."""
    build = BRep_Builder()
    rim = TopoDS.Face(opened.Oriented(TopAbs_FORWARD).EmptyCopied())
    if BRepAdaptor_Surface(opened).GetType() != GeomAbs_Plane:
        # The flat side of a loft is a spline surface, which ends at the old
        # outline and would need every new edge drawn on it.
        plane = plane_of(opened)
        assert plane is not None  # noqa: S101 - only flat faces are opened
        build.MakeFace(rim, Geom_Plane(plane), stitch.TOLERANCE_MM)
    turned = opened.Orientation() == TopAbs_REVERSED
    old = subshapes(opened, TopAbs_WIRE)[0]
    new = subshapes(cap, TopAbs_WIRE)[0]
    if not inward:
        # The old outline goes round the hole.
        old = old.Reversed()
    for wire in (old, new):
        build.Add(rim, wire.Reversed() if turned else wire)
    return TopoDS.Face(rim.Reversed()) if turned else rim
