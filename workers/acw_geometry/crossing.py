"""Whether the sides of a loft run through each other (F-101, ACW-228).

The kernel's check of a solid looks at each face by itself, so it passes a
loft whose sides cross. Such a part has a closed mesh and a wrong volume, and
its walls cross in the slicer. Four things make a loft do so:

- Two profiles are too unlike, or thin ones swing out by more than they are
  thick: a cut across the loft crosses itself.
- A smooth surface runs past a profile and comes back, where the next profiles
  are spaced unevenly.
- The plane of one profile cuts through its neighbour, so sides pass through
  one of the two flat ends.
- A waist between round profiles swings in past the middle, so all sides pass
  through one point there and come out opposite.

A net laid over the sides finds the first three where one of its edges goes
through a cell of it, or through a flat end. In the fourth no side goes through
another beside that point, but there the net turns inside out. The net is laid
from points, so it strays a little from a curved side, and two walls that lie
close can seem to cross. What a coarse net finds therefore counts only when a
finer one finds it too.
"""

from __future__ import annotations

from collections.abc import Callable, Iterator

import numpy as np
from numpy.typing import NDArray

Floats = NDArray[np.float64]
Ints = NDArray[np.intp]

# How far a side must come out behind a flat end to run through it (mm): as much
# as two parts may share before they collide (F-112).
HAIR_MM = 0.01
# An edge that ends nearer than this to a cell's plane ends on it (mm), and one
# that meets a triangle within this share of a side meets its side.
ON_PLANE_MM = 1e-6
ON_SIDE_OF = 1e-3
# How many points lie round a loft, and how many on each side of it at least.
AROUND = 64
PER_SIDE = 3
# How many rings of points lie from each profile to the next.
RINGS = 12
# How much finer the net is that confirms a crossing, both ways.
FINER = 3
# How many cells side by side are looked at as one before each of them is.
BLOCK = 16
# How many pairs of rows are looked at in one step, and the square of it for
# pairs of blocks.
AT_ONCE = 64

# Lays the net: how many points on each side, and how many rings from each
# profile to the next. It gives the points, one row a ring, and the last
# profile's ring as the last row.
Net = Callable[[int, int], Floats]


def crossing(net: Net, sides: int) -> tuple[int, int] | None:
    """The two gaps between profiles, counted from 0, whose sides run through
    each other, or None. They are the same where a gap crosses itself."""
    points = max(PER_SIDE, -(-AROUND // sides))
    if _crossing(net(points, RINGS)) is None:
        return None
    found = _crossing(net(points * FINER, RINGS * FINER))
    if found is None:
        return None
    first, second = sorted(row // (RINGS * FINER) for row in found)
    return first, second


def _crossing(net: Floats) -> tuple[int, int] | None:
    """The rows of two cells of the net that run through each other."""
    near, far = net[:-1], net[1:]
    # Between two rings the net turns inside out where most of it changes sides
    # of the middle. One point alone may, as on the way round a deep notch.
    spokes = net - net.mean(axis=1, keepdims=True)
    turned = np.nonzero(np.einsum("ijk,ijk->i", spokes[:-1], spokes[1:]) <= 0)[0]
    if len(turned):
        return int(turned[0]), int(turned[0])
    corners = np.stack([near, np.roll(near, -1, axis=1), np.roll(far, -1, axis=1), far], axis=2)
    for rows, others, places, beside in _close(corners.min(axis=2), corners.max(axis=2)):
        one, other = corners[rows, places], corners[others, beside]
        hit = _pierces(one, other) | _pierces(other, one)
        if hit.any():
            k = int(np.argmax(hit))
            return int(rows[k]), int(others[k])
    for end, row in ((net[0], 0), (net[-1], len(net) - 2)):
        through = _through_end(net, end)
        if through is not None:
            return row, through
    return None


def _close(low: Floats, high: Floats) -> Iterator[tuple[Ints, Ints, Ints, Ints]]:
    """The pairs of cells whose boxes overlap, some at a time. Cells that share
    a corner are left out: they meet there, and most pairs are such. Whole rows
    are looked at first, then blocks of cells, so that a loft with hundreds of
    sides takes neither minutes nor gigabytes."""
    count = low.shape[1]
    row_low, row_high = low.min(axis=1), high.max(axis=1)
    rows, others = np.nonzero(np.triu(
        _overlap(row_low[:, None], row_high[:, None], row_low[None], row_high[None])))
    starts = np.arange(0, count, BLOCK)
    block_low = np.minimum.reduceat(low, starts, axis=1)
    block_high = np.maximum.reduceat(high, starts, axis=1)
    inside = np.arange(BLOCK)
    for first in range(0, len(rows), AT_ONCE):
        a, b = rows[first:first + AT_ONCE], others[first:first + AT_ONCE]
        pairs, ones, twos = np.nonzero(_overlap(block_low[a, :, None], block_high[a, :, None],
                                                block_low[b, None], block_high[b, None]))
        for at in range(0, len(pairs), AT_ONCE * AT_ONCE):
            part = slice(at, at + AT_ONCE * AT_ONCE)
            row, other = a[pairs[part], None], b[pairs[part], None]
            i, j = starts[ones[part], None] + inside, starts[twos[part], None] + inside
            # The last block can be shorter than the others.
            here, there = np.minimum(i, count - 1), np.minimum(j, count - 1)
            boxes = _overlap(low[row, here][:, :, None], high[row, here][:, :, None],
                             low[other, there][:, None], high[other, there][:, None])
            boxes &= (i < count)[:, :, None] & (j < count)[:, None]
            k, u, v = np.nonzero(boxes)
            way = (i[k, u] - j[k, v]) % count
            apart = (other[k, 0] - row[k, 0] > 1) | ((way > 1) & (way < count - 1))
            k, u, v = k[apart], u[apart], v[apart]
            yield row[k, 0], other[k, 0], i[k, u], j[k, v]


def _overlap(low: Floats, high: Floats, others_low: Floats,
             others_high: Floats) -> NDArray[np.bool_]:
    """Whether boxes overlap, given their lowest and their highest corners."""
    found: NDArray[np.bool_] = low[..., 0] <= others_high[..., 0]
    found = found & (others_low[..., 0] <= high[..., 0])
    for axis in (1, 2):
        found &= low[..., axis] <= others_high[..., axis]
        found &= others_low[..., axis] <= high[..., axis]
    return found


def _pierces(cells: Floats, others: Floats) -> NDArray[np.bool_]:
    """Whether an edge of each cell goes through the cell beside it in `others`,
    which is two triangles. The edges run from the cell's first corner."""
    hit = np.zeros(len(cells), dtype=bool)
    a = cells[:, 0]
    for u, v in ((1, 2), (2, 3)):
        p, q, r = others[:, 0], others[:, u], others[:, v]
        normal = np.cross(q - p, r - p)
        size = np.linalg.norm(normal, axis=1)
        above = _dot(a - p, normal)
        for end in (1, 2, 3):
            way = cells[:, end] - a
            below = above + _dot(way, normal)
            through = np.minimum(abs(above), abs(below)) > ON_PLANE_MM * size
            k = np.nonzero((above * below < 0) & through & ~hit)[0]
            # Where the edge meets the plane, and whether that lies inside the
            # triangle and not on a side of it. A step in the outline can shrink
            # to nothing and grow the other way: edges then meet the corner of
            # the next side, and nothing is wrong.
            at = a[k] + way[k] * (above[k] / (above[k] - below[k]))[:, None]
            within = np.ones(len(k), dtype=bool)
            for s, e in ((p[k], q[k]), (q[k], r[k]), (r[k], p[k])):
                within &= (_dot(np.cross(e - s, at - s), normal[k])
                           > ON_SIDE_OF * size[k] * size[k])
            hit[k[within]] = True
    return hit


def _through_end(net: Floats, end: Floats) -> int | None:
    """The row of a cell with an edge that goes through a flat end, or None.
    `end` is the end's outline."""
    base = end[0]
    normal = np.cross(end - base, np.roll(end, -1, axis=0) - base).sum(axis=0)
    height = (net - base) @ (normal / np.linalg.norm(normal))
    # The outline and the plane seen along the normal's largest part.
    axes = [axis for axis in range(3) if axis != int(np.argmax(abs(normal)))]
    x, y = end[:, axes].T
    next_x, next_y = np.roll(x, -1), np.roll(y, -1)
    count = net.shape[1]
    for down, on in ((1, 0), (0, 1)):
        above = height[:len(net) - down]
        below = np.roll(height, -on, axis=1)[down:]
        rows, places = np.nonzero((above < 0) != (below < 0))
        beyond = (places + on) % count
        deep = np.minimum(_reach(height, rows, places, -down, -on),
                          _reach(height, rows + down, beyond, down, on)) > HAIR_MM
        rows, places, beyond = rows[deep], places[deep], beyond[deep]
        near, far = net[rows, places], net[rows + down, beyond]
        share = above[rows, places] / (above[rows, places] - below[rows, places])
        px, py = (near + (far - near) * share[:, None])[:, axes].T[:, :, None]
        # A point lies inside when a ray from it meets the outline an odd
        # number of times.
        spans = (y > py) != (next_y > py)
        with np.errstate(divide="ignore", invalid="ignore"):
            meets = spans & (px < x + (py - y) * (next_x - x) / (next_y - y))
        inside = meets.sum(axis=1) % 2 == 1
        if inside.any():
            return min(int(rows[np.argmax(inside)]), len(net) - 2)
    return None


def _reach(height: Floats, rows: Ints, places: Ints, down: int, on: int) -> Floats:
    """How far from a plane the net gets from each of some points on, when it is
    followed `down` rows and `on` places at a time until it comes back."""
    under = height[rows, places] < 0
    reach = abs(height[rows, places])
    away = np.ones(len(rows), dtype=bool)
    for step in range(1, len(height) if down else height.shape[1]):
        row = rows + step * down
        away &= (row >= 0) & (row < len(height))
        if not away.any():
            break
        there = height[np.clip(row, 0, len(height) - 1), (places + step * on) % height.shape[1]]
        away &= (there < 0) == under
        reach = np.where(away, np.maximum(reach, abs(there)), reach)
    return reach


def _dot(a: Floats, b: Floats) -> Floats:
    out: Floats = np.einsum("ij,ij->i", a, b)
    return out
