"""What a cut would do to a part that is too big for the plate (F-803).

The core plans where to cut; this measures each place it asks about: how
large the cut is, in how many islands, whether both sides hang together, the
box round each side, and which details the cut goes through or comes near.

All of it is read off a mesh, so that sixty places take no longer than one
cut by the kernel. The numbers choose between places and nothing else: the
pieces themselves are cut by the kernel (`do_cut_piece`), which refuses one
that falls apart.
"""

from __future__ import annotations

import math
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_Copy
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopoDS import TopoDS_Shape
from scipy.sparse import coo_array
from scipy.sparse.csgraph import connected_components

from acw_geometry.facets import read
from acw_geometry.naming import faces_of, subshapes
from acw_geometry.rebuild import Body, Replay, block_between

Floats = NDArray[np.float64]
Ints = NDArray[np.int64]

ACROSS = "XYZ"
# How far a triangle may lie from its face, in mm, and what two of them on a
# round face may turn by, in radians.
ERROR_MM = 0.1
TURN_RAD = 0.35
# The most places one question takes.
MAX_PLACES = 400
# A loop round less than this, in mm2, is where a corner touches the plane.
LEAST_MM2 = 1e-6


def refused(spec: dict[str, Any]) -> str | None:
    """Why a `cuts` query is not one, or None."""
    if set(spec) != {"what", "across", "at_mm", "between_mm", "small_mm", "clear_mm"}:
        return "cuts takes across, at_mm, between_mm, small_mm and clear_mm"

    def number(value: Any) -> bool:
        return (isinstance(value, (int, float)) and not isinstance(value, bool)
                and math.isfinite(value))

    if spec["across"] not in tuple(ACROSS):
        return "cuts go across X, Y or Z"
    places = spec["at_mm"]
    if not isinstance(places, list) or len(places) > MAX_PLACES or not all(map(number, places)):
        return f"at_mm is at most {MAX_PLACES} places in mm"
    between = spec["between_mm"]
    if not isinstance(between, list) or len(between) != 3 or not all(
            isinstance(ends, list) and len(ends) == 2 and all(e is None or number(e) for e in ends)
            for ends in between):
        return "between_mm is the lower and the upper end along x, y and z, each a number or null"
    if not all(number(spec[key]) and spec[key] >= 0 for key in ("small_mm", "clear_mm")):
        return "small_mm and clear_mm are lengths in mm"
    return None


def cuts(state: Replay, spec: dict[str, Any]) -> dict[str, Any]:
    """The box round what of the part lies between the ends, and what a cut at
    each place would do to it."""
    axis = ACROSS.index(spec["across"])
    low = [-math.inf if ends[0] is None else float(ends[0]) for ends in spec["between_mm"]]
    high = [math.inf if ends[1] is None else float(ends[1]) for ends in spec["between_mm"]]
    bodies = []
    for _, body in sorted(state.bodies.items()):
        shape = _part_of(body.shape, low, high)
        solids = [] if shape is None else subshapes(shape, TopAbs_SOLID)
        meshes = [mesh for mesh in (_mesh(solid)[0] for solid in solids) if len(mesh[1])]
        if meshes:
            bodies.append((len(subshapes(body.shape, TopAbs_SOLID)), meshes))
    if not bodies:
        return {"box_mm": None, "cuts": []}
    points = np.concatenate([points for _, meshes in bodies for points, _ in meshes])
    details = _details(state, axis, low, high, spec["small_mm"])
    clear = spec["clear_mm"]
    out = []
    for at in spec["at_mm"]:
        near = sorted({name for name, a, b in details if a - clear < at < b + clear})
        out.append({"at_mm": at, **_across(bodies, axis, float(at)), "details": near})
    return {"box_mm": _box(points), "cuts": out}


def _part_of(shape: TopoDS_Shape, low: Sequence[float],
             high: Sequence[float]) -> TopoDS_Shape | None:
    """What of `shape` lies between the ends."""
    if not any(map(math.isfinite, (*low, *high))):
        return shape
    block, _ = block_between("", shape, low, high, {})
    if block is None:
        return None
    common = BRepAlgoAPI_Common(shape, block)
    common.Build()
    return common.Shape() if common.IsDone() else None


def _mesh(shape: TopoDS_Shape) -> tuple[tuple[Floats, Ints], list[int]]:
    """A mesh of `shape`, and for each triangle the place of its face among
    the faces of the shape. It is made on a copy: a mesh left on a body would
    change what is meshed next."""
    copy = BRepBuilderAPI_Copy(shape).Shape()
    faces = faces_of(copy)
    BRepMesh_IncrementalMesh(copy, ERROR_MM, False, TURN_RAD, False)
    points, tris, owners = read(faces)
    place = {id(face): i for i, face in enumerate(faces)}
    return ((np.array(points, dtype=float).reshape(-1, 3),
             np.array(tris, dtype=np.int64).reshape(-1, 3)), [place[id(o)] for o in owners])


def _box(points: Floats) -> list[list[float]]:
    return [points.min(axis=0).tolist(), points.max(axis=0).tolist()]


def _details(state: Replay, axis: int, low: Sequence[float], high: Sequence[float],
             small: float) -> list[tuple[str, float, float]]:
    """What a cut should go round: the faces no longer than `small` along the
    axis, by what made them, such as one hole of a row or a boss, and every
    standard part. Each with the ends it has on the axis."""
    out = []
    for body, whole in [*((b, False) for b in state.bodies.values()),
                        *((b, True) for b in state.standard.values())]:
        (points, tris), owners = _mesh(body.shape)
        if not len(tris):
            continue
        faces = faces_of(body.shape)
        named: dict[int, str] = dict.fromkeys(range(len(faces)), _first(body) if whole else "")
        for i, face in enumerate(faces):
            names = body.names.names_of(face)
            if names and not whole:
                named[i] = min(names).rpartition(".")[0] or names[0]
        of = np.array(owners)
        for i in ([None] if whole else sorted(set(owners))):
            its = points[tris if i is None else tris[of == i]].reshape(-1, 3)
            a, b = its.min(axis=0), its.max(axis=0)
            within = all(b[k] > low[k] and a[k] < high[k] for k in range(3))
            if within and b[axis] - a[axis] <= small:
                out.append((named[i or 0], float(a[axis]), float(b[axis])))
    return out


def _first(body: Body) -> str:
    """What placed a standard part, by the name of one of its faces."""
    return min(body.names.faces, default="").partition(".")[0]


def _joined(count: int, links: Iterable[tuple[Ints, Ints]]) -> Ints:
    """The number of the group that each of `count` things is in, where each
    link holds two together."""
    pairs = list(links)
    a = np.concatenate([a for a, _ in pairs]) if pairs else np.zeros(0, dtype=np.int64)
    b = np.concatenate([b for _, b in pairs]) if pairs else np.zeros(0, dtype=np.int64)
    graph = coo_array((np.ones(len(a), dtype=np.int8), (a, b)), shape=(count, count))
    return np.asarray(connected_components(graph, directed=False)[1], dtype=np.int64)


def _across(bodies: Sequence[tuple[int, Sequence[tuple[Floats, Ints]]]], axis: int,
            at: float) -> dict[str, Any]:
    """What the plane at `at` does to the bodies, each given by how many lumps
    the whole of it has and by the meshes of those that lie here.

    `lumps` is 1 on a side where nothing comes loose. What was loose before,
    such as two bodies side by side, does not count, as for `do_cut_piece`.
    """
    area, islands, lumps = 0.0, 0, [1, 1]
    sides: tuple[list[Floats], list[Floats]] = ([], [])
    for had, meshes in bodies:
        kept = [0, 0]
        for points, corners in meshes:
            made = _cut(points, corners, axis, at)
            if made is None:
                side = int(points[:, axis].mean() > at)
                kept[side] += 1
                sides[side].append(points)
                continue
            area += made.area
            islands += made.islands
            for side in (0, 1):
                kept[side] += made.lumps[side]
                sides[side].append(made.points[side])
        lumps = [max(most, 1 + n - had) for most, n in zip(lumps, kept, strict=True)]
    if not islands:
        return {"area_mm2": 0.0, "islands": 0, "lumps": [0, 0], "boxes_mm": [None, None]}
    return {"area_mm2": area, "islands": islands, "lumps": lumps,
            "boxes_mm": [_box(np.concatenate(side)) for side in sides]}


@dataclass(frozen=True)
class _Cut:
    """What a plane does to one solid that it goes through."""

    area: float
    islands: int
    # In how many lumps it falls before the plane and after it,
    lumps: tuple[int, int]
    # and the points there.
    points: tuple[Floats, Floats]


def _cut(points: Floats, corners: Ints, axis: int, at: float) -> _Cut | None:
    """What the plane at `at` does to the mesh of a solid, or None when all of
    it lies on one side."""
    away = points[:, axis] - at
    # A corner on the plane counts as just after it.
    away = np.where(away == 0, 1e-9, away)
    after = away > 0
    over = after[corners]
    hit = np.flatnonzero(over.any(axis=1) & ~over.all(axis=1))
    if not len(hit):
        return None
    tris, over = corners[hit], over[hit]
    alone = np.where(over.sum(axis=1) == 1, over.argmax(axis=1), (~over).argmax(axis=1))
    rows = np.arange(len(hit))
    ends, keys = [], []
    for step in (1, 2):
        a, b = tris[rows, alone], tris[rows, (alone + step) % 3]
        share = (away[a] / (away[a] - away[b]))[:, None]
        ends.append(points[a] + (points[b] - points[a]) * share)
        keys.append(np.minimum(a, b) * len(points) + np.maximum(a, b))
    # Each line runs with the part on its left, seen from after the cut.
    flat = [(axis + 1) % 3, (axis + 2) % 3]
    normal = np.cross(points[tris[:, 1]] - points[tris[:, 0]],
                      points[tris[:, 2]] - points[tris[:, 0]])
    way = ends[1] - ends[0]
    turned = way[:, flat[0]] * -normal[:, flat[1]] + way[:, flat[1]] * normal[:, flat[0]] < 0
    start = np.where(turned[:, None], ends[1], ends[0])[:, flat]
    stop = np.where(turned[:, None], ends[0], ends[1])[:, flat]
    # Lines that share an end are one loop.
    known, place = np.unique(np.concatenate(keys), return_inverse=True)
    first, second = place[:len(hit)], place[len(hit):]
    loop = _joined(len(known), [(first, second)])[first]
    loops, loop = np.unique(loop, return_inverse=True)
    area = np.bincount(loop, weights=(start[:, 0] * stop[:, 1] - start[:, 1] * stop[:, 0]) / 2,
                       minlength=len(loops))
    around = [i for i in range(len(loops)) if area[i] > LEAST_MM2]
    holes = [i for i in range(len(loops)) if area[i] < -LEAST_MM2]
    if not around:
        return None
    # Which island each hole is in: the smallest that goes round it.
    links = []
    for hole in holes:
        spot = start[np.argmax(loop == hole)]
        inside = [i for i in around if _within(spot, start[loop == i], stop[loop == i])]
        if inside:
            links.append((hole, min(inside, key=lambda i: area[i])))
    lumps = []
    for side in (~after, after):
        both = side[corners]
        edges = [(corners[both[:, i] & both[:, j]][:, i], corners[both[:, i] & both[:, j]][:, j])
                 for i, j in ((0, 1), (1, 2), (2, 0))]
        lump = _joined(len(points), edges)
        # Every triangle of the cut has a corner on this side.
        there = np.where(side[tris].any(axis=1), side[tris].argmax(axis=1), 0)
        of = np.zeros(len(loops), dtype=np.int64)
        of[loop] = lump[tris[rows, there]]
        used, of = np.unique(of, return_inverse=True)
        held = [(np.array([of[a]]), np.array([of[b]])) for a, b in links]
        groups = _joined(len(used), held)
        lumps.append(len({int(groups[of[i]]) for i in (*around, *holes)}))
    before, beyond = (np.concatenate([points[side], *ends]) for side in (~after, after))
    return _Cut(float(area[around].sum() + area[holes].sum()), len(around),
                (lumps[0], lumps[1]), (before, beyond))


def _within(spot: Floats, start: Floats, stop: Floats) -> bool:
    """Whether the loop goes round the spot."""
    crosses = (start[:, 1] > spot[1]) != (stop[:, 1] > spot[1])
    a, b = start[crosses], stop[crosses]
    at = a[:, 0] + (spot[1] - a[:, 1]) / (b[:, 1] - a[:, 1]) * (b[:, 0] - a[:, 0])
    return int((at > spot[0]).sum()) % 2 == 1
