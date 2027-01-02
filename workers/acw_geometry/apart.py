"""The `apart` method: what stands in the way when the assembly is taken
apart (F-112, F-708).

The core sends parts and asks about pairs of them, each with where the second
one stands as seen from the first. An ask without a second part looks inside
the first. As for `collide`, a part is taken item by item: its bodies, and
each bought part in it. An ask is one of two:

- **Along a way** (`along`, a direction in the first part's space): which item
  stops which when the one goes that way in a straight line and the other
  stays. `stops_a` says that `b` is in the way of `a`, and `stops_b` that `a`
  is in the way of `b`. To go back along the way is to have the other one go
  along it, so one answer holds for both ends of the line.
- **Without one:** `reach`, what stands in the way of a tool, and `holds`,
  what a screw goes through. The core gives the tool of each feature that
  places standard parts (`tools`): the room it takes, as round bars along the
  bought part's axis, counted from its `top` face outward. The numbers are
  the rules engine's (AD-04).

How a way is looked at: the display meshes of two items are seen along it, and
at each point of a grid of `STEP_MM` the worker notes where each item begins
and where it ends. One stops the other where it ends further along than the
other begins. What covers fewer than `SPOTS` points in a row does not count:
two things that slide along each other, a press fit or a lip of up to 0.4 mm
are no obstacle, and one that is 0.6 mm wide always is. A mesh strays from
its surface by at most 0.1 mm, which the same rule takes in, and so it does a
face that small which the kernel finds no triangles for, as the sliver where
two lofts nearly meet.

A snap hook bends out of the way, so its arm stops nothing, and nor does the
ridge of a sliding joint that clicks in between two parts. A heat insert is
melted into its body and never leaves it, so the two are not looked at.

What any of this means is the core's to say.
"""

from __future__ import annotations

import math
from collections.abc import Iterator
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.GProp import GProp_GProps
from OCP.gp import gp_Ax2, gp_Ax3, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.Standard import Standard_Failure
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape

from acw_geometry.bounds import box_of
from acw_geometry.collide import ITEM, Item, _built, _held, _items, _length, _solid
from acw_geometry.query import QueryError, _is_pose, _location
from acw_geometry.sketch import outward_normal

Array = NDArray[np.float64]

# The grid a way is looked at on (mm), and how many of its points in a row,
# both ways, an obstacle covers at least.
STEP_MM = 0.2
SPOTS = 3

# How much further one item ends than the other begins before it is in its
# way (mm): two faces that lie on each other are not.
DEEP_MM = 0.2

# The widest face that may be without a mesh (mm): what is that narrow covers
# fewer spots.
NARROW_MM = (SPOTS - 1) * STEP_MM

# How many grid points are worked out at once, so the memory stays small.
CHUNK = 2_000_000

# What a tool and an item may share before it counts (mm³): a corner that
# touches is no obstacle.
ROOM_MM3 = 0.5

# How much wider than its screw a hole may be on each side (mm), and how close
# together a screw is looked at along its length (mm).
HOLE_ROOM_MM = 0.5
LEVEL_MM = 0.5


def request(params: Any) -> str | None:
    """Why `params` is not an `apart` request, or None. The parts' feature
    lists are the replay's to read."""
    if not isinstance(params, dict) or not isinstance(params.get("parts"), dict) \
            or not isinstance(params.get("asks"), list):
        return "apart takes parts and asks"
    for part in params["parts"].values():
        if not (isinstance(part, dict) and isinstance(part.get("part"), str)
                and isinstance(part.get("features"), list)
                and all(isinstance(f, dict) and isinstance(f.get("id"), str)
                        and isinstance(f.get("type"), str) for f in part["features"])):
            return "each of parts is a part id and a feature list"
        tools = part.get("tools", {})
        if not isinstance(tools, dict) or not all(
                isinstance(bars, list) and all(_is_bar(bar) for bar in bars)
                for bars in tools.values()):
            return "tools gives the round bars of each feature's tool: d_mm and length_mm"
    for ask in params["asks"]:
        if not isinstance(ask, dict) or ask.get("a") not in params["parts"]:
            return "an ask names its first part"
        if ("b" in ask) != ("at" in ask) or ("b" in ask and (
                ask["b"] not in params["parts"] or not _is_pose(ask["at"]))):
            return "an ask of two parts takes b and at"
        if "along" in ask and not _is_way(ask["along"]):
            return "along is a direction of length one"
    return None


def _is_bar(bar: Any) -> bool:
    return (isinstance(bar, dict) and set(bar) == {"d_mm", "length_mm"}
            and all(_length(size) and size > 0 for size in bar.values()))


def _is_way(way: Any) -> bool:
    return (isinstance(way, list) and len(way) == 3
            and all(isinstance(c, (int, float)) and not isinstance(c, bool) for c in way)
            and abs(math.hypot(*way) - 1.0) <= 1e-9)


def apart(params: dict[str, Any]) -> dict[str, Any]:
    """What each of the asks of `params` comes to, in their order."""
    parts = {key: _things(part) for key, part in params["parts"].items()}
    answers = []
    for ask in params["asks"]:
        ones = parts[ask["a"]]
        others = parts[ask["b"]] if "b" in ask else None
        at = _location(ask.get("at"))
        if "along" in ask:
            answers.append(_along(ones, others, at, ask["along"]))
        else:
            answers.append(_reached(ones, others, at))
    return {"asks": answers}


# ---- The items ---------------------------------------------------------------


class _Thing:
    """An item of a part, with what this method needs of it."""

    def __init__(self, part: str, item: Item, tools: dict[str, Any], hooks: set[str],
                 kinds: dict[str, str]) -> None:
        self.part = part
        self.item = item
        self.bars: list[dict[str, float]] = []
        self.kind = None
        self._hooks = hooks
        if item.bought:
            found = ITEM.match(f"{item.name}.")
            feature = found[2] if found else str(item.name)
            self.kind = kinds.get(feature)
            self.bars = tools.get(feature, [])

    def named(self, side: str) -> dict[str, Any]:
        """What an answer calls it, as `collide` does."""
        return {side: self.item.name, f"{side}_body": self.item.body}

    def mesh(self) -> Array:
        """Its triangles, one row of three corners each, without the arms of
        what bends out of the way. They stay with the item, which is asked
        about along hundreds of ways."""
        if self.item.triangles is None:
            found = [np.empty((0, 3, 3))]
            for face, name in zip(self.item.faces, self.item.called, strict=True):
                if name is not None and (of := ITEM.match(name)) and of[2] in self._hooks:
                    continue
                triangles = _triangles(face)
                if triangles is not None:
                    found.append(triangles)
                elif _width(face) > NARROW_MM:
                    which = f"the face {name}" if name is not None else "a face"
                    raise QueryError("KERNEL_FAILED", f"{which} of {self.part} has no mesh")
            self.item.triangles = np.concatenate(found)
        mesh: Array = self.item.triangles
        return mesh


def _triangles(face: TopoDS_Face) -> Array | None:
    """The corners of the triangles of `face`, or None where it has no mesh."""
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is None:
        return None
    stands = location.Transformation()
    points = [mesh.Node(n).Transformed(stands) for n in range(1, mesh.NbNodes() + 1)]
    corners = np.array([[p.X(), p.Y(), p.Z()] for p in points])
    index = [mesh.Triangle(n).Get() for n in range(1, mesh.NbTriangles() + 1)]
    return corners[np.array(index, dtype=int).reshape(-1, 3) - 1]


def _width(face: TopoDS_Face) -> float:
    """How wide `face` is at most, on the whole: as a square or a disc that is
    as large for how long it is round. A long strip is half as wide."""
    inside, around = GProp_GProps(), GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, inside)
    BRepGProp.LinearProperties_s(face, around)
    return 4.0 * inside.Mass() / around.Mass() if around.Mass() > 0 else 0.0


def _things(part: dict[str, Any]) -> list[_Thing]:
    hooks = {f["id"] for f in part["features"]
             if (f["type"] == "snap_fit" and f.get("end") == "hook") or f.get("springs", False)}
    kinds = {f["id"]: f.get("kind", f["type"]) for f in part["features"]}
    return [_Thing(part["part"], item, part.get("tools", {}), hooks, kinds) for item in _items(part)]


def _couples(ones: list[_Thing], others: list[_Thing] | None) -> Iterator[tuple[_Thing, _Thing]]:
    """Every item of the one with every item of the other, or those of one
    part with each other: its bodies stay together, and so do a heat insert
    and what it is melted into."""
    if others is not None:
        yield from ((one, other) for one in ones for other in others)
        return
    for i, one in enumerate(ones):
        for other in ones[i + 1:]:
            stays = [thing for thing in (one, other)
                     if not thing.item.bought or thing.kind == "heat_insert"]
            if len(stays) < 2:
                yield one, other


# ---- Along a way -------------------------------------------------------------


def _along(ones: list[_Thing], others: list[_Thing] | None, at: TopLoc_Location,
           way: list[float]) -> dict[str, Any]:
    """Which items stop each other along `way`, and the couples that could
    not be looked at."""
    seen = _view(way)
    there = seen if others is None else _placed(seen, at)
    found, failed = [], []
    looks: dict[tuple[int, bool], Array] = {}

    def look(thing: _Thing, second: bool) -> Array:
        key = (id(thing), second)
        if key not in looks:
            turn, move = there if second else seen
            looks[key] = thing.mesh() @ turn.T + move
        return looks[key]

    for one, other in _couples(ones, others):
        ends = {**one.named("a"), **other.named("b")}
        try:
            stops = _stops(look(one, False), look(other, others is not None))
        except (Standard_Failure, QueryError, ValueError) as err:
            failed.append({**ends, "message": str(err) or type(err).__name__})
            continue
        if any(stops):
            found.append({**ends, "stops_a": stops[0], "stops_b": stops[1]})
    return {"found": found, **({"failed": failed} if failed else {})}


def _view(way: list[float]) -> tuple[Array, Array]:
    """The turn that has `way` as its third axis, and no move. The other two
    lie along the part's own axes where they can, so that a straight edge runs
    along the grid."""
    z = np.array(way, dtype=float)
    first = np.eye(3)[int(np.argmin(np.abs(np.round(z, 9))))]
    x = first - z * (first @ z)
    x /= np.linalg.norm(x)
    return np.array([x, np.cross(z, x), z]), np.zeros(3)


def _placed(seen: tuple[Array, Array], at: TopLoc_Location) -> tuple[Array, Array]:
    """`seen` for the points of a part that stands at `at`."""
    pose = at.Transformation()
    turn = np.array([[pose.Value(i, j) for j in (1, 2, 3)] for i in (1, 2, 3)])
    move = np.array([pose.Value(i, 4) for i in (1, 2, 3)])
    return seen[0] @ turn, seen[0] @ move


def _stops(one: Array, other: Array) -> tuple[bool, bool]:
    """Whether the triangles `other` are in the way of `one` along the third
    axis, and whether `one` is in the way of `other`."""
    if not len(one) or not len(other):
        return False, False
    (low, high), (its_low, its_high) = ((mesh.min(axis=(0, 1)), mesh.max(axis=(0, 1)))
                                        for mesh in (one, other))
    ahead = bool(its_high[2] > low[2] + DEEP_MM)
    behind = bool(high[2] > its_low[2] + DEEP_MM)
    corner = np.maximum(low, its_low)[:2]
    size = np.minimum(high, its_high)[:2] - corner
    spots = np.floor(size / STEP_MM + 0.5).astype(int)
    if min(spots) < SPOTS or not (ahead or behind):
        return False, False
    begins, ends = _depths(one, corner, spots)
    its_begin, its_end = _depths(other, corner, spots)
    return (ahead and _wide(its_end > begins + DEEP_MM),
            behind and _wide(ends > its_begin + DEEP_MM))


def _wide(blocked: NDArray[np.bool_]) -> bool:
    """Whether `SPOTS` by `SPOTS` points in a square are all blocked."""
    for _ in range(SPOTS - 1):
        blocked = blocked[1:, :] & blocked[:-1, :]
        blocked = blocked[:, 1:] & blocked[:, :-1]
    return bool(blocked.any())


def _depths(mesh: Array, corner: Array, spots: NDArray[np.int_]) -> tuple[Array, Array]:
    """Where `mesh` begins and where it ends along the third axis at each
    point of a grid of `spots` that starts at `corner`: infinite where there
    is nothing of it."""
    wide, high = int(spots[0]), int(spots[1])
    begins, ends = np.full(wide * high, np.inf), np.full(wide * high, -np.inf)
    # Grid point n lies at n on each axis.
    at = (mesh[:, :, :2] - corner) / STEP_MM - 0.5
    low, top = at.min(axis=1), at.max(axis=1)
    side, edge = at[:, 1] - at[:, 0], at[:, 2] - at[:, 0]
    turn = side[:, 0] * edge[:, 1] - side[:, 1] * edge[:, 0]
    seen = ((np.abs(turn) > 1e-9) & (top >= 0).all(axis=1)
            & (low[:, 0] <= wide - 1) & (low[:, 1] <= high - 1))
    at, side, edge, turn = at[seen], side[seen], edge[seen], turn[seen]
    depth = mesh[seen, :, 2]
    # How the depth of each triangle's plane grows along the two axes.
    up, across = depth[:, 1] - depth[:, 0], depth[:, 2] - depth[:, 0]
    grow_x = (up * edge[:, 1] - across * side[:, 1]) / turn
    grow_y = (across * side[:, 0] - up * edge[:, 0]) / turn
    base = depth[:, 0] - grow_x * at[:, 0, 0] - grow_y * at[:, 0, 1]
    least, most = depth.min(axis=1), depth.max(axis=1)
    first = np.maximum(np.ceil(low[seen, 1]), 0).astype(int)
    last = np.minimum(np.floor(top[seen, 1]), high - 1).astype(int)
    for rows in _chunks(np.maximum(last - first + 1, 0), CHUNK):
        which, row = _spread(rows, first, last)
        # Where the line of the grid goes into the triangle and out of it.
        start, stop = np.full(len(which), np.inf), np.full(len(which), -np.inf)
        for p, q in ((0, 1), (1, 2), (2, 0)):
            a, b = at[which, p], at[which, q]
            meets = (a[:, 1] <= row) != (b[:, 1] <= row)
            share = (row[meets] - a[meets, 1]) / (b[meets, 1] - a[meets, 1])
            x = a[meets, 0] + share * (b[meets, 0] - a[meets, 0])
            start[meets], stop[meets] = np.minimum(start[meets], x), np.maximum(stop[meets], x)
        meets = np.isfinite(start)
        which, row = which[meets], row[meets]
        start = np.maximum(np.ceil(start[meets]), 0).astype(int)
        stop = np.minimum(np.ceil(stop[meets]) - 1, wide - 1).astype(int)
        for run in _chunks(np.maximum(stop - start + 1, 0), CHUNK):
            line, column = _spread(run, start, stop)
            tri = which[line]
            z = np.clip(base[tri] + grow_x[tri] * column + grow_y[tri] * row[line],
                        least[tri], most[tri])
            spot = column * high + row[line]
            np.minimum.at(begins, spot, z)
            np.maximum.at(ends, spot, z)
    shape = (wide, high)
    return begins.reshape(shape), ends.reshape(shape)


def _chunks(counts: NDArray[np.int_], most: int) -> Iterator[NDArray[np.int_]]:
    """The indices of `counts` that are above zero, in groups whose counts add
    up to about `most`."""
    index = np.flatnonzero(counts)
    if not len(index):
        return
    group = np.cumsum(counts[index]) // most
    yield from np.split(index, np.flatnonzero(np.diff(group)) + 1)


def _spread(index: NDArray[np.int_], first: NDArray[np.int_],
            last: NDArray[np.int_]) -> tuple[NDArray[np.int_], NDArray[np.int_]]:
    """Each of `index` once for every whole number from its `first` to its
    `last`, and these numbers."""
    counts = last[index] - first[index] + 1
    starts = np.cumsum(counts) - counts
    steps = np.arange(int(counts.sum())) - np.repeat(starts, counts)
    return np.repeat(index, counts), np.repeat(first[index], counts) + steps


# ---- Tools and screws --------------------------------------------------------


def _reached(ones: list[_Thing], others: list[_Thing] | None, at: TopLoc_Location) -> dict[str, Any]:
    """What stands in the way of the tools of each part, what its screws go
    through, and the couples that could not be looked at. `of` is the part the
    bought part is in, `a` or `b`; `by` and `by_body` name the other item."""
    here = TopLoc_Location()
    if others is None:
        sides = [("a", ones, here, ones, here)]
    else:
        sides = [("a", ones, here, others, at), ("b", others, at, ones, here)]
    reach, holds, failed = [], [], []
    for of, things, stands, rest, there in sides:
        for thing in things:
            if not thing.bars:
                continue
            for other in rest:
                # An insert is melted in before anything else is there.
                if other is thing or (thing.kind == "heat_insert" and other.item.bought):
                    continue
                ends = {"of": of, "item": thing.item.name,
                        "by": other.item.name, "by_body": other.item.body}
                try:
                    blocked = _in_the_way(thing, stands, other.item, there)
                    held = thing.kind == "screw" and _through(thing.item, stands, other.item, there)
                except (Standard_Failure, QueryError, ValueError) as err:
                    failed.append({**ends, "message": str(err) or type(err).__name__})
                    continue
                if blocked is not None:
                    reach.append({**ends, **blocked})
                if held:
                    holds.append(ends)
    return {"reach": reach, "holds": holds, **({"failed": failed} if failed else {})}


def _in_the_way(thing: _Thing, at: TopLoc_Location, other: Item,
                there: TopLoc_Location) -> dict[str, Any] | None:
    """How far the tool of `thing` is free of `other` along the axis, and the
    middle of what is in its way, or None when it is free all along."""
    axes = _top(thing.item, at)
    around = other.box.Transformed(there.Transformation())
    first: tuple[float, gp_Pnt] | None = None
    for bar in thing.bars:
        tool = BRepPrimAPI_MakeCylinder(axes, bar["d_mm"] / 2, bar["length_mm"]).Shape()
        box = Bnd_Box()
        BRepBndLib.AddOptimal_s(tool, box, False, False)
        if around.IsVoid() or box.IsOut(around):
            continue
        shared = _built(BRepAlgoAPI_Common(), tool, other.shape.Moved(there)).Shape()
        solid = _solid(shared)
        if solid.Mass() <= ROOM_MM3:
            continue
        free = _starts(shared, axes)
        if first is None or free < first[0]:
            first = free, solid.CentreOfMass()
    if first is None:
        return None
    free, middle = first
    return {"free_mm": free, "at_mm": [middle.X(), middle.Y(), middle.Z()]}


def _top(item: Item, at: TopLoc_Location) -> gp_Ax2:
    """The middle of the `top` face of a standard part, where its axis goes
    through, with the way out of it."""
    if not item.round:
        raise QueryError("KERNEL_FAILED", "it has no axis")
    for face, name in zip(item.faces, item.called, strict=True):
        if name is None or not name.endswith(".top"):
            continue
        plane = BRepAdaptor_Surface(face).Plane()
        out = gp_Dir(*outward_normal(face, plane))
        axis = BRepAdaptor_Surface(item.round[0][1]).Cylinder().Axis()
        start = axis.Location()
        height = gp_Vec(start, plane.Location()).Dot(gp_Vec(out))
        middle = start.Translated(gp_Vec(out).Multiplied(height))
        return gp_Ax2(middle, out).Transformed(at.Transformation())
    raise QueryError("KERNEL_FAILED", "it has no top")


def _starts(shape: TopoDS_Shape, axes: gp_Ax2) -> float:
    """How far along the axis `shape` begins."""
    seen = gp_Trsf()
    seen.SetTransformation(gp_Ax3(axes))
    box = box_of([shape.Moved(TopLoc_Location(seen))])
    return max(0.0, box.CornerMin().Z())


def _through(screw: Item, at: TopLoc_Location, other: Item, there: TopLoc_Location) -> bool:
    """Whether the shank of `screw` goes through a hole or a slot of `other`."""
    around = Bnd_Box()
    BRepBndLib.AddOptimal_s(screw.round[0][1].Moved(at), around, False, False)
    if around.IsOut(other.box.Transformed(there.Transformation())):
        return False
    shank = BRepAdaptor_Surface(screw.round[0][1])
    levels = math.ceil((shank.LastVParameter() - shank.FirstVParameter()) / LEVEL_MM)
    return _held(screw, at, other.faces, there, HOLE_ROOM_MM, max(levels, 1))
