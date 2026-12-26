"""STL files: their triangles, and the faces to measure them by (F-700,
F-704; architecture, "Imported files").

An STL file holds triangles and nothing else. To measure one, to stand
something on it or to pick a side of it, it needs faces. `regions` finds
them: triangles that lie on one plane are a flat face, strips that go round
one axis are a round face with a radius, and what is left and bends smoothly
is a free face. A free face has an outline and an area, but no plane, no axis
and no radius.

Only the triangles are the truth. The plane or the cylinder of a face is what
they fit within `FIT_MM`, or within the noise of the file's own numbers, and
the file's vertices are never moved.

The faces are in the order of their first triangle in the file, so the same
file gives the same faces every time (NF-09).
"""

from __future__ import annotations

import math
import struct
from collections.abc import Iterator
from dataclasses import dataclass, field, replace

import numpy as np
from numpy.typing import NDArray
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

Floats = NDArray[np.float64]
Ints = NDArray[np.int64]

# The most triangles a file may have. The view stays smooth with them, and
# they are read in some seconds (NF-01, NF-05).
MAX_TRIANGLES = 500_000

# Two triangles lie on one plane when they turn by less than this.
FLAT_RAD = math.radians(0.1)
# Two faces meet smoothly when they turn by at most this. A round face of 12
# strips turns by 30 degrees at each.
SMOOTH_RAD = math.radians(31.0)
# A flat piece this much wider than the strips beside it is a face of its
# own, such as the top of a plate beside its rounded edge.
WIDER = 2.5
# A flat piece this much larger than what it runs into smoothly is a face of
# its own too, such as the end of a pin beside its rounded rim.
LARGER = 4.0
# Strips lie along one axis when their directions agree this well.
ALONG_RAD = math.radians(0.5)
# How far the corners of a round face may lie off its cylinder, in mm, and as
# a share of its radius for what a file rounds.
FIT_MM = 0.002
FIT_SHARE = 1e-4
# How well the corners must settle the radius, as a share of it. A short arc
# says little: corners that stray a little from it allow many radii.
SURE_SHARE = 1e-3
# Directions this near to each other are one: the noise of the file's numbers
# would keep two holes of one plate from being parallel.
AGREE_RAD = 3e-5
# The fewest strips of a round face.
MIN_STRIPS = 3

HEADER = 80
COUNT = struct.Struct("<I")
RECORD = np.dtype([("normal", "<f4", 3), ("corners", "<f4", (3, 3)), ("extra", "<u2")])


class StlError(ValueError):
    """The bytes are no STL file this app reads; the text says why, and `why`
    in one word, as `imported.Unreadable` does."""

    def __init__(self, text: str, why: str = "broken") -> None:
        super().__init__(text)
        self.why = why


@dataclass(frozen=True)
class Fit:
    """The plane or the cylinder of a face. `way` is the outward normal of a
    plane, or the direction of the axis; `radius` is 0 for a plane. `hollow`
    says that the material lies outside of the cylinder, as round a hole."""

    kind: str
    point: Floats
    way: Floats
    radius: float = 0.0
    hollow: bool = False


@dataclass(frozen=True)
class Border:
    """The line between two faces, as the vertices along it. Both faces are
    the same where the surface ends."""

    faces: tuple[int, int]
    line: Ints
    smooth: bool


@dataclass
class Meshed:
    """The triangles of a file, sorted by the face they belong to."""

    points: Floats
    triangles: Ints
    # The first triangle of each face, and the end of the last one.
    starts: Ints
    fits: list[Fit | None]
    borders: list[Border] = field(default_factory=list)
    # Whether the surface ends somewhere, so that it bounds no volume.
    open: bool = False

    @property
    def faces(self) -> int:
        return len(self.fits)

    def corners(self, face: int) -> Floats:
        """The triangles of `face`, as three points each."""
        return self.points[self.triangles[self.starts[face]:self.starts[face + 1]]]


# ---- Reading -----------------------------------------------------------------


def read(data: bytes) -> Floats:
    """The triangles in the bytes of an STL file, binary or text, as three
    points each."""
    found = _binary(data)
    if found is None:
        found = _text(data)
    if not np.isfinite(found).all():
        raise StlError("a corner of a triangle has no place")
    if len(found) > MAX_TRIANGLES:
        raise StlError(too_many(len(found)), "large")
    return found


def too_many(count: int) -> str:
    return (f"it has {count:,} triangles, and the most is {MAX_TRIANGLES:,}: make the mesh "
            "coarser first")


def _binary(data: bytes) -> Floats | None:
    """The triangles of a binary file, whose length follows from its count.
    None when it is not one: some binary files start with `solid` too."""
    start = HEADER + COUNT.size
    if len(data) < start:
        return None
    (count,) = COUNT.unpack_from(data, HEADER)
    if len(data) < start + count * RECORD.itemsize or count == 0:
        return None
    if data[:HEADER].lstrip().startswith(b"solid") and len(data) != start + count * RECORD.itemsize:
        return None
    if count > MAX_TRIANGLES:
        raise StlError(too_many(count), "large")
    records = np.frombuffer(data, dtype=RECORD, count=count, offset=start)
    return np.asarray(records["corners"], dtype=np.float64)


def _text(data: bytes) -> Floats:
    """The triangles of a text file."""
    if not data.lstrip()[:5].lower() == b"solid":
        raise StlError("it is neither a binary nor a text STL file")
    rows: list[tuple[float, float, float]] = []
    try:
        for line in data.splitlines():
            words = line.split()
            if words and words[0].lower() == b"vertex":
                x, y, z = words[1:4]
                rows.append((float(x), float(y), float(z)))
                if len(rows) > 3 * MAX_TRIANGLES:
                    raise StlError(f"it has more than {MAX_TRIANGLES:,} triangles: make the mesh "
                                   "coarser first", "large")
    except StlError:
        raise
    except ValueError as err:
        raise StlError("a corner of a triangle cannot be read") from err
    if not rows or len(rows) % 3:
        raise StlError("it holds no whole triangles", "empty")
    return np.array(rows, dtype=np.float64).reshape(-1, 3, 3)


# ---- Faces -------------------------------------------------------------------


def _groups(count: int, a: Ints, b: Ints) -> Ints:
    """Which group each of `count` things is in, when the pairs of `a` and
    `b` hang together."""
    links = coo_matrix((np.ones(len(a), dtype=np.int8), (a, b)), shape=(count, count))
    return np.asarray(connected_components(links, directed=False)[1], dtype=np.int64)


def _welded(corners: Floats, grain: float) -> tuple[Floats, Ints]:
    """The points of `corners` without repeats, and the triangles by them.
    Points in one cell of `grain` are one. Triangles without an area go."""
    flat = corners.reshape(-1, 3)
    cells = np.round(flat / grain).astype(np.int64)
    _, first, place = np.unique(cells, axis=0, return_index=True, return_inverse=True)
    # In the order the file names them.
    order = np.argsort(first, kind="stable")
    rank = np.empty_like(order)
    rank[order] = np.arange(len(order))
    points = flat[first[order]]
    triangles = rank[place.reshape(-1)].reshape(-1, 3)
    a, b, c = triangles.T
    whole = (a != b) & (b != c) & (a != c)
    triangles = triangles[whole]
    p = points[triangles]
    area = np.linalg.norm(np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=1)
    return points, triangles[area > grain * grain]


def _normals(points: Floats, triangles: Ints) -> tuple[Floats, Floats]:
    """The normal and the area of each triangle."""
    p = points[triangles]
    cross = np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])
    size = np.linalg.norm(cross, axis=1)
    return cross / size[:, None], size / 2


def _turn(a: Floats, b: Floats) -> Floats:
    """The angle between the unit vectors of two lists."""
    return np.arctan2(np.linalg.norm(np.cross(a, b), axis=1), (a * b).sum(axis=1))


@dataclass(frozen=True)
class _Edges:
    """Each edge of the mesh once: its two vertices, how many triangles it
    has, and the first two of them."""

    ends: Ints
    count: Ints
    sides: Ints


def _edges(triangles: Ints) -> _Edges:
    half = np.concatenate([triangles[:, [0, 1]], triangles[:, [1, 2]], triangles[:, [2, 0]]])
    owner = np.tile(np.arange(len(triangles)), 3)
    ends = np.sort(half, axis=1)
    order = np.lexsort((owner, ends[:, 1], ends[:, 0]))
    ends, owner = ends[order], owner[order]
    new = np.ones(len(ends), dtype=bool)
    new[1:] = (ends[1:] != ends[:-1]).any(axis=1)
    start = np.flatnonzero(new)
    count = np.diff(np.append(start, len(ends)))
    second = np.where(count > 1, owner[np.minimum(start + 1, len(owner) - 1)], owner[start])
    return _Edges(ends[start], count, np.column_stack([owner[start], second]))


def _open(triangles: Ints) -> bool:
    """Whether the triangles leave an edge that is not run along as often one
    way as the other: there the surface ends, or turns inside out."""
    one = np.concatenate([triangles[:, 0], triangles[:, 1], triangles[:, 2]])
    other = np.concatenate([triangles[:, 1], triangles[:, 2], triangles[:, 0]])
    count = int(triangles.max()) + 1
    _, edge = np.unique(np.minimum(one, other) * count + np.maximum(one, other),
                        return_inverse=True)
    return bool(np.bincount(edge, weights=np.where(one < other, 1, -1)).any())


def meshed(corners: Floats, scale: float) -> Meshed:
    """The faces of the triangles `corners`, made `scale` times as large.

    The faces are found at the size the file has, so that a drawing at full
    size and the same one at 1:7 have the same faces."""
    size = float(np.ptp(corners.reshape(-1, 3), axis=0).max(initial=0.0))
    if size <= 0.0:
        raise StlError("its triangles have no size", "empty")
    # What single precision keeps of a number of this size.
    grain = max(size, float(np.abs(corners).max())) * 2.0 ** -22
    points, triangles = _welded(corners, grain)
    if not len(triangles):
        raise StlError("its triangles have no area", "empty")
    face_of, fits = _faces(points, triangles, grain)
    fits = _agreed(fits)
    # The faces by their first triangle, and the triangles by their face.
    _, first = np.unique(face_of, return_index=True)
    order = np.argsort(first, kind="stable")
    rank = np.empty_like(order)
    rank[order] = np.arange(len(order))
    face_of = rank[face_of]
    sorted_ = np.argsort(face_of, kind="stable")
    triangles, face_of = triangles[sorted_], face_of[sorted_]
    starts = np.searchsorted(face_of, np.arange(len(order) + 1))
    found = Meshed(points * scale, triangles, starts,
                   [_scaled(fits.get(int(i)), scale) for i in order])
    found.borders = list(_borders(points, triangles, face_of))
    found.open = _open(triangles)
    return found


def _agreed(fits: dict[int, Fit]) -> dict[int, Fit]:
    """`fits` with one direction for all that run nearly the same way: the
    first one's, or the file's own axis."""
    ways = np.vstack([np.eye(3), np.empty((len(fits), 3))])
    known = 3
    out = {}
    for face, fit in fits.items():
        along = ways[:known] @ fit.way
        apart = np.linalg.norm(ways[:known] * np.sign(along)[:, None] - fit.way, axis=1)
        nearest = int(np.argmin(apart))
        if apart[nearest] <= AGREE_RAD:
            way = ways[nearest] * np.sign(along[nearest])
            out[face] = replace(fit, way=way + 0.0)
        else:
            ways[known] = fit.way
            known += 1
            out[face] = fit
    return out


def _scaled(fit: Fit | None, scale: float) -> Fit | None:
    return fit and replace(fit, point=fit.point * scale, radius=fit.radius * scale)


def _faces(points: Floats, triangles: Ints, grain: float) -> tuple[Ints, dict[int, Fit]]:
    """Which face each triangle belongs to, and what each face fits."""
    normals, areas = _normals(points, triangles)
    edges = _edges(triangles)
    inner = edges.count == 2
    ends, sides = edges.ends[inner], edges.sides[inner]
    turn = _turn(normals[sides[:, 0]], normals[sides[:, 1]])

    # Flat pieces: triangles that do not turn where they meet. A chain of
    # them could creep round a large curve, so a piece whose triangles stray
    # from their mean by more than the limit falls apart again.
    flat = turn < FLAT_RAD
    piece = _groups(len(triangles), sides[flat, 0], sides[flat, 1])
    way = _mean(normals * areas[:, None], piece)
    bent = np.bincount(piece, weights=_turn(normals, way[piece]) > 2 * FLAT_RAD) > 0
    if bent.any():
        alone = bent[piece]
        piece = np.where(alone, piece.max() + 1 + np.arange(len(piece)), piece)
        piece = np.unique(piece, return_inverse=True)[1].reshape(-1)
        way = _mean(normals * areas[:, None], piece)
    count = int(piece.max()) + 1
    area = np.bincount(piece, weights=areas, minlength=count)

    # Where two pieces meet smoothly, and along which line.
    a, b = piece[sides[:, 0]], piece[sides[:, 1]]
    smooth = (a != b) & (_turn(way[a], way[b]) <= SMOOTH_RAD)
    a, b, ends = a[smooth], b[smooth], ends[smooth]
    line = points[ends[:, 1]] - points[ends[:, 0]]
    length = np.linalg.norm(line, axis=1)
    line /= length[:, None]

    fits: dict[int, Fit] = {}
    # The face of each piece: at first the piece itself.
    face = np.arange(count)
    round_ = np.zeros(count, dtype=bool)
    corners = _corners_of(piece, triangles, count)
    for strips, fit in _rounds(points, corners, way, area, a, b, line, length, grain):
        face[strips] = strips.min()
        round_[strips] = True
        fits[int(strips.min())] = fit

    # What is left and runs on smoothly is one free face, but for a flat
    # piece that is much larger than everything it runs into.
    left = ~round_[a] & ~round_[b]
    a, b = a[left], b[left]
    largest = np.zeros(count)
    np.maximum.at(largest, a, area[b])
    np.maximum.at(largest, b, area[a])
    many = np.bincount(piece, minlength=count) > 1
    own = many & (area > LARGER * largest)
    keep = ~own[a] & ~own[b]
    free = _groups(count, a[keep], b[keep])
    lowest = np.full(int(free.max()) + 1, count)
    np.minimum.at(lowest, free, np.arange(count))
    face = np.where(round_, face, lowest[free])

    size = np.bincount(np.unique(np.column_stack([face, np.arange(count)]), axis=0)[:, 0],
                       minlength=count)
    for one in np.flatnonzero((size == 1) & ~round_):
        at = points[corners[one]]
        fits[int(one)] = Fit("plane", at.mean(axis=0), way[one])
    renamed, face = np.unique(face, return_inverse=True)
    return face.reshape(-1)[piece], {i: fits[int(f)] for i, f in enumerate(renamed)
                                     if int(f) in fits}


def _mean(vectors: Floats, group: Ints) -> Floats:
    """The direction of the sum of the vectors in each group."""
    total = np.column_stack([np.bincount(group, weights=vectors[:, i]) for i in range(3)])
    return total / np.maximum(np.linalg.norm(total, axis=1), 1e-300)[:, None]


def _corners_of(piece: Ints, triangles: Ints, count: int) -> list[Ints]:
    """The vertices of each piece."""
    pairs = np.unique(np.column_stack([np.repeat(piece, 3), triangles.reshape(-1)]), axis=0)
    return np.split(pairs[:, 1], np.searchsorted(pairs[:, 0], np.arange(1, count)))


def _rounds(points: Floats, corners: list[Ints], way: Floats, area: Floats, a: Ints, b: Ints,
            line: Floats, length: Floats, grain: float) -> Iterator[tuple[Ints, Fit]]:
    """The groups of pieces that go round one axis, each with its cylinder.

    A strip of a round face meets the next along a line that runs as the
    axis does. So each piece takes the way of its longest smooth line, and
    pieces that meet along both their ways belong together."""
    if not len(a):
        return
    count = len(way)
    pieces = np.concatenate([a, b])
    lines = np.concatenate([line, line])
    order = np.lexsort((-np.concatenate([length, length]), pieces))
    first = np.unique(pieces[order], return_index=True)[1]
    along = np.zeros((count, 3))
    along[pieces[order][first]] = lines[order][first]

    def runs(piece: Ints) -> NDArray[np.bool_]:
        return np.linalg.norm(np.cross(line, along[piece]), axis=1) < ALONG_RAD

    strips = runs(a) & runs(b)
    beside = np.column_stack([a, b])[~strips]
    a, b, line = a[strips], b[strips], line[strips]
    if not len(a):
        return
    # How wide a strip is, square to the line it meets the next one along.
    width = np.zeros(count)
    for one in np.unique(np.concatenate([a, b])):
        across = points[corners[one]] @ np.cross(way[one], along[one])
        width[one] = np.ptp(across)
    # A piece much wider than its neighbour is a flat face beside a curve.
    wide = np.maximum(width[a], width[b]) > WIDER * np.minimum(width[a], width[b])
    a, b = a[~wide], b[~wide]
    group = _groups(count, a, b)
    members = np.argsort(group, kind="stable")
    starts = np.searchsorted(group[members], np.arange(group.max() + 2))
    found = []
    for i in np.flatnonzero(np.diff(starts) >= MIN_STRIPS):
        strips_ = members[starts[i]:starts[i + 1]]
        fit = _cylinder(points, corners, way, along, strips_, grain)
        if fit is not None:
            found.append((strips_, fit))
    slices = _slices(found, beside, count)
    yield from (one for i, one in enumerate(found) if i not in slices)


def _slices(found: list[tuple[Ints, Fit]], beside: Ints, count: int) -> set[int]:
    """Which of the round faces `found` are slices of a ball or of a ring:
    they lie side by side along their whole length, and each is turned a
    little to the next. `beside` holds the pieces that meet smoothly along
    other lines than their axes."""
    of = np.full(count, -1)
    for i, (strips, _) in enumerate(found):
        of[strips] = i
    pairs = beside[(of[beside] >= 0).all(axis=1)]
    pairs = pairs[of[pairs[:, 0]] != of[pairs[:, 1]]]
    # Each pair with the lower face first.
    turned = of[pairs[:, 0]] > of[pairs[:, 1]]
    pairs[turned] = pairs[turned][:, ::-1]
    meet: dict[tuple[int, int], tuple[set[int], set[int]]] = {}
    for a, b in pairs.tolist():
        ones, others = meet.setdefault((int(of[a]), int(of[b])), (set(), set()))
        ones.add(a)
        others.add(b)
    slices: set[int] = set()
    for (i, j), (ones, others) in meet.items():
        if min(len(ones), len(others)) < MIN_STRIPS:
            continue
        lean = float(np.linalg.norm(np.cross(found[i][1].way, found[j][1].way)))
        if ALONG_RAD < lean <= math.sin(SMOOTH_RAD):
            slices |= {i, j}
    return slices


def _cylinder(points: Floats, corners: list[Ints], way: Floats, along: Floats, strips: Ints,
              grain: float) -> Fit | None:
    """The cylinder through the corners of `strips`, or None when they lie on
    none. The corners of a round face lie on it, and its strips cut inside."""
    ways = along[strips]
    axis = (ways * np.sign(ways @ ways[0])[:, None]).sum(axis=0)
    axis /= np.linalg.norm(axis)
    # The axis is square to every strip's normal.
    _, _, rows = np.linalg.svd(way[strips], full_matrices=True)
    if abs(rows[2] @ axis) > math.cos(ALONG_RAD):
        axis = rows[2] * np.sign(rows[2] @ axis)
    at = points[np.unique(np.concatenate([corners[i] for i in strips]))]
    x = np.cross(axis, np.eye(3)[int(np.argmin(np.abs(axis)))])
    x /= np.linalg.norm(x)
    y = np.cross(axis, x)
    middle = at.mean(axis=0)
    u, v = (at - middle) @ x, (at - middle) @ y
    # The circle through the points, by least squares.
    rows_ = np.column_stack([2 * u, 2 * v, np.ones(len(u))])
    (cu, cv, c), *_ = np.linalg.lstsq(rows_, u * u + v * v, rcond=None)
    square = c + cu * cu + cv * cv
    if square <= 0.0:
        return None
    radius = math.sqrt(square)
    stray = np.abs(np.hypot(u - cu, v - cv) - radius).max()
    if stray > max(FIT_MM, FIT_SHARE * radius, 4 * grain):
        return None
    centre = middle + cu * x + cv * y
    turned = np.column_stack([u - cu, v - cv]) / np.hypot(u - cu, v - cv)[:, None]
    mean = turned.mean(axis=0)
    reach = 1.0 - (turned @ mean).min() / max(float(np.hypot(*mean)), 1e-12)
    if stray > SURE_SHARE * radius * reach:
        return None
    # The strips' normals point away from the axis on a pin, and to it in a
    # hole.
    out = np.array([points[corners[i]].mean(axis=0) for i in strips]) - centre
    out -= np.outer(out @ axis, axis)
    side = (out * way[strips]).sum(axis=1)
    if not ((side > 0).all() or (side < 0).all()):
        return None
    largest = int(np.argmax(np.abs(axis) >= np.abs(axis).max() - 1e-6))
    axis = axis if axis[largest] > 0 else -axis
    return Fit("cylinder", centre, axis, radius, bool(side[0] < 0))


# ---- Borders -----------------------------------------------------------------


def _borders(points: Floats, triangles: Ints, face_of: Ints) -> Iterator[Border]:
    """The lines between the faces, each from end to end."""
    normals, _ = _normals(points, triangles)
    edges = _edges(triangles)
    one, other = face_of[edges.sides[:, 0]], face_of[edges.sides[:, 1]]
    low, high = np.minimum(one, other), np.maximum(one, other)
    # An edge with one triangle is a rim; one with three or more is a seam
    # where surfaces cross, and both are drawn.
    drawn = (low != high) | (edges.count != 2)
    turn = _turn(normals[edges.sides[:, 0]], normals[edges.sides[:, 1]])
    smooth = (turn <= SMOOTH_RAD) & (edges.count == 2)
    ends, low, high, smooth = edges.ends[drawn], low[drawn], high[drawn], smooth[drawn]
    order = np.lexsort((ends[:, 1], ends[:, 0], high, low))
    ends, low, high, smooth = ends[order], low[order], high[order], smooth[order]
    new = np.ones(len(ends), dtype=bool)
    new[1:] = (low[1:] != low[:-1]) | (high[1:] != high[:-1])
    starts = [*np.flatnonzero(new).tolist(), len(ends)]
    for start, end in zip(starts[:-1], starts[1:], strict=True):
        pair = (int(low[start]), int(high[start]))
        gentle = bool(smooth[start:end].all())
        for line in _chains(ends[start:end].tolist()):
            yield Border(pair, np.array(line, dtype=np.int64), gentle)


def _chains(segments: list[list[int]]) -> Iterator[list[int]]:
    """The segments joined end to end. A line stops where three meet; a
    closed one ends at the point it starts from."""
    beside: dict[int, list[int]] = {}
    for i, (a, b) in enumerate(segments):
        beside.setdefault(a, []).append(i)
        beside.setdefault(b, []).append(i)
    used = [False] * len(segments)

    def walk(at: int, i: int) -> list[int]:
        line = [at]
        while True:
            used[i] = True
            a, b = segments[i]
            at = b if at == a else a
            line.append(at)
            if len(beside[at]) != 2:
                return line
            i = beside[at][0] if beside[at][1] == i else beside[at][1]
            if used[i]:
                return line

    for at, around in beside.items():
        if len(around) != 2:
            for i in around:
                if not used[i]:
                    yield walk(at, i)
    for i, (a, _) in enumerate(segments):
        if not used[i]:
            yield walk(a, i)
