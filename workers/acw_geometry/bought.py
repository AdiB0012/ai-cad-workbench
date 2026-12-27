"""What a maker's STEP file says of a bought component (F-403; architecture,
"A component from its files").

A component's spec counts from its mounting face: the origin in the middle of
the body, X along its length, and Z into the component (`component.py`). A
maker's file has a frame of its own and says nothing of a mounting face. So
the faces are asked for it: a flat side that holes start on, best with a shaft
in their middle that points out of it, as a motor's front has, or on the far
side of two ears, as a servo's. Each side that could be meant is measured in
its own frame, the likeliest first, and the user picks.

What is measured is what stands in the file: diameters, lengths and places in
millimetres. Which screw a hole takes is not in the geometry, and the rules
engine says it (AD-04).

The sizes of round and flat faces are the exact ones. Where the body begins
and ends comes from cuts across the display mesh, so a file with free faces,
wires or a printed label is measured as well as a plain one.
"""

from __future__ import annotations

import itertools
import math
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, replace
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from OCP.gp import gp_Cylinder
from OCP.ShapeAnalysis import ShapeAnalysis_CanonicalRecognition

from acw_geometry.flat import plane_of
from acw_geometry.imported import Loaded

Floats = NDArray[np.float64]

# Two places nearer than this are one, in mm: files round what they hold, and
# a maker draws no two sizes this near to each other.
SAME_MM = 0.05
# Two directions are the same up to this, as 1 minus their cosine.
SAME_WAY = 1e-6
# A surface that is a cylinder though the file has it as a free one lies this
# near to it.
ROUND_MM = 1e-3
# How much of a turn a hole's wall and a rod's side have at least. A flat
# takes less than half of a shaft's side away, and a servo's ears often have
# holes that are open to the side.
OPEN = 0.6
MOST = 0.55
WHOLE = 0.95
# The sides of a moulded case lean by up to this, in degrees.
DRAFT_DEG = 3.0
# The holes that can take a screw from M2 to M8, in mm.
HOLES_MM = (1.2, 10.5)
# What is left of a wall between two bevels is no hole when it is this short.
LAND_MM = 0.3
# A hole that goes on narrower than this share is a counterbore or a recess
# before the hole the screw takes. A tap drill is wider than that beside its
# thread.
COUNTERBORE = 0.75
# A chamfer or a countersink at the start of a hole, and at a shaft's end.
BEVEL_MM = 1.6
# What a section must have of the body's size to be body, and beside the
# mounting face, where a wide boss is none.
BODY_SHARE = 0.6
SUNK_SHARE = 0.9
# How much of the surface is in the body at least.
MAIN_SHARE = 0.6
# How far ears stand out at least, both together, in mm.
EARS_MM = 2.0
# The shortest shaft and the lowest boss, in mm.
SHAFT_MM = 1.5
BOSS_MM = 0.2
# A side of a box counts from the flat that has this share of the largest one
# facing the same way: a plug or an ear's end does not make a body longer.
SIDE_SHARE = 0.2
# How far something stands beyond that flat, as a share of the body's size,
# to be a label or a sleeve, which makes the body as wide as it is, and to be
# at most a plug.
LABEL_SHARE = 0.03
PLUG_SHARE = 0.25
# The most heights a component is cut at, the most directions that are tried
# and flat sides in each, and the most sides the answer holds. A maker's file
# often has the inside of the case too, with screws of its own.
CUTS = 40
WAYS = 6
LEVELS = 6
SIDES = 4


@dataclass(frozen=True)
class Round:
    """A round face, or several that make one: a hole's wall when it is
    `hollow`, or the side of a rod."""

    way: Floats
    # The point of the axis that is nearest to the file's origin.
    foot: Floats
    d: float
    hollow: bool
    # Where it starts and ends along `way`, from `foot`.
    low: float
    high: float
    # How much of a full turn it goes round, 1 for a whole one.
    turn: float


@dataclass(frozen=True)
class Flat:
    """A flat face: the way out of the material, how far along it the face
    lies from the file's origin, its corners and its area."""

    out: Floats
    offset: float
    corners: Floats
    area: float


@dataclass(frozen=True)
class Rod:
    """A round face along Z of a side's frame."""

    x: float
    y: float
    d: float
    hollow: bool
    low: float
    high: float
    turn: float

    def near(self, x: float, y: float) -> bool:
        return math.hypot(self.x - x, self.y - y) <= SAME_MM


@dataclass(frozen=True)
class Slab:
    """What a cut between two heights meets: the box round it."""

    low: float
    high: float
    x: tuple[float, float]
    y: tuple[float, float]

    @property
    def size(self) -> tuple[float, float]:
        return self.x[1] - self.x[0], self.y[1] - self.y[0]


def measure(loaded: Loaded) -> dict[str, Any]:
    """The sides `loaded` could be mounted by, the likeliest first, each with
    what the component measures from there."""
    mesh = loaded.mesh()
    corners = mesh.positions[mesh.triangles]
    starts = mesh.face_start
    rounds: list[Round] = []
    flats: list[Flat] = []
    for i, face in enumerate(loaded.faces):
        own = corners[starts[i]:starts[i + 1]]
        if len(own) == 0:
            continue
        found = _round(face, own) or _flat(face, own)
        if isinstance(found, Round):
            rounds.append(found)
        elif found is not None:
            flats.append(found)
    rounds = _joined(rounds)
    largest = max((f.area for f in flats), default=1.0)
    sides: list[tuple[float, dict[str, Any]]] = []
    outline: dict[str, Any] | None = None
    for out, offset, area in _levels(rounds, flats):
        from_there = _Side(corners, rounds, flats, out, offset)
        side = from_there.measured()
        if side is not None and all(side != other for _, other in sides):
            sides.append((_likely(side, from_there.share) + area / largest / 2, side))
        outline = outline or from_there.outline()
    if not any(side["holes"] or "shaft" in side or side["body"]["shape"] == "cylinder"
               for _, side in sides):
        # A board full of parts, say, has no body to find: its outline is all
        # there is to tell.
        low, high = corners.reshape(-1, 3).min(axis=0), corners.reshape(-1, 3).max(axis=0)
        sides.append((0.0, outline or _outline(low, high)))
    # A sort keeps the order of equals, so the same file gives the same answer.
    sides.sort(key=lambda s: -s[0])
    return {"solids": loaded.solids, "faces": len(loaded.faces),
            "sides": [side for _, side in sides[:SIDES]]}


# ---- The faces ---------------------------------------------------------------


def _areas(corners: Floats) -> Floats:
    """The area of each triangle as a vector out of the material."""
    return np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0]) / 2


def _round(face: Any, corners: Floats) -> Round | None:
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() == GeomAbs_Cylinder:
        cylinder = surface.Cylinder()
    elif surface.GetType() == GeomAbs_Plane:
        return None
    else:
        cylinder = gp_Cylinder()
        if not ShapeAnalysis_CanonicalRecognition(face).IsCylinder(ROUND_MM, cylinder):
            return None
    axis = cylinder.Axis()
    way = _signed(np.array([axis.Direction().X(), axis.Direction().Y(), axis.Direction().Z()]))
    at = np.array([axis.Location().X(), axis.Location().Y(), axis.Location().Z()])
    foot = at - (at @ way) * way
    points = corners.reshape(-1, 3) - foot
    along = points @ way
    low, high = float(along.min()), float(along.max())
    if high - low < 1e-6:
        return None
    vectors = _areas(corners)
    away = corners.mean(axis=1) - foot
    away -= np.outer(away @ way, way)
    facing = float((vectors * away).sum())
    radius = cylinder.Radius()
    turn = float(np.linalg.norm(vectors, axis=1).sum()) / (math.tau * radius * (high - low))
    return Round(way, foot, 2 * radius, facing < 0, low, high, min(turn, 1.0))


def _flat(face: Any, corners: Floats) -> Flat | None:
    if plane_of(face) is None:
        return None
    vector = _areas(corners).sum(axis=0)
    area = float(np.linalg.norm(vector))
    if area < 1e-6:
        return None
    out = vector / area
    points = corners.reshape(-1, 3)
    return Flat(out, float((points @ out).mean()), points, area)


def _signed(way: Floats) -> Floats:
    """`way` or its opposite, so that an axis has one direction."""
    first = next((c for c in way if abs(c) > 1e-6), 1.0)
    return way if first > 0 else -way


def _same_way(a: Floats, b: Floats) -> bool:
    return bool(a @ b > 1 - SAME_WAY)


def _joined(rounds: list[Round]) -> list[Round]:
    """Pieces of one round face put together: two halves, or a side with a
    slot across it."""
    left = sorted(rounds, key=lambda r: (r.hollow, r.d, *r.way, *r.foot, r.low, r.high))
    made: list[Round] = []
    for one in left:
        for i, other in enumerate(made):
            if (one.hollow == other.hollow and abs(one.d - other.d) <= SAME_MM / 5
                    and _same_way(one.way, other.way)
                    and np.linalg.norm(one.foot - other.foot) <= SAME_MM / 5
                    and one.low <= other.high + SAME_MM and other.low <= one.high + SAME_MM):
                low, high = min(one.low, other.low), max(one.high, other.high)
                turn = (one.turn * (one.high - one.low)
                        + other.turn * (other.high - other.low)) / (high - low)
                made[i] = replace(other, low=low, high=high, turn=min(turn, 1.0))
                break
        else:
            made.append(one)
    return made


# ---- The sides it could be mounted by ----------------------------------------


def _levels(rounds: list[Round], flats: list[Flat]) -> Iterator[tuple[Floats, float, float]]:
    """The flat sides that could be the mounting face: the way out of each,
    where it lies along that way, and its area."""
    ways: list[tuple[int, Floats]] = []
    holes = [r for r in rounds
             if r.hollow and r.turn >= OPEN and HOLES_MM[0] <= r.d <= HOLES_MM[1]
             and r.high - r.low >= LAND_MM]
    for r in holes:
        for i, (count, way) in enumerate(ways):
            if _same_way(r.way, way):
                ways[i] = (count + 1, way)
                break
        else:
            ways.append((1, r.way))
    ways.sort(key=lambda w: -w[0])
    found = False
    for _, way in ways[:WAYS]:
        along = [r for r in holes if _same_way(r.way, way)]
        for out in (way, -way):
            held: dict[float, int] = {}
            for r in along:
                start = max(r.low * (r.way @ out), r.high * (r.way @ out)) + float(r.foot @ out)
                if (mouth := _mouth(flats, r, out, start)) is not None:
                    level = next((o for o in held if abs(o - mouth) <= SAME_MM), mouth)
                    held[level] = held.get(level, 0) + 1
            for level, count in sorted(held.items(), key=lambda h: (-h[1], -h[0]))[:LEVELS]:
                if count >= 2:
                    found = True
                    yield out, level, sum(area for offset, area in _offsets(flats, out)
                                          if abs(offset - level) <= SAME_MM)
    if found:
        return
    # Nothing to screw it on by: it stands on the end of its largest round
    # side, where the shaft comes out if one does, or lies on its largest flat.
    rods = [r for r in rounds if not r.hollow and r.turn >= MOST]
    can = max(rods, key=lambda r: r.d * r.d * (r.high - r.low), default=None)
    largest = max(flats, key=lambda f: f.area, default=None)
    for way in ([can.way] if can else []) + ([largest.out] if largest else []):
        for out in (way, -way):
            for offset, area in sorted(_offsets(flats, out), key=lambda o: -o[1])[:1]:
                yield out, offset, area


def _mouth(flats: Iterable[Flat], hole: Round, out: Floats, start: float) -> float | None:
    """Where the flat lies that `hole` starts on: the nearest one facing `out`
    that has the hole's rim, or the rim of its chamfer, among its corners."""
    best = None
    for f in flats:
        above = f.offset - start
        if (not -SAME_MM <= above <= BEVEL_MM or f.area < hole.d ** 2 / 2
                or not _same_way(f.out, out)):
            continue
        off = f.corners - hole.foot
        off = off - np.outer(off @ out, out)
        if np.linalg.norm(off, axis=1).min() > hole.d / 2 + 1.5 * above + 0.2:
            continue
        if best is None or f.offset < best:
            best = f.offset
    return best


def _offsets(flats: Iterable[Flat], out: Floats) -> list[tuple[float, float]]:
    """Where flats that face `out` lie along it, each with their area."""
    levels: list[tuple[float, float]] = []
    for offset, area in sorted((f.offset, f.area) for f in flats if _same_way(f.out, out)):
        if levels and offset - levels[-1][0] <= SAME_MM / 5:
            levels[-1] = (levels[-1][0], levels[-1][1] + area)
        else:
            levels.append((offset, area))
    return levels


def _likely(side: dict[str, Any], share: float) -> float:
    """How likely a component is mounted by `side`, whose body holds this
    `share` of it."""
    shaft = side.get("shaft")
    held = sum(h.get("count") or (4 if len(h.keys() & {"spacing_x_mm", "spacing_y_mm"}) == 2
                                  else 2) for h in side["holes"])
    score = 3.0 + min(held, 8) / 10 if held >= 2 else 0.0
    if shaft is not None and ("ears" in side if shaft["side"] == "away"
                              else "offset_mm" not in shaft):
        score += 2
    body = side["body"]
    if "sinks_mm" in body and "ears" not in side or "ears" in side and held < 2:
        score -= 2
    if body["shape"] == "cylinder":
        score += 1
    elif not side["holes"]:
        # A battery or a board lies flat.
        score += 1 - body["height_mm"] / (body["length_mm"] + body["width_mm"]
                                          + body["height_mm"])
    if share < MAIN_SHARE:
        score -= 2
    return score


# ---- One side, measured in its own frame -------------------------------------


class _Side:
    """The component seen from one mounting face: Z into the component, from
    the face, and X and Y along it, not yet from the middle of the body."""

    def __init__(self, corners: Floats, rounds: list[Round], flats: list[Flat], out: Floats,
                 offset: float) -> None:
        into = -out
        seed = np.eye(3)[int(np.argmin(np.abs(into)))]
        across = seed - (seed @ into) * into
        # The largest flat beside the face says how a square body stands.
        beside = [f for f in flats if abs(f.out @ into) < 1e-3]
        if beside:
            across = max(beside, key=lambda f: f.area).out
            across = across - (across @ into) * into
        across = across / np.linalg.norm(across)
        self.turn = np.array([across, np.cross(into, across), into])
        self.at = out * offset
        self.triangles = self._local(corners)
        self.rods = [self._rod(r) for r in rounds if abs(r.way @ into) > 1 - SAME_WAY]
        self.flats = [(self.turn @ f.out, self._local(f.corners), f.area) for f in flats]
        heights = self.triangles[:, :, 2]
        self.lows, self.highs = heights.min(axis=1), heights.max(axis=1)
        self.share = 1.0

    def _local(self, points: Floats) -> Floats:
        return (points - self.at) @ self.turn.T

    def _rod(self, r: Round) -> Rod:
        foot = self._local(r.foot)
        up = float(self.turn[2] @ r.way)
        ends = sorted((foot[2] + up * r.low, foot[2] + up * r.high))
        return Rod(float(foot[0]), float(foot[1]), r.d, r.hollow, float(ends[0]), float(ends[1]),
                   r.turn)

    def _section(self, z: float) -> Floats:
        """The points where the plane at `z` crosses the triangles' sides."""
        some = self.triangles[(self.lows < z) & (self.highs > z)]
        found = []
        for i, j in ((0, 1), (1, 2), (2, 0)):
            a, b = some[:, i], some[:, j]
            crossed = (a[:, 2] - z) * (b[:, 2] - z) < 0
            a, b = a[crossed], b[crossed]
            share = (z - a[:, 2]) / (b[:, 2] - a[:, 2])
            found.append(a[:, :2] + share[:, None] * (b[:, :2] - a[:, :2]))
        return np.concatenate(found)

    def outline(self) -> dict[str, Any]:
        """The box round all of the component, as it stands here."""
        points = self.triangles.reshape(-1, 3)
        return _outline(points.min(axis=0), points.max(axis=0))

    def _slabs(self) -> list[Slab]:
        """What lies between each two heights at which something ends."""
        low, high = float(self.lows.min()), float(self.highs.max())
        heights = [(area, float(points[:, 2].mean())) for out, points, area in self.flats
                   if abs(out[2]) > 1 - SAME_WAY]
        heights += [(r.d, z) for r in self.rods for z in (r.low, r.high)]
        levels = [low, high, 0.0]
        for _, z in sorted(heights, key=lambda h: (-h[0], h[1])):
            if len(levels) >= CUTS:
                break
            if low < z < high and all(abs(z - level) > SAME_MM for level in levels):
                levels.append(z)
        levels.sort()
        slabs = []
        for a, b in itertools.pairwise(levels):
            if b - a < SAME_MM / 2:
                continue
            met = [m for share in (0.1, 0.3, 0.5, 0.7, 0.9)
                   if len(m := self._section(a + share * (b - a)))]
            if not met:
                continue
            # The middle one of the cuts, since a cable that leaves the body
            # there widens only some.
            lows = np.sort([m.min(axis=0) for m in met], axis=0)[len(met) // 2]
            highs = np.sort([m.max(axis=0) for m in met], axis=0)[len(met) // 2]
            slabs.append(Slab(a, b, (float(lows[0]), float(highs[0])),
                              (float(lows[1]), float(highs[1]))))
        return slabs

    def measured(self) -> dict[str, Any] | None:
        slabs = self._slabs()
        main = max(slabs, key=lambda s: s.size[0] * s.size[1] * (s.high - s.low), default=None)
        if main is None or min(main.size) <= 0:
            return None
        body = self._can(main) or self._box(main)
        wide, deep = body.wide, body.deep
        low, high = self._ends(slabs, main, wide, deep)
        ears = self._ears(slabs, body, high)
        if ears is None and low < 0:
            # A wide boss is none of the body: what stands below the face has
            # to be about as wide.
            low = self._ends(slabs, main, wide, deep, SUNK_SHARE)[0]
        if low > 0 or high <= 0:
            return None
        low = 0.0 if low > -SAME_MM else low
        if not body.round:
            body = self._covering(body, slabs, low, high)
        shaft = self._shaft(body, low, high)
        boss = self._boss(body, shaft) if low == 0 else None
        holes, odd = self._holes(body, shaft)
        if not (body.round or shaft or holes or ears):
            # Nothing says how it is mounted, so it lies there with all that
            # stands on it or under it, such as the chips on a board.
            low, high = 0.0, self._stack(slabs, body, low, high)
        turned = self._along(body, shaft, holes)
        self.share = self._share(body, low, high)
        return self._told(turned, body, (low, high), ears, boss, shaft, holes, odd)

    # The body.

    def _share(self, body: _Body, low: float, high: float) -> float:
        """How much of the component's surface the body holds. Cables and a
        shaft are little of it, and what stands beside a chip is much."""
        middles = self.triangles.mean(axis=1)
        across = np.abs(middles[:, :2] - (body.x, body.y))
        within = ((across[:, 0] <= body.wide / 2 + SAME_MM)
                  & (across[:, 1] <= body.deep / 2 + SAME_MM)
                  & (middles[:, 2] >= low - SAME_MM) & (middles[:, 2] <= high + SAME_MM))
        areas = np.linalg.norm(_areas(self.triangles), axis=1)
        return float(areas[within].sum() / areas.sum())

    def _can(self, main: Slab) -> _Body | None:
        """The round body whose side `main` cuts, or None for a square one."""
        across = max(main.size)
        rods = [r for r in self.rods if not r.hollow and r.turn >= MOST
                and r.low < main.high - SAME_MM and r.high > main.low + SAME_MM
                and r.d >= BODY_SHARE * across]
        if not rods:
            return None
        # A box has rods as round corners, but none that wide; a wire beside a
        # can makes the cut wider than the can is.
        can = max(rods, key=lambda r: (r.d, r.high - r.low))
        return _Body(can.x, can.y, can.d, can.d, True)

    def _box(self, main: Slab) -> _Body:
        """The square body `main` cuts, between its largest flat sides."""
        x0, y0 = (-self._edge(i, -1.0, -low, high - low)
                  for i, (low, high) in enumerate((main.x, main.y)))
        x1, y1 = (self._edge(i, 1.0, high, high - low)
                  for i, (low, high) in enumerate((main.x, main.y)))
        return _Body((x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0, False)

    def _edge(self, axis: int, sign: float, end: float, size: float) -> float:
        """How far the body reaches along `sign` times an axis: to its flat
        side there, or to the `end` of the cut where only a label or a sleeve
        lies over that side, or none is near."""
        sides = [(float((points[:, axis] * sign).max()), area)
                 for out, points, area in self.flats
                 if sign * out[axis] > math.cos(math.radians(DRAFT_DEG))]
        least = SIDE_SHARE * max((area for _, area in sides), default=0.0)
        far = max((at for at, area in sides if area >= least
                   and -PLUG_SHARE * size < at - end < LABEL_SHARE * size), default=end)
        return far if far < end - LABEL_SHARE * size else max(far, end)

    def _covering(self, body: _Body, slabs: list[Slab], low: float, high: float) -> _Body:
        """A square body with the label or sleeve that lies over it at any
        height from `low` to `high`."""
        ends = []
        for middle, size, which in ((body.x, body.wide, 0), (body.y, body.deep, 1)):
            least, most = middle - size / 2, middle + size / 2
            for slab in slabs:
                if slab.low < low - SAME_MM or slab.high > high + SAME_MM:
                    continue
                a, b = slab.x if which == 0 else slab.y
                if 0 < middle - size / 2 - a <= LABEL_SHARE * size:
                    least = min(least, a)
                if 0 < b - middle - size / 2 <= LABEL_SHARE * size:
                    most = max(most, b)
            ends.append((least, most))
        (x0, x1), (y0, y1) = ends
        return _Body((x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0, False)

    def _ends(self, slabs: list[Slab], main: Slab, wide: float, deep: float,
              share: float = BODY_SHARE) -> tuple[float, float]:
        """Where the body begins and ends: on from `main` in both directions,
        as long as the cuts are about as large."""
        at = slabs.index(main)
        first = last = at

        def holds(slab: Slab, share: float) -> bool:
            return slab.size[0] >= share * wide and slab.size[1] >= share * deep

        while first > 0 and holds(slabs[first - 1],
                                  share if slabs[first - 1].high <= SAME_MM else BODY_SHARE):
            first -= 1
        while last + 1 < len(slabs) and holds(slabs[last + 1], BODY_SHARE):
            last += 1
        return slabs[first].low, slabs[last].high

    def _stack(self, slabs: list[Slab], body: _Body, low: float, high: float) -> float:
        """How tall the body is with everything that lies over or under it and
        does not reach out beside it, as a cable does."""
        def within(slab: Slab) -> bool:
            return (slab.x[0] >= body.x - body.wide / 2 - SAME_MM
                    and slab.x[1] <= body.x + body.wide / 2 + SAME_MM
                    and slab.y[0] >= body.y - body.deep / 2 - SAME_MM
                    and slab.y[1] <= body.y + body.deep / 2 + SAME_MM)

        for slab in slabs:
            if slab.low >= high - SAME_MM and slab.low <= high + SAME_MM and within(slab):
                high = slab.high
        for slab in reversed(slabs):
            if slab.high <= low + SAME_MM and slab.high >= low - SAME_MM and within(slab):
                low = slab.low
        return high - low

    def _ears(self, slabs: list[Slab], body: _Body, high: float) -> tuple[float, float, float] | None:
        """The ears on the mounting face: how long and wide over both, and how
        thick."""
        wide: list[Slab] = []
        for slab in slabs:
            if slab.low < -SAME_MM / 2:
                continue
            stands_out = (slab.size[0] > body.wide + EARS_MM or slab.size[1] > body.deep + EARS_MM)
            if not stands_out or slab.low > (wide[-1].high if wide else 0.0) + SAME_MM:
                break
            wide.append(slab)
        if not wide or wide[-1].high > high / 2 + SAME_MM and wide[-1].high > 0.8 * high:
            return None
        # The plate itself: ribs on it are narrower.
        plate = [s for s in wide if s.size[0] >= 0.9 * wide[0].size[0]
                 and s.size[1] >= 0.9 * wide[0].size[1]]
        # The body may be the wider one across the ears, so only what lies
        # beside it says how wide they are.
        met = self._section((wide[0].low + wide[0].high) / 2)
        off = np.abs(met - (body.x, body.y))
        beside = off[(off[:, 0] > body.wide / 2 + EARS_MM / 4)
                     | (off[:, 1] > body.deep / 2 + EARS_MM / 4)]
        if len(beside) == 0:
            return None
        length, width = 2 * beside.max(axis=0)
        return float(max(length, 0.0)), float(width), plate[-1].high

    # What stands out of it.

    def _shaft(self, body: _Body, low: float, high: float) -> _Shaft | None:
        """The rod that comes out of the component: through the mount, or else
        out of the far end."""
        lowest, highest = float(self.lows.min()), float(self.highs.max())
        for side, end, start in (("mount", lowest, low), ("away", highest, high)):
            if abs(end - start) < SHAFT_MM:
                continue
            # From the mounting face, or from the far end of the body.
            length = abs(end) if side == "mount" else end - start
            rods = [r for r in self.rods if not r.hollow and r.turn >= MOST
                    and r.d < BODY_SHARE * min(body.wide, body.deep)
                    and abs((r.low if side == "mount" else r.high) - end) <= BEVEL_MM]
            if rods:
                rod = min(rods, key=lambda r: (round(math.hypot(r.x - body.x, r.y - body.y), 2)
                                               if body.round else 0.0, r.d))
                made = _Shaft(rod.x, rod.y, rod.d, length, side, None)
                return replace(made, flat=self._flat_of(made, end))
            splined = self._splined(end, length, side, body)
            if splined is not None:
                return splined
        return None

    def _splined(self, end: float, length: float, side: str, body: _Body) -> _Shaft | None:
        """A shaft with teeth, as a servo has: about as wide as it is deep."""
        into = 1.0 if side == "mount" else -1.0
        met = self._section(end + into * min(length, 4.0) * 0.4)
        if len(met) < 12:
            return None
        low, high = met.min(axis=0), met.max(axis=0)
        wide, deep = high - low
        if abs(wide - deep) > 0.05 * wide or wide >= BODY_SHARE * min(body.wide, body.deep):
            return None
        x, y = (low + high) / 2
        # Round, and not the four corners of a square plug.
        off = met - (x, y)
        sectors = np.unique(np.floor(np.arctan2(off[:, 1], off[:, 0]) / math.tau * 12))
        if np.linalg.norm(off, axis=1).max() > 0.55 * wide or len(sectors) < 10:
            return None
        return _Shaft(float(x), float(y), float(max(wide, deep)), length, side, None)

    def _flat_of(self, shaft: _Shaft, end: float) -> tuple[float, float] | None:
        """Across the flat of a shaft and how far it runs from the end. A
        shaft with two flats has none that a spec can say."""
        found = []
        for out, points, _ in self.flats:
            if abs(out[2]) > 1e-3:
                continue
            off = points - (shaft.x, shaft.y, 0.0)
            away = float((off @ out).mean())
            if not shaft.d / 4 < away < shaft.d / 2 - 0.02:
                continue
            # It goes across the whole shaft, and to its end.
            across = np.abs(off @ np.cross(out, (0.0, 0.0, 1.0))).max()
            whole = math.sqrt(shaft.d ** 2 / 4 - away ** 2)
            heights = np.abs(points[:, 2] - end)
            if abs(across - whole) <= 0.1 * shaft.d and heights.min() <= BEVEL_MM:
                found.append((shaft.d / 2 + away, float(heights.max())))
        return found[0] if len(found) == 1 else None

    def _boss(self, body: _Body, shaft: _Shaft | None) -> tuple[float, float] | None:
        """The round step round the shaft: as wide and as high as all of its
        steps, so that the mount leaves room for each."""
        if shaft is not None and shaft.side != "mount":
            return None
        x, y = (shaft.x, shaft.y) if shaft else (body.x, body.y)
        steps = [r for r in self.rods if not r.hollow and r.turn >= MOST and r.near(x, y)
                 and r.low < -BOSS_MM and r.high <= BEVEL_MM * 4
                 and r.d < 0.95 * min(body.wide, body.deep)
                 and (shaft is None or r.d > shaft.d + 0.5)]
        if not steps:
            return None
        return max(r.d for r in steps), -min(r.low for r in steps)

    # The holes.

    def _crossed(self, x: float, y: float) -> Floats:
        """The heights at which the line along Z through `x`, `y` meets the
        surface."""
        flat = self.triangles[:, :, :2] - (x, y)
        a, b, c = flat[:, 0], flat[:, 1], flat[:, 2]

        def cross(p: Floats, q: Floats) -> Floats:
            return p[:, 0] * q[:, 1] - p[:, 1] * q[:, 0]

        u, v, w = cross(b, c), cross(c, a), cross(a, b)
        whole = u + v + w
        inside = (np.minimum(np.minimum(u, v), w) >= 0) | (np.maximum(np.maximum(u, v), w) <= 0)
        inside &= np.abs(whole) > 1e-12
        heights = self.triangles[inside][:, :, 2]
        shares = np.stack([u, v, w], axis=1)[inside] / whole[inside][:, None]
        return np.sort((heights * shares).sum(axis=1))

    def _covered(self, hole: Rod) -> bool:
        """Whether something stands before the face at a hole, so that no screw gets
        there: the wall of the case before one inside. A cable that hangs
        there does not count."""
        ring = [(hole.x, hole.y)] + [
            (hole.x + hole.d * math.cos(math.tau * i / 8), hole.y + hole.d * math.sin(math.tau * i / 8))
            for i in range(8)]
        return sum(bool((self._crossed(x, y) < -SAME_MM).any()) for x, y in ring) >= 6

    def _holes(self, body: _Body, shaft: _Shaft | None) -> tuple[list[_Holes], int]:
        """The mounting holes in groups a spec can say, and how many holes are
        in none."""
        walls = sorted((r for r in self.rods if r.hollow and r.turn >= OPEN
                        and HOLES_MM[0] <= r.d <= HOLES_MM[1] and r.high - r.low >= LAND_MM),
                       key=lambda r: (r.low, r.d))
        found: list[Rod] = []
        floors: list[float] = []
        for rod in walls:
            if (not -SAME_MM <= rod.low <= BEVEL_MM or rod.near(body.x, body.y)
                    or (shaft and rod.near(shaft.x, shaft.y))
                    or any(rod.near(f.x, f.y) for f in found) or self._covered(rod)):
                continue
            floor = rod.high
            for on in walls:
                if on.near(rod.x, rod.y) and -SAME_MM <= on.low - floor <= BEVEL_MM:
                    floor = on.high
                    if on.d < COUNTERBORE * rod.d:
                        rod = on
            found.append(rod)
            floors.append(floor)
        groups: list[tuple[float, float, bool, list[tuple[float, float]]]] = []
        for rod, floor in zip(found, floors, strict=True):
            x, y = rod.x, rod.y
            beyond = self._crossed(x, y)
            # A drilled hole ends in a cone, about a third as deep as wide.
            through = not ((beyond >= floor - SAME_MM) & (beyond <= floor + rod.d / 2)).any()
            for d, depth, open_, places in groups:
                if (abs(d - rod.d) <= SAME_MM / 2 and abs(depth - rod.high) <= SAME_MM
                        and open_ == through):
                    places.append((x - body.x, y - body.y))
                    break
            else:
                groups.append((rod.d, rod.high, through, [(x - body.x, y - body.y)]))
        made: list[_Holes] = []
        odd = 0
        for d, depth, through, places in groups:
            patterns, left = _patterns(places, square=not body.round)
            made += [_Holes(d, depth, through, p) for p in patterns]
            odd += left
        made.sort(key=lambda h: (-h.pattern.count, h.pattern.reach, h.d))
        return made, odd

    # The frame of the spec.

    def _along(self, body: _Body, shaft: _Shaft | None, holes: list[_Holes]) -> float:
        """How far the spec's X is turned from this frame's, in degrees: along
        the length of a square body and towards its shaft, or to the first
        hole of a round one."""
        if body.round:
            on_circle = [h for h in holes if h.pattern.first is not None]
            return on_circle[0].pattern.first or 0.0 if on_circle else 0.0
        turn = 0.0 if body.wide >= body.deep - SAME_MM else 90.0
        if shaft is not None:
            x, y = shaft.x - body.x, shaft.y - body.y
            if abs(body.wide - body.deep) <= SAME_MM and abs(y) > max(abs(x), SAME_MM):
                turn = 90.0
            if (x if turn == 0 else y) < -SAME_MM:
                turn += 180.0
        return turn

    def _told(self, turn: float, body: _Body, ends: tuple[float, float],
              ears: tuple[float, float, float] | None, boss: tuple[float, float] | None,
              shaft: _Shaft | None, holes: list[_Holes], odd: int) -> dict[str, Any]:
        """The answer, in the spec's frame."""
        low, high = ends
        quarter = turn % 180 == 90
        tall = _mm(high - low)
        told: dict[str, Any] = {}
        if body.round:
            told["body"] = {"shape": "cylinder", "diameter_mm": _mm(body.wide), "length_mm": tall}
        else:
            along, across = (body.deep, body.wide) if quarter else (body.wide, body.deep)
            told["body"] = {"shape": "box", "length_mm": _mm(along), "width_mm": _mm(across),
                            "height_mm": tall}
        if low < 0:
            told["body"]["sinks_mm"] = _mm(-low)
        if ears is not None:
            long, wide, thick = ears
            told["ears"] = {"length_mm": _mm(wide if quarter else long),
                            "width_mm": _mm(long if quarter else wide), "thickness_mm": _mm(thick)}
        if boss is not None:
            told["boss"] = {"diameter_mm": _mm(boss[0]), "height_mm": _mm(boss[1])}
        if shaft is not None:
            x, y = _turned(shaft.x - body.x, shaft.y - body.y, -turn)
            if abs(y) <= 2 * SAME_MM:
                told["shaft"] = {"diameter_mm": _mm(shaft.d), "length_mm": _mm(shaft.length),
                                 "side": shaft.side}
                if abs(x) > SAME_MM:
                    told["shaft"]["offset_mm"] = _mm(x)
                if shaft.flat is not None:
                    told["shaft"]["flat_mm"] = _mm(shaft.flat[0])
                    told["shaft"]["flat_length_mm"] = _mm(min(shaft.flat[1], shaft.length))
            else:
                # A spec has the shaft on the line along its length.
                told["shaft_aside"] = True
        elif (bore := self._bore(body)) is not None:
            told["bore"] = {"diameter_mm": _mm(bore)}
        told["holes"] = [h.told(turn, quarter) for h in holes]
        if odd:
            told["odd_holes"] = odd
        return told

    def _bore(self, body: _Body) -> float | None:
        """The hole through the middle that sits on a shaft."""
        inner = [r.d for r in self.rods if r.hollow and r.turn >= WHOLE and r.near(body.x, body.y)
                 and r.d < 0.9 * min(body.wide, body.deep)]
        if not inner or len(self._crossed(body.x, body.y)) > 0:
            return None
        return min(inner)


@dataclass(frozen=True)
class _Body:
    """The middle of the body and its size along this frame's X and Y."""

    x: float
    y: float
    wide: float
    deep: float
    round: bool


@dataclass(frozen=True)
class _Shaft:
    x: float
    y: float
    d: float
    length: float
    side: str
    # Across the flat, and how long it is.
    flat: tuple[float, float] | None


@dataclass(frozen=True)
class _Pattern:
    """Holes round the middle: on a circle, with the angle of the first one,
    or in a rectangle of `apart`."""

    count: int
    # How far from the middle a hole is.
    reach: float
    first: float | None
    apart: tuple[float, float] | None


@dataclass(frozen=True)
class _Holes:
    d: float
    depth: float
    through: bool
    pattern: _Pattern

    def told(self, turn: float, quarter: bool) -> dict[str, Any]:
        said: dict[str, Any] = {"d_mm": _mm(self.d), "depth_mm": _mm(self.depth),
                                "through": self.through}
        p = self.pattern
        if p.apart is None:
            said |= {"pitch_circle_mm": _mm(2 * p.reach), "count": p.count}
            step = 360 / p.count
            first = ((p.first or 0.0) - turn) % step
            if min(first, step - first) * math.radians(1) * p.reach > SAME_MM / 2:
                said["first_deg"] = round(first, 2) + 0.0
            return said
        x, y = reversed(p.apart) if quarter else p.apart
        return said | {name: _mm(v) for name, v in (("spacing_x_mm", x), ("spacing_y_mm", y))
                       if v > SAME_MM}


def _turned(x: float, y: float, deg: float) -> tuple[float, float]:
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    return c * x - s * y, s * x + c * y


def _patterns(places: list[tuple[float, float]], square: bool) -> tuple[list[_Pattern], int]:
    """`places` round the middle in patterns that hold all of them, or as many
    as can be, and how many are left. A `square` body has its holes in a
    rectangle where both would do."""
    made: list[_Pattern] = []
    left = sorted(places, key=lambda p: (round(math.hypot(*p), 1), math.atan2(p[1], p[0])))

    def taken(wanted: list[tuple[float, float]]) -> list[int] | None:
        """Which of `left` stand at `wanted`, or None when one is missing."""
        found = [next((i for i, p in enumerate(left) if math.dist(p, w) <= 1.5 * SAME_MM), -1)
                 for w in wanted]
        return found if -1 not in found and len(set(found)) == len(wanted) else None

    def take(pattern: _Pattern, those: list[int]) -> None:
        made.append(pattern)
        for i in sorted(those, reverse=True):
            del left[i]

    def rectangles() -> None:
        for x, y in list(left):
            wide, deep = 2 * abs(x), 2 * abs(y)
            if wide <= SAME_MM or deep <= SAME_MM:
                wanted = [(x, y), (-x, -y)]
            else:
                wanted = [(-x, -y), (x, -y), (x, y), (-x, y)]
            those = taken(wanted)
            if those is not None and math.hypot(x, y) > SAME_MM:
                apart = (wide if wide > SAME_MM else 0.0, deep if deep > SAME_MM else 0.0)
                take(_Pattern(len(wanted), math.hypot(x, y), None, apart), those)

    def circles() -> None:
        for count in range(min(len(left), 24), 1, -1):
            for x, y in list(left):
                if math.hypot(x, y) <= SAME_MM:
                    continue
                wanted = [_turned(x, y, 360 / count * i) for i in range(count)]
                those = taken(wanted)
                if those is not None:
                    reach = float(np.mean([math.hypot(*left[i]) for i in those]))
                    first = min(math.degrees(math.atan2(left[i][1], left[i][0])) % 360
                                for i in those)
                    take(_Pattern(count, reach, first, None), those)

    for step in (rectangles, circles) if square else (circles, rectangles):
        step()
    return made, len(left)


def _outline(low: Floats, high: Floats) -> dict[str, Any]:
    """A box round everything, with its longer side first."""
    long, wide, tall = high - low
    if wide > long:
        long, wide = wide, long
    return {"body": {"shape": "box", "length_mm": _mm(long), "width_mm": _mm(wide),
                     "height_mm": _mm(tall)}, "holes": []}


def _mm(value: float) -> float:
    """A length to a thousandth of a millimetre."""
    return round(float(value), 3) + 0.0

