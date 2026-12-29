"""Smooth sections of a reference, to lay a body of one's own over it (F-704).

A model the user brought in is only looked at and measured. A body like it is
drawn anew: planes cut the model's triangles at even steps along one axis, and
here each cut becomes one smooth outline of a few points. The core makes a
sketch of each and a loft through them, so the body is an ordinary one and does
without the file from then on (ACW-240).

What a cut leaves is no outline yet. A model made for pictures has loose skins,
gaps, wings, mirrors and arms. So each section is worked on as a field of
distances on a grid, where all of that is a matter of adding and taking away:

- **From outside.** A ball as wide as the smallest detail rolls round the cut.
  Where it does not get in is inside, so an open skin or one that runs through
  another does no harm, and a gap narrower than the ball is closed.
- **Without the fine parts.** What the same ball does not fit into is left out,
  and of what is left only the piece on the middle stays.
- **Flat underneath**, if a height is asked for: only what lies above counts,
  and what then still hangs over is filled down to there, unless it is to stay.
- **Along the axis** the fields of neighbouring sections are blended, over the
  length from one section of the body to the next. A side pod that starts at
  once then grows in over that length. A curve through sections farther apart
  than the shape changes would swing.
- **With room for a wall**, if the body gets one: where its outside would bend
  more tightly than the wall is thick, the fields are blended over a longer way.

The numbers are the same every time: no choice here depends on the time, on
chance or on the order of a set (NF-09), and points are rounded to `STEP_MM`.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, replace
from itertools import pairwise
from typing import Any

import numpy as np
from numpy.typing import NDArray
from scipy.interpolate import CubicSpline
from scipy.ndimage import distance_transform_edt, label
from scipy.spatial import cKDTree

Floats = NDArray[np.float64]

# How exact a point of an outline is given (mm).
STEP_MM = 0.01
# How far within the model its first and last outline are looked for (mm).
WITHIN = 1e-4
# The steps of the grid across the smallest detail, and the cuts looked at from
# one section of the body to the next.
ACROSS, BETWEEN = 6, 4
# The fewest sections: a smooth loft takes three.
FEWEST = 3
# The points of an outline: one for every so much of the smallest detail along
# the longest one, within these numbers.
APART, POINTS = 0.8, (9, 99)
# The most cells of a grid along one side, and the most cuts. The core asks for
# less than either.
CELLS, CUTS = 700, 400
# How far fields are blended along the axis, in ways from one section of the body
# to the next: the first that leaves room for the wall.
BLENDS = (0.5, 0.75, 1.0, 1.5)
# How far the inside of a wall may step back beside its outside (mm). It does so
# where the outside bends more tightly than the wall is thick.
FOLD_MM = 0.02
# Two sides are alike about zero where the middle of the model lies this near
# to it, as a share of its width.
MIDDLE = 0.02
# The cuts that say where the middle is.
LOOKS = 15


class NoSection(Exception):
    """There is no outline somewhere along the body. `why` is `nothing` where
    the model leaves none there, `hangs` where it stays above the height of the
    flat underside, and `tight` where no outline leaves room for the wall."""

    def __init__(self, why: str, at_mm: float) -> None:
        super().__init__(why)
        self.why, self.at_mm = why, at_mm


@dataclass(frozen=True)
class Asked:
    """What the core asks for, in the part's own coordinates."""

    # The axis the sections stand square to: 0 for x, 1 for y and 2 for z.
    axis: int
    start: float
    end: float
    # Whether the body may start later or end earlier, where the model does.
    loose: tuple[bool, bool]
    every: float
    detail: float
    # The height of the flat underside, or None for a body round all about.
    above: float | None = None
    undercuts: bool = False
    mirrored: bool = True
    # The wall the body gets on its inside, or None for a solid one.
    wall: float | None = None


def extent(triangles: Floats) -> tuple[Floats, Floats]:
    """The box round `triangles`."""
    corners = triangles.reshape(-1, 3)
    return corners.min(axis=0), corners.max(axis=0)


def cut(triangles: Floats, axis: int, at: float) -> Floats:
    """The straight pieces that the plane at `at` leaves on the triangles, in
    the other two axes. A corner on the plane counts as just above it."""
    away = triangles[:, :, axis] - at
    away = np.where(away == 0, 1e-9, away)
    over = away > 0
    hit = np.flatnonzero(over.any(axis=1) & ~over.all(axis=1))
    over, away, corners = over[hit], away[hit], triangles[hit]
    # The corner that lies alone on its side of the plane.
    alone = np.where(over.sum(axis=1) == 1, over.argmax(axis=1), (~over).argmax(axis=1))
    rows, flat = np.arange(len(hit)), [i for i in range(3) if i != axis]

    def crossed(to: NDArray[np.int64]) -> Floats:
        a, b = away[rows, alone], away[rows, to]
        p, q = corners[rows, alone], corners[rows, to]
        return (p + (q - p) * (a / (a - b))[:, None])[:, flat]

    return np.stack([crossed((alone + 1) % 3), crossed((alone + 2) % 3)], axis=1)


def _above(pieces: Floats, level: float) -> Floats:
    """What of the straight pieces lies above `level`."""
    high = pieces[:, :, 1] - level
    kept = (high >= 0).any(axis=1)
    pieces, high = pieces[kept].copy(), high[kept]
    for end in (0, 1):
        under = high[:, end] < 0
        near, far = pieces[under, end], pieces[under, 1 - end]
        share = high[under, 1 - end] / (high[under, 1 - end] - high[under, end])
        near = far + (near - far) * share[:, None]
        near[:, 1] = level
        pieces[under, end] = near
    return pieces


def _spots(pieces: Floats, step: float) -> Floats:
    """Points on the straight pieces, no farther apart than `step`."""
    count = np.maximum(1, np.ceil(np.linalg.norm(pieces[:, 1] - pieces[:, 0], axis=1) / step)
                       ).astype(int)
    of = np.repeat(np.arange(len(pieces)), count)
    place = np.arange(count.sum()) - np.repeat(np.cumsum(count) - count, count)
    return pieces[of, 0] + (pieces[of, 1] - pieces[of, 0]) * ((place + 0.5) / count[of])[:, None]


class _Grid:
    """Even places over a section, and fields of distances on them. A field is
    above zero inside."""

    def __init__(self, low: Floats, high: Floats, step: float) -> None:
        self.low, self.step = low, step
        self.shape = tuple(int(n) for n in np.ceil((high - low) / step - 1e-9).astype(int) + 1)
        if max(self.shape) > CELLS:
            raise ValueError("the smallest detail is too small for the model")
        u, v = (low[k] + step * np.arange(n) for k, n in enumerate(self.shape))
        self.places = np.stack(np.meshgrid(u, v, indexing="ij"), axis=2).reshape(-1, 2)

    def far(self, pieces: Floats, most: float) -> Floats:
        """How far each place lies from the pieces, and `most` where more."""
        if not len(pieces):
            return np.full(self.shape, most)
        tree = cKDTree(_spots(pieces, self.step / 2))
        found = tree.query(self.places, distance_upper_bound=most)[0]
        return np.minimum(found, most).reshape(self.shape)

    def signed(self, field: Floats, most: float) -> Floats:
        """The distance from the line where `field` is zero: exact up to
        `most`, and beyond it to about a step of the grid."""
        inside = field > 0
        if not inside.any():
            return np.full(self.shape, -math.inf)
        near = self.far(self.pieces(field), most)
        rough = np.where(inside, distance_transform_edt(inside),
                         distance_transform_edt(~inside)) * self.step
        far = np.where(near < most, near, np.maximum(rough, most))
        return np.where(inside, far, -far)

    def pieces(self, field: Floats) -> Floats:
        loops = self.loops(field)
        if not loops:
            return np.zeros((0, 2, 2))
        return np.concatenate([np.stack([p, np.roll(p, -1, axis=0)], axis=1) for p in loops])

    def loops(self, field: Floats) -> list[Floats]:
        """The closed lines where `field` is zero, each with the inside on its
        left (marching squares)."""
        value = np.pad(np.where(field == 0, -1e-12, field), 1, constant_values=-1e9)
        _, high = value.shape
        first_up = value.size
        inside = value > 0
        mixed = np.zeros((value.shape[0] - 1, high - 1), dtype=np.int64)
        for a, b in ((slice(None, -1), slice(None, -1)), (slice(1, None), slice(None, -1)),
                     (slice(1, None), slice(1, None)), (slice(None, -1), slice(1, None))):
            mixed += inside[a, b]
        i, j = np.nonzero((mixed > 0) & (mixed < 4))
        # The four corners of a cell go round to the left, and side k runs from
        # corner k to the next. A side along the first axis has the number of
        # the corner it starts at, one along the second that and `first_up`.
        sides = np.stack([i * high + j, first_up + (i + 1) * high + j, i * high + j + 1,
                          first_up + i * high + j], axis=1)
        corner = np.stack([value[i, j], value[i + 1, j], value[i + 1, j + 1], value[i, j + 1]],
                          axis=1)
        within = corner > 0
        # Where two corners across from each other are inside and the other two
        # are not, the middle says whether they hang together.
        joined = (within[:, 0] == within[:, 2]) & (corner.mean(axis=1) > 0)
        after: dict[int, int] = {}
        for k in range(4):
            left = np.flatnonzero(within[:, k] & ~within[:, (k + 1) % 4])
            open_ = np.ones(len(left), dtype=bool)
            for step in (1, 2, 3):
                other = np.where(joined[left], (k + step) % 4, (k - step) % 4)
                enters = open_ & ~within[left, other] & within[left, (other + 1) % 4]
                after |= zip(sides[left[enters], k].tolist(),
                             sides[left[enters], other[enters]].tolist(), strict=True)
                open_ &= ~enters
        out = []
        while after:
            start, at = after.popitem()
            ring = [start]
            while at != start:
                ring.append(at)
                at = after.pop(at)
            number = np.array(ring)
            up = number >= first_up
            a, b = np.divmod(number - first_up * up, high)
            here, there = value[a, b], value[a + ~up, b + up]
            share = here / (here - there)
            cell = np.stack([a + share * ~up, b + share * up], axis=1) - 1
            out.append(self.low + self.step * cell)
        return out


def _area(line: Floats) -> float:
    after = np.roll(line, -1, axis=0)
    return float(np.sum(line[:, 0] * after[:, 1] - line[:, 1] * after[:, 0])) / 2


def _core(grid: _Grid, pieces: Floats, asked: Asked) -> Floats:
    """The field of where the middle of the ball has room in one section: what
    is finer is gone, and the outline lies half a ball farther out."""
    ball, step = asked.detail / 2, grid.step
    reach = ball + 2 * step
    flat = asked.above is not None
    away = grid.far(pieces, reach)
    # Where the ball gets from outside. What lies under a flat underside is
    # not outside.
    free, _ = label(away > ball)
    rim = [free[0], free[-1], free[:, -1], *([] if flat else [free[:, 0]])]
    numbers = np.unique(np.concatenate(rim))
    outside = np.isin(free, numbers[numbers > 0])
    body = np.where(outside, ball - away, np.maximum(ball - away, 1e-6))
    closed = grid.signed(body, reach) - ball
    return np.asarray(grid.signed(closed, reach) - ball)


def _smooth(grid: _Grid, pieces: Floats, asked: Asked) -> Floats | None:
    """The field of one section: how far each place lies inside its smooth
    outline. None where there is none."""
    ball, step = asked.detail / 2, grid.step
    core = _core(grid, pieces, asked)
    # Of what the ball fits into, the piece on the middle, or else the largest.
    apart, count = label(core > 0)
    if count == 0:
        return None
    sizes = np.bincount(apart.reshape(-1), minlength=count + 1)
    sizes[0] = 0
    if asked.mirrored:
        on = np.zeros_like(sizes, dtype=bool)
        on[apart[grid.shape[0] // 2]] = True
        sizes = np.where(on, sizes, 0)
    if sizes.max() == 0:
        return None
    core = np.where(apart == int(sizes.argmax()), core, np.minimum(core, -1e-6))
    smooth = np.asarray(grid.signed(core, 2 * ball + 6 * step) + ball)
    if asked.above is not None and not asked.undercuts:
        # Last, so that a wing or a floor plate, which is gone by now, casts
        # nothing down.
        smooth = np.maximum.accumulate(smooth[:, ::-1], axis=1)[:, ::-1]
    return smooth


def _outline(grid: _Grid, field: Floats, asked: Asked) -> Floats:
    """The outline of a section's field, from its start: for a body round all
    about once round to the left from the bottom of its middle, and with a flat
    underside from the right end of that over the top to the left end."""
    ring = max(grid.loops(field), key=_area, default=None)
    if ring is None:
        raise NoSection("nothing", 0.0)
    after = np.roll(ring, -1, axis=0)
    if asked.above is None:
        middle = 0.0 if asked.mirrored else float(ring[:, 0].min() + ring[:, 0].max()) / 2
        over = np.flatnonzero((ring[:, 0] <= middle) & (after[:, 0] > middle))
        k = int(over[np.argmin(ring[over, 1])])
        a, b = ring[k], after[k]
        start = a + (b - a) * ((middle - a[0]) / (b[0] - a[0]))
        return np.vstack([start, np.roll(ring, -k - 1, axis=0), start])
    level = asked.above
    rises = np.flatnonzero((ring[:, 1] <= level) & (after[:, 1] > level))
    if not len(rises):
        raise NoSection("hangs", 0.0)
    k = int(rises[np.argmax(ring[rises, 0])])
    ring = np.vstack([ring[k], np.roll(ring, -k - 1, axis=0)])
    falls = 1 + int(np.argmax(ring[1:, 1] <= level))
    for i, j in ((0, 1), (falls, falls - 1)):
        a, b = ring[i], ring[j]
        ring[i] = a + (b - a) * ((level - a[1]) / (b[1] - a[1]))
    return ring[:falls + 1]


def _points(line: Floats, count: int, asked: Asked) -> Floats:
    """`count` points along an outline, an even way apart."""
    way = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1))])
    round_ = asked.above is None
    places = np.linspace(0, way[-1], count + round_)[:count]
    points = np.column_stack([np.interp(places, way, line[:, k]) for k in (0, 1)])
    if asked.mirrored:
        turned = np.roll(points[::-1], 1, axis=0) if round_ else points[::-1]
        points = (points + turned * (-1.0, 1.0)) / 2
    return points


def _curve(points: Floats, steps: int, closed: bool) -> Floats:
    """Places on the smooth curve through `points`, as the core lays it
    (`acw_core::spline`)."""
    if closed:
        points = np.vstack([points, points[:1]])
    knots = np.concatenate(
        [[0.0], np.cumsum(np.sqrt(np.linalg.norm(np.diff(points, axis=0), axis=1)))])
    curve = CubicSpline(knots, points, bc_type="periodic" if closed else "not-a-knot")
    return np.asarray(curve(np.interp(np.arange(steps * (len(points) - 1) + 1) / steps,
                                      np.arange(len(points)), knots)))


def _blended(fields: Floats, width: float) -> Floats:
    """Each field averaged with its neighbours, `width` of them to each side at
    most weight. Beyond an end the change goes on as it was before it."""
    count, reach = len(fields), math.ceil(4 * width)
    weights = np.zeros((count, count))
    for i in range(count):
        for j in range(i - reach, i + reach + 1):
            share = math.exp(-0.5 * ((i - j) / width) ** 2)
            end = 0 if j < 0 else count - 1
            if 0 <= j < count:
                weights[i, j] += share
            else:
                weights[i, end] += 2 * share
                weights[i, min(count - 1, max(0, 2 * end - j))] -= share
    weights /= weights.sum(axis=1, keepdims=True)
    return np.tensordot(weights, fields, axes=1)


def _runs(there: list[bool], loose: tuple[bool, bool]) -> tuple[int, int]:
    """The first and the last of a row of cuts without a gap. An end that is
    not `loose` belongs to it."""
    edges = np.flatnonzero(np.diff(np.concatenate([[False], there, [False]]).astype(int)))
    runs = [(int(a), int(b) - 1) for a, b in edges.reshape(-1, 2)]
    if not loose[0]:
        runs = [run for run in runs if run[0] == 0]
    if not loose[1]:
        runs = [run for run in runs if run[1] == len(there) - 1]
    return max(runs, key=lambda run: run[1] - run[0], default=(0, -1))


def _middle(triangles: Floats, asked: Asked) -> float:
    """Where the plane lies that has one side of the model like the other: as
    far from both sides as in most sections, without the fine parts. So neither
    an aerial nor a mirror on one side moves it."""
    side = 1 if asked.axis == 0 else 0
    grid, pieces = _laid(triangles, np.linspace(asked.start, asked.end, LOOKS),
                         replace(asked, mirrored=False))
    sides = []
    for some in pieces:
        if loops := grid.loops(_core(grid, some, asked)):
            across = np.concatenate(loops)[:, 0]
            sides.append((float(across.min()), float(across.max())))
    low, high = (float(corner[side]) for corner in extent(triangles))
    middle = (low + high) / 2
    if sides:
        found = float(np.median([(a + b) / 2 for a, b in sides]))
        # The corners of the model are exact, and the grid is not.
        if abs(found - middle) > grid.step:
            middle = found
        low, high = min(a for a, _ in sides), max(b for _, b in sides)
    return 0.0 if abs(middle) <= MIDDLE * (high - low + asked.detail) else round(middle, 2)


def smooth_sections(triangles: Floats, asked: Asked) -> dict[str, Any]:
    """The sections of a body over `triangles`: `at_mm`, where each stands
    along the axis, `points_mm`, the points of each outline in the other two
    axes, `middle_mm`, about which they are alike, and `off`, how far the body
    lies from the outlines it was asked to follow."""
    axis = asked.axis
    side = 1 if axis == 0 else 0
    middle = _middle(triangles, asked) if asked.mirrored else 0.0
    if asked.mirrored:
        triangles = triangles.copy()
        triangles[:, :, side] -= middle

    start, end = asked.start, asked.end
    if any(asked.loose):
        # A first look, to find where the model has something to follow.
        count = math.ceil((end - start) / asked.every * 2) + 1
        at = np.linspace(start, end, max(count, 2 * FEWEST))
        grid, pieces = _laid(triangles, at, asked)
        there = [_smooth(grid, some, asked) is not None for some in pieces]
        first, last = _runs(there, asked.loose)
        if last - first < 1:
            raise NoSection("nothing", float(at[there.index(False)]) if False in there else start)
        start, end = float(at[first]), float(at[last])
    sections = max(FEWEST, round((end - start) / asked.every) + 1)
    at = np.linspace(start, end, BETWEEN * (sections - 1) + 1)
    grid, pieces = _laid(triangles, at, asked)
    fields = []
    for x, some in zip(at, pieces, strict=True):
        field = _smooth(grid, some, asked)
        if field is None:
            raise NoSection("nothing", float(x))
        fields.append(field.astype(np.float32))
    model = np.stack(fields)
    wanted = _outlines(grid, at, model, asked)
    for blend in BLENDS:
        points = _laid_points(_outlines(grid, at[::BETWEEN],
                                        _blended(model, blend * BETWEEN)[::BETWEEN], asked), asked)
        folds = None if asked.wall is None else _folds(at[::BETWEEN], points, asked.wall, asked)
        if folds is None:
            break
    else:
        raise NoSection("tight", folds)
    off = _off(at, points, wanted, asked)
    points[:, :, 0] += middle
    return {
        "at_mm": [round(float(x), 2) for x in at[::BETWEEN]],
        "points_mm": (np.round(points, 2) + 0.0).tolist(),
        "middle_mm": middle if asked.mirrored else None,
        "off": off,
    }


def _outlines(grid: _Grid, at: Floats, fields: Floats, asked: Asked) -> list[Floats]:
    lines = []
    for x, field in zip(at, fields, strict=True):
        try:
            lines.append(_outline(grid, field.astype(np.float64), asked))
        except NoSection as none:
            raise NoSection(none.why, float(x)) from none
    return lines


def _laid_points(lines: list[Floats], asked: Asked) -> Floats:
    """The points of each outline, as many for all of them."""
    longest = max(float(np.linalg.norm(np.diff(line, axis=0), axis=1).sum()) for line in lines)
    fewest, most = POINTS
    # An odd number: one lies on the middle of the top.
    count = min(most, max(fewest, math.ceil(longest / (APART * asked.detail)) // 2 * 2 + 1))
    return np.stack([np.round(_points(line, count, asked) / STEP_MM) * STEP_MM for line in lines])


def _folds(at: Floats, points: Floats, wall: float, asked: Asked) -> float | None:
    """Where along the axis the inside of a wall of `wall` runs into itself
    most, or None where it does not. The wall is laid on a net of places on the
    body through `points`: seven between two sections and between two points."""
    closed = asked.above is None
    fine = np.interp(np.arange(8 * (len(at) - 1) + 1) / 8, np.arange(len(at)), at)
    net = np.stack([_curve(line, 8, closed) for line in CubicSpline(at, points, axis=0)(fine)])
    outside = np.dstack([np.broadcast_to(fine[:, None], net.shape[:2]), net])
    along, around = np.gradient(outside, axis=0), np.gradient(outside, axis=1)
    if closed:
        around[:, 0] = around[:, -1] = (outside[:, 1] - outside[:, -2]) / 2
    # An outline has the inside on its left, so this looks inward.
    inward = np.cross(along, around)
    inward /= np.linalg.norm(inward, axis=2, keepdims=True)
    inside = outside + wall * inward
    back = np.zeros(len(fine))
    for axis in (0, 1):
        steps, ahead = np.diff(inside, axis=axis), np.diff(outside, axis=axis)
        turned = np.where(np.sum(steps * ahead, axis=2) < 0, np.linalg.norm(steps, axis=2), 0.0)
        worst = turned.max(axis=1)
        back[:len(worst)] = np.maximum(back[:len(worst)], worst)
    return float(fine[int(np.argmax(back))]) if back.max() > FOLD_MM else None


def _laid(triangles: Floats, at: Floats, asked: Asked) -> tuple[_Grid, list[Floats]]:
    """The cuts at each place of `at`, and one grid that holds them all."""
    if len(at) > CUTS:
        raise ValueError("too many sections")
    # At the very end of a model there is an outline too, right behind its face.
    first, last = (float(corner[asked.axis]) for corner in extent(triangles))
    pieces = []
    for x in at:
        if first - STEP_MM <= x <= last + STEP_MM:
            x = min(max(x, first + WITHIN), last - WITHIN)
        some = cut(triangles, asked.axis, float(x))
        if asked.mirrored:
            some = np.concatenate([some, some * (-1.0, 1.0)])
        pieces.append(some if asked.above is None else _above(some, asked.above))
    step = asked.detail / ACROSS
    room = 2 * asked.detail + 4 * step
    held = np.concatenate(pieces).reshape(-1, 2)
    if not len(held):
        raise NoSection("nothing", float(at[0]))
    low, high = held.min(axis=0) - room, held.max(axis=0) + room
    if asked.mirrored:
        # A column of the grid lies on the middle.
        half = math.ceil(max(-low[0], high[0]) / step) * step
        low[0], high[0] = -half, half
    if asked.above is not None:
        low[1] = asked.above - math.ceil(room / step) * step
        # Below the flat underside each outline goes straight on.
        for i, some in enumerate(pieces):
            feet = some.reshape(-1, 2)
            feet = feet[feet[:, 1] == asked.above]
            down = np.column_stack([feet[:, 0], np.full(len(feet), low[1] - step)])
            pieces[i] = np.concatenate([some, np.stack([feet, down], axis=1)])
    return _Grid(low, high, step), pieces


def _off(at: Floats, points: Floats, wanted: list[Floats], asked: Asked) -> dict[str, float]:
    """How far the body through `points` lies from the `wanted` outlines, at
    the sections and between them: mostly, at most, and where that is. The
    outlines are the model's own without its fine parts, before they are
    blended along the axis."""
    closed = asked.above is None
    # The nearest of places this close together is as good as the line.
    close = asked.detail / ACROSS / 8
    between = CubicSpline(at[::BETWEEN], points, axis=0)(at)
    usual, most = [], []
    for laid, line in zip(between, wanted, strict=True):
        ours = _curve(laid, 8, closed)
        theirs = _spots(np.stack(list(pairwise(line))), close)
        ways = [cKDTree(theirs).query(ours)[0],
                cKDTree(_spots(np.stack(list(pairwise(ours))), close)).query(line)[0]]
        usual.append(np.median(ways[0]))
        most.append(max(float(way.max()) for way in ways))
    where = int(np.argmax(most))
    return {"usual_mm": round(float(np.median(usual)), 2), "most_mm": round(most[where], 2),
            "at_mm": round(float(at[where]), 2)}
