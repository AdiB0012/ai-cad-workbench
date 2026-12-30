"""The closed outlines of a drawing (F-701; architecture, "Outlines from
drawings"): which of its curves meet, which outlines cross or touch another
one, and which lie inside another one.

A sketch takes closed outlines that lie apart or one inside the other. What a
file holds beside them is left out and counted, never mended by a guess.
"""

from __future__ import annotations

import math
from collections import defaultdict
from collections.abc import Iterable, Sequence
from dataclasses import dataclass, field, replace

import numpy as np
from numpy.typing import NDArray

from acw_geometry.drawing_curves import Arc, Box, Curve, Line, Simple, back, moved
from acw_geometry.drawing_fit import Points

# Ends this near to each other meet, as a share of the drawing's larger side:
# 0.01 mm on a plate of 100 mm.
JOIN = 1e-4
# Outlines nearer to each other than this touch.
TOUCH = 2e-6
# Two curves that follow each other meet in a point. This far round it, they
# are not compared.
ROUND_JOINT = 1e-3
# How many pairs of curves are compared at a time.
CHUNK = 200_000

Ints = NDArray[np.int64]


@dataclass
class Strand:
    """Curves of a file that follow each other."""

    curves: list[Curve]
    # Whether the file says that it is closed.
    closed: bool = False
    # A shape of an SVG file that is filled. It is closed with a line if it is
    # open, as a browser fills it.
    filled: bool = False
    # The outlines of one path share its number where a colour fills whatever
    # they go round in one direction; an outline that changes nothing in that
    # is no edge of it.
    path: int | None = None
    # Its place in the file, by its first curve.
    order: int = 0

    @property
    def start(self) -> complex:
        return self.curves[0].start

    @property
    def end(self) -> complex:
        return self.curves[-1].end


# ---- Joining -----------------------------------------------------------------


def joined(strands: Iterable[Strand], size: float) -> tuple[list[Strand], list[Strand], list[Strand]]:
    """The closed strands, the open ones, and the open ones that end where
    more than two meet, each in the order of the file. Open strands that meet
    at their ends are joined."""
    near = JOIN * size
    closed: list[Strand] = []
    loose: list[Strand] = []
    for strand in _without_doubles(strands, near):
        if strand.closed or strand.filled or (
                abs(strand.end - strand.start) < near and _reach(strand) > 2 * near):
            closed.append(_shut(strand, near))
        else:
            loose.append(strand)
    nodes = _nodes([end for strand in loose for end in (strand.start, strand.end)], near)
    meeting: dict[int, list[int]] = defaultdict(list)
    for end, node in enumerate(nodes):
        meeting[node].append(end)
    # The end that each end goes on at, where exactly two meet.
    onto = {a: b for ends in meeting.values() if len(ends) == 2 for a, b in (ends, ends[::-1])}
    forks = {end for ends in meeting.values() if len(ends) > 2 for end in ends}
    open_: list[Strand] = []
    forked: list[Strand] = []
    used: set[int] = set()
    # From the ends that go on nowhere first; what is left goes round.
    for first in [*(e for e in range(len(nodes)) if e not in onto), *range(len(nodes))]:
        if first // 2 in used:
            continue
        curves: list[Curve] = []
        end = first
        order = loose[first // 2].order
        while True:
            n = end // 2
            used.add(n)
            order = min(order, loose[n].order)
            piece = loose[n].curves
            if end % 2:
                piece = [back(curve) for curve in reversed(piece)]
            if curves and curves[-1].end != piece[0].start:
                curves[-1], piece = _meeting(curves[-1], piece)
            curves += piece
            last = end ^ 1
            if last not in onto or onto[last] // 2 in used:
                break
            end = onto[last]
        strand = Strand(curves, order=order)
        if last in onto and onto[last] == first:
            closed.append(_shut(strand, near))
        elif first in forks or last in forks:
            forked.append(strand)
        else:
            open_.append(strand)
    closed, open_, forked = (sorted(found, key=lambda strand: strand.order)
                             for found in (closed, open_, forked))
    return closed, open_, forked


def _reach(strand: Strand) -> float:
    """How far a strand gets from its start, by the points that name it."""
    return max(abs(point - strand.start) for curve in strand.curves
               for point in (_middle(curve), curve.end))


def _middle(curve: Curve) -> complex:
    if isinstance(curve, Line):
        return (curve.start + curve.end) / 2
    if isinstance(curve, Arc):
        return curve.middle
    return (curve.start + 3 * curve.first + 3 * curve.second + curve.end) / 8


def _meeting(a: Curve, rest: list[Curve]) -> tuple[Curve, list[Curve]]:
    """`a` and the curves after it, with one point where they meet. A line
    gives way to an arc, which would change its radius."""
    if isinstance(a, Line):
        return moved(a, a.start, rest[0].start), rest
    return a, [moved(rest[0], a.end, rest[0].end), *rest[1:]]


def _shut(strand: Strand, near: float) -> Strand:
    """`strand` with its end on its start."""
    gap = abs(strand.end - strand.start)
    if gap == 0:
        return strand
    curves = list(strand.curves)
    if gap >= near or len(curves) == 1:
        curves.append(Line(strand.end, strand.start))
    else:
        curves[-1], curves = _meeting(curves[-1], curves)
        if curves[-1].end != curves[0].start:
            curves[-1] = moved(curves[-1], curves[-1].start, curves[0].start)
    return replace(strand, curves=curves, closed=True)


def _nodes(points: Sequence[complex], near: float) -> list[int]:
    """For each point the place where it meets others: a number."""
    cells: dict[tuple[int, int], list[tuple[complex, int]]] = defaultdict(list)
    found = []
    count = 0
    for point in points:
        x, y = math.floor(point.real / near), math.floor(point.imag / near)
        node = next((node for i in (x, x - 1, x + 1) for j in (y, y - 1, y + 1)
                     for other, node in cells.get((i, j), ()) if abs(other - point) < near), None)
        if node is None:
            node, count = count, count + 1
        cells[x, y].append((point, node))
        found.append(node)
    return found


def _without_doubles(strands: Iterable[Strand], near: float) -> list[Strand]:
    """`strands` without those that lie exactly on another one, as a shape
    that is drawn once for its colour and once for its line."""
    known: set[tuple[tuple[int, int], ...]] = set()
    kept = []
    grain = near / 100
    for order, strand in enumerate(strands):
        points = [strand.start, *(p for c in strand.curves for p in (_middle(c), c.end))]
        cells = [(round(p.real / grain), round(p.imag / grain)) for p in points]
        if cells[0] == cells[-1]:
            # It may start at any of its points and go either way.
            ring = cells[:-1]
            at = ring.index(min(ring))
            forward = ring[at:] + ring[:at]
            key = min(tuple(forward), tuple(forward[:1] + forward[:0:-1]))
        else:
            key = min(tuple(cells), tuple(cells[::-1]))
        if key in known:
            continue
        known.add(key)
        kept.append(replace(strand, order=order))
    return kept


# ---- Loops -------------------------------------------------------------------


@dataclass
class Loop:
    """A closed outline of lines and arcs."""

    curves: list[Simple]
    path: int | None = None
    # The area inside, above zero when it goes counter-clockwise.
    area: float = field(init=False)
    # x and y of its lowest and of its highest corner.
    box: Box = field(init=False)

    def __post_init__(self) -> None:
        self.area = sum((c.start.conjugate() * c.end).imag / 2 for c in self.curves) + sum(
            c.radius**2 * (c.turn - math.sin(c.turn)) / 2
            for c in self.curves if isinstance(c, Arc))
        boxes = [box_of(curve) for curve in self.curves]
        self.box = (min(b[0] for b in boxes), min(b[1] for b in boxes),
                    max(b[2] for b in boxes), max(b[3] for b in boxes))

    @property
    def larger(self) -> float:
        return max(self.box[2] - self.box[0], self.box[3] - self.box[1])


def box_of(curve: Simple) -> Box:
    """The box round a line or an arc."""
    points = [curve.start, curve.end]
    if isinstance(curve, Arc):
        radius = curve.radius
        first = math.atan2((curve.start - curve.centre).imag, (curve.start - curve.centre).real)
        for quarter, way in enumerate((1, 1j, -1, -1j)):
            ahead = (quarter * math.pi / 2 - first) % math.tau
            if curve.turn < 0:
                ahead = (-ahead) % math.tau
            if ahead <= abs(curve.turn):
                points.append(curve.centre + radius * way)
    xs, ys = [p.real for p in points], [p.imag for p in points]
    return min(xs), min(ys), max(xs), max(ys)


@dataclass
class _Table:
    """The curves of many loops as columns, for work on all of them at once."""

    start: Points
    end: Points
    centre: Points
    radius: NDArray[np.float64]
    turn: NDArray[np.float64]
    arc: NDArray[np.bool_]

    @classmethod
    def of(cls, curves: Sequence[Simple]) -> _Table:
        arc = np.array([isinstance(c, Arc) for c in curves], dtype=bool)
        return cls(np.array([c.start for c in curves], dtype=complex),
                   np.array([c.end for c in curves], dtype=complex),
                   np.array([c.centre if isinstance(c, Arc) else 0 for c in curves], dtype=complex),
                   np.array([c.radius if isinstance(c, Arc) else 0 for c in curves], dtype=float),
                   np.array([c.turn if isinstance(c, Arc) else 0 for c in curves], dtype=float),
                   arc)

    def rows(self, which: Ints) -> _Table:
        return _Table(self.start[which], self.end[which], self.centre[which],
                      self.radius[which], self.turn[which], self.arc[which])

    def off(self, points: Points) -> NDArray[np.float64]:
        """How far each of `points` lies from the curve in its row. Not a
        number stays infinitely far."""
        with np.errstate(invalid="ignore"):
            ends = np.minimum(np.abs(points - self.start), np.abs(points - self.end))
            way = self.end - self.start
            along = ((points - self.start) * way.conj()).real
            square = np.abs(way) ** 2
            beside = np.abs(((points - self.start) * way.conj()).imag) / np.sqrt(
                np.where(square > 0, square, 1))
            on_line = (along > 0) & (along < square)
            out = points - self.centre
            # How far round the arc the point lies, from its start.
            ahead = np.angle(out * (self.start - self.centre).conj()) * np.sign(self.turn)
            on_arc = np.mod(ahead, math.tau) <= np.abs(self.turn)
            near = np.where(self.arc, np.where(on_arc, np.abs(np.abs(out) - self.radius), ends),
                            np.where(on_line, beside, ends))
        return np.where(np.isfinite(near), near, np.inf)


def _meet(a: _Table, b: _Table) -> Points:
    """For the curves in each row the points where they can be nearest to
    each other, beside their ends: where the lines or circles they lie on
    cross, or are nearest."""
    gone = complex(math.nan, math.nan)
    with np.errstate(all="ignore"):
        # Two lines.
        u, v = a.end - a.start, b.end - b.start
        across = (u.conj() * v).imag
        cross = a.start + u * (((b.start - a.start).conj() * v).imag / across)
        lines = np.stack([cross, np.full_like(cross, gone)])
        # A line and a circle.
        start, way = np.where(a.arc, b.start, a.start), np.where(a.arc, v, u)
        centre, radius = np.where(a.arc, a.centre, b.centre), np.where(a.arc, a.radius, b.radius)
        way = way / np.abs(way)
        foot = start + way * ((centre - start) * way.conj()).real
        half = np.sqrt(np.maximum(radius**2 - np.abs(foot - centre) ** 2, 0))
        mixed = np.stack([foot + way * half, foot - way * half])
        # Two circles.
        between = b.centre - a.centre
        far = np.abs(between)
        to = between / far
        along = (far**2 + a.radius**2 - b.radius**2) / (2 * far)
        along = np.clip(along, -a.radius, a.radius)
        half = np.sqrt(np.maximum(a.radius**2 - along**2, 0))
        round_ = np.stack([a.centre + to * (along + 1j * half), a.centre + to * (along - 1j * half)])
    both, one = a.arc & b.arc, a.arc ^ b.arc
    return np.where(both, round_, np.where(one, mixed, lines))


def crossing(loops: Sequence[Loop], size: float) -> set[int]:
    """The places of the loops that cross or touch themselves or another
    one."""
    near = TOUCH * size
    curves = [curve for loop in loops for curve in loop.curves]
    if not curves:
        return set()
    table = _Table.of(curves)
    owner = np.repeat(np.arange(len(loops)), [len(loop.curves) for loop in loops])
    # The curve after each one in its loop.
    after = np.arange(1, len(curves) + 1)
    firsts = np.cumsum([0, *(len(loop.curves) for loop in loops)])
    after[firsts[1:] - 1] = firsts[:-1]
    low = np.array([box_of(c)[:2] for c in curves]) - near
    high = np.array([box_of(c)[2:] for c in curves]) + near
    lengths = np.where(table.arc, table.radius * np.abs(table.turn), np.abs(table.end - table.start))
    found: set[int] = set()
    first = [np.zeros(0, dtype=np.int64)]
    second = [np.zeros(0, dtype=np.int64)]
    waiting = 0

    def compare() -> None:
        nonlocal waiting
        i, j = np.concatenate(first), np.concatenate(second)
        del first[1:], second[1:]
        waiting = 0
        a, b = table.rows(i), table.rows(j)
        follows, leads = after[i] == j, after[j] == i
        tested = np.concatenate([np.stack([a.start, a.end, b.start, b.end]), _meet(a, b)])
        gone = complex(math.nan, math.nan)
        # What two curves in a row share is no crossing, and what lies next
        # to it cannot be told from it.
        about = np.minimum(ROUND_JOINT * size, np.minimum(lengths[i], lengths[j]) / 4)
        for shares, joint in ((follows, table.end[i]), (leads, table.end[j])):
            tested = np.where(shares & (np.abs(tested - joint) <= about), gone, tested)
        gaps = np.maximum(np.stack([a.off(row) for row in tested]),
                          np.stack([b.off(row) for row in tested])).min(axis=0)
        hit = gaps <= near
        found.update(owner[i[hit]].tolist(), owner[j[hit]].tolist())

    for n in range(len(curves) - 1):
        late = slice(n + 1, None)
        beside = np.nonzero((low[late, 0] <= high[n, 0]) & (high[late, 0] >= low[n, 0])
                            & (low[late, 1] <= high[n, 1]) & (high[late, 1] >= low[n, 1]))[0]
        if owner[n] in found:
            beside = beside[~np.isin(owner[beside + n + 1], list(found))]
        first.append(np.full(len(beside), n, dtype=np.int64))
        second.append(beside + n + 1)
        waiting += len(beside)
        if waiting > CHUNK:
            compare()
    compare()
    return found


def _turns(loop: Loop, points: Points) -> Ints:
    """How often `loop` goes round each of `points`, above zero
    counter-clockwise."""
    table = _Table.of(loop.curves)
    a = table.start[None, :] - points[:, None]
    b = table.end[None, :] - points[:, None]
    angles = np.angle(b * a.conj())
    # Seen from between an arc and its chord, the arc goes the long way.
    chord = table.end - table.start
    side = ((points[:, None] - table.start) * chord.conj()).imag * np.sign(table.turn)
    inside = table.arc & (np.abs(points[:, None] - table.centre) < table.radius) & (side < 0)
    whole = table.arc & (chord == 0)
    inside |= whole & (np.abs(points[:, None] - table.centre) < table.radius)
    angles = angles + np.where(inside, np.sign(table.turn) * math.tau, 0.0)
    return np.round(angles.sum(axis=1) / math.tau).astype(np.int64)


def around(loops: Sequence[Loop]) -> list[dict[int, int]]:
    """For each loop those that it lies inside of, by their places, and how
    often each goes round it. The loops neither cross nor touch."""
    found: list[dict[int, int]] = [{} for _ in loops]
    if not loops:
        return found
    boxes = np.array([loop.box for loop in loops])
    starts = np.array([loop.curves[0].start for loop in loops], dtype=complex)
    for n, loop in enumerate(loops):
        box = loop.box
        within = np.nonzero((boxes[:, 0] >= box[0]) & (boxes[:, 1] >= box[1])
                            & (boxes[:, 2] <= box[2]) & (boxes[:, 3] <= box[3]))[0]
        within = within[within != n]
        if len(within):
            for i, turns in zip(within.tolist(), _turns(loop, starts[within]).tolist(), strict=True):
                if turns:
                    found[i][n] = turns
    return found


def edges(loops: Sequence[Loop]) -> list[int]:
    """The places of the loops that are the edge of something. In a path of
    an SVG file that is filled whatever its outlines go round, one that lies
    in the filled part and goes the same way changes nothing."""
    kept = []
    for n, (loop, outer) in enumerate(zip(loops, around(loops), strict=True)):
        if loop.path is not None:
            before = sum(turns for i, turns in outer.items() if loops[i].path == loop.path)
            if (before == 0) == (before + (1 if loop.area > 0 else -1) == 0):
                continue
        kept.append(n)
    return kept

