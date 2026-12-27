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
from OCP.BRepBuilderAPI import BRepBuilderAPI_Copy, BRepBuilderAPI_MakeVertex
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape, BRepExtrema_ShapeProximity
from OCP.BRepGProp import BRepGProp, BRepGProp_Face
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
from OCP.gp import gp_Ax2, gp_Ax3, gp_Dir, gp_Lin, gp_Pnt, gp_Trsf, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.Standard import Standard_Failure
from OCP.TopAbs import TopAbs_IN, TopAbs_SOLID, TopAbs_VERTEX
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Face, TopoDS_Shape

from acw_geometry.component import pieces
from acw_geometry.errors import RebuildError
from acw_geometry.kept import keys
from acw_geometry.mesh import tessellate, write
from acw_geometry.mounting import SLACK_MM
from acw_geometry.naming import FaceIndex, ShapeSet, faces_of, listed, subshapes
from acw_geometry.query import QueryError, _is_pose, _location
from acw_geometry.rebuild import Body, Replay, _shapes, replay

# Two items this near each other touch (mm). The app shows lengths to a
# hundredth, and a printer sets nothing finer (NF-21).
TOUCH_MM = 0.01

# A gap that lacks no more than this (mm) has the clearance asked for: the core
# settles where a part stands to a millionth, and the kernel's numbers carry
# noise far below that. Verify allows a size as much.
ROUNDING_MM = 1e-6

# How far a mesh that only sorts out may stray from the surface: this share
# of the item's size, within these limits (mm), and by this angle (rad). The
# search takes in twice as much, since the kernel does not hold a free-form
# face to it exactly.
SORT_SHARE = 0.001
SORT_MM = (0.02, 0.1)
SORT_RAD = 0.35
SORT_ROOM = 2.0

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

# How many prepared parts are kept, the one used longest ago going first: a
# part that moves is compared again with the ones round it.
PREPARED = 64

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

    @property
    def bought(self) -> bool:
        return self.name is not None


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
    fits = part.get("fits_mm", {})
    after = keys(part["features"])
    key = f"{after[-1] if after else ''} {json.dumps(fits, sort_keys=True)}"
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
    for feature, held in sorted(state.standard.items()):
        items += _bought(state, feature, held, fits)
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
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    across = 0.0 if box.IsVoid() else box.CornerMin().Distance(box.CornerMax())
    strays = min(max(SORT_SHARE * across, SORT_MM[0]), SORT_MM[1])
    BRepMesh_IncrementalMesh(shape, strays, False, SORT_RAD, False)
    faces = faces_of(shape)
    meshed = all(BRep_Tool.Triangulation_s(face, TopLoc_Location()) is not None for face in faces)
    return Item(name, body, shape, faces, [called.best(face) for face in faces], box,
                strays * SORT_ROOM if meshed else None)


def _bought(state: Replay, feature: str, held: Body, fits: dict[str, dict[str, float]]) -> list[Item]:
    """The standard parts, or the component, that `feature` placed: one item
    for each solid."""
    called = _Called(held)
    items = []
    for solid in subshapes(held.shape, TopAbs_SOLID):
        if feature in state.components:
            item = _item(feature, None, solid, called)
            item.drawn_in = _drawn_in(state, feature)
            items.append(item)
            continue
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
    placed = state.components[feature]

    def drawn() -> list[TopoDS_Shape]:
        stands = gp_Trsf()
        stands.SetDisplacement(gp_Ax3(), placed.axes)
        at = TopLoc_Location(stands)
        return [piece.Moved(at) for piece in pieces(placed.solid, SLACK_MM).values()]

    return drawn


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
        except (Standard_Failure, QueryError, ValueError) as err:
            failed.append({**ends, "message": str(err) or type(err).__name__})
            continue
        if what is not None:
            found.append({**ends, **what})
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


def _built(op: BRepAlgoAPI_BooleanOperation, one: TopoDS_Shape,
           other: TopoDS_Shape) -> BRepAlgoAPI_BooleanOperation:
    """`op` on the two shapes, which it leaves as they are: a shape is
    compared with many others, and no comparison may tell on the next
    (NF-09)."""
    op.SetArguments(_shapes([one]))
    op.SetTools(_shapes([other]))
    op.SetNonDestructive(True)
    op.Build()
    if not op.IsDone():
        raise QueryError("KERNEL_FAILED", "the kernel could not work out what the two share")
    return op


def _solid(shape: TopoDS_Shape) -> GProp_GProps:
    """The volume of `shape` and its middle."""
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return props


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
    common = _built(BRepAlgoAPI_Common(), one.shape, moved)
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
    # The first of the largest, by the order the kernel gives them in.
    parts = [(piece, _solid(piece)) for piece in subshapes(shape, TopAbs_SOLID)]
    largest, middle = max(parts, key=lambda one: one[1].Mass(), default=(shape, middle))
    closest = Bnd_OBB()
    BRepBndLib.AddOBB_s(largest, closest, False, True, False)
    size = sorted((2 * closest.XHSize(), 2 * closest.YHSize(), 2 * closest.ZHSize()), reverse=True)
    at_mm = middle.CentreOfMass()
    what: dict[str, Any] = {
        "kind": "overlap", "volume_mm3": volume,
        "at_mm": [at_mm.X(), at_mm.Y(), at_mm.Z()],
        "size_mm": size,
        "deep_mm": min(_deep(largest) or size[2], size[2]),
        "a_faces": _sharing(common, one, one.faces),
        "b_faces": _sharing(common, other, [TopoDS.Face(f.Moved(at)) for f in other.faces]),
    }
    if one.bought != other.bought:
        item, stands = (one, TopLoc_Location()) if one.bought else (other, at)
        what["past_fit_mm3"] = _past_fit(shape, volume, item, stands)
    if folder is not None:
        # A copy, since the mesher drops the triangles of the faces it is
        # given, and the common solid may hold some of an item's own.
        what["mesh"] = write(tessellate(BRepBuilderAPI_Copy(shape, True, False).Shape()), folder)
    return what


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


def _sharing(common: BRepAlgoAPI_BooleanOperation, item: Item,
             faces: list[TopoDS_Face]) -> list[str]:
    """The names of the faces of `item` that border what the two share, those
    with the most of it first. `faces` are the item's where it stands."""
    present = FaceIndex(common.Shape())
    areas: dict[str, float] = {}
    for index, face in enumerate(faces):
        if common.IsDeleted(face):
            continue
        images = listed(common.Modified(face)) or [face]
        border = [image for shape in images if (image := present.find(shape)) is not None]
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
