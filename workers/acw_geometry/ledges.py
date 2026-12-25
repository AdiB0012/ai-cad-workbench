"""Which roofs are ledges too narrow to need support (F-504).

A slicer draws an outline as lines side by side. Where a layer juts out by no
more than a line or two, those lines hold on to the ones beside them, which
lie on the layer below. So a roof (`roofs.py`) prints by itself when it is
narrow, whatever its angle and however long it is:

- no place of it lies further than `max_ledge_mm` from what holds it. That
  is measured along the layer, seen from above. Past a corner of what holds
  it, a place counts by how far it lies out square to either side, since the
  lines turn the corner there;
- and no edge of it hangs free all round further out than `max_rim_mm`. The
  line along such an edge, as round the head of a mushroom, meets the layer
  below nowhere. A ledge on one side of a part ends on the wall, and its
  lines start and end there.

A ledge just above another one, as in stairs upside down, stands on nothing
that holds: where the wall between the two is lower than the upper one is
wide, the upper one counts from what holds the lower one. At a height of its
width the stairs lean 45 degrees, which prints.

The mesh cuts a round edge into straight lines, which would make a round
ledge up to the mesh's deflection wider or narrower than it is. Each line
carries how far the edge bulges out of it, so what is measured follows the
edge.
"""

from __future__ import annotations

import math
from collections.abc import Iterator
from dataclasses import dataclass

import numpy as np

from acw_geometry.skin import groups

# A ledge past its limit by less than this, in mm, is at the limit: what is
# left between a round edge and the lines drawn along it.
SLACK_MM = 1e-3
# Lengths below this, in mm, are rounding.
TINY_MM = 1e-6
# Ends of lines this close, in mm, are one point.
JOINED_MM = 1e-5
# What holds a ledge has a corner where it turns by more than this, in
# degrees. The mesh of a round edge turns by at most 20 at each point.
CORNER_DEG = 30.0
# A piece of a roof this small, in mm, needs no closer look.
FINE_MM = 0.05
# A roof whose pieces are cut more often than this is taken for no ledge, so
# that a check ends. A ceiling over nearly 10,000 thin posts takes as many.
MAX_CUTS = 1_000_000
# How many distances are worked out at a time.
AT_ONCE = 1_000_000
# About how many points are held against the sides near them at a time.
BLOCK = 64
# No lines.
NONE = np.zeros(0, dtype=np.int64)


@dataclass(frozen=True)
class Lines:
    """The lines around roofs, seen from above."""

    # Where each starts and ends, and its height there.
    ends: np.ndarray
    heights: np.ndarray
    # How far the edge lies off the middle of the line, and which way.
    bulge: np.ndarray
    # Whether the part holds the roof there, and which roof it is.
    held: np.ndarray
    roof: np.ndarray

    def only(self, some: np.ndarray) -> Lines:
        return Lines(self.ends[some], self.heights[some], self.bulge[some], self.held[some], self.roof[some])

    def cut(self, into: np.ndarray) -> Lines:
        """Each line cut `into` so many pieces along its edge."""
        which = np.repeat(np.arange(len(into)), into)
        first = np.repeat(np.cumsum(into) - into, into)
        low = (np.arange(len(which)) - first) / into[which]
        high = (np.arange(len(which)) - first + 1) / into[which]
        a, b, bulge = self.ends[which, :2], self.ends[which, 2:], self.bulge[which]
        z = self.heights[which]

        def at(share: np.ndarray) -> np.ndarray:
            t = share[:, None]
            return np.asarray(a + t * (b - a) + 4.0 * t * (1.0 - t) * bulge)

        # A piece of a flat arc is flatter by the square of its share.
        flatter = ((high - low) ** 2)[:, None]
        return Lines(np.concatenate([at(low), at(high)], axis=1),
                     np.stack([z[:, 0] + share * (z[:, 1] - z[:, 0]) for share in (low, high)], axis=1),
                     bulge * flatter, self.held[which], self.roof[which])

    def drawn(self) -> Lines:
        """The lines cut so finely that they follow their edges."""
        stray = np.hypot(self.bulge[:, 0], self.bulge[:, 1])
        return self.cut(np.maximum(np.ceil(np.sqrt(2.0 * stray / SLACK_MM)), 1.0).astype(np.int64))

    def points(self) -> np.ndarray:
        return np.concatenate([self.ends[:, :2], self.ends[:, 2:]])

    @staticmethod
    def joined(parts: list[Lines]) -> Lines:
        return Lines(*(np.concatenate([getattr(part, name) for part in parts])
                       for name in ("ends", "heights", "bulge", "held", "roof")))


class Ledges:
    """Says of each roof whether it is a ledge that prints by itself."""

    def __init__(self, lines: Lines, pieces: np.ndarray, piece_roof: np.ndarray,
                 max_ledge_mm: float, max_rim_mm: float) -> None:
        """`pieces` are the triangles of the roofs, seen from above, each
        with the roof it belongs to."""
        self._max_ledge = max_ledge_mm
        self._max_rim = max_rim_mm
        self._lines = lines
        self._pieces = pieces
        # Which of them belong to each roof, so that none is looked for among
        # those of all the others.
        self._pieces_of = _by_roof(piece_roof, np.arange(len(piece_roof)))
        self._held_of = _by_roof(lines.roof, np.flatnonzero(lines.held))
        self._free_of = _by_roof(lines.roof, np.flatnonzero(~lines.held))
        # The box around the free lines of each roof: across, along and up.
        self._edged = np.array(sorted(self._free_of), dtype=np.int64)
        boxes = [_box(lines.only(self._free_of[int(roof)])) for roof in self._edged]
        self._boxes = np.array(boxes).reshape(-1, 2, 3)
        # What holds the roofs that stand on another ledge.
        self._below: dict[int, Lines] = {}

    def narrow(self) -> set[int]:
        """The roofs that print by themselves."""
        found = set()
        heights = {roof: float(self._lines.heights[self._held_of[roof]].min())
                   for roof in self._pieces_of if roof in self._held_of}
        # From the lowest up: one that stands on another comes after it.
        for roof in sorted(heights, key=lambda r: (heights[r], r)):
            held = self._held(roof)
            wide = self._width(roof, held)
            if wide is None:
                continue
            low = self._standing_low(roof, held, wide)
            if low is not None:
                self._below[roof] = held = low
                if not len(held.ends) or self._width(roof, held) is None:
                    continue
            if not self._floats(roof, held):
                found.add(roof)
        return found

    def _held(self, roof: int) -> Lines:
        return self._lines.only(self._held_of.get(roof, NONE))

    def _free(self, roof: int) -> Lines:
        return self._lines.only(self._free_of.get(roof, NONE))

    def _width(self, roof: int, held: Lines) -> float | None:
        """How far `roof` reaches from the lines `held`, or None when that is
        more than a ledge may."""
        most = self._max_ledge + SLACK_MM
        pieces = self._pieces[self._pieces_of[roof]]
        free = self._free(roof)
        around = _Sides(held.drawn(), most)
        points = np.unique(np.concatenate([free.drawn().points(), pieces.reshape(-1, 2)]), axis=0)
        # Most roofs that are too wide show it at the first few points.
        if float(around.off(points[::max(1, len(points) // 32)]).max()) > most:
            return None
        width = float(around.off(points).max())
        if width > most:
            return None
        # The points say nothing of a place between them, as in the middle of
        # a ceiling that is held all round. The lines of the mesh lie off the
        # edge by the bulge, so that much is no width.
        every = Lines.joined([free, held])
        most += float(np.hypot(every.bulge[:, 0], every.bulge[:, 1]).max())
        around, whole = _Sides(held.drawn(), most), _Sides(held, most)
        middles = (pieces + pieces[:, [1, 2, 0]]).reshape(-1, 2) / 2.0
        width = max(width, float(around.off(middles).max()))
        cut = 0
        while width <= most and len(pieces):
            # A side is as far from all of a piece as from its furthest
            # corner, at most.
            pieces = pieces[whole.off(pieces.reshape(-1, 2), 3) > most]
            side = pieces[:, [1, 2, 0]] - pieces
            length = np.hypot(side[:, :, 0], side[:, :, 1])
            longest = length.argmax(axis=1)
            large = length.max(axis=1, initial=0.0) > FINE_MM
            pieces, longest = pieces[large], longest[large]
            cut += len(pieces)
            if cut > MAX_CUTS:
                return None
            row = np.arange(len(pieces))
            a, b = pieces[row, longest], pieces[row, (longest + 1) % 3]
            c, middle = pieces[row, (longest + 2) % 3], (a + b) / 2.0
            width = max(width, float(around.off(middle).max(initial=0.0)))
            pieces = np.concatenate([np.stack([a, middle, c], axis=1), np.stack([middle, b, c], axis=1)])
        return width if width <= most else None

    def _standing_low(self, roof: int, held: Lines, wide: float) -> Lines | None:
        """What holds `roof`, which is `wide`, where a part of the lines
        `held` stands on a ledge less than that below it; None where none
        does."""
        low, high = _box(held)
        near = ((self._edged != roof)
                & (self._boxes[:, 0, :2] <= high[:2] + wide).all(axis=1)
                & (self._boxes[:, 1, :2] >= low[:2] - wide).all(axis=1)
                & (self._boxes[:, 0, 2] < high[2]) & (self._boxes[:, 1, 2] > low[2] - wide))
        if not near.any():
            return None
        edges = Lines.joined([self._free(int(other)) for other in self._edged[near]]).drawn()
        length = np.hypot(held.ends[:, 2] - held.ends[:, 0], held.ends[:, 3] - held.ends[:, 1])
        parts = held.cut(np.maximum(np.ceil(length / max(wide, FINE_MM * 10.0)), 1.0).astype(np.int64))
        height = parts.heights.mean(axis=1)
        stands, under = np.ones(len(height), dtype=bool), np.zeros(len(edges.ends), dtype=bool)
        below = _Sides(edges, wide)
        for some, sides, off, share in below.nearest((parts.ends[:, :2] + parts.ends[:, 2:]) / 2.0):
            z = edges.heights[sides]
            drop = height[some][:, None] - (z[:, 0] + share * (z[:, 1] - z[:, 0]))
            # The wall between them leans no more than prints by itself.
            rests = (drop > SLACK_MM) & (drop < wide - SLACK_MM) & (off <= drop + SLACK_MM)
            stands[some] = ~rests.any(axis=1)
            under[sides[rests.any(axis=0)]] = True
        if bool(stands.all()):
            return None
        return Lines.joined([parts.only(stands),
                             *(self._below.get(int(r), self._held(int(r))) for r in np.unique(edges.roof[under]))])

    def _floats(self, roof: int, held: Lines) -> bool:
        """Whether an edge of `roof` hangs free all round, further from the
        lines `held` than a rim may."""
        free = self._free(roof)
        if not len(free.ends):
            return False
        most = self._max_rim + SLACK_MM
        run = _runs(free)
        drawn = held.drawn()
        sides, ends = _Sides(drawn, most), drawn.points()
        for number in np.unique(run):
            rim = free.only(run == number).drawn()
            if not (sides.within(rim.points()) or _Sides(rim, most).within(ends)):
                return True
        return False


class _Sides:
    """The straight sides that hold a roof, to measure from. What lies further
    from one than `reach_mm` is too far to tell how far."""

    def __init__(self, lines: Lines, reach_mm: float) -> None:
        self._at = lines.ends[:, :2]
        step = lines.ends[:, 2:] - self._at
        self._length = np.hypot(step[:, 0], step[:, 1])
        short = self._length <= TINY_MM
        self._way = np.where(short[:, None], (1.0, 0.0), step / np.where(short, 1.0, self._length)[:, None])
        self._corner = _corners(lines.ends, self._way)
        self._reach = reach_mm
        # A place square off a corner lies further from it than it counts.
        grown = reach_mm * math.sqrt(2.0) + SLACK_MM
        self._low = np.minimum(self._at, lines.ends[:, 2:]) - grown
        self._high = np.maximum(self._at, lines.ends[:, 2:]) + grown

    def off(self, points: np.ndarray, each: int = 1) -> np.ndarray:
        """How far out the furthest of every `each` points lies, from the side
        where that is least: infinite where it is further than the reach."""
        found = np.full(len(points) // each, np.inf)
        for some, sides in self._near(points, each):
            of = points.reshape(-1, each, 2)[some].reshape(-1, 2)
            along, across = self._split(of, sides)
            past = self._past(along, sides)
            corner = np.where(along < 0.0, self._corner[sides, 0], self._corner[sides, 1])
            off = np.where(corner, np.maximum(across, past), np.hypot(across, past))
            found[some] = off.reshape(-1, each, len(sides)).max(axis=1).min(axis=1)
        return found

    def nearest(self, points: np.ndarray) -> Iterator[tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]]:
        """Some of the `points` at a time, the sides near them, the plain
        distance from each point to each side, and where on the side it is
        met, as a share of its length."""
        for some, sides in self._near(points):
            along, across = self._split(points[some], sides)
            share = np.clip(along / np.maximum(self._length[sides], TINY_MM), 0.0, 1.0)
            yield some, sides, np.hypot(across, self._past(along, sides)), share

    def within(self, points: np.ndarray) -> bool:
        """Whether any of `points` lies within the reach of a side."""
        return any(bool((off <= self._reach).any()) for _, _, off, _ in self.nearest(points))

    def _near(self, points: np.ndarray, each: int = 1) -> Iterator[tuple[np.ndarray, np.ndarray]]:
        """The `points`, every `each` of them as one, in blocks that lie side
        by side, and the sides that may be within reach of a block. A block
        with no such side is left out."""
        first = points[::each]
        for some in _blocks(first, self._reach):
            low, high = first[some].min(axis=0), first[some].max(axis=0)
            sides = np.flatnonzero((self._low[:, 0] <= high[0]) & (self._high[:, 0] >= low[0])
                                   & (self._low[:, 1] <= high[1]) & (self._high[:, 1] >= low[1]))
            if not len(sides):
                continue
            count = max(1, AT_ONCE // (each * len(sides)))
            for i in range(0, len(some), count):
                yield some[i:i + count], sides

    def _past(self, along: np.ndarray, sides: np.ndarray) -> np.ndarray:
        return np.asarray(np.maximum(np.maximum(-along, along - self._length[sides]), 0.0))

    def _split(self, points: np.ndarray, sides: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
        at, way = self._at[sides], self._way[sides]
        x = points[:, 0][:, None] - at[:, 0]
        y = points[:, 1][:, None] - at[:, 1]
        return x * way[:, 0] + y * way[:, 1], np.abs(y * way[:, 0] - x * way[:, 1])


def _blocks(points: np.ndarray, reach_mm: float) -> list[np.ndarray]:
    """The places of `points` in blocks of about `BLOCK`, each in one square
    of a grid no finer than `reach_mm`."""
    if len(points) <= BLOCK:
        return [np.arange(len(points))] if len(points) else []
    low = points.min(axis=0)
    size = points.max(axis=0) - low
    cell = max(reach_mm, math.sqrt(float(size[0]) * float(size[1]) * BLOCK / len(points)),
               float(size.max()) * BLOCK / len(points))
    at = np.floor((points - low) / cell).astype(np.int64)
    square = at[:, 0] * (int(at[:, 1].max()) + 1) + at[:, 1]
    order = np.argsort(square, kind="stable")
    return np.split(order, np.flatnonzero(np.diff(square[order])) + 1)


def _by_roof(roof: np.ndarray, some: np.ndarray) -> dict[int, np.ndarray]:
    """The places `some` in `roof`, by the roof that stands there."""
    if not len(some):
        return {}
    order = some[np.argsort(roof[some], kind="stable")]
    starts = np.flatnonzero(np.diff(roof[order])) + 1
    return {int(roof[of[0]]): of for of in np.split(order, starts)}


def _box(lines: Lines) -> np.ndarray:
    """The lowest and the highest place of the edges `lines` are drawn along:
    across, along and up."""
    at, z = lines.points(), lines.heights
    bulge = np.abs(lines.bulge).max(axis=0)
    return np.array([[*(at.min(axis=0) - bulge), z.min()], [*(at.max(axis=0) + bulge), z.max()]])


def _corners(ends: np.ndarray, way: np.ndarray) -> np.ndarray:
    """Whether each of the lines with these `ends`, which run along `way`,
    starts and ends at a corner."""
    count = len(ends)
    place = _places(ends)
    out = np.concatenate([way, -way])
    total = np.zeros((int(place.max(initial=-1)) + 1, 2))
    np.add.at(total, place, out)
    met = np.bincount(place, minlength=len(total))
    other = total[place] - out
    # Two lines that go straight on leave their point opposite ways.
    turns = (out * other).sum(axis=1) > -math.cos(math.radians(CORNER_DEG))
    corner = (met[place] == 2) & turns | (met[place] > 2)
    return np.stack([corner[:count], corner[count:]], axis=1)


def _runs(lines: Lines) -> np.ndarray:
    """The number of the run each of `lines` belongs to: lines that meet end
    to end are one."""
    count = len(lines.ends)
    place = _places(lines.ends)
    size = int(place.max(initial=-1)) + 1
    return groups(size, place[:count], place[count:])[place[:count]]


def _places(ends: np.ndarray) -> np.ndarray:
    """A number for the start of each line and then for the end of each, the
    same for ends that are one point."""
    points = np.concatenate([ends[:, :2], ends[:, 2:]])
    # Rounded off centre, so that a point on a round number does not fall to
    # either side of it.
    key = np.floor(points / JOINED_MM + 0.31).astype(np.int64)
    _, place = np.unique(key, axis=0, return_inverse=True)
    return np.asarray(place.reshape(-1))
