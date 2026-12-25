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
# A roof cut into more pieces than this is no ledge.
MAX_PIECES = 20_000
# How many distances are worked out at a time.
AT_ONCE = 1_000_000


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
        self._lines = lines
        self._pieces = pieces
        self._piece_roof = piece_roof
        self._max_ledge = max_ledge_mm
        self._max_rim = max_rim_mm
        # What holds the roofs that stand on another ledge.
        self._below: dict[int, Lines] = {}

    def narrow(self) -> set[int]:
        """The roofs that print by themselves."""
        found = set()
        heights = {}
        for roof in np.unique(self._piece_roof):
            held = self._held(int(roof))
            if len(held.ends):
                heights[int(roof)] = float(held.heights.min())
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
        return self._lines.only((self._lines.roof == roof) & self._lines.held)

    def _free(self, roof: int) -> Lines:
        return self._lines.only((self._lines.roof == roof) & ~self._lines.held)

    def _width(self, roof: int, held: Lines) -> float | None:
        """How far `roof` reaches from the lines `held`, or None when that is
        more than a ledge may."""
        most = self._max_ledge + SLACK_MM
        around = _Sides(held.drawn())
        pieces = self._pieces[self._piece_roof == roof]
        free = self._free(roof)
        points = np.unique(np.concatenate([free.drawn().points(), pieces.reshape(-1, 2)]), axis=0)
        # Most roofs that are too wide show it at the first few points.
        some = points[::max(1, len(points) // 32)]
        if float(around.off(some).max()) > most:
            return None
        width = float(around.off(points).max())
        if width > most:
            return None
        # The points say nothing of a place between them, as in the middle of
        # a ceiling that is held all round. The lines of the mesh lie off the
        # edge by the bulge, so that much is no width.
        every = Lines.joined([free, held])
        most += float(np.hypot(every.bulge[:, 0], every.bulge[:, 1]).max())
        whole = _Sides(held)
        looked = 0
        while len(pieces):
            looked += len(pieces)
            if looked > MAX_PIECES:
                return None
            # A side is as far from all of a piece as from its furthest
            # corner, at most.
            corners = pieces.reshape(-1, 2)
            pieces = pieces[whole.off_all(corners, 3) > most]
            side = pieces[:, [1, 2, 0]] - pieces
            length = np.hypot(side[:, :, 0], side[:, :, 1])
            longest = length.argmax(axis=1)
            row = np.arange(len(pieces))
            large = length[row, longest] > FINE_MM
            pieces, longest, row = pieces[large], longest[large], row[:int(large.sum())]
            if not len(pieces):
                break
            a, b = pieces[row, longest], pieces[row, (longest + 1) % 3]
            c, middle = pieces[row, (longest + 2) % 3], (a + b) / 2.0
            if float(around.off(middle).max()) > most:
                return None
            pieces = np.concatenate([np.stack([a, middle, c], axis=1), np.stack([middle, b, c], axis=1)])
        return width

    def _standing_low(self, roof: int, held: Lines, wide: float) -> Lines | None:
        """What holds `roof`, which is `wide`, where a part of the lines
        `held` stands on a ledge less than that below it; None where none
        does."""
        others = self._lines
        z = held.heights
        near = ((others.roof != roof) & ~others.held
                & (others.heights.min(axis=1) < z.max()) & (others.heights.max(axis=1) > z.min() - wide))
        box = held.points()
        for axis in (0, 1):
            low, high = box[:, axis].min() - wide, box[:, axis].max() + wide
            near &= (others.ends[:, [axis, axis + 2]].min(axis=1) <= high) \
                & (others.ends[:, [axis, axis + 2]].max(axis=1) >= low)
        if not near.any():
            return None
        length = np.hypot(held.ends[:, 2] - held.ends[:, 0], held.ends[:, 3] - held.ends[:, 1])
        parts = held.cut(np.maximum(np.ceil(length / max(wide, FINE_MM * 10.0)), 1.0).astype(np.int64))
        middle = (parts.ends[:, :2] + parts.ends[:, 2:]) / 2.0
        height = parts.heights.mean(axis=1)
        edges = others.only(near).drawn()
        off, share = _Sides(edges).nearest(middle)
        drop = height[:, None] - (edges.heights[:, 0] + share * (edges.heights[:, 1] - edges.heights[:, 0]))
        # The wall between them leans no more than prints by itself.
        rests = (drop > SLACK_MM) & (drop < wide - SLACK_MM) & (off <= drop + SLACK_MM)
        stands = ~rests.any(axis=1)
        if bool(stands.all()):
            return None
        under = np.unique(edges.roof[rests.any(axis=0)])
        return Lines.joined([parts.only(stands),
                             *(self._below.get(int(r), self._held(int(r))) for r in under)])

    def _floats(self, roof: int, held: Lines) -> bool:
        """Whether an edge of `roof` hangs free all round, further from the
        lines `held` than a rim may."""
        free = self._free(roof)
        if not len(free.ends):
            return False
        run = _runs(free)
        drawn = held.drawn()
        for number in np.unique(run):
            rim = free.only(run == number).drawn()
            near = min(float(_Sides(drawn).nearest(rim.points())[0].min()),
                       float(_Sides(rim).nearest(drawn.points())[0].min()))
            if near > self._max_rim + SLACK_MM:
                return True
        return False


class _Sides:
    """The straight sides that hold a roof, to measure from."""

    def __init__(self, lines: Lines) -> None:
        self._at = lines.ends[:, :2]
        step = lines.ends[:, 2:] - self._at
        self._length = np.hypot(step[:, 0], step[:, 1])
        short = self._length <= TINY_MM
        self._way = np.where(short[:, None], (1.0, 0.0), step / np.where(short, 1.0, self._length)[:, None])
        self._corner = _corners(lines.ends, self._way)

    def off(self, points: np.ndarray) -> np.ndarray:
        """How far each of `points` lies out from the nearest side."""
        return self.off_all(points, 1)

    def off_all(self, points: np.ndarray, each: int) -> np.ndarray:
        """How far out the furthest of every `each` points lies, from the side
        where that is least."""
        count = max(1, AT_ONCE // (each * max(1, len(self._at)))) * each
        found = [self._matrix(points[i:i + count]).reshape(-1, each, len(self._at)).max(axis=1).min(axis=1)
                 for i in range(0, len(points), count)]
        return np.concatenate(found) if found else np.zeros(0)

    def _matrix(self, points: np.ndarray) -> np.ndarray:
        along, across = self._split(points)
        past = np.maximum(np.maximum(-along, along - self._length), 0.0)
        corner = np.where(along < 0.0, self._corner[:, 0], self._corner[:, 1])
        return np.asarray(np.where(corner, np.maximum(across, past), np.hypot(across, past)))

    def nearest(self, points: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
        """The plain distance from each of `points` to each side, and where on
        the side it is met, as a share of its length."""
        along, across = self._split(points)
        past = np.maximum(np.maximum(-along, along - self._length), 0.0)
        share = np.clip(along / np.maximum(self._length, TINY_MM), 0.0, 1.0)
        return np.hypot(across, past), share

    def _split(self, points: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
        x = points[:, 0][:, None] - self._at[:, 0]
        y = points[:, 1][:, None] - self._at[:, 1]
        return (x * self._way[:, 0] + y * self._way[:, 1],
                np.abs(y * self._way[:, 0] - x * self._way[:, 1]))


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
