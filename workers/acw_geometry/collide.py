"""The `collide` method: where the parts of the assembly run into each other,
and how close they come (F-112).

The core sends pairs of parts, each with where the second one stands as seen
from the first, and leaves out those whose boxes lie apart. The worker
replays each part once and compares it item by item. An item is a body of the
part, or one bought part in it: a screw, a nut, a heat insert, a bearing, a
shaft or a component. A pair without a second part looks inside the first:
its bought parts against its bodies and against each other.

What is found of two items is one of these:

- `overlap`: they share space. `volume_mm3` is how much, in all. Two items may
  share several pieces, and the next three are of the largest: `at_mm` is its
  middle, `size_mm` its length, width and height, the longest first, in the
  box that fits it closest, however it is turned, and `deep_mm` how deep the
  one is in the other there: the width of the widest ball found that fits into
  the piece. For a shaft too thick for its bore that is the thickness of the
  tube they share, and not the width of its box. `a_faces` and `b_faces` name
  the faces of each item that lie in the other, the largest first. With a
  `mesh_dir` the shape of all pieces is written there as a display mesh.
- `gap`: they do not, and come as near as `gap_mm`, less than the pair's
  `clearance_mm`. `from_mm` and `to_mm` are the two points that come nearest,
  and `a_faces` and `b_faces` the faces these lie on. Two items that come
  within `TOUCH_MM`, or share a layer no thicker than that, touch: their gap
  is 0, and nothing more is said of them.

Every place is in the first part's own space. `a` and `b` name the bought part,
and `a_body` and `b_body` the body, by its id: a part may have several.

A bought part is drawn at its nominal size, and a printed part gives way
where it is meant to: a thread cuts into it, an insert melts in, a bearing is
pressed in. So an overlap of a bought part and a body also says how much of
it lies deeper than that, as `past_fit_mm3`. The core sends the depths for each
feature that places standard parts, by the role of the round face
(`fits_mm`, AD-04); a component is drawn in by `SLACK_MM`, as where Verify
looks at its mount. And a gap beside a
bought part that sits in a hole or a slot of the other item is `held`: that
near is where it belongs. What any of this means is the core's to say.

**The room a component needs** (F-404, F-407). `keep_out` gives, for each
component of a part, the zones that have to stay free, each as plain blocks in
the component's own space (AD-04). A body or another component that lies in one
is found as `keep_out`, with the zone by its place in that list, whose it is
(`of`, `a` or `b`), and how much lies in it, as for an overlap. A screw, a nut,
an insert, a bearing and a shaft may be there, and so may another zone. One
that also overlaps the component itself says no more than that.

Two printed bodies give way to each other only where the one is a soft ring
that holds by being stretched over the other, such as a tyre on its rim. So an
overlap of a ring that is smaller all round than the round thing in it is also
`stretched`: whose the ring is (`of`, `a` or `b`), how wide its bore is where
it is narrowest (`round_mm`), how much it has to widen to a side (`tight_mm`),
how much of what they share lies deeper than that (`past_mm3`), and where the
axis of the bore begins and ends (`axis_mm`). The worker knows no material, so
whether the ring is soft is the core's to say.

An overlap of a component and a printed body also says how much `room` the
component has there: from the middle of its body along its own axes, both ways,
as far as the body leaves it free (`free_mm`; None where nothing is in the
way), with the axes in the first part's space and its size along them. A round
one says so along its axis alone. So the core can tell a battery that is too
long from one that only has to move.

How it is found: the display meshes of two items, with room for how far they
stray from the surfaces, say in milliseconds that two items are apart. Only
of those that are not does the kernel work out the common solid or the
shortest distance, on the exact surfaces, and for the distance only on the
faces the meshes found near (NF-09, NF-02).
"""

from __future__ import annotations

import json
import math
import re
from collections import OrderedDict
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from OCP.Bnd import Bnd_Box, Bnd_OBB
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_BooleanOperation, BRepAlgoAPI_Common, BRepAlgoAPI_Cut
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_Copy,
    BRepBuilderAPI_GTransform,
    BRepBuilderAPI_MakeVertex,
    BRepBuilderAPI_Transform,
)
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape, BRepExtrema_ShapeProximity
from OCP.BRepGProp import BRepGProp, BRepGProp_Face
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
from OCP.gp import gp_Ax1, gp_Ax2, gp_Ax3, gp_Dir, gp_GTrsf, gp_Lin, gp_Pnt, gp_Trsf, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.Standard import Standard_Failure
from OCP.TopAbs import TopAbs_IN, TopAbs_SOLID, TopAbs_VERTEX
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Face, TopoDS_Shape

from acw_geometry.bounds import box_of
from acw_geometry.closer import mesh_closely, rough_mm
from acw_geometry.component import pieces
from acw_geometry.errors import RebuildError
from acw_geometry.freeform import volume_of
from acw_geometry.kept import keys
from acw_geometry.mesh import tessellate, write
from acw_geometry.mounting import SLACK_MM
from acw_geometry.naming import FaceIndex, ShapeSet, faces_of, listed, subshapes
from acw_geometry.query import QueryError, _is_pose, _location
from acw_geometry.rebuild import Body, Placed, Replay, _shapes, replay

# Two items this near each other touch (mm). The app shows lengths to a
# hundredth, and a printer sets nothing finer (NF-21).
TOUCH_MM = 0.01

# A gap that lacks no more than this (mm) has the clearance asked for: the core
# settles where a part stands to a millionth, and the kernel's numbers carry
# noise far below that. Verify allows a size as much.
ROUNDING_MM = 1e-6

# How far a mesh that only sorts out may stray from the surface: this share
# of the item's size, within these limits (mm), and by this angle (rad). The
# search takes in twice as much, since a mesh is measured at some points of its
# triangles only, and what the edges of the item are off by themselves.
SORT_SHARE = 0.001
SORT_MM = (0.02, 0.1)
SORT_RAD = 0.35
SORT_ROOM = 2.0

# How far a mesh may stray that tells whether a ring is clear of what is in it
# once it is widened by `SLACK_MM` more than it has to be.
FINE_MM = 0.02

# A ring is where it belongs when it sits on what is in it with this share of
# the length of its bore.
SEATED = 0.5

# The least volume the kernel's noise does not reach (mm³), and how much
# larger than the smaller item a common solid may come out by rounding.
NOISE_MM3 = 1e-6
NOISE_SHARE = 1e-6

# How many faces of an item an overlap names.
NAMED = 4

# How deep an overlap goes is looked for from this many of its faces, the
# largest first, from a point this far inside each (mm).
DEEP_FROM = 12
INSIDE_MM = 1e-4

# The round faces of a standard part, by their role (`acw_geometry.standard`):
# its material lies inside the first two, and outside a bore.
ROUND = ("shank", "outer", "bore")

# A bought part sits in a hole when the other item is all round its axis, at
# most this many radii away, or in a slot when it is near on two sides. It is
# looked at along this many levels, each in this many directions.
HOLE_REACH = 2.0
LEVELS = 9
AROUND = 12

# The standard parts that may stand in the room a component keeps free, as a
# feature's `kind` names them.
FASTENERS = ("screw", "nut", "heat_insert", "bearing", "shaft")

# How many prepared parts are kept, the one used longest ago going first: a
# part that moves is compared again with the ones round it. An assembly with
# more parts than that would prepare them again for every few questions.
PREPARED = 256

# The part of a face's name that is the item's: `screws[a]` of
# `screws[a].shank`, with the copy in front of a pattern's.
ITEM = re.compile(r"((?:\w+\[\w+\]/)*(\w+)(?:\[\w+\])?)\.")

# The faces of each of two items that the meshes found near the other.
Near = tuple[list[TopoDS_Face], list[TopoDS_Face]]
NOTHING: Near = ([], [])


@dataclass
class Item:
    """One solid thing of a part, in the part's own space."""

    # The bought part's name, such as `screws[a]`, or the body's id.
    name: str | None
    body: str | None
    shape: TopoDS_Shape
    faces: list[TopoDS_Face]
    # What a finding calls each of the faces, None for one without a name.
    called: list[str | None]
    box: Bnd_Box
    # How far the mesh may stray, or None when a face has none.
    strays: float | None
    # How deep a printed part gives way to a standard part, by the role of
    # its round face (mm).
    fits: dict[str, float] = field(default_factory=dict)
    # A component as `component.pieces` draws it in, and where it stands.
    drawn_in: Callable[[], list[TopoDS_Shape]] | None = None
    # Its round faces by their roles, the one that says most of its axis
    # first; a body and a component have none.
    round: list[tuple[str, TopoDS_Face]] = field(default_factory=list)
    # The zones a component keeps free, each as blocks where it stands.
    zones: list[list[TopoDS_Shape]] = field(default_factory=list)
    # A component's shape in numbers, and where it stands in the part.
    placed: Placed | None = None
    # The solids of a component that has several, such as a shock.
    pieces: list[TopoDS_Shape] = field(default_factory=list)
    # A screw or another standard part, which a zone does not mind.
    fastener: bool = False
    # Its triangles, once `motion` has made them, and as `apart` sees them.
    skin: Any = None
    triangles: Any = None

    @property
    def bought(self) -> bool:
        return self.name is not None

    @property
    def solids(self) -> list[TopoDS_Shape]:
        """What the kernel compares. The solids of a shock touch each other,
        and it takes these one by one: a compound of them it would read as one
        shape with doubled faces."""
        return self.pieces or [self.shape]


_prepared: OrderedDict[str, list[Item]] = OrderedDict()


def forget() -> None:
    """Drop the prepared parts."""
    _prepared.clear()


def request(params: Any) -> str | None:
    """Why `params` is not a `collide` request, or None. The parts' feature
    lists are the replay's to read."""
    if not isinstance(params, dict) or not isinstance(params.get("parts"), dict) \
            or not isinstance(params.get("pairs"), list):
        return "collide takes parts and pairs"
    for part in params["parts"].values():
        if not (isinstance(part, dict) and isinstance(part.get("part"), str)
                and isinstance(part.get("features"), list)
                and all(isinstance(f, dict) and isinstance(f.get("id"), str)
                        and isinstance(f.get("type"), str) for f in part["features"])):
            return "each of parts is a part id and a feature list"
        fits = part.get("fits_mm", {})
        if not isinstance(fits, dict) or not all(
                isinstance(depths, dict) and all(role in ROUND and _length(depth)
                                                 for role, depth in depths.items())
                for depths in fits.values()):
            return "fits_mm gives a depth in mm for the round faces of each feature"
        zones = part.get("keep_out", {})
        if not isinstance(zones, dict) or not all(
                isinstance(of, list) and all(isinstance(zone, list) and all(map(_is_block, zone))
                                             for zone in of) for of in zones.values()):
            return "keep_out gives the blocks of each zone of a component"
    for pair in params["pairs"]:
        if not isinstance(pair, dict) or pair.get("a") not in params["parts"]:
            return "a pair names its first part"
        if "b" not in pair:
            if set(pair) != {"a"}:
                return "a pair of one part takes no more than that"
        elif pair["b"] not in params["parts"] or not _is_pose(pair.get("at")) \
                or not _length(pair.get("clearance_mm")):
            return "a pair of two parts takes b, at and clearance_mm"
    return None


def _length(value: Any) -> bool:
    return (isinstance(value, (int, float)) and not isinstance(value, bool)
            and math.isfinite(value) and value >= 0)


def _is_block(value: Any) -> bool:
    """A box by its corners, or a cylinder along z, which may be hollow."""
    def numbers(name: str, count: int) -> bool:
        of = value.get(name)
        return (isinstance(of, list) and len(of) == count
                and all(_length(abs(n)) if isinstance(n, (int, float)) else False for n in of))

    if not isinstance(value, dict):
        return False
    if set(value) == {"min_mm", "max_mm"}:
        return (numbers("min_mm", 3) and numbers("max_mm", 3)
                and all(a < b for a, b in zip(value["min_mm"], value["max_mm"], strict=True)))
    if set(value) - {"inner_d_mm"} != {"at_mm", "d_mm", "from_mm", "to_mm"}:
        return False
    low, high = value["from_mm"], value["to_mm"]
    return (numbers("at_mm", 2) and _length(value["d_mm"])
            and all(isinstance(end, (int, float)) and _length(abs(end)) for end in (low, high))
            and low < high and 0 <= value.get("inner_d_mm", 0) < value["d_mm"])


def collide(params: dict[str, Any], folder: Path | None) -> dict[str, Any]:
    """What each of the pairs of `params` comes to, in their order. The
    shapes of the overlaps go to `folder`."""
    parts = {key: _items(part) for key, part in params["parts"].items()}
    answer = []
    for pair in params["pairs"]:
        ones = parts[pair["a"]]
        if "b" in pair:
            at = _location(pair["at"])
            couples = [(one, other) for one in ones for other in parts[pair["b"]]]
            found = _compare(couples, at, pair["clearance_mm"], folder)
        else:
            couples = [(one, other) for i, one in enumerate(ones) for other in ones[i + 1:]
                       if one.bought or other.bought]
            found = _compare(couples, TopLoc_Location(), None, folder)
        answer.append(found)
    return {"pairs": answer}


# ---- The items of a part ---------------------------------------------------


def _items(part: dict[str, Any]) -> list[Item]:
    """The items of the part a request carries, prepared for comparing."""
    fits, zones = part.get("fits_mm", {}), part.get("keep_out", {})
    after = keys(part["features"])
    key = f"{after[-1] if after else ''} {json.dumps([fits, zones], sort_keys=True)}"
    known = _prepared.get(key)
    if known is not None:
        _prepared.move_to_end(key)
        return known
    try:
        state, _ = replay(part)
    except RebuildError as err:
        raise QueryError(err.code, err.detail, err.reference, err.feature, part["part"]) from err
    items = [_item(None, name, body.shape, _Called(body))
             for name, body in sorted(state.bodies.items())]
    kinds = {f["id"]: f.get("kind") for f in part["features"] if f["type"] == "standard_part"}
    for feature, held in sorted(state.standard.items()):
        bought = _bought(state, feature, held, fits)
        for item in bought:
            item.fastener = kinds.get(feature) in FASTENERS
            if feature in state.components:
                stands = _stands(state, feature)
                item.zones = [[_block(block).Moved(stands) for block in zone]
                              for zone in zones.get(feature, [])]
        items += bought
    _prepared[key] = items
    while len(_prepared) > PREPARED:
        _prepared.popitem(last=False)
    return items


class _Called:
    """The names of a body's faces, by face."""

    def __init__(self, body: Body) -> None:
        self._faces = ShapeSet(faces_of(body.shape))
        self._names: dict[int, list[str]] = {}
        self._counts = body.names.counts()
        for name, faces in body.names.faces.items():
            for face in faces:
                index = self._faces.index(face)
                if index is not None:
                    self._names.setdefault(index, []).append(name)

    def names(self, face: TopoDS_Face) -> list[str]:
        """Every name of `face`."""
        index = self._faces.index(face)
        return [] if index is None else self._names.get(index, [])

    def best(self, face: TopoDS_Face) -> str | None:
        """What a finding calls `face`, as the print checks do: the name the
        fewest faces carry, the first in name order among equals."""
        return min(self.names(face), key=lambda n: (self._counts[n], n), default=None)


def _item(name: str | None, body: str | None, shape: TopoDS_Shape, called: _Called) -> Item:
    box = box_of([shape])
    across = 0.0 if box.IsVoid() else box.CornerMin().Distance(box.CornerMax())
    strays = min(max(SORT_SHARE * across, SORT_MM[0]), SORT_MM[1])
    mesh_closely(shape, strays, SORT_RAD)
    faces = faces_of(shape)
    meshed = all(BRep_Tool.Triangulation_s(face, TopLoc_Location()) is not None for face in faces)
    return Item(name, body, shape, faces, [called.best(face) for face in faces], box,
                strays * SORT_ROOM + rough_mm(shape) if meshed else None)


def _bought(state: Replay, feature: str, held: Body, fits: dict[str, dict[str, float]]) -> list[Item]:
    """The standard parts, or the component, that `feature` placed: one item
    for each solid of a standard part, and one for the whole component."""
    called = _Called(held)
    items = []
    solids = subshapes(held.shape, TopAbs_SOLID)
    if feature in state.components:
        placed = state.components[feature]
        item = _item(feature, None, held.shape, called)
        item.drawn_in, item.placed = _drawn_in(state, feature), placed
        if "pieces" in placed.solid:
            item.pieces = solids
        return [item]
    for solid in solids:
        names = [(name, face) for face in faces_of(solid) for name in called.names(face)]
        match = next((found for name, _ in names if (found := ITEM.match(name))), None)
        item = _item(match[1] if match else feature, None, solid, called)
        item.fits = fits.get(match[2] if match else feature, {})
        if any(name.endswith(".teeth") for name, _ in names):
            # A gear is no nut: its bore is for a shaft, and what stands round
            # its teeth is a guard, which needs its clearance.
            items.append(item)
            continue
        item.round = sorted(
            ((role, face) for name, face in names
             if (role := name.rpartition(".")[2]) in ROUND
             and BRepAdaptor_Surface(face).GetType() == GeomAbs_Cylinder),
            key=lambda one: ROUND.index(one[0]))
        items.append(item)
    return items


def _drawn_in(state: Replay, feature: str) -> Callable[[], list[TopoDS_Shape]]:
    """What the component `feature` takes up, `SLACK_MM` thinner to a side."""
    placed, at = state.components[feature], _stands(state, feature)
    return lambda: [piece.Moved(at) for piece in pieces(placed.solid, SLACK_MM).values()]


def _stands(state: Replay, feature: str) -> TopLoc_Location:
    """Where the component `feature` stands in the part."""
    stands = gp_Trsf()
    stands.SetDisplacement(gp_Ax3(), state.components[feature].axes)
    return TopLoc_Location(stands)


def _block(block: dict[str, Any]) -> TopoDS_Shape:
    """A block of a zone, in the component's own space."""
    if "min_mm" in block:
        return BRepPrimAPI_MakeBox(gp_Pnt(*block["min_mm"]), gp_Pnt(*block["max_mm"])).Shape()
    low, high = block["from_mm"], block["to_mm"]
    axes = gp_Ax2(gp_Pnt(*block["at_mm"], low), gp_Dir(0.0, 0.0, 1.0))
    whole = BRepPrimAPI_MakeCylinder(axes, block["d_mm"] / 2, high - low).Shape()
    if not block.get("inner_d_mm"):
        return whole
    inner = BRepPrimAPI_MakeCylinder(axes, block["inner_d_mm"] / 2, high - low).Shape()
    return _built(BRepAlgoAPI_Cut(), whole, inner).Shape()


# ---- Two items ---------------------------------------------------------------


def _compare(couples: list[tuple[Item, Item]], at: TopLoc_Location, clearance: float | None,
             folder: Path | None) -> dict[str, Any]:
    """What there is of the couples of one pair, and the couples the kernel
    could not compare."""
    found, failed = [], []
    for one, other in couples:
        ends = {"a": one.name, "b": other.name, "a_body": one.body, "b_body": other.body}
        try:
            what = _between(one, other, at, clearance, folder)
            entered = [] if what is not None and what["kind"] == "overlap" else \
                _entered(one, other, at, folder)
        except (Standard_Failure, QueryError, ValueError) as err:
            failed.append({**ends, "message": str(err) or type(err).__name__})
            continue
        found += [{**ends, **what} for what in ([] if what is None else [what]) + entered]
    return {"found": found, **({"failed": failed} if failed else {})}


def _between(one: Item, other: Item, at: TopLoc_Location, clearance: float | None,
             folder: Path | None) -> dict[str, Any] | None:
    """How `one` and `other`, which stands at `at`, meet, or None when they
    are `clearance` apart or more. Without one, only what they share counts."""
    reach = max(clearance or 0.0, TOUCH_MM)
    there = other.box.Transformed(at.Transformation())
    if one.box.IsVoid() or there.IsVoid() or one.box.Distance(there) > reach:
        return None
    moved = other.shape.Moved(at)
    near = None
    if one.strays is None or other.strays is None:
        # An item without a mesh is not sorted out: the kernel compares it
        # whole.
        meet = True
    else:
        strays = one.strays + other.strays
        near = _near(one.shape, moved, reach + strays)
        meet = (near != NOTHING and _near(one.shape, moved, strays) != NOTHING
                or _inside(moved, one.shape, one.box)
                or _inside(one.shape, moved, there))
    if meet:
        shared = _overlap(one, other, moved, at, folder)
        if shared is not None:
            return shared if clearance is not None or shared["kind"] == "overlap" else None
    if clearance is None or near == NOTHING:
        return None
    return _gap(one, other, moved, at, near, clearance)


def _near(one: TopoDS_Shape, other: TopoDS_Shape, reach: float) -> Near:
    """The faces of each whose meshes come within `reach` of the other's."""
    search = BRepExtrema_ShapeProximity(one, other, reach)
    # It says that it is not done also when the two are out of each other's
    # reach as a whole, and then it has found nothing.
    search.Perform()
    return (_found(search.OverlapSubShapes1(), search.GetSubShape1),
            _found(search.OverlapSubShapes2(), search.GetSubShape2))


def _found(overlaps: Any, face: Callable[[int], TopoDS_Shape]) -> list[TopoDS_Face]:
    """The faces whose numbers, which start at 0, `overlaps` holds."""
    found: list[TopoDS_Face] = []
    number = 0
    while len(found) < overlaps.Size():
        if overlaps.IsBound(number):
            found.append(TopoDS.Face(face(number)))
        number += 1
    return found


def _inside(inner: TopoDS_Shape, outer: TopoDS_Shape, around: Bnd_Box) -> bool:
    """Whether a solid of `inner` lies in `outer`, whose box is `around`,
    given that their surfaces do not meet: then any one of its corners
    tells."""
    for solid in subshapes(inner, TopAbs_SOLID):
        corner = next(iter(subshapes(solid, TopAbs_VERTEX)), None)
        if corner is None:
            continue
        point = BRep_Tool.Pnt_s(TopoDS.Vertex(corner))
        if around.IsOut(point):
            continue
        for room in subshapes(outer, TopAbs_SOLID):
            if BRepClass3d_SolidClassifier(room, point, 1e-7).State() == TopAbs_IN:
                return True
    return False


def _built(op: BRepAlgoAPI_BooleanOperation, one: TopoDS_Shape | list[TopoDS_Shape],
           other: TopoDS_Shape | list[TopoDS_Shape]) -> BRepAlgoAPI_BooleanOperation:
    """`op` on the two shapes, or on the solids of each, which it leaves as
    they are: a shape is compared with many others, and no comparison may tell
    on the next (NF-09)."""
    op.SetArguments(_shapes(one if isinstance(one, list) else [one]))
    op.SetTools(_shapes(other if isinstance(other, list) else [other]))
    op.SetNonDestructive(True)
    op.Build()
    if not op.IsDone():
        raise QueryError("KERNEL_FAILED", "the kernel could not work out what the two share")
    return op


def _solid(shape: TopoDS_Shape) -> GProp_GProps:
    """The volume of `shape` and its middle."""
    return volume_of(shape)


def _area(shape: TopoDS_Shape) -> float:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    return props.Mass()


def _touches(shape: TopoDS_Shape, volume: float) -> bool:
    """Whether what two items share is no more than their touching: a layer
    of `TOUCH_MM`, whose volume is that times half its surface."""
    return volume <= max(NOISE_MM3, TOUCH_MM * _area(shape) / 2)


def _overlap(one: Item, other: Item, moved: TopoDS_Shape, at: TopLoc_Location,
             folder: Path | None) -> dict[str, Any] | None:
    """The space the two items share, or None when that is none."""
    common = _built(BRepAlgoAPI_Common(), one.solids, [solid.Moved(at) for solid in other.solids])
    shape = common.Shape()
    middle = _solid(shape)
    volume = middle.Mass()
    most = min(_solid(one.shape).Mass(), _solid(moved).Mass())
    if not -NOISE_MM3 <= volume <= most * (1 + NOISE_SHARE) + NOISE_MM3:
        raise QueryError("KERNEL_FAILED", "the kernel's common solid of the two makes no sense")
    if volume <= NOISE_MM3:
        return None
    if _touches(shape, volume):
        return {"kind": "gap", "gap_mm": 0.0}
    faces = one.faces, [TopoDS.Face(f.Moved(at)) for f in other.faces]
    what: dict[str, Any] = {
        "kind": "overlap", "volume_mm3": volume, **_largest(shape),
        "a_faces": _sharing(common, one, faces[0]),
        "b_faces": _sharing(common, other, faces[1]),
    }
    if not one.bought and not other.bought:
        stretched = _stretched(common, faces, (one.shape, moved))
        if stretched is not None:
            what["stretched"] = stretched
    if one.bought != other.bought:
        item, stands = (one, TopLoc_Location()) if one.bought else (other, at)
        what["past_fit_mm3"] = _past_fit(shape, volume, item, stands)
        # What lies has no one body whose sides a printed part could free.
        if item.placed is not None and "body" in item.placed.solid and what["past_fit_mm3"] > 0.0:
            what["room"] = {"of": "a" if one.bought else "b",
                            **_room(item.placed, stands, moved if one.bought else one.shape)}
    if folder is not None:
        what["mesh"] = _drawn(shape, folder)
    return what


def _drawn(shape: TopoDS_Shape, folder: Path) -> str:
    """The name of the display mesh of `shape` in `folder`."""
    # A copy, since the mesher drops the triangles of the faces it is given,
    # and the common solid may hold some of an item's own.
    return write(tessellate(BRepBuilderAPI_Copy(shape, True, False).Shape()), folder)


def _largest(shape: TopoDS_Shape) -> dict[str, Any]:
    """Where the largest piece of what two things share lies, how large it is
    and how deep the one is in the other there."""
    # The first of the largest, by the order the kernel gives them in.
    parts = [(piece, _solid(piece)) for piece in subshapes(shape, TopAbs_SOLID)]
    largest, middle = max(parts, key=lambda one: one[1].Mass(), default=(shape, _solid(shape)))
    closest = Bnd_OBB()
    BRepBndLib.AddOBB_s(largest, closest, False, True, False)
    size = sorted((2 * closest.XHSize(), 2 * closest.YHSize(), 2 * closest.ZHSize()), reverse=True)
    at_mm = middle.CentreOfMass()
    return {"at_mm": [at_mm.X(), at_mm.Y(), at_mm.Z()], "size_mm": size,
            "deep_mm": min(_deep(largest) or size[2], size[2])}


# ---- The room a component needs ----------------------------------------------


def _entered(one: Item, other: Item, at: TopLoc_Location,
             folder: Path | None) -> list[dict[str, Any]]:
    """The zones that either of the two keeps free and the other lies in."""
    found = []
    for of, owner, guest in (("a", one, other), ("b", other, one)):
        if guest.fastener:
            continue
        faces = guest.faces if of == "b" else [TopoDS.Face(f.Moved(at)) for f in guest.faces]
        body = guest.shape if of == "b" else guest.shape.Moved(at)
        solids = guest.solids if of == "b" else [solid.Moved(at) for solid in guest.solids]
        for number, blocks in enumerate(owner.zones):
            shared = []
            for block in blocks:
                there = block if of == "a" else block.Moved(at)
                if _apart(there, body):
                    continue
                common = _built(BRepAlgoAPI_Common(), solids, there)
                volume = _solid(common.Shape()).Mass()
                if not _touches(common.Shape(), volume):
                    shared.append((volume, common))
            if not shared:
                continue
            # The first of the largest, by the order of the blocks.
            _, most = max(shared, key=lambda s: s[0])
            named: dict[str, list[str]] = {"a_faces": [], "b_faces": []}
            named["b_faces" if of == "a" else "a_faces"] = _sharing(most, guest, faces)
            found.append({
                "kind": "keep_out", "zone": number, "of": of,
                "volume_mm3": sum(volume for volume, _ in shared), **_largest(most.Shape()), **named,
                **({} if folder is None else
                   {"mesh": _drawn(_group(common.Shape() for _, common in shared), folder)}),
            })
    return found


def _apart(one: TopoDS_Shape, other: TopoDS_Shape) -> bool:
    """Whether the boxes of the two do not meet."""
    boxes = []
    for shape in (one, other):
        box = Bnd_Box()
        BRepBndLib.Add_s(shape, box, False)
        boxes.append(box)
    return boxes[0].IsVoid() or boxes[1].IsVoid() or boxes[0].IsOut(boxes[1])


def _room(placed: Placed, stands: TopLoc_Location,
          body: TopoDS_Shape) -> dict[str, Any]:
    """How far the printed `body` leaves the component `placed` free from the
    middle of its body, along its own axes and both ways. What the component
    is wide otherwise goes along, drawn in by `SLACK_MM`, so a floor it
    stands on is not in its way."""
    axes = placed.axes.Transformed(stands.Transformation())
    into = gp_Trsf()
    into.SetTransformation(axes)
    # The body in the component's own space.
    there = BRepBuilderAPI_Transform(body, into, True).Shape()
    around = Bnd_Box()
    BRepBndLib.Add_s(there, around, False)
    size = placed.solid["body"]
    low, high, round_mm = size["from_mm"], size["to_mm"], size.get("d_mm")
    length, width = size.get("size_mm") or [round_mm, round_mm]
    middle = [0.0, 0.0, (low + high) / 2]
    half = [length / 2, width / 2, (high - low) / 2]
    # Past everything of the body.
    corners = around.CornerMin(), around.CornerMax()
    far = 1.0 + max(abs(c - m) for corner in corners
                    for c, m in zip((corner.X(), corner.Y(), corner.Z()), middle, strict=True))
    free: list[list[float | None] | None] = []
    for axis in range(3):
        if round_mm is not None and axis < 2:
            free.append(None)
            continue
        ways: list[float | None] = []
        for way in (-1.0, 1.0):
            if round_mm is not None:
                foot = gp_Pnt(0.0, 0.0, middle[2])
                swept = BRepPrimAPI_MakeCylinder(
                    gp_Ax2(foot, gp_Dir(0.0, 0.0, way)), round_mm / 2 - SLACK_MM, far).Shape()
            else:
                a = [m - h + SLACK_MM for m, h in zip(middle, half, strict=True)]
                b = [m + h - SLACK_MM for m, h in zip(middle, half, strict=True)]
                a[axis], b[axis] = sorted((middle[axis], middle[axis] + way * far))
                swept = BRepPrimAPI_MakeBox(gp_Pnt(*a), gp_Pnt(*b)).Shape()
            common = _built(BRepAlgoAPI_Common(), there, swept).Shape()
            if _solid(common).Mass() <= NOISE_MM3:
                ways.append(None)
                continue
            box = box_of([common])
            ends = box.CornerMin(), box.CornerMax()
            reach = [(end.X(), end.Y(), end.Z())[axis] - middle[axis] for end in ends]
            ways.append(max(min(way * r for r in reach), 0.0))
        free.append(ways)
    frame = [axes.XDirection(), axes.YDirection(), axes.Direction()]
    return {"axes": [[d.X(), d.Y(), d.Z()] for d in frame],
            "size_mm": [2 * h for h in half], "free_mm": free}


def _deep(piece: TopoDS_Shape) -> float:
    """How thick `piece` is where it is thickest: the width of the widest ball
    found that fits into it, or 0 without one. A ball is tried at the middle
    of each face, half way to the other side."""
    # A copy, as for the display mesh.
    piece = BRepBuilderAPI_Copy(piece, True, False).Shape()
    BRepMesh_IncrementalMesh(piece, SORT_MM[1], False, SORT_RAD, False)
    faces = sorted(faces_of(piece), key=lambda face: -round(_area(face), 6))
    skin, rays = _group(faces), IntCurvesFace_ShapeIntersector()
    rays.Load(piece, 1e-7)
    inside = BRepClass3d_SolidClassifier(piece)
    widest = 0.0
    for face in faces[:DEEP_FROM]:
        for point, inward in _middles(face):
            rays.Perform(gp_Lin(point, inward), INSIDE_MM, math.inf)
            across = min((rays.WParameter(n) for n in range(1, rays.NbPnt() + 1)), default=0.0)
            # No ball between these two points is wider than that.
            if across <= widest:
                continue
            centre = point.Translated(gp_Vec(inward).Multiplied(across / 2))
            inside.Perform(centre, 1e-7)
            room = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(centre).Vertex(), skin)
            if inside.State() == TopAbs_IN and room.IsDone():
                widest = max(widest, 2 * room.Value())
    return widest


def _middles(face: TopoDS_Face) -> list[tuple[gp_Pnt, gp_Dir]]:
    """The points of the surface of the meshed `face` nearest to its centre of
    mass and to the middle of its largest triangle, each with the way into
    the solid. The first may lie in a hole of the face, the second does not."""
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    points = [props.CentreOfMass()]
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is not None:
        corners = [[mesh.Node(n).Transformed(location.Transformation())
                    for n in mesh.Triangle(i).Get()] for i in range(1, mesh.NbTriangles() + 1)]
        # The first of the largest, by the mesh's order (NF-09).
        a, b, c = max(corners, key=lambda abc: round(gp_Vec(abc[0], abc[1]).Crossed(
            gp_Vec(abc[0], abc[2])).Magnitude(), 9))
        points.append(gp_Pnt((a.X() + b.X() + c.X()) / 3, (a.Y() + b.Y() + c.Y()) / 3,
                             (a.Z() + b.Z() + c.Z()) / 3))
    out = (_outward(face, point) for point in points)
    return [(on, way.Reversed()) for on, way in filter(None, out)]


def _outward(face: TopoDS_Face, point: gp_Pnt) -> tuple[gp_Pnt, gp_Dir] | None:
    """The place on `face` nearest to `point`, and the way out of the solid
    there. None where the face has no direction."""
    foot = GeomAPI_ProjectPointOnSurf(point, BRep_Tool.Surface_s(face), *BRepTools.UVBounds_s(face))
    if foot.NbPoints() == 0:
        return None
    on, way = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal(*foot.LowerDistanceParameters(), on, way)
    return (on, gp_Dir(way)) if way.Magnitude() > 1e-12 else None


def _borders(common: BRepAlgoAPI_BooleanOperation,
             faces: list[TopoDS_Face]) -> list[list[TopoDS_Face]]:
    """What of each of `faces` borders the solid that two items share."""
    present = FaceIndex(common.Shape())
    return [[] if common.IsDeleted(face) else
            [image for shape in listed(common.Modified(face)) or [face]
             if (image := present.find(shape)) is not None] for face in faces]


def _sharing(common: BRepAlgoAPI_BooleanOperation, item: Item,
             faces: list[TopoDS_Face]) -> list[str]:
    """The names of the faces of `item` that border what the two share, those
    with the most of it first. `faces` are the item's where it stands."""
    areas: dict[str, float] = {}
    for index, border in enumerate(_borders(common, faces)):
        name = item.called[index]
        if name is not None and border:
            areas[name] = areas.get(name, 0.0) + sum(_area(image) for image in border)
    order = sorted(areas, key=lambda name: (-round(areas[name], 6), name))
    return order[:NAMED]


def _past_fit(shared: TopoDS_Shape, volume: float, item: Item, at: TopLoc_Location) -> float:
    """How much of what the bought `item` shares with a printed body lies
    deeper in it than a body may give way."""
    if item.drawn_in is not None:
        rests = [_built(BRepAlgoAPI_Common(), shared, piece.Moved(at)).Shape()
                 for piece in item.drawn_in()]
    elif item.fits:
        rest = shared
        for role, face in item.round:
            if role not in item.fits:
                continue
            layer = _layer(role, face, item.fits[role]).Moved(at)
            rest = _built(BRepAlgoAPI_Cut(), rest, layer).Shape()
            if not subshapes(rest, TopAbs_SOLID):
                return 0.0
        rests = [rest]
    else:
        return volume
    volumes = [(rest, _solid(rest).Mass()) for rest in rests]
    return sum(past for rest, past in volumes if not _touches(rest, past))


def _layer(role: str, face: TopoDS_Face, depth: float) -> TopoDS_Shape:
    """The outermost `depth` of a standard part at its round `face`, as a
    ring, a little longer and wider than that. Past a face's ends lie the
    chamfers of a bearing, which a tight seat meets too."""
    surface = BRepAdaptor_Surface(face)
    cylinder = surface.Cylinder()
    radius = cylinder.Radius()
    low, high = surface.FirstVParameter() - depth, surface.LastVParameter() + depth
    inner, outer = ((radius - TOUCH_MM, radius + depth) if role == "bore"
                    else (radius - depth, radius + TOUCH_MM))
    along = cylinder.Axis().Direction()
    foot = cylinder.Axis().Location().Translated(gp_Vec(along).Multiplied(low))
    axes = gp_Ax2(foot, along)
    ring = BRepPrimAPI_MakeCylinder(axes, outer, high - low).Shape()
    if inner <= 0.0:
        return ring
    return _built(BRepAlgoAPI_Cut(), ring,
                  BRepPrimAPI_MakeCylinder(axes, inner, high - low).Shape()).Shape()


# ---- A ring stretched over what is in it -------------------------------------


@dataclass
class Wall:
    """A round face of a body, or what of it borders what two bodies share."""

    axis: gp_Ax1
    radius: float
    # Where it ends along its axis.
    ends: tuple[gp_Pnt, gp_Pnt]
    # It is a bore: its body lies round it, and not inside it.
    hollow: bool

    def shares_axis(self, other: Wall) -> bool:
        line = gp_Lin(self.axis)
        return all(line.Distance(end) <= TOUCH_MM for end in other.ends)

    def goes_round(self, bore: Wall) -> bool:
        """Whether it is the outside of something round about the axis of `bore`
        that is no narrower than that."""
        return (not self.hollow and self.radius >= bore.radius - TOUCH_MM
                and bore.shares_axis(self))

    def beside(self, other: Wall) -> tuple[float, float]:
        """Where the two lie beside each other along the axis of this one. The
        second is not above the first when they do not."""
        ends = list(zip(self.along(self.axis), other.along(self.axis), strict=True))
        return max(ends[0]), min(ends[1])

    def along(self, axis: gp_Ax1) -> tuple[float, float]:
        """Where it ends along `axis`, the lower end first."""
        way, foot = gp_Vec(axis.Direction()), axis.Location()
        low, high = sorted(gp_Vec(foot, end).Dot(way) for end in self.ends)
        return low, high


def _walls(faces: Iterable[TopoDS_Face]) -> list[Wall]:
    """The round ones of `faces`."""
    walls = []
    for face in faces:
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() != GeomAbs_Cylinder:
            continue
        axis = surface.Cylinder().Axis()
        low, high = surface.FirstVParameter(), surface.LastVParameter()
        on, out = gp_Pnt(), gp_Vec()
        BRepGProp_Face(face).Normal(
            (surface.FirstUParameter() + surface.LastUParameter()) / 2, (low + high) / 2, on, out)
        way, foot = gp_Vec(axis.Direction()), axis.Location()
        ends = [foot.Translated(way.Multiplied(end)) for end in (low, high)]
        walls.append(Wall(axis, surface.Cylinder().Radius(), (ends[0], ends[1]),
                          hollow=gp_Vec(foot, on).Dot(out) < 0.0))
    return walls


def _stretched(common: BRepAlgoAPI_BooleanOperation,
               faces: tuple[list[TopoDS_Face], list[TopoDS_Face]],
               bodies: tuple[TopoDS_Shape, TopoDS_Shape]) -> dict[str, Any] | None:
    """How the one of two `bodies` sits round the other, when it is a ring too
    small for it, or None when neither is."""
    shared = common.Shape()
    try:
        walls = [_walls(face for border in _borders(common, its) for face in border)
                 for its in faces]
        found = []
        for ring, core in ((0, 1), (1, 0)):
            for bore in walls[ring]:
                for seat in walls[core]:
                    if bore.hollow and seat.goes_round(bore):
                        low, high = bore.beside(seat)
                        if high > low:
                            found.append((low - high, ring, bore, (low, high)))
        if not found:
            return None
        # The first of the longest, by the order of the faces (NF-09).
        _, ring, bore, between = min(found, key=lambda one: round(one[0], 6))
        bores = [wall for wall in _walls(faces[ring]) if wall.hollow and bore.shares_axis(wall)]
        tight = _made_for(bore, between, bores, _walls(faces[1 - ring])) - bore.radius
        if tight <= TOUCH_MM or not _all_round(shared, bore, between, tight):
            return None
        widest = max(wall.radius for wall in bores)
        past = sum(_past_stretch(piece, bodies[1 - ring], bore, tight + SLACK_MM, widest)
                   for piece in subshapes(shared, TopAbs_SOLID))
    except (Standard_Failure, QueryError):
        # What the kernel cannot work out explains no overlap.
        return None
    # Every bore that is in the other has to widen, the narrowest most of all.
    least = min(wall.radius for wall in walls[ring] if wall.hollow and bore.shares_axis(wall))
    return {"of": "ab"[ring], "round_mm": 2 * least, "tight_mm": tight, "past_mm3": past,
            "axis_mm": [[end.X(), end.Y(), end.Z()] for end in bore.ends]}


def _made_for(bore: Wall, between: tuple[float, float], bores: list[Wall],
              core: list[Wall]) -> float:
    """The radius of the round face of the `core` that the ring with this
    `bore` is made for: the narrowest that is wider than it. One beside the ring
    counts too, unless the ring sits well where it is, `between` these ends: a
    tyre pushed off its bed is on the lip of the rim alone, and that is not its
    place. `bores` are all those of the ring about that axis."""
    low, high = between
    own = max(end - start for start, end in (
        wall.along(bore.axis) for wall in bores if abs(wall.radius - bore.radius) <= TOUCH_MM))
    seats = [wall for wall in core if wall.goes_round(bore)]
    if high - low >= SEATED * own:
        ends = [wall.along(bore.axis) for wall in bores]
        start, end = min(low for low, _ in ends), max(high for _, high in ends)
        reach = [(seat, *seat.along(bore.axis)) for seat in seats]
        seats = [seat for seat, low, high in reach
                 if min(high, end) - max(low, start) > TOUCH_MM] or seats
    return min(seat.radius for seat in seats)


def _all_round(shared: TopoDS_Shape, bore: Wall, between: tuple[float, float],
               tight: float) -> bool:
    """Whether the layer `tight` thick on `bore` goes all the way round, at some
    level `between` its ends: half a ring holds on to nothing."""
    rays = IntCurvesFace_ShapeIntersector()
    rays.Load(shared, 1e-7)
    across = gp_Ax2(bore.axis.Location(), bore.axis.Direction())
    x, y = gp_Vec(across.XDirection()), gp_Vec(across.YDirection())
    ways = [gp_Dir(x.Multiplied(math.cos(turn)).Added(y.Multiplied(math.sin(turn))))
            for turn in (math.tau * (i + 0.5) / AROUND for i in range(AROUND))]
    low, high = between

    def there(level: int, way: gp_Dir) -> bool:
        along = low + (high - low) * (level + 0.5) / LEVELS
        middle = across.Location().Translated(gp_Vec(across.Direction()).Multiplied(along))
        rays.Perform(gp_Lin(middle, way), bore.radius - TOUCH_MM, bore.radius + tight + TOUCH_MM)
        return rays.NbPnt() > 0

    return any(all(there(level, way) for way in ways) for level in range(LEVELS))


def _past_stretch(piece: TopoDS_Shape, core: TopoDS_Shape, bore: Wall, give: float,
                  widest: float) -> float:
    """How much of this `piece` of what a ring shares with the `core` is still
    in it once the ring has widened round its `bore`, and is as long as before.
    The widest bore in the piece gives way by `give`, and a narrower one by as
    much less: so nothing goes further than that, and a bump beside a narrow bore
    is not taken for its stretch. A piece without a bore counts as one in the
    `widest` of the ring."""
    here = [wall.radius for wall in _walls(faces_of(piece))
            if wall.hollow and bore.shares_axis(wall)]
    widen = gp_GTrsf()
    widen.SetAffinity(bore.axis, 1.0 + give / max(here, default=widest))
    out = BRepBuilderAPI_GTransform(piece, widen, True).Shape()
    if _lie_apart(out, core):
        return 0.0
    rest = _built(BRepAlgoAPI_Common(), subshapes(out, TopAbs_SOLID), core).Shape()
    volume = _solid(rest).Mass()
    return 0.0 if _touches(rest, volume) else volume


def _lie_apart(one: TopoDS_Shape, other: TopoDS_Shape) -> bool:
    """Whether the close meshes of the two do not cross, so that they share
    nothing, or a layer as thin as these meshes stray. That takes a fraction of
    the time the kernel needs for the common solid of a shape it widened. `one`
    has no mesh yet, and `other` the one that sorts out."""
    mesh_closely(one, FINE_MM, SORT_RAD)
    _, near = _near(one, other, SORT_ROOM * (FINE_MM + SORT_MM[1]))
    # A copy, since the item keeps the mesh it has.
    close = BRepBuilderAPI_Copy(_group(near), True, False).Shape()
    mesh_closely(close, FINE_MM, SORT_RAD)
    return not ((near and _near(one, close, 0.0) != NOTHING)
                or _inside(one, other, box_of([other])) or _inside(other, one, box_of([one])))


# ---- The gap -----------------------------------------------------------------


def _group(faces: Iterable[TopoDS_Shape]) -> TopoDS_Shape:
    builder, group = BRep_Builder(), TopoDS_Compound()
    builder.MakeCompound(group)
    for face in faces:
        builder.Add(group, face)
    return group


def _gap(one: Item, other: Item, moved: TopoDS_Shape, at: TopLoc_Location,
         near: tuple[list[TopoDS_Face], list[TopoDS_Face]] | None,
         clearance: float) -> dict[str, Any] | None:
    """How near two items come that share no space, or None when that is the
    `clearance` or more."""
    ones, others = near if near is not None else (faces_of(one.shape), faces_of(moved))
    if not ones or not others:
        return None
    dist = BRepExtrema_DistShapeShape(_group(ones), _group(others))
    if not dist.IsDone():
        raise QueryError("KERNEL_FAILED", "the gap between the two could not be found")
    gap = dist.Value()
    if gap <= TOUCH_MM:
        return {"kind": "gap", "gap_mm": 0.0}
    if gap >= clearance - ROUNDING_MM:
        return None
    a, b = dist.PointOnShape1(1), dist.PointOnShape2(1)
    what: dict[str, Any] = {
        "kind": "gap", "gap_mm": gap,
        "from_mm": [a.X(), a.Y(), a.Z()], "to_mm": [b.X(), b.Y(), b.Z()],
        "a_faces": _beside(one, one.faces, ones, a, b),
        "b_faces": _beside(other, [TopoDS.Face(f.Moved(at)) for f in other.faces], others, b, a),
    }
    if (_held(one, TopLoc_Location(), other.faces, at, gap)
            or _held(other, at, one.faces, TopLoc_Location(), gap)):
        what["held"] = True
    return what


def _beside(item: Item, faces: list[TopoDS_Face], near: list[TopoDS_Face],
            point: gp_Pnt, across: gp_Pnt) -> list[str]:
    """The name of the face of `item` that `point` lies on. `faces` are the
    item's where it stands. Where faces meet, it is the one that looks at
    `across`, the other end of the gap: the nearest points of two gears lie on
    the rims of their teeth, and it is the flank that looks at the other gear.
    The first by name among equals."""
    all_of_it = ShapeSet(faces)
    vertex = BRepBuilderAPI_MakeVertex(point).Vertex()
    gap = gp_Dir(gp_Vec(point, across))
    names = []
    for face in near:
        dist = BRepExtrema_DistShapeShape(vertex, face)
        index = all_of_it.index(face)
        if index is None or not dist.IsDone() or dist.Value() > 1e-6:
            continue
        name = item.called[index]
        if name is not None:
            out = _outward(face, point)
            names.append((-round(out[1].Dot(gap), 3) if out else 0.0, name))
    return [name for _, name in sorted(names)[:1]]


def _held(item: Item, at: TopLoc_Location, others: list[TopoDS_Face],
          there: TopLoc_Location, gap: float, levels: int = LEVELS) -> bool:
    """Whether the standard part `item`, which stands at `at`, sits in a hole
    or a slot of the item with the faces `others`, which stands at `there`:
    at some of the `levels` along its axis they lie all round it, or about as
    near as `gap` on two sides that face each other."""
    if not item.round:
        return False
    role, face = item.round[0]
    surface = BRepAdaptor_Surface(TopoDS.Face(face.Moved(at)))
    cylinder = surface.Cylinder()
    axis, radius = cylinder.Axis(), cylinder.Radius()
    if role == "bore":
        # A nut, whose sides are flat: as wide as its corners.
        line = gp_Lin(axis)
        radius = max(line.Distance(BRep_Tool.Pnt_s(TopoDS.Vertex(corner.Moved(at))))
                     for corner in subshapes(item.shape, TopAbs_VERTEX))
    # Twice the gap for a part that stands off the middle of its hole.
    beside, round_about = radius + 2 * gap + TOUCH_MM, HOLE_REACH * radius + gap
    box = Bnd_Box()
    BRepBndLib.Add_s(item.shape.Moved(at), box, True)
    box.Enlarge(round_about)
    walls = []
    for wall in others:
        its = Bnd_Box()
        moved = wall.Moved(there)
        BRepBndLib.Add_s(moved, its, True)
        if not box.IsOut(its):
            walls.append(moved)
    if not walls:
        return False
    rays = IntCurvesFace_ShapeIntersector()
    rays.Load(_group(walls), 1e-7)
    x = gp_Vec(cylinder.Position().XDirection())
    y = gp_Vec(axis.Direction()).Crossed(x)
    ways = [gp_Dir(x.Multiplied(math.cos(turn)).Added(y.Multiplied(math.sin(turn))))
            for turn in (math.tau * i / AROUND for i in range(AROUND))]
    low, high = surface.FirstVParameter(), surface.LastVParameter()
    for level in range(levels):
        along = low + (high - low) * (level + 0.5) / levels
        middle = axis.Location().Translated(gp_Vec(axis.Direction()).Multiplied(along))
        hits = []
        for way in ways:
            rays.Perform(gp_Lin(middle, way), 0.0, round_about)
            hits.append(min((rays.WParameter(n) for n in range(1, rays.NbPnt() + 1)),
                            default=math.inf))
        if max(hits) <= round_about or any(
                max(hits[i], hits[i + AROUND // 2]) <= beside for i in range(AROUND // 2)):
            return True
    return False
