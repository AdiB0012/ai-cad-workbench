"""Curves of a drawing as lines and arcs (F-701; architecture, "Outlines from
drawings").

A sketch takes an outline as lines and arcs: the kernel cuts them out of a
part ten times as fast as free curves, and a printer draws them as finely as
it can. This module turns the curves of a file into them.

A curve that stands for part of a circle, as SVG and many DXF files write one,
becomes that arc again, so that a hole of a carbon plate keeps its exact
diameter. Any other curve is followed by pairs of arcs that meet smoothly
(biarcs), each as long as it stays within `FIT` of the curve.
"""

from __future__ import annotations

import cmath
import math
from collections.abc import Iterable, Sequence

import numpy as np
from numpy.typing import NDArray

from acw_geometry.drawing_curves import (
    Arc,
    Cubic,
    Curve,
    Line,
    Simple,
    back,
    moved,
    through,
    whole,
)

Points = NDArray[np.complex128]

# All of these are shares of the drawing's larger side, so that the same file
# gives the same curves at any width.

# How far an arc may lie off the curve it stands for: 0.008 mm on a logo of
# 40 mm, far less than a printer can show.
FIT = 2e-4
# An arc that bulges less than this is a line.
FLAT = 1e-5
# A curve shorter than this is a point.
SHORT = 5e-5
# Arcs whose points lie this near to one circle are on that circle.
SAME = 5e-5

# How far a cubic curve may lie off the circle it stands for, as a share of
# the radius: a quarter circle drawn the usual way is 2.7e-4 off.
ROUND = 4e-4
# Two curves meet smoothly when they turn by less than this, in radians.
SMOOTH = math.radians(2.0)
# The most that one pair of arcs turns, in radians.
TURN = math.radians(100.0)
# How many pieces of a straight line become one.
PIECES = 500
# How many points stand for a cubic curve.
STEPS = 48


# ---- Fitting -----------------------------------------------------------------


class TooManyError(ValueError):
    """Free curves need more arcs than there may be."""


def fitted(curves: Sequence[Curve], size: float, *, closed: bool,
           most: int = 1_000_000) -> list[Simple]:
    """The lines and arcs that stand for `curves`, which follow each other.
    `size` is the larger side of the drawing. A whole circle comes out as one
    arc. Raises `TooManyError` when the free curves need more than `most`,
    before it has worked them all out."""
    made: list[Simple] = []
    run: list[Cubic] = []

    def follow() -> None:
        nonlocal run, most
        if run:
            arcs = _followed(run, size, most)
            most -= len(arcs)
            made.extend(arcs)
            run = []

    for curve in curves:
        simple = _simple(curve, size)
        if simple is None:
            assert isinstance(curve, Cubic)
            if run and abs(_angle(_leaves(run[-1]), _starts(curve))) > SMOOTH:
                follow()
            run.append(curve)
            continue
        follow()
        made.append(simple)
    follow()
    return _merged(_without_points(made, size, closed=closed), size, closed=closed)


def _simple(curve: Curve, size: float) -> Simple | None:
    """The line or the arc that `curve` is, or None for a free curve."""
    if isinstance(curve, Line):
        return curve
    if isinstance(curve, Arc):
        if abs(curve.turn) < math.pi and curve.radius * (1 - math.cos(curve.turn / 2)) < FLAT * size:
            return Line(curve.start, curve.end)
        return curve
    a, b, c, d = curve
    chord = d - a
    if abs(chord) > SHORT * size:
        # How far the two handles lie beside the chord, and along it.
        seen = [(point - a) / chord for point in (b, c)]
        beside = max(abs(point.imag) for point in seen) * abs(chord)
        if beside < FLAT * size and all(-1e-6 <= point.real <= 1 + 1e-6 for point in seen):
            return Line(a, d)
    elif max(abs(b - a), abs(c - a)) < SHORT * size:
        return Line(a, d)
    middle = (a + 3 * b + 3 * c + d) / 8
    arc = through(a, middle, d, FLAT * size) if abs(chord) > SHORT * size else None
    if not isinstance(arc, Arc) or arc.radius > 1e3 * size:
        return None
    off = np.abs(np.abs(_points([curve])[0] - arc.centre) - arc.radius).max()
    side = 1j if arc.turn > 0 else -1j
    if (off <= min(ROUND * arc.radius, FIT * size)
            and abs(_angle(_starts(curve), (a - arc.centre) * side)) < SMOOTH
            and abs(_angle(_leaves(curve), (d - arc.centre) * side)) < SMOOTH):
        return arc
    return None


def _angle(a: complex, b: complex) -> float:
    """The angle from the direction `a` to `b`, in radians."""
    return cmath.phase(b * a.conjugate())


def _starts(curve: Cubic) -> complex:
    """The direction in which a cubic curve starts."""
    return next((p - curve.start for p in curve[1:] if abs(p - curve.start) > 1e-12), 1 + 0j)


def _leaves(curve: Cubic) -> complex:
    """The direction in which a cubic curve ends."""
    return next((curve.end - p for p in reversed(curve[:3]) if abs(curve.end - p) > 1e-12), 1 + 0j)


def _points(run: Sequence[Cubic]) -> tuple[Points, Points]:
    """Points along the curves of `run`, and the direction at each, of length
    one. A joint of two curves is one point."""
    knots = np.array(run, dtype=np.complex128)
    at = np.linspace(0.0, 1.0, STEPS + 1)
    rest = 1.0 - at
    where = np.stack([rest**3, 3 * rest**2 * at, 3 * rest * at**2, at**3])
    ways = np.stack([-(rest**2), rest**2 - 2 * rest * at, 2 * rest * at - at**2, at**2])
    points = knots @ where
    ways_there = knots @ ways
    # Where the handles meet the ends, the curve has a direction, but no speed.
    for n, curve in enumerate(run):
        ways_there[n, 0], ways_there[n, -1] = _starts(curve), _leaves(curve)
    lengths = np.abs(ways_there)
    slow = lengths < 1e-9 * max(float(lengths.max()), 1e-300)
    if slow.any():
        between = np.gradient(points, axis=1)
        ways_there[slow] = between[slow]
        lengths = np.abs(ways_there)
    ways_there = ways_there / np.where(lengths > 0, lengths, 1.0)
    flat = np.concatenate([points[:, :-1].ravel(), points[-1:, -1]])
    turned = np.concatenate([ways_there[:, :-1].ravel(), ways_there[-1:, -1]])
    return flat, turned


def _followed(run: list[Cubic], size: float, most: int) -> list[Simple]:
    """The arcs that follow curves which meet smoothly."""
    points, ways = _points(run)
    turns = np.concatenate([[0.0], np.cumsum(np.abs(np.angle(ways[1:] * ways[:-1].conj())))])
    made: list[Simple] = []
    at, last = 0, len(points) - 1
    reach = STEPS
    while at < last:
        if len(made) > most:
            raise TooManyError
        # As far as the direction does not turn too much.
        furthest = int(np.searchsorted(turns, turns[at] + TURN, side="right")) - 1
        furthest = min(max(furthest, at + 1), last)
        good = at + 1
        found = _biarc(points, ways, at, good, size) or [
            Line(complex(points[at]), complex(points[good]))]
        # Twice as far while it fits, then half way between what fits and
        # what does not.
        bad = furthest + 1
        while good < furthest:
            trying = min(at + reach, furthest)
            pair = _biarc(points, ways, at, trying, size) if trying > good else None
            if pair is None:
                bad = max(trying, good + 1)
                break
            good, found = trying, pair
            reach *= 2
        while bad - good > 1:
            trying = (good + bad) // 2
            pair = _biarc(points, ways, at, trying, size)
            if pair is None:
                bad = trying
            else:
                good, found = trying, pair
        made += found
        reach, at = max(2, good - at), good
    return made


def _biarc(points: Points, ways: Points, i: int, j: int, size: float) -> list[Simple] | None:
    """The two arcs from the point `i` to `j` that keep the directions there,
    when they stay near enough to every point between."""
    a, b = complex(points[i]), complex(points[j])
    s, t = complex(ways[i]), complex(ways[j])
    way = b - a
    # The joint lies where both arcs have handles of one length.
    along = (way * (s + t).conjugate()).real
    apart = 2 * (1 - (s * t.conjugate()).real)
    square = abs(way) ** 2
    if square == 0:
        return None
    if apart > 1e-9:
        root = along * along + apart * square
        length = (math.sqrt(root) - along) / apart
    elif along > 0:
        length = square / (2 * along)
    else:
        return None
    joint = (a + b + length * (s - t)) / 2
    first, second = _from(a, s, joint, size), _from(b, -t, joint, size)
    if any(isinstance(arc, Arc) and abs(arc.turn) > math.pi for arc in (first, second)):
        return None
    inner = points[i + 1:j]
    # Each point belongs to the arc on its side of the joint.
    before = ((inner - joint) * np.conj(way)).real < 0
    if _off(first, inner[before]) > FIT * size or _off(second, inner[~before]) > FIT * size:
        return None
    turned = back(second)
    assert not isinstance(turned, Cubic)
    return [first, turned]


def _from(a: complex, way: complex, b: complex, size: float) -> Simple:
    """The arc that leaves `a` in the direction `way` and ends in `b`."""
    chord = b - a
    if abs(chord) < 1e-300:
        return Line(a, b)
    half = _angle(way, chord)
    if abs(chord) / 2 * abs(math.tan(half / 2)) < FLAT * size / 2:
        return Line(a, b)
    centre = a + way * 1j * (abs(chord) / (2 * math.sin(half)))
    return Arc(a, b, centre, 2 * half)


def _off(curve: Simple, points: Points) -> float:
    """How far `points` lie off the circle or the line of `curve`."""
    if len(points) == 0:
        return 0.0
    if isinstance(curve, Arc):
        return float(np.abs(np.abs(points - curve.centre) - curve.radius).max())
    way = curve.end - curve.start
    if way == 0:
        return float(np.abs(points - curve.start).max())
    return float(np.abs(((points - curve.start) * way.conjugate()).imag).max()) / abs(way)


# ---- Merging -----------------------------------------------------------------


def _without_points(curves: Iterable[Simple], size: float, *, closed: bool) -> list[Simple]:
    """`curves` without those that are a point; their neighbours meet there."""
    kept: list[Simple] = []
    for curve in curves:
        short = abs(curve.end - curve.start) < SHORT * size
        if short and (isinstance(curve, Line) or curve.radius * abs(curve.turn) < SHORT * size):
            continue
        if kept and kept[-1].end != curve.start:
            curve = _simply(curve, kept[-1].end, curve.end)
        kept.append(curve)
    if closed and len(kept) > 1 and kept[-1].end != kept[0].start:
        kept[-1] = _simply(kept[-1], kept[-1].start, kept[0].start)
    return kept


def _simply(curve: Simple, start: complex, end: complex) -> Simple:
    made = moved(curve, start, end)
    assert not isinstance(made, Cubic)
    return made


def _merged(curves: list[Simple], size: float, *, closed: bool) -> list[Simple]:
    """`curves` with what goes on in one line or round one circle as one."""
    made: list[Simple] = []
    # The points that the lines at the end of `made` went over.
    over: list[complex] = []
    for curve in curves:
        one = _one(made[-1], curve, over, size) if made else None
        if one is None:
            made.append(curve)
            over = []
        else:
            over.append(curve.start)
            made[-1] = one
    # A closed outline starts anywhere, also in the middle of a line.
    while closed and len(made) > 1:
        one = _one(made[-1], made[0], [], size)
        if one is None:
            break
        made = [one, *made[1:-1]]
    return made


def _one(a: Simple, b: Simple, over: list[complex], size: float) -> Simple | None:
    """`a` and `b`, which follows it, as one line or one arc."""
    if isinstance(a, Line) and isinstance(b, Line):
        way = b.end - a.start
        # A line of very many pieces stays a few lines: each piece is compared
        # with all before it.
        ahead = ((a.end - a.start) * (b.end - b.start).conjugate()).real > 0
        if not ahead or len(over) >= PIECES or abs(way) < SHORT * size:
            return None
        line = Line(a.start, b.end)
        return line if _off(line, np.array([*over, a.end])) < FLAT * size else None
    if not (isinstance(a, Arc) and isinstance(b, Arc)) or a.turn * b.turn <= 0:
        return None
    turn = a.turn + b.turn
    # Rounded numbers make the pieces of a whole circle a little more or less.
    round_ = abs(math.tau - abs(turn)) < 1e-2 and abs(b.end - a.start) < SHORT * size
    if abs(turn) > math.tau and not round_:
        return None
    # The longer one says more of the circle than the shorter one.
    keeps, other = (a, b) if abs(a.turn) >= abs(b.turn) else (b, a)
    points = np.array([other.start, other.middle, other.end])
    if _off(keeps, points) > SAME * size or abs(other.centre - keeps.centre) > keeps.radius:
        return None
    if round_:
        return whole(keeps.centre, keeps.radius)
    return Arc(a.start, b.end, keeps.centre, turn)
