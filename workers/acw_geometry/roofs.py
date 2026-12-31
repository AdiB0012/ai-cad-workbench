"""What of a part hangs over as it prints, and what holds it (F-504).

A nozzle lays each layer on the one below. Where the surface faces down more
steeply than prints by itself, it depends on what holds it there. This
module cuts that surface into its connected pieces, the roofs, and says of
each what it is:

- an **island** starts in mid-air: nothing of the part is under it or
  beside it when its first layer is drawn;
- a **hole** is the top of a round hole that lies on its side: its wall
  comes down on either hand to where it prints by itself. It counts by its
  diameter. An arch too flat for that is judged as a bridge;
- a **bridge** is held on both sides, so its lines can be drawn across from
  one side to the other. It counts by its span, the longest line in the
  direction that needs the shortest ones, as a slicer picks it;
- an **overhang** is any other: something of it has nothing to be drawn to.

A ledge too narrow to need support is no roof at all: `ledges.py` tells it by
how far it juts out. So is the top of a hole that shallow, such as an engraved
badge on a wall. An island stays one, however narrow.

It works on the part's skin (`skin.py`), +Z up, with the plate at the
part's lowest point. The numbers it goes by come from the core (AD-04): the
steepest overhang that prints by itself, how far a ledge may jut out on one
side and all round, and the smallest gap that a layer can leave open.

The side of a letter of a text on a wall juts out of the wall, or lies back in
it, as far as the text is deep. Where that is no more than a line may jut out
by itself, it is no roof.

A roof ends where its surface gets less steep. That line runs inside a
curved face, so the mesh's triangles are cut along it, with the angle taken
as even between two points of the mesh; on a cylinder it is. An edge of a
roof is held where the surface goes on below it, as down a wall, or where
it stands on the plate. Where the surface goes on upward, the edge is free.
"""

from __future__ import annotations

import math
from collections.abc import Iterator
from dataclasses import dataclass
from typing import Literal

import numpy as np

from acw_geometry.ledges import Ledges, Lines
from acw_geometry.skin import Skin, groups

Kind = Literal["island", "hole", "bridge", "overhang"]

# A face counts as steeper than the limit only past this many degrees, so a
# 45 degree chamfer passes a 45 degree limit whatever the last bit of the
# kernel's arithmetic says.
ANGLE_SLACK_DEG = 1e-6
# A flat face this close to the part's lowest point, in mm, lies on the plate.
ON_PLATE_MM = 1e-6
# A normal within this of straight down, as its Z part, faces straight down.
STRAIGHT_DOWN = 1e-9
# Points this close in height, in mm, are level.
LEVEL_MM = 1e-5
# Lengths below this, in mm, are rounding.
TINY_MM = 1e-6
# A hole lies on its side where it runs nearer to level than to upright: the
# level part of its direction is longer than this.
ON_ITS_SIDE = math.sqrt(0.5)
# A round pocket is as good as a hole when its wall comes down through half
# a turn, as at the round end of one. Its mesh may miss that by this much.
HALF_TURN_DEG = 181.0
# A bridge tries the directions of its own edges, the longest first, at most
# this many, and every `TURN_DEG` degrees.
EDGE_WAYS = 24
TURN_DEG = 15
# A roof with more corners than this is measured on this many lines.
MAX_LINES = 256
# The mesh of a round face turns by at most 20 degrees from point to point. A
# side whose ends face further apart than this runs along no such face.
MAX_TURN_DEG = 45.0


@dataclass(frozen=True)
class Hang:
    """The limits that say what each roof is."""

    max_deg: float
    max_ledge_mm: float
    max_rim_mm: float
    min_gap_mm: float


@dataclass(frozen=True)
class Roof:
    """One connected piece of surface that hangs over too steeply to print
    by itself, or that starts in mid-air."""

    kind: Kind
    # A hole's diameter, a bridge's span; 0 for the others.
    size_mm: float
    angle_deg: float
    # The faces it lies on, by their place in the skin: for a hole only the
    # round ones around it.
    faces: tuple[int, ...]
    # The triangles of the skin that hold it, or part of it.
    triangles: np.ndarray


@dataclass(frozen=True)
class Roofs:
    """Every roof of a part."""

    roofs: list[Roof]
    # The steepest overhang of the surface that is no steep island, no hole's
    # top, no bridge and no narrow ledge, in degrees from the vertical.
    steepest_deg: float


def roofs_of(skin: Skin, lowest: float, hang: Hang) -> Roofs:
    """The roofs of `skin`, which stands on the plate at the height
    `lowest`."""
    angle = _angles(skin, lowest)
    # The short sides of a text's letters on a wall print by themselves.
    juts = np.array([face.juts_mm for face in skin.faces])
    angle[((juts > 0.0) & (juts <= hang.max_ledge_mm + TINY_MM))[skin.face_of]] = 0.0
    starts = _starts(skin, lowest, hang.min_gap_mm)
    limit = hang.max_deg + ANGLE_SLACK_DEG
    steep = angle > limit
    hanging = np.flatnonzero(steep.any(axis=1))
    found: list[Roof] = []
    # The faces that another check than `overhang` judges.
    judged = np.zeros(len(skin.faces), dtype=bool)
    if len(hanging):
        pieces = _Pieces.of(skin, angle, steep, hanging, limit, lowest)
        first = np.zeros(int(skin.weld.max()) + 1, dtype=bool)
        for start in starts:
            first[start.nodes] = True
        for roof in pieces.roofs(hang, first):
            found.append(roof)
            if roof.kind != "overhang":
                judged[skin.face_of[roof.triangles]] = True
    over = [roof.angle_deg for roof in found if roof.kind == "overhang"]
    found += _gentle(skin, angle, steep, starts)
    rest = np.where(steep, 0.0, angle)[~judged[skin.face_of]]
    steepest = max([*over, float(rest.max()) if rest.size else 0.0])
    return Roofs(found, steepest + 0.0)


def _gentle(skin: Skin, angle: np.ndarray, steep: np.ndarray, starts: list[_Start]) -> list[Roof]:
    """The islands among `starts` with no steep surface around them, such as
    the tip of a hook. Their faces would print by themselves if anything
    held their first layer."""
    found = []
    first = np.unique(skin.weld[skin.corners][steep])
    for start in starts:
        if bool(np.isin(start.nodes, first).any()):
            continue
        triangles = np.flatnonzero(np.isin(skin.face_of, start.faces) & (angle > 0.0).any(axis=1))
        if len(triangles):
            found.append(Roof("island", 0.0, float(angle[triangles].max()), start.faces, triangles))
    return found


def islands_of(skin: Skin, lowest: float, min_gap_mm: float) -> list[tuple[int, ...]]:
    """The faces around each place where `skin` starts in mid-air, by their
    places in the skin. The part stands on the plate at the height
    `lowest`."""
    return [start.faces for start in _starts(skin, lowest, min_gap_mm)]


def needing_support(roofs: Roofs, max_d_mm: float, max_span_mm: float) -> list[Roof]:
    """The roofs that print only on supports: holes wider than `max_d_mm`,
    bridges longer than `max_span_mm`, and every overhang and island."""
    limits = {"hole": max_d_mm, "bridge": max_span_mm}
    return [roof for roof in roofs.roofs
            if roof.kind not in limits or roof.size_mm > limits[roof.kind] + TINY_MM]


def _angles(skin: Skin, lowest: float) -> np.ndarray:
    """The overhang at each corner of each triangle, in degrees from the
    vertical: 0 for a wall, what looks up, and what lies on the plate."""
    down = np.degrees(np.arcsin(np.clip(-skin.normals[:, 2], 0.0, 1.0)))
    angle = down[skin.corners]
    angle[_on_plate(skin, lowest)] = 0.0
    return angle


def _on_plate(skin: Skin, lowest: float) -> np.ndarray:
    """Which triangles lie flat on the plate."""
    flat = np.array([face.flat for face in skin.faces], dtype=bool)
    corner = skin.corners[:, 0]
    return np.asarray(flat[skin.face_of]
                      & (skin.normals[corner, 2] <= -1.0 + STRAIGHT_DOWN)
                      & (np.abs(skin.points[corner, 2] - lowest) <= ON_PLATE_MM))


@dataclass(frozen=True)
class _Start:
    """A place where a part starts in mid-air."""

    # Its welded points, and the faces around it.
    nodes: np.ndarray
    faces: tuple[int, ...]


def _starts(skin: Skin, lowest: float, min_gap_mm: float) -> list[_Start]:
    """Where `skin` starts in mid-air: more than `min_gap_mm` over the plate
    and over any other body of the part.

    A part starts at each low point of its surface that has the material
    above it. One that the surface leads down from without first rising by
    that gap is less than a layer, so it is none. Twice the mesh's
    deflection is the least gap that counts, since a curved face's mesh has
    low points of its own."""
    if not len(skin.corners):
        return []
    gap = max(min_gap_mm, 2.0 * skin.deflection_mm)
    z = np.full(int(skin.weld.max()) + 1, np.inf)
    np.minimum.at(z, skin.weld, skin.points[:, 2])
    corners = skin.weld[skin.corners]
    a, b = corners.reshape(-1), corners[:, [1, 2, 0]].reshape(-1)
    rise = z[b] - z[a]
    level = np.abs(rise) <= LEVEL_MM
    # Points that are level and joined are one place; it is a lowest one
    # when none of them has a lower neighbour.
    place = groups(len(z), a[level], b[level])
    lower = np.zeros(len(z), dtype=bool)
    lower[place[a[rise < -LEVEL_MM]]] = True
    lower[place[b[rise > LEVEL_MM]]] = True
    used = np.unique(place[corners])
    # The normals of a place with the material above it point down.
    facing = np.zeros(len(z))
    np.add.at(facing, place[skin.weld], skin.normals[:, 2])
    at = [int(p) for p in used
          if not lower[p] and facing[p] < 0.0 and z[p] - lowest > gap]
    if not at:
        return []
    # Each point's neighbours, to walk along: those of point n lie from
    # begin[n] up to begin[n + 1].
    from_, to = np.r_[a, b], np.r_[b, a]
    ends = to[np.argsort(from_, kind="stable")]
    begin = np.searchsorted(np.sort(from_), np.arange(len(z) + 1))
    found = []
    for p in at:
        nodes = np.flatnonzero(place == p)
        if _joins_lower(nodes, z, ends, begin, gap) or _rests(skin, nodes, float(z[p]), gap):
            continue
        touching = np.isin(corners, nodes).any(axis=1)
        down = skin.normals[skin.corners[touching]][:, :, 2].min(axis=1) < -LEVEL_MM
        faces = np.unique(skin.face_of[touching][down])
        found.append(_Start(nodes, tuple(int(f) for f in faces)))
    return found


def _joins_lower(nodes: np.ndarray, z: np.ndarray, ends: np.ndarray, begin: np.ndarray,
                 gap: float) -> bool:
    """Whether the surface leads from `nodes` to a lower point without
    rising more than `gap` over them."""
    lowest = float(z[nodes].min())
    seen = {int(n) for n in nodes}
    open_ = list(seen)
    while open_:
        n = open_.pop()
        for m in ends[begin[n]:begin[n + 1]]:
            other = int(m)
            if other in seen or z[other] > lowest + gap:
                continue
            if z[other] < lowest - LEVEL_MM:
                return True
            seen.add(other)
            open_.append(other)
    return False


def _rests(skin: Skin, nodes: np.ndarray, height: float, gap: float) -> bool:
    """Whether the lowest place `nodes` of one body, at `height`, stands on
    another body of the part, or within `gap` over it."""
    body = np.array([face.body for face in skin.faces])[skin.face_of]
    if len(np.unique(body)) < 2:
        return False
    mine = np.isin(skin.weld[skin.corners], nodes)
    own = body[np.flatnonzero(mine.any(axis=1))[0]]
    level = mine.all(axis=1)
    top = skin.points[skin.corners]
    under = (body != own) & (skin.normals[skin.corners][:, :, 2].max(axis=1) > 0.0)
    # A point of the place over the other body, or a point of the other body
    # under the place.
    points = np.unique(skin.points[np.isin(skin.weld, nodes)], axis=0)
    if _meets(points, top[under], height - gap, height + TINY_MM):
        return True
    others = np.unique(top[under].reshape(-1, 3), axis=0)
    near = others[(others[:, 2] >= height - gap) & (others[:, 2] <= height + TINY_MM)]
    return bool(level.any()) and _meets(near, top[level], -np.inf, np.inf)


def _meets(points: np.ndarray, triangles: np.ndarray, low: float, high: float) -> bool:
    """Whether a vertical line through one of `points` meets one of
    `triangles` between the heights `low` and `high`."""
    a, b, c = triangles[:, 0], triangles[:, 1], triangles[:, 2]
    area = (b[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (c[:, 0] - a[:, 0])
    keep = np.abs(area) > TINY_MM ** 2
    a, b, c, area = a[keep], b[keep], c[keep], area[keep]
    for p in points:
        wb = ((p[0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (p[1] - a[:, 1]) * (c[:, 0] - a[:, 0])) / area
        wc = ((b[:, 0] - a[:, 0]) * (p[1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (p[0] - a[:, 0])) / area
        inside = (wb >= -TINY_MM) & (wc >= -TINY_MM) & (wb + wc <= 1.0 + TINY_MM)
        z = a[:, 2] + wb * (b[:, 2] - a[:, 2]) + wc * (c[:, 2] - a[:, 2])
        if bool((inside & (z >= low) & (z <= high)).any()):
            return True
    return False


@dataclass(frozen=True)
class _Pieces:
    """The steep part of a skin, cut out of its triangles, with its edge."""

    skin: Skin
    angle: np.ndarray
    steep: np.ndarray
    # Which round surfaces of the skin are the walls of holes on their side.
    lying: np.ndarray
    # The triangles with a steep part, and the roof each belongs to.
    hanging: np.ndarray
    roof: np.ndarray
    # The lines around the roofs, and the roofs' surface as triangles seen
    # from above, each with its roof.
    lines: Lines
    pieces: np.ndarray
    piece_roof: np.ndarray

    @staticmethod
    def of(skin: Skin, angle: np.ndarray, steep: np.ndarray, hanging: np.ndarray,
           limit: float, lowest: float) -> _Pieces:
        a, s = angle[hanging], steep[hanging]
        points = skin.points[skin.corners[hanging]]
        # The steep stretch of each side, as shares of its length from its
        # own first corner; empty where it ends before it starts.
        low, high = _stretch(a, s, limit)
        across = skin.across[hanging]
        met = across >= 0
        other, side = np.where(met, across // 3, 0), np.where(met, across % 3, 0)
        far_low, far_high = _stretch(angle[other.reshape(-1)], steep[other.reshape(-1)], limit)
        rows = np.arange(other.size)
        # The neighbour runs along the side the other way round.
        near_low = np.where(met, 1.0 - far_high[rows, side.reshape(-1)].reshape(other.shape), 1.0)
        near_high = np.where(met, 1.0 - far_low[rows, side.reshape(-1)].reshape(other.shape), 0.0)
        shared = np.minimum(high, near_high) - np.maximum(low, near_low) > TINY_MM
        number = np.full(len(skin.corners), -1)
        number[hanging] = np.arange(len(hanging))
        t, _ = np.nonzero(shared)
        roof = groups(len(hanging), t, number[other[shared]])

        # Around a roof run the stretches its neighbours do not share, ...
        start, end = points, points[:, [1, 2, 0]]
        kept = _held_across(skin, hanging, other, side, met, lowest)
        bulge = _bulge(skin, points, other, side, met)
        around = []
        none = near_low >= near_high
        for from_, to in ((low, np.where(none, high, np.minimum(high, near_low))),
                          (np.where(none, high, np.maximum(low, near_high)), high)):
            some = to - from_ > TINY_MM
            t, k = np.nonzero(some)
            f, g = from_[some][:, None], to[some][:, None]
            p, q = start[t, k], end[t, k]
            # A piece of a side is as good as straight.
            whole = (f <= 0.0) & (g >= 1.0)
            around.append(_lines(p + f * (q - p), p + g * (q - p), np.where(whole, bulge[t, k], 0.0),
                                 kept[t, k], roof[t]))
        # ... and the lines where its own surface gets less steep.
        full = s.all(axis=1)
        pieces, piece_roof = [points[full][:, :, :2]], [roof[full]]
        cut = np.flatnonzero(s.any(axis=1) & ~full)
        if len(cut):
            one = s[cut].sum(axis=1) == 1
            odd = np.where(one, s[cut].argmax(axis=1), (~s[cut]).argmax(axis=1))
            row = np.arange(len(cut))
            ends = []
            for step in (1, 2):
                to_ = (odd + step) % 3
                a0, a1 = a[cut][row, odd], a[cut][row, to_]
                share = ((limit - a0) / (a1 - a0))[:, None]
                p, q = points[cut][row, odd], points[cut][row, to_]
                ends.append(p + share * (q - p))
            z = points[cut][:, :, 2]
            less = ~s[cut]
            below = (z * less).sum(axis=1) / less.sum(axis=1) < (ends[0][:, 2] + ends[1][:, 2]) / 2.0
            around.append(_lines(ends[0], ends[1], np.zeros((len(cut), 2)), below, roof[cut]))
            # What is steep of such a triangle is its odd corner, or all but
            # that one.
            c, d, e = (points[cut][row, (odd + step) % 3] for step in range(3))
            for of, corners in ((one, (c, *ends)), (~one, (ends[0], d, e)), (~one, (ends[0], e, ends[1]))):
                pieces.append(np.stack(corners, axis=1)[of][:, :, :2])
                piece_roof.append(roof[cut][of])
        return _Pieces(skin, angle, steep, _lying(skin, limit), hanging, roof, Lines.joined(around),
                       np.concatenate(pieces), np.concatenate(piece_roof))

    def roofs(self, hang: Hang, first: np.ndarray) -> Iterator[Roof]:
        """Each roof, in the order of its first triangle. `first` marks the
        welded points where an island starts."""
        skin = self.skin
        order = np.argsort(self.roof, kind="stable")
        numbers, begin = np.unique(self.roof[order], return_index=True)
        line_order = np.argsort(self.lines.roof, kind="stable")
        line_begin = np.searchsorted(self.lines.roof[line_order], numbers)
        line_end = np.searchsorted(self.lines.roof[line_order], numbers, side="right")
        narrow = Ledges(self.lines, self.pieces, self.piece_roof, hang.max_ledge_mm, hang.max_rim_mm).narrow()
        for i, own in enumerate(np.split(order, begin[1:])):
            triangles = self.hanging[own]
            faces = np.unique(skin.face_of[triangles])
            steep = self.steep[triangles]
            angle = float(self.angle[triangles][steep].max())
            of = line_order[line_begin[i]:line_end[i]]
            kind: Kind = "overhang"
            size = 0.0
            if bool(first[skin.weld[skin.corners[triangles]]][steep].any()):
                kind = "island"
            elif int(numbers[i]) in narrow and all(skin.faces[f].covered for f in faces):
                continue
            elif (around := self._hole(faces)) is not None:
                kind, size = "hole", max(skin.faces[f].hollow_d_mm for f in around)
                faces = around
            elif (span := span_of(self.lines.ends[of], self.lines.held[of], hang.max_ledge_mm)) is not None:
                kind, size = "bridge", span
            yield Roof(kind, size, angle, tuple(int(f) for f in faces), triangles)

    def _hole(self, faces: np.ndarray) -> np.ndarray | None:
        """The round ones of the `faces` of a roof that is the top of a hole,
        or None: it has no flat part, and its widest round surface is the
        wall of a hole on its side. A narrower one, such as the rounded
        bottom of the hole, changes nothing."""
        held = [self.skin.faces[f] for f in faces]
        if any(face.flat for face in held):
            return None
        widest = max(face.hollow_d_mm for face in held)
        if widest <= 0.0 or not any(self.lying[face.round] for face in held
                                    if face.hollow_d_mm >= widest - TINY_MM):
            return None
        return np.array([f for f, face in zip(faces, held, strict=True) if face.hollow_d_mm > 0.0],
                        dtype=np.int64)


def _lying(skin: Skin, limit: float) -> np.ndarray:
    """Which round surfaces of `skin` are the walls of holes that lie on
    their side: seen along the way the hole runs, the wall comes down on
    either hand to where it is no steeper than `limit`. A flat arch ends
    before that, a cove curves to one hand only, and an upright hole runs
    the wrong way."""
    number = np.array([face.round for face in skin.faces], dtype=np.int64)
    count = int(number.max(initial=-1)) + 1
    at = np.full(len(skin.points), -1)
    at[skin.corners] = number[skin.face_of][:, None]
    x, y = skin.along[:, 0], skin.along[:, 1]
    # How far each normal leans to the left of the way the hole runs.
    lean = skin.normals[:, 1] * x - skin.normals[:, 0] * y
    prints = (at >= 0) & (-skin.normals[:, 2] <= math.sin(math.radians(limit)))
    level = prints & (np.hypot(x, y) > ON_ITS_SIDE)
    either = [np.bincount(at[level & (hand * lean > TINY_MM)], minlength=count) > 0 for hand in (1, -1)]
    lying = np.asarray(either[0] & either[1])
    # A round pocket runs no way of its own.
    balls = prints & ~skin.along.any(axis=1)
    for ball in np.unique(at[balls]):
        normals = skin.normals[balls & (at == ball)]
        turn = np.sort(np.degrees(np.arctan2(normals[:, 1], normals[:, 0])))
        gaps = np.diff(np.r_[turn, turn[0] + 360.0])
        lying[ball] = float(gaps.max()) <= HALF_TURN_DEG
    return lying


def _stretch(angle: np.ndarray, steep: np.ndarray, limit: float) -> tuple[np.ndarray, np.ndarray]:
    """Where the steep stretch of each side of the triangles with these
    corner angles starts and ends, as shares of the side's length. A side
    with none starts at 1 and ends at 0."""
    ahead, steep_ahead = angle[:, [1, 2, 0]], steep[:, [1, 2, 0]]
    change = ahead - angle
    # Only a side with one steep end is cut, and its ends differ.
    at = (limit - angle) / np.where(change == 0.0, 1.0, change)
    low = np.where(steep, 0.0, np.where(steep_ahead, at, 1.0))
    high = np.where(steep_ahead, 1.0, np.where(steep, at, 0.0))
    return low, high


def _lines(start: np.ndarray, end: np.ndarray, bulge: np.ndarray, held: np.ndarray,
           roof: np.ndarray) -> Lines:
    """The lines from each `start` to its `end`, seen from above."""
    return Lines(np.concatenate([start[:, :2], end[:, :2]], axis=1), np.stack([start[:, 2], end[:, 2]], axis=1),
                 bulge, held, roof)


def _bulge(skin: Skin, points: np.ndarray, other: np.ndarray, side: np.ndarray, met: np.ndarray) -> np.ndarray:
    """How far the edge along each side of the triangles with these corner
    `points` lies off the side's middle, seen from above, and which way.

    Where the face across the side is a round wall, the edge is an arc, and
    the wall's normals at its two ends say how far it turns."""
    # The neighbour runs along the side the other way round.
    first, last = (skin.normals[skin.corners[other, (side + step) % 3]][:, :, :2] for step in (1, 0))
    size = np.hypot(first[:, :, 0], first[:, :, 1]), np.hypot(last[:, :, 0], last[:, :, 1])
    wall = met & (size[0] > LEVEL_MM) & (size[1] > LEVEL_MM)
    first = first / np.where(wall, size[0], 1.0)[:, :, None]
    last = last / np.where(wall, size[1], 1.0)[:, :, None]
    turn = np.arccos(np.clip((first * last).sum(axis=2), -1.0, 1.0))
    wall &= turn < math.radians(MAX_TURN_DEG)
    step = (points[:, [1, 2, 0]] - points)[:, :, :2]
    out = np.sign(((last - first) * step).sum(axis=2)) * np.hypot(step[:, :, 0], step[:, :, 1]) / 2.0 \
        * np.tan(turn / 4.0)
    middle = first + last
    long = np.hypot(middle[:, :, 0], middle[:, :, 1])
    return np.asarray(np.where(wall, out / np.where(wall, long, 1.0), 0.0)[:, :, None] * middle)


def _held_across(skin: Skin, hanging: np.ndarray, other: np.ndarray, side: np.ndarray,
                 met: np.ndarray, lowest: float) -> np.ndarray:
    """Whether what lies across each side of the triangles `hanging` holds
    them: it goes on in front of the triangle, as a wall does that comes
    down from a ceiling, or it lies on the plate."""
    points = skin.points[skin.corners[hanging]]
    out = np.cross(points[:, 1] - points[:, 0], points[:, 2] - points[:, 0])
    length = np.sqrt((out * out).sum(axis=1))
    out = out / np.where(length > 0.0, length, 1.0)[:, None]
    # The corner of the neighbour that is not on the side.
    apex = skin.points[skin.corners[other, (side + 2) % 3]]
    ahead = ((apex - points) * out[:, None, :]).sum(axis=2)
    plate = _on_plate(skin, lowest)[other]
    return np.asarray(met & ((ahead > TINY_MM) | plate))


def span_of(lines: np.ndarray, held: np.ndarray, max_ledge_mm: float) -> float | None:
    """The longest line it takes to bridge the outline of these `lines`, in
    the direction where that is shortest, or None when no direction has both
    ends of its lines on what holds the outline.

    A few lines beside the last one that is held may have an end in the air,
    as at the curved mouth of a slot: they lie side by side on the held one.
    They may take up `max_ledge_mm`, the width of a ledge that prints by
    itself."""
    best: float | None = None
    for way in _ways(lines):
        span = _span(lines, held, way, max_ledge_mm)
        if span is not None and (best is None or span < best - TINY_MM):
            best = span
    return best


def _ways(lines: np.ndarray) -> list[float]:
    """The directions a bridge tries, as angles in radians: along and square
    to its own edges, and all round."""
    step = lines[:, 2:] - lines[:, :2]
    length = np.hypot(step[:, 0], step[:, 1])
    step, length = step[length > TINY_MM], length[length > TINY_MM]
    # An edge and one square to it try the same two directions.
    turn = np.round(np.mod(np.arctan2(step[:, 1], step[:, 0]), math.pi / 2.0), 6)
    turn[turn >= round(math.pi / 2.0, 6)] = 0.0
    turns, which = np.unique(turn, return_inverse=True)
    total = np.zeros(len(turns))
    np.add.at(total, which.reshape(-1), length)
    longest = np.argsort(-np.round(total, 6), kind="stable")[:EDGE_WAYS // 2]
    ways = [float(turns[i]) + quarter for i in longest for quarter in (0.0, math.pi / 2.0)]
    ways += [math.radians(d) for d in range(0, 180, TURN_DEG)]
    return list(dict.fromkeys(round(way, 6) for way in ways))


def _span(lines: np.ndarray, held: np.ndarray, way: float, max_ledge_mm: float) -> float | None:
    """The longest line across the outline along `way`, or None when more
    than a ledge of them has an end that nothing holds."""
    c, s = math.cos(way), math.sin(way)
    u = lines[:, [0, 2]] * c + lines[:, [1, 3]] * s
    v = lines[:, [1, 3]] * c - lines[:, [0, 2]] * s
    marks = np.unique(v)
    if len(marks) > MAX_LINES:
        marks = np.linspace(marks[0], marks[-1], MAX_LINES + 1)
    wide = np.diff(marks)
    kept = wide > TINY_MM
    low, high = marks[:-1][kept], marks[1:][kept]
    if not len(low):
        return None
    # Between two marks the same edges end a line, and its length changes
    # evenly, so the middle says what holds it and the marks how long it is.
    middle = ((low + high) / 2.0)[:, None]
    v0, v1 = v[:, 0][None, :], v[:, 1][None, :]
    meets = (v0 < middle) != (v1 < middle)
    count = meets.sum(axis=1)
    most = int(count.max())
    if most == 0:
        return None
    run = np.where(v1 == v0, 1.0, v1 - v0)
    slope = (u[:, 1][None, :] - u[:, 0][None, :]) / run

    def at(line: np.ndarray) -> np.ndarray:
        return np.asarray(u[:, 0][None, :] + (line - v0) * slope)

    order = np.argsort(np.where(meets, at(middle), np.inf), axis=1, kind="stable")[:, :most]
    ends = np.take_along_axis(np.broadcast_to(held[None, :], meets.shape), order, axis=1)
    real = np.arange(most)[None, :] < count[:, None]
    pairs = most // 2
    reach = np.maximum(
        *(np.diff(np.take_along_axis(at(line[:, None]), order, axis=1), axis=1)[:, ::2][:, :pairs]
          for line in (low, high)))
    both = real[:, 1::2][:, :pairs]
    fast = both & ends[:, ::2][:, :pairs] & ends[:, 1::2][:, :pairs]
    loose = (both & ~fast & (reach > TINY_MM)).any(axis=1) | (count % 2 == 1)
    if not bool(fast.any()):
        return None
    # The widest stretch of lines side by side with a loose one among them.
    width = 0.0
    for is_loose, step in zip(loose, high - low, strict=True):
        width = width + float(step) if is_loose else 0.0
        if width > max_ledge_mm + TINY_MM:
            return None
    return float(reach[fast].max())
