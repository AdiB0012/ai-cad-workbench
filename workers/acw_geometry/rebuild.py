"""`rebuild_part`: replay a part's resolved features (Worker API).

The core sends every feature with its numbers already resolved: lengths in
millimetres under `<name>_mm`, angles in degrees under `<name>_deg` (AD-04,
NF-21). The worker keeps no model between calls (AD-15); it builds the part
in the order of its features, names each feature's faces when it makes them,
and carries every name through each later operation by the kernel's history
(AD-06).

It starts at the first feature whose input changed: what the ones before it
left behind is kept (`acw_geometry.kept`; ACW-115, NF-02).

The result holds, for each body, its measurements and the names of its faces
with how many faces each resolves to, and for each feature the names it
made. A failure stops the rebuild at the feature that failed, with one of
the fixed error codes.
"""

from __future__ import annotations

import json
import math
import time
from collections.abc import Callable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Builder
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import (
    BRepAlgoAPI_BooleanOperation,
    BRepAlgoAPI_Common,
    BRepAlgoAPI_Cut,
    BRepAlgoAPI_Fuse,
)
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakePolygon,
    BRepBuilderAPI_MakeVertex,
    BRepBuilderAPI_MakeWire,
    BRepBuilderAPI_Transform,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
from OCP.BRepGProp import BRepGProp
from OCP.BRepOffset import BRepOffset_Skin
from OCP.BRepOffsetAPI import (
    BRepOffsetAPI_MakePipe,
    BRepOffsetAPI_MakeThickSolid,
)
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCylinder,
    BRepPrimAPI_MakePrism,
    BRepPrimAPI_MakeRevol,
)
from OCP.BRepTools import BRepTools
from OCP.GC import GC_MakeArcOfCircle
from OCP.collections import List_TopoDS_Shape
from OCP.GeomAbs import (
    GeomAbs_Arc,
    GeomAbs_BezierSurface,
    GeomAbs_Circle,
    GeomAbs_BSplineSurface,
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Intersection,
    GeomAbs_JoinType,
    GeomAbs_Line,
    GeomAbs_OffsetSurface,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_SurfaceOfExtrusion,
    GeomAbs_SurfaceOfRevolution,
    GeomAbs_Torus,
)
from OCP.gp import gp_Ax1, gp_Ax2, gp_Ax3, gp_Circ, gp_Dir, gp_Pln, gp_Pnt, gp_Trsf, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
from OCP.Standard import Standard_Failure
from OCP.TopAbs import (
    TopAbs_EDGE,
    TopAbs_FACE,
    TopAbs_IN,
    TopAbs_ON,
    TopAbs_SOLID,
    TopAbs_WIRE,
)
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import (
    TopoDS,
    TopoDS_Compound,
    TopoDS_Edge,
    TopoDS_Face,
    TopoDS_Shape,
    TopoDS_Wire,
)

from acw_geometry.bounds import box_of
from acw_geometry.errors import RebuildError
from acw_geometry.cache import mesh_folder
from acw_geometry.component import generate as build_component
from acw_geometry.facets import free_form, open_faces
from acw_geometry.flat import plane_of
from acw_geometry.freeform import (
    SHARE,
    area_of,
    intricate,
    rough_volume_of,
    volume_of,
    with_spline_sides,
)
from acw_geometry.guided import Guide, GuideError, line_along
from acw_geometry.hollow import NoTube, NoWall, hollow
from acw_geometry.imported import ORIGINS, UP, Import, Stands, Unreadable
from acw_geometry.kept import KEPT, keys
from acw_geometry.loft import (
    DoublesBack,
    Guides,
    LoftError,
    RunsThroughItself,
    SamePlace,
    smooth_loft,
    straight_loft,
)
from acw_geometry.match import cut_through, side_by_side
from acw_geometry.mesh import Mesh, tessellate, write
from acw_geometry.naming import (
    BuilderHistory,
    Expect,
    FaceIndex,
    History,
    Names,
    ShapeSet,
    SurfaceSet,
    ToolsHistory,
    bound,
    edges_of,
    faces_of,
    listed,
    subshapes,
    unique,
)
from acw_geometry.packing import pack, packed_class, unpack
from acw_geometry.placing import frames
from acw_geometry.reach import LONG_MM, reach_of
from acw_geometry.sketch import (
    SQUARE_RAD,
    Frame,
    Profile,
    Sketch,
    base_frame,
    build_sketch,
    direction,
    face_frame,
    given_frame,
    outward_normal,
    path_wire,
    profile,
    seat_behind,
    seat_frame,
    seated,
    seated_at,
)
from acw_geometry.standard import generate
from acw_geometry.touch import Point, Touches, place, reference
from acw_geometry.wall import crosses, normal_at
from acw_geometry.wall import fault as wall_fault

# Feature types this worker build replays (F-101).
SUPPORTED = ("sketch", "extrude", "revolve", "loft", "sweep", "fillet", "chamfer", "shell",
             "boolean", "pattern", "mirror", "hole", "standard_part", "component", "import", "pin",
             "alignment_pin", "dovetail", "snap_fit", "split_joint", "text", "gear", "mirror_image",
             "cut_piece")


packed_class(Names)


@packed_class
@dataclass(frozen=True)
class Blend:
    """A fillet or a chamfer as it was made: the body it left, and the faces
    along the edges of each of its references."""

    feature: str
    kind: str
    after: TopoDS_Shape
    made: dict[str, list[TopoDS_Face]]
    # The faces of `after` that the blend made: those of `made`, and the
    # corners between them.
    own: list[TopoDS_Face]
    # These, and the faces the blend trimmed.
    changed: list[TopoDS_Face]

    @classmethod
    def of(cls, feature: str, kind: str, before: TopoDS_Shape, after: TopoDS_Shape,
           made: dict[str, list[TopoDS_Face]]) -> Blend:
        """The blend that made `after` from `before`. A face it only trimmed
        still lies on its old surface."""
        old = faces_of(before)
        kept, surfaces = ShapeSet(old), SurfaceSet(old)
        changed = [face for face in faces_of(after) if kept.find(face) is None]
        own = [face for face in changed if not surfaces.holds(face)]
        return cls(feature, kind, after, made, own, changed)


@packed_class
@dataclass
class Body:
    """One body of the part: its shape and the names of its faces.

    A feature that changes anything of a body gives it a new shape. A body
    still at its old one needs no new check, and is not packed again (NF-02).
    """

    shape: TopoDS_Shape
    names: Names
    # The shape that passed `_check` last.
    checked: TopoDS_Shape | None = None
    # The fillets and chamfers on this body and on those joined to it, for
    # `_refuse_open_blends`. They are packed with the body, whose faces lie
    # on their surfaces.
    blends: list[Blend] = field(default_factory=list)
    # How deep the sides of a text's letters are, or how high they stand, in
    # mm, by the name of those sides (ACW-99). The checks do not take a
    # letter's stroke for a wall, or its short side for an overhang.
    letter_sides: dict[str, float] = field(default_factory=dict)
    # The names of the sides of its gears' teeth (F-410). A tooth is no wall:
    # the core checks the size of the teeth by the numbers it drew them with.
    teeth: list[str] = field(default_factory=list)

    def check(self, feature: str) -> None:
        """Check the body's shape, unless it passed already."""
        if self.checked is not self.shape:
            _check(self.shape, feature)
            self.checked = self.shape


@packed_class
@dataclass(frozen=True)
class Anchor:
    """A point that must lie inside a face: a hole's centre, with the
    outward normal of the face it is drilled into (Appendix B, 5.4)."""

    label: str
    point: gp_Pnt
    normal: gp_Dir
    # A blind hole's floor, which must be left in the body.
    floor: str | None = None
    # A pocket whose floor must be left in the body: the name of its faces.
    pocket: str | None = None
    # The kind of hole, which says why one that runs out is refused.
    kind: str = "plain"
    # A second cut at a point an earlier cut of the same feature placed, such
    # as a captive nut's pocket around its screw hole. That cut's copy
    # already landed, and took the face away under the point.
    follows: bool = False
    # A hole's radius: a hole may start over a round hole of the face that
    # is no wider, centred on its point (see `_around`).
    radius: float | None = None
    # How deep a bearing's seat is and how high the steps of its shoulder are,
    # in mm: that much must be left of the shoulder (F-505).
    steps_mm: tuple[float, float] | None = None

    def moved(self, trsf: gp_Trsf, prefix: str) -> Anchor:
        """The anchor of a copy, whose names start with `prefix`."""
        return Anchor(_under(prefix, self.label), self.point.Transformed(trsf),
                      self.normal.Transformed(trsf),
                      None if self.floor is None else _under(prefix, self.floor),
                      None if self.pocket is None else _under(prefix, self.pocket), self.kind,
                      self.follows, self.radius, self.steps_mm)


def _under(prefix: str, name: str) -> str:
    """The name a copy's face has: `name` after the copy's `prefix`. What a
    mirror image turns keeps its names, so it has none."""
    return f"{prefix}/{name}" if prefix else name


@packed_class
@dataclass(frozen=True)
class Letters:
    """The letters of a text where they stand on a face or are cut into it
    (ACW-99)."""

    # The id of the text.
    text: str
    # Each letter with its pieces, flat faces in the plane of the text's face.
    drawn: list[tuple[str, list[TopoDS_Face]]]
    # The outward normal of the face, and the way the text runs.
    normal: gp_Dir
    along: gp_Dir
    # The name of the letters' sides, and how deep or how high they are, in mm.
    sides: str
    depth_mm: float
    # The name of an engraved text's floor; None for a raised text.
    floor: str | None

    def moved(self, trsf: gp_Trsf, prefix: str) -> Letters:
        """The letters of a copy, whose names start with `prefix`."""
        def move(face: TopoDS_Face) -> TopoDS_Face:
            return TopoDS.Face(BRepBuilderAPI_Transform(face, trsf, True).Shape())

        return Letters(self.text,
                       [(char, [move(piece) for piece in pieces]) for char, pieces in self.drawn],
                       self.normal.Transformed(trsf), self.along.Transformed(trsf),
                       _under(prefix, self.sides), self.depth_mm,
                       None if self.floor is None else _under(prefix, self.floor))


@packed_class
@dataclass
class Copyable:
    """What a feature added to or cut from its body, or the standard parts
    it placed (operation `reference`), as the feature made it, with the
    names it gave. A pattern or a mirror moves a copy of it."""

    feature: str
    shape: TopoDS_Shape
    names: dict[str, list[TopoDS_Face]]
    operation: str
    anchors: list[Anchor]
    # A text's letters where they meet the face, which a copy of them must
    # lie on as well, and the name of their floors when they are cut in.
    letters: Letters | None = None
    # The names of faces the feature made in several pieces (`Names.pieces`).
    pieces: dict[str, int] = field(default_factory=dict)

    def moved(self, trsf: gp_Trsf) -> Copyable:
        """The same, moved with the whole part: every name stays."""
        mover = BRepBuilderAPI_Transform(self.shape, trsf, True)
        names = {name: [TopoDS.Face(mover.ModifiedShape(face)) for face in faces]
                 for name, faces in self.names.items()}
        return Copyable(self.feature, mover.Shape(), names, self.operation,
                        [anchor.moved(trsf, "") for anchor in self.anchors],
                        None if self.letters is None else self.letters.moved(trsf, ""),
                        self.pieces)


# A hole feature's points, with their ids, and the outward normal of the face
# they were drilled into.
Drilled = tuple[list[tuple[str, gp_Pnt]], gp_Dir]


@packed_class
@dataclass(frozen=True)
class Placed:
    """Where a component stands (F-407): the middle of its mounting face, the
    way that face looks out and the component's first axis. `solid` is its
    shape in numbers, as the core gave it."""

    origin: gp_Pnt
    outward: gp_Dir
    along: gp_Dir
    solid: dict[str, Any]

    @property
    def axes(self) -> gp_Ax3:
        """The component's own frame."""
        return gp_Ax3(self.origin, self.outward, self.along)


@dataclass
class Replay:
    """What the features built so far.

    After each feature but a sketch, `settle` packs what the feature changed
    and goes on from the unpacked value. So the next feature always finds
    what it would find in a rebuild that starts there, and nothing an earlier
    one did to a shape in passing, such as widening a tolerance, tells the
    two apart (NF-09).
    """

    bodies: dict[str, Body] = field(default_factory=dict)
    # The standard parts and the component each feature placed, a pattern's
    # copies under the pattern. They are references: no feature changes them,
    # and nothing that measures, checks or exports the part's bodies meets
    # them (F-401, F-407).
    standard: dict[str, Body] = field(default_factory=dict)
    # Where each component stands, for the holes at its points.
    components: dict[str, Placed] = field(default_factory=dict)
    # Where each imported file stands (F-700). It is a reference too, and is
    # read only when something asks for its faces (`acw_geometry.imported`).
    imported: dict[str, Stands] = field(default_factory=dict)
    # Where each hole feature drilled, for the parts that stand in its holes.
    holes: dict[str, Drilled] = field(default_factory=dict)
    # Each sketch's frame and its feature. `sketch` draws it.
    sketches: dict[str, tuple[Frame, dict[str, Any]]] = field(default_factory=dict)
    # What the running feature added or cut, in order, for patterns and
    # mirrors, and what the ones before it did, packed.
    copies: list[Copyable] = field(default_factory=list)
    copied: dict[str, bytes] = field(default_factory=dict)
    # The planes the whole part was mirrored in after a feature of `copied`,
    # in order: `left_by` turns what it left only when something asks.
    imaged: dict[str, list[str]] = field(default_factory=dict)
    # What each face reference resolved to, under (feature, name), in the
    # order the rebuild met them: the reference check's report (F-106).
    references: dict[tuple[str, str], dict[str, Any]] = field(default_factory=dict)
    # How far each smooth loft swings out, and between which profiles.
    swings: dict[str, dict[str, Any]] = field(default_factory=dict)
    # How far each loft with guides lies from every one of them at most.
    followed: dict[str, list[dict[str, Any]]] = field(default_factory=dict)
    # Each feature's entry in the result, in order.
    features: list[dict[str, Any]] = field(default_factory=list)
    # The bodies, standard parts, holes and components as they were packed
    # last, by `<group>/<name>`, and the shape each solid had then.
    packed: dict[str, tuple[TopoDS_Shape | None, bytes]] = field(default_factory=dict)

    def body(self, name: str, feature: str) -> Body:
        found = self.bodies.get(name)
        if found is None:
            raise RebuildError("INVALID_INPUT", feature, f"body {name!r} does not exist yet")
        return found

    def solids(self) -> list[Body]:
        """The part's bodies, then its standard parts, each in the order of
        their names."""
        return [*(body for _, body in sorted(self.bodies.items())),
                *(body for _, body in sorted(self.standard.items()))]

    def imports(self) -> list[Import]:
        """The imported files, in the order of their features. This reads
        those that were not read yet."""
        return [stands.body() for _, stands in sorted(self.imported.items())]

    def import_of(self, name: str) -> Import | None:
        """The imported file whose face is named `name`."""
        feature, dot, _ = name.partition(".")
        if not dot or feature not in self.imported:
            return None
        found = self.imported[feature].body()
        return found if name in found.names.faces else None

    def faces(self, name: str, expect: Expect, feature: str) -> list[TopoDS_Face]:
        """The faces named `name` in whichever body or standard part
        carries it.

        A feature works on one body, so a name lives in one body at a time.
        """
        for body in self.solids():
            if name in body.names.faces:
                return self.named(body, name, expect, feature)
        for body in self.bodies.values():
            if name in body.names.lost:
                return self.named(body, name, expect, feature)
        held = self._held(name, feature)
        if held is not None:
            return self.named(held, name, expect, feature)
        raise RebuildError("REF_NOT_FOUND", feature, "no feature made a face with this name",
                           reference=name)

    def _held(self, name: str, feature: str) -> Import | None:
        """`import_of` for a feature that uses the face."""
        try:
            return self.import_of(name)
        except Unreadable as err:
            raise RebuildError("INVALID_INPUT", feature, str(err), reference=name) from err

    def named(self, body: Body | Import, name: str, expect: Expect,
              feature: str) -> list[TopoDS_Face]:
        """The faces named `name` in `body`, noted in the reference report."""
        faces = body.names.resolve(name, expect, feature)
        self.references.setdefault(
            (feature, name), {"feature": feature, "reference": name,
                              **_resolved(faces, body.names.pieces.get(name, 1))})
        return faces

    def sketch(self, sid: str, feature: str) -> tuple[Sketch, dict[str, Any]]:
        """The sketch `sid`, drawn anew for each feature that uses it, and
        its feature."""
        found = self.sketches.get(sid)
        if found is None:
            raise RebuildError("INVALID_INPUT", feature, f"no earlier sketch {sid!r}")
        frame, drawn = found
        return build_sketch(drawn, frame), drawn

    def left_by(self, feature: str) -> list[Copyable]:
        """What the earlier `feature` added, cut or placed, where it is now."""
        items: list[Copyable] = unpack(self.copied[feature])
        for plane in self.imaged.get(feature, []):
            items = [item.moved(mirror_in(plane)) for item in items]
        return items

    def blends(self) -> list[Blend]:
        """The fillets and chamfers, in the order of their features."""
        place = {made["id"]: i for i, made in enumerate(self.features)}
        return sorted((blend for body in self.bodies.values() for blend in body.blends),
                      key=lambda blend: place[blend.feature])

    def settle(self, fid: str) -> None:
        """Pack what feature `fid` changed, and go on from the unpacked
        value."""
        if self.copies:
            self.copied[fid] = pack(self.copies)
            self.copies = []
        packed = {}
        for group, solids in (("bodies", self.bodies), ("standard", self.standard)):
            for name, body in solids.items():
                shape, data = self.packed.get(f"{group}/{name}", (None, b""))
                if shape is not body.shape:
                    data = pack(body)
                    body = solids[name] = unpack(data)
                packed[f"{group}/{name}"] = (body.shape, data)
        places: tuple[tuple[str, dict[str, Any]], ...] = (
            ("holes", self.holes), ("components", self.components))
        for group, placed in places:
            for name, place in placed.items():
                _, data = self.packed.get(f"{group}/{name}", (None, b""))
                if not data:
                    data = pack(place)
                    placed[name] = unpack(data)
                packed[f"{group}/{name}"] = (None, data)
        self.packed = packed

    def kept(self) -> dict[str, bytes]:
        """All of it as bytes, once it is settled: `resumed` takes them."""
        plain = {
            "sketches": {sid: [frame.origin, frame.x, frame.y, frame.normal]
                         for sid, (frame, _) in self.sketches.items()},
            "references": list(self.references.values()),
            "swings": self.swings,
            "followed": self.followed,
            "imaged": self.imaged,
            "imported": {fid: stands.plain() for fid, stands in self.imported.items()},
            "features": self.features,
        }
        return {"plain": json.dumps(plain, separators=(",", ":")).encode(),
                **{name: data for name, (_, data) in self.packed.items()},
                **{f"copied/{fid}": data for fid, data in self.copied.items()}}

    @classmethod
    def resumed(cls, kept: Mapping[str, bytes], features: Sequence[dict[str, Any]]) -> Replay:
        """What `kept` had packed after the last of `features`."""
        state = cls()
        groups: dict[str, dict[str, Any]] = {
            "bodies": state.bodies, "standard": state.standard, "holes": state.holes,
            "components": state.components}
        for name, data in kept.items():
            group, _, inner = name.partition("/")
            if group == "copied":
                state.copied[inner] = data
            elif group in groups:
                value = groups[group][inner] = unpack(data)
                state.packed[name] = (value.shape if isinstance(value, Body) else None, data)
        plain = json.loads(kept["plain"])
        drawn = {f["id"]: f for f in features if f["type"] == "sketch"}
        for sid, axes in plain["sketches"].items():
            state.sketches[sid] = (Frame(*map(tuple, axes)), drawn[sid])
        for entry in plain["references"]:
            state.references[entry["feature"], entry["reference"]] = entry
        state.swings = plain["swings"]
        state.followed = plain["followed"]
        state.imaged = plain["imaged"]
        state.imported = {fid: Stands.of(stands) for fid, stands in plain["imported"].items()}
        state.features = plain["features"]
        return state


def _compound(shapes: list[TopoDS_Shape]) -> TopoDS_Shape:
    if len(shapes) == 1:
        return shapes[0]
    builder = BRep_Builder()
    compound = TopoDS_Compound()
    builder.MakeCompound(compound)
    for shape in shapes:
        builder.Add(compound, shape)
    return compound


def _shapes(shapes: list[TopoDS_Shape]) -> List_TopoDS_Shape:
    out = List_TopoDS_Shape()
    for shape in shapes:
        out.Append(shape)
    return out


# A solid smaller than this has no volume: a flat sweep or loft (mm^3).
MIN_VOLUME_MM3 = 1e-6

# How far a profile may reach past a revolve axis: the kernel's confusion
# tolerance (mm).
ON_AXIS_MM = 1e-7


def _volume(shape: TopoDS_Shape) -> float:
    return float(volume_of(shape).Mass())


# Surface kinds as the reference report names them.
SURFACE_KINDS = {
    GeomAbs_Plane: "plane",
    GeomAbs_Cylinder: "cylinder",
    GeomAbs_Cone: "cone",
    GeomAbs_Sphere: "sphere",
    GeomAbs_Torus: "torus",
    GeomAbs_BezierSurface: "bezier",
    GeomAbs_BSplineSurface: "bspline",
    GeomAbs_SurfaceOfRevolution: "revolution",
    GeomAbs_SurfaceOfExtrusion: "extrusion",
    GeomAbs_OffsetSurface: "offset",
}

# The angle, in radians, below which two outward normals face one way. The
# core uses the same number to say that a face turned (Appendix B, 5.4;
# `TURNED_RAD` in acw-tools).
SAME_FACING_RAD = 1e-6


def _angle(a: Sequence[float], b: Sequence[float]) -> float:
    """The angle between two unit vectors. `atan2` keeps small angles exact
    where `acos` of a dot product near 1 loses them."""
    cross = (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
    return math.atan2(math.sqrt(sum(c * c for c in cross)),
                      sum(x * y for x, y in zip(a, b, strict=True)))


def _resolved(faces: list[TopoDS_Face], pieces: int = 1) -> dict[str, Any]:
    """What a reference resolved to: how many faces, their kind and, when
    they are planar and all face one way, that way. A face its feature made in
    `pieces` is one until a later feature splits it further, as for `resolve`.

    Pieces face one way when every two of their outward normals lie within
    `SAME_FACING_RAD` of each other. The way reported is the first of the
    normals in sorted order, so the order of the faces does not decide it.

    The core compares this with the part's last good rebuild and warns when
    it changed (Appendix B, 5.4). A face that only moves or grows, as an
    edit of a dimension makes it, keeps its kind and its facing.
    """
    planes = [plane_of(face) for face in faces]
    kinds = {"plane" if plane is not None
             else SURFACE_KINDS.get(BRepAdaptor_Surface(face).GetType(), "other")
             for face, plane in zip(faces, planes, strict=True)}
    kind = kinds.pop() if len(kinds) == 1 else "mixed"
    report: dict[str, Any] = {"faces": 1 if len(faces) <= pieces else len(faces), "kind": kind}
    if kind == "plane":
        normals = sorted(tuple(outward_normal(face, plane))
                         for face, plane in zip(faces, planes, strict=True) if plane is not None)
        if all(_angle(a, b) < SAME_FACING_RAD
               for i, a in enumerate(normals) for b in normals[i + 1:]):
            report["facing"] = [c + 0.0 for c in normals[0]]
    return report


def _check(shape: TopoDS_Shape, feature: str) -> None:
    if not BRepCheck_Analyzer(shape).IsValid():
        raise RebuildError("KERNEL_FAILED", feature, "the kernel made a shape that is not valid")
    if not subshapes(shape, TopAbs_SOLID):
        raise RebuildError("KERNEL_FAILED", feature, "the result has no solid left")
    # The kernel can call a flat solid valid.
    if rough_volume_of(shape) is None and _volume(shape) <= MIN_VOLUME_MM3:
        raise RebuildError("KERNEL_FAILED", feature, "the result has no volume")


def combine(replay: Replay, feature: str, body_name: str, operation: str,
            tool: TopoDS_Shape, tool_names: Names, *, anchors: Sequence[Anchor] = (),
            copyable: bool = True) -> None:
    """Make a body from a tool, or add, cut or intersect the tool into it.

    The body's names and the tool's names both follow the boolean's history,
    and then the merge of faces that lie in one surface, as build123d's
    `clean()` does. A merged face answers to every name of its pieces
    (Appendix B, 5.1, rule 3).

    A tool that adds or cuts is kept, with its names as made, so that a
    pattern or a mirror can copy it. A `new` body counts as added.
    """
    if copyable and operation in ("new", "add", "cut"):
        replay.copies.append(Copyable(
            feature, tool, {name: list(faces) for name, faces in tool_names.faces.items()},
            "cut" if operation == "cut" else "add", list(anchors),
            pieces=dict(tool_names.pieces)))
    if operation == "new":
        if body_name in replay.bodies:
            raise RebuildError("INVALID_INPUT", feature, f"body {body_name!r} exists already")
        tool_names.bind(tool)
        replay.bodies[body_name] = Body(tool, tool_names)
        return
    _boolean(replay.body(body_name, feature), feature, operation, [tool], tool_names)


def _boolean(body: Body, feature: str, operation: str, tools: Sequence[TopoDS_Shape],
             tool_names: Names) -> BRepAlgoAPI_BooleanOperation:
    """Add, cut or intersect the tools into the body in one operation of the
    kernel. The answer says what became of each face, before faces that lie
    in one surface were merged."""
    makers: dict[str, Callable[[], BRepAlgoAPI_BooleanOperation]] = {
        "add": BRepAlgoAPI_Fuse, "cut": BRepAlgoAPI_Cut, "intersect": BRepAlgoAPI_Common,
    }
    if operation not in makers:
        raise RebuildError("INVALID_INPUT", feature, f"unknown operation {operation!r}")
    builder = makers[operation]()
    builder.SetArguments(_shapes([body.shape]))
    # The solids of a tool may overlap, as two holes of one feature do whose
    # roofs meet. The kernel takes each argument to be sound in itself: in one
    # compound it would drop one of the two without a word.
    apart: list[TopoDS_Shape] = []
    for tool in tools:
        solids = subshapes(tool, TopAbs_SOLID)
        apart += solids if len(solids) > 1 else [tool]
    builder.SetTools(_shapes(apart))
    builder.Build()
    if not builder.IsDone():
        raise RebuildError("KERNEL_FAILED", feature, f"the {operation} failed in the kernel")
    result = builder.Shape()
    body.names.carry(BuilderHistory(builder), result, feature)
    tool_names.carry(BuilderHistory(builder), result, feature)
    body.names.absorb(tool_names)
    unify = ShapeUpgrade_UnifySameDomain(result, True, True, True)
    unify.Build()
    merged = unify.Shape()
    body.names.carry(ToolsHistory(unify.History()), merged, feature)
    body.shape = merged
    return builder


# ---- Feature types --------------------------------------------------------


def do_sketch(replay: Replay, f: dict[str, Any]) -> None:
    fid = f["id"]
    on = f["on"]
    frame: Frame
    if "plane" in on:
        if on["plane"] not in ("XY", "XZ", "YZ"):
            raise RebuildError("INVALID_INPUT", fid, f"unknown base plane {on['plane']!r}")
        frame = base_frame(on["plane"], on.get("offset_mm", 0.0))
    elif "frame" in on:
        frame = given_frame(on["frame"])  # A tilted plane.
    else:
        if (any(on["face"] in held.names.faces for held in replay.standard.values())
                or on["face"].partition(".")[0] in replay.imported):
            # Only the plane of a reference's face counts, a standard part's
            # or an imported file's: it lies in no body, so it cannot lie in
            # another body than the sketch's.
            faces = replay.faces(on["face"], _expect(on, fid), fid)
        else:
            body = replay.body(f.get("body", "main"), fid)
            faces = replay.named(body, on["face"], _expect(on, fid), fid)
        frame = planar_frame(faces, fid, on["face"])
    if "seat" in f:
        f = seated(f, frame, on.get("face"))
    build_sketch(f, frame)  # One that cannot be drawn stops here.
    replay.sketches[fid] = (frame, f)


def planar_frame(faces: list[TopoDS_Face], fid: str, reference: str) -> Frame:
    """The frame of the planar face, or faces, a name resolved to.

    `expect: all` accepts every piece of a split face. The pieces must lie
    on one plane, so they give one frame (Appendix B, 4.2).
    """
    frame = face_frame(faces[0], fid, reference)
    for piece in faces[1:]:
        if not frame.same_plane(face_frame(piece, fid, reference)):
            raise RebuildError("INVALID_INPUT", fid,
                               f"the {len(faces)} pieces do not lie on one plane",
                               reference=reference)
    return frame


def _expect(spec: dict[str, Any], fid: str) -> Expect:
    expect = spec.get("expect", "one")
    if expect not in ("one", "all"):
        raise RebuildError("INVALID_INPUT", fid, f"expect is 'one' or 'all', not {expect!r}")
    return expect  # type: ignore[no-any-return]


def do_extrude(replay: Replay, f: dict[str, Any]) -> None:
    fid = f["id"]
    sketch, sketch_feature = replay.sketch(f["profile"], fid)
    senses = {"normal": 1.0, "reverse": -1.0, "symmetric": 1.0}
    kind = f.get("direction", "normal")
    if kind not in senses:
        raise RebuildError("INVALID_INPUT", fid, f"unknown direction {kind!r}")
    sense = senses[kind]
    through = f.get("through", False)
    if through:
        if f["operation"] != "cut":
            raise RebuildError("INVALID_INPUT", fid, "only a cut runs through the body")
        body = replay.body(f.get("body", "main"), fid)
        distance = _past_body(body, sketch.frame, sense)
        if kind == "symmetric":
            distance = 2 * max(distance, _past_body(body, sketch.frame, -sense))
    else:
        distance = f["distance_mm"]
    if distance <= 0:
        raise RebuildError("INVALID_INPUT", fid, "distance must be above zero")
    if kind == "symmetric":
        # Start half the distance behind the sketch plane. The profile is
        # built on the moved plane, so its edges are the ones swept.
        frame = sketch.frame
        n = frame.normal
        moved = Frame(
            (frame.origin[0] - n[0] * distance / 2, frame.origin[1] - n[1] * distance / 2,
             frame.origin[2] - n[2] * distance / 2),
            frame.x, frame.y, frame.normal,
        )
        sketch = build_sketch(sketch_feature, moved)
    prof = profile(sketch, fid)
    names = Names()
    solids = []
    vector = direction(sketch.frame, sense * distance)
    hashes = {eid: hash(edge) for eid, edge in prof.edges.items()}
    for face in prof.faces:
        prism = BRepPrimAPI_MakePrism(face, vector)
        prism.Build()
        if not prism.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, "the extrusion failed in the kernel")
        solids.append(prism.Shape())
        # A cut through the body ends outside it, and a symmetric one starts
        # there too, so those caps make no face of the part.
        if not (through and kind == "symmetric"):
            names.add(f"{fid}.start", [prism.FirstShape()])
        if not through:
            names.add(f"{fid}.end", [prism.LastShape()])
        # Only the face's own curves made a side of this prism. Asking for
        # each of them alone keeps a sketch of many loops from asking every
        # prism about every curve.
        bounds = _edges(face)
        keys = {hash(edge) for edge in bounds}
        for eid, edge in prof.edges.items():
            if hashes[eid] not in keys or not any(edge.IsSame(b) for b in bounds):
                continue
            made = listed(prism.Generated(edge))
            if made:
                names.add(f"{fid}.side[{eid}]", made)
    tool, names = with_spline_sides(_compound(solids), names)
    combine(replay, fid, f.get("body", "main"), f["operation"], tool, names)


def _edges(shape: TopoDS_Shape) -> list[TopoDS_Edge]:
    """The edges of `shape`, as the explorer meets them."""
    out = []
    explorer = TopExp_Explorer(shape, TopAbs_EDGE)
    while explorer.More():
        out.append(TopoDS.Edge(explorer.Current()))
        explorer.Next()
    return out


def _name_sides(names: Names, fid: str, builder: Any, prof: Profile) -> None:
    """One side face per sketch curve, from what the operation generated from it."""
    for eid, edge in prof.edges.items():
        made = listed(builder.Generated(edge))
        if made:
            names.add(f"{fid}.side[{eid}]", made)


def shared_edges(lookup: Callable[[str], list[TopoDS_Face]], pair: list[str], expect: str,
                 fid: str) -> tuple[list[TopoDS_Edge], list[TopoDS_Face], str]:
    """The edges two named faces share, the first name's faces, and the
    reference as errors quote it (Appendix B, 5.1, rule 4).

    `lookup` gives every face that carries a name.
    """
    first, second = pair
    reference = f"edge({first}, {second})"
    if expect not in ("one", "all"):
        raise RebuildError("INVALID_INPUT", fid, f"expect is 'one' or 'all', not {expect!r}",
                           reference=reference)
    faces_a = lookup(first)
    faces_b = lookup(second)
    on_a = [e for f in faces_a for e in edges_of(f)]
    shared = [TopoDS.Edge(e) for e in unique(
        e for f in faces_b for e in edges_of(f) if any(e.IsSame(x) for x in on_a))]
    if not shared:
        raise RebuildError("REF_NOT_FOUND", fid, "the two faces share no edge",
                           reference=reference)
    if expect == "one" and len(shared) > 1:
        raise RebuildError("REF_AMBIGUOUS", fid,
                           f"expected one edge, found {len(shared)}", reference=reference)
    return shared, faces_a, reference


def _edge_axis(replay: Replay, spec: dict[str, Any], fid: str) -> gp_Ax1:
    """The axis along the straight edge two named faces share.

    It points along the first face's outward normal crossed with the
    second's, taken at the edge's middle (Appendix B, 5.2).
    """
    shared, faces_a, reference = shared_edges(
        lambda name: replay.faces(name, "all", fid), spec["edge"], spec.get("expect", "one"), fid)
    faces_b = replay.faces(spec["edge"][1], "all", fid)
    edge = shared[0]
    curve = BRepAdaptor_Curve(edge)
    if curve.GetType() != GeomAbs_Line:
        raise RebuildError("INVALID_INPUT", fid, "an axis needs a straight edge",
                           reference=reference)
    line = curve.Line()
    for other in shared[1:]:
        c = BRepAdaptor_Curve(other)
        if c.GetType() != GeomAbs_Line or not c.Line().Position().IsCoaxial(
                line.Position(), 1e-9, 1e-6):
            raise RebuildError("INVALID_INPUT", fid,
                               "the pieces of the edge do not lie on one line",
                               reference=reference)
    t = (curve.FirstParameter() + curve.LastParameter()) / 2
    middle = curve.Value(t)

    def normal(face_list: list[TopoDS_Face]) -> gp_Vec:
        face = next(f for f in face_list if any(edge.IsSame(e) for e in edges_of(f)))
        return normal_at(edge, face, t)

    sense = normal(faces_a).Crossed(normal(faces_b))
    if sense.Magnitude() < 1e-9:
        raise RebuildError("INVALID_INPUT", fid,
                           "the two faces are tangent at the edge, so it has no sense",
                           reference=reference)
    d = gp_Vec(line.Direction())
    if d.Dot(sense) < 0:
        d.Reverse()
    return gp_Ax1(middle, gp_Dir(d))


def axis(replay: Replay, spec: dict[str, Any], fid: str) -> gp_Ax1:
    """An axis with a sense: a base axis, a sketch line or an edge (Appendix B, 5.2)."""
    if "axis" in spec:
        dirs = {"X": (1.0, 0.0, 0.0), "Y": (0.0, 1.0, 0.0), "Z": (0.0, 0.0, 1.0)}
        if spec["axis"] not in dirs:
            raise RebuildError("INVALID_INPUT", fid, f"unknown axis {spec['axis']!r}")
        found = gp_Ax1(gp_Pnt(0.0, 0.0, 0.0), gp_Dir(*dirs[spec["axis"]]))
    elif "sketch_line" in spec:
        sid, _, eid = spec["sketch_line"].partition(".")
        sketch, sketch_feature = replay.sketch(sid, fid)
        entity = next((e for e in sketch_feature["entities"] if e["id"] == eid), None)
        if entity is None or "line" not in entity:
            raise RebuildError("INVALID_INPUT", fid, f"sketch {sid!r} has no line {eid!r}")
        a = sketch.frame.point(entity["line"]["from_mm"])
        b = sketch.frame.point(entity["line"]["to_mm"])
        found = gp_Ax1(a, gp_Dir(gp_Vec(a, b)))
    elif "edge" in spec:
        found = _edge_axis(replay, spec, fid)
    else:
        raise RebuildError("INVALID_INPUT", fid, "an axis is a base axis, a sketch line or an edge")
    return found.Reversed() if spec.get("reverse") else found


def _one_side(prof: Profile, around: gp_Ax1, normal: tuple[float, float, float],
              sid: str, fid: str) -> None:
    """Refuse a profile that reaches across the revolve axis.

    Each curve is sampled at fixed parameters; a point's side is the sign of
    (point - axis origin) x axis direction, along the sketch normal.
    """
    origin = around.Location()
    d = gp_Vec(around.Direction())
    n = gp_Vec(*normal)
    low, high = 0.0, 0.0
    for face in prof.faces:
        for edge in edges_of(face):
            curve = BRepAdaptor_Curve(edge)
            first, last = curve.FirstParameter(), curve.LastParameter()
            for i in range(33):
                p = curve.Value(first + (last - first) * i / 32)
                side = gp_Vec(origin, p).Crossed(d).Dot(n)
                low, high = min(low, side), max(high, side)
    if low < -ON_AXIS_MM and high > ON_AXIS_MM:
        raise RebuildError("INVALID_INPUT", fid,
                           f"profile {sid!r} lies on both sides of the axis; "
                           "a revolve turns a profile that lies on one side")


def do_revolve(replay: Replay, f: dict[str, Any]) -> None:
    fid = f["id"]
    sketch, _ = replay.sketch(f["profile"], fid)
    angle = f["angle_deg"]
    if not 0 < angle <= 360:
        raise RebuildError("INVALID_INPUT", fid, "angle must be above 0 and at most 360 deg")
    around = axis(replay, f["axis"], fid)
    prof = profile(sketch, fid)
    _one_side(prof, around, sketch.frame.normal, f["profile"], fid)
    names = Names()
    solids = []
    for face in prof.faces:
        builder = BRepPrimAPI_MakeRevol(face, around, math.radians(angle))
        builder.Build()
        if not builder.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, "the revolve failed in the kernel")
        solids.append(builder.Shape())
        if angle < 360:
            names.add(f"{fid}.start", [builder.FirstShape()])
            names.add(f"{fid}.end", [builder.LastShape()])
        # In a full turn, MakeRevol's Generated() misses the faces swept by
        # curves square to the axis; the sweep's own record has every one.
        # A curve on the axis sweeps nothing: a null shape. Only this face's
        # own curves are asked, since the record holds no others.
        present = FaceIndex(builder.Shape())
        sweep = builder.Revol()
        own = edges_of(face)
        for eid, edge in prof.edges.items():
            if not any(edge.IsSame(e) for e in own):
                continue
            made = sweep.Shape(edge)
            if made.IsNull():
                continue
            kept = bound(faces_of(made), present)
            if kept:
                names.add(f"{fid}.side[{eid}]", kept)
    tool, names = with_spline_sides(_compound(solids), names)
    _check(tool, fid)
    combine(replay, fid, f.get("body", "main"), f["operation"], tool, names)


def _runs_through_itself(err: RunsThroughItself, ids: Sequence[str],
                         wires: Sequence[TopoDS_Wire]) -> str:
    """Which profiles of a loft make it run through itself, and what helps."""
    near, far = ids[err.first], ids[err.first + 1]
    beyond, last = ids[err.second], ids[err.second + 1]
    alone = err.first == err.second
    if err.straight:
        helps = "give it straight sides"
        if alone:
            helps += ", or make it as lofts that meet at these two"
        return f"the loft runs through itself between {near!r} and {last!r}; {helps}"
    if (beside := side_by_side(wires)) is not None:
        return (f"loft profiles {ids[beside]!r} and {ids[beside + 1]!r} lie beside each other in "
                "one plane, so the sides between them would enclose nothing; move one of them out "
                "of that plane")
    pair = cut_through(wires[err.first:err.second + 2])
    if pair is not None:
        cut, by = (ids[err.first + k] for k in pair)
        return (f"the loft runs through itself; the plane of {by!r} cuts through {cut!r}, so "
                "move or turn one of them until it does not")
    if alone:
        return (f"loft profiles {near!r} and {far!r} are too unlike: the sides between them "
                "would run through each other; loft the profiles without their notches, and cut "
                "those with a loft of their own")
    return (f"the loft runs through itself: the sides from {near!r} to {far!r} meet those from "
            f"{beyond!r} to {last!r}; move these profiles apart, or make it as separate lofts")


def _guides(replay: Replay, f: dict[str, Any], sketches: Sequence[Sketch]) -> Guides | None:
    """The lines loft `f` follows, or None for one without."""
    fid, asked = f["id"], f.get("guides", [])
    if not asked:
        return None

    def axis_of(way: Sequence[float]) -> int | None:
        """The base axis `way` runs along."""
        return next((i for i in range(3) if abs(way[i]) > 1 - 1e-9), None)

    axis = axis_of(sketches[0].frame.normal)
    if axis is None:
        raise RebuildError("INVALID_INPUT", fid, "the profiles of a loft with guides stand square "
                                                 "to one axis of the part")
    lines = []
    for guide in asked:
        sid, side = guide["line"], guide["side"]
        sketch = replay.sketch(sid, fid)[0]
        across = "XYZ".index(side[1])
        if across == axis:
            raise RebuildError("INVALID_INPUT", fid, f"the loft runs along {side[1]}, so guide "
                                                     f"{sid!r} cannot be its {side} side")
        if axis_of(sketch.frame.normal) != 3 - axis - across:
            raise RebuildError("INVALID_INPUT", fid,
                               f"guide {sid!r} says how far the loft reaches to {side}, so it "
                               f"lies in a plane along {'XYZ'[axis]} and {side[1]}")
        try:
            points = line_along(path_wire(sketch, fid), axis, across)
        except ValueError as err:
            raise RebuildError("INVALID_INPUT", fid,
                               f"guide {sid!r} runs back at {'XYZ'[axis]} {err.args[0]:.2f} mm; a "
                               "guide runs along the loft without turning round") from err
        lines.append(Guide(points, across, 1 if side[0] == "+" else -1,
                           guide.get("mirrored", False)))
    return Guides(axis, lines)


def do_loft(replay: Replay, f: dict[str, Any]) -> None:
    """Loft through the profiles, in their order.

    Two profiles, or `ruled`, give straight sides from each profile to the
    next, made by the kernel. Three or more give one smooth surface, made in
    `acw_geometry.loft`, and so do two with `guides`. Either way the sides take
    the names of the first profile's curves (Appendix B, 4.3).
    """
    fid = f["id"]
    ids = f["profiles"]
    if len(ids) < 2:
        raise RebuildError("INVALID_INPUT", fid, "a loft needs at least two profiles")
    sketches = [replay.sketch(sid, fid)[0] for sid in ids]
    profiles = [profile(sketch, fid) for sketch in sketches]
    wires = []
    for sid, prof in zip(ids, profiles, strict=True):
        if len(prof.faces) != 1 or len(subshapes(prof.faces[0], TopAbs_WIRE)) != 1:
            raise RebuildError("INVALID_INPUT", fid,
                               f"loft profile {sid!r} must be one loop without holes")
        wires.append(BRepTools.OuterWire_s(prof.faces[0]))
    edges = profiles[0].edges
    asked = list(edges.values())
    guides = _guides(replay, f, sketches)
    try:
        if guides is None and (len(ids) == 2 or f.get("ruled", False)):
            made = straight_loft(wires, asked)
        else:
            made = smooth_loft(wires, sketches[0].frame.plane(), sketches[-1].frame.plane(), asked,
                               guides)
    except GuideError as err:
        named = "" if err.line is None else f"guide {f['guides'][err.line]['line']!r}: "
        raise RebuildError("INVALID_INPUT", fid, f"{named}{err}") from err
    except SamePlace as err:
        raise RebuildError("INVALID_INPUT", fid,
                           f"loft profiles {ids[err.gap]!r} and {ids[err.gap + 1]!r} lie in "
                           "one place; each profile lies further along the loft") from err
    except DoublesBack as err:
        raise RebuildError("INVALID_INPUT", fid,
                           f"loft profiles {ids[err.before]!r} and {ids[err.after]!r} lie on "
                           f"the same side of {ids[err.at]!r}, so the loft would run back "
                           "through itself; put the profiles in the order the loft runs "
                           "through them") from err
    except RunsThroughItself as err:
        raise RebuildError("KERNEL_FAILED", fid, _runs_through_itself(err, ids, wires)) from err
    except (LoftError, Standard_Failure) as err:
        raise RebuildError("KERNEL_FAILED", fid, f"the loft failed: {err}") from err
    names = Names()
    names.add(f"{fid}.start", [made.start])
    names.add(f"{fid}.end", [made.end])
    for eid, faces in zip(edges, made.sides, strict=True):
        if faces:
            names.add(f"{fid}.side[{eid}]", faces)
    tool = made.solid
    if (swing := made.swing) is not None:
        replay.swings[fid] = {"mm": swing.mm, "thickness_mm": swing.thickness_mm,
                              "between": [ids[swing.gap], ids[swing.gap + 1]]}
    if made.followed:
        replay.followed[fid] = [{"line": guide["line"], "side": guide["side"], "mm": off.mm,
                                 "at_mm": off.at_mm}
                                for guide, off in zip(f["guides"], made.followed, strict=True)]
    volume = _volume(tool)
    if abs(volume) <= MIN_VOLUME_MM3:
        raise RebuildError("INVALID_INPUT", fid,
                           "the profiles span no volume; place them on different planes")
    # Whatever else is wrong with it, a loft encloses more than nothing and not
    # all of space. The check of the shape passes both, since it looks at each
    # face by itself.
    broken = volume < 0
    if not broken:
        _check(tool, fid)
        space = BRepClass3d_SolidClassifier(tool)
        space.PerformInfinitePoint(PLACE_MM)
        broken = space.State() == TopAbs_IN
    if broken:
        raise RebuildError("KERNEL_FAILED", fid,
                           "the loft encloses no space; move its profiles further apart, or make "
                           "it as separate lofts")
    combine(replay, fid, f.get("body", "main"), f["operation"], tool, names)


def do_sweep(replay: Replay, f: dict[str, Any]) -> None:
    """Sweep a profile along an open path.

    The profile moves along the path from where it lies: it need not touch
    the path's start, and it keeps its distance from the path.
    """
    fid = f["id"]
    if f["path"] == f["profile"]:
        raise RebuildError("INVALID_INPUT", fid, "the path is another sketch than the profile")
    prof = profile(replay.sketch(f["profile"], fid)[0], fid)
    spine = path_wire(replay.sketch(f["path"], fid)[0], fid)
    names = Names()
    solids = []
    for face in prof.faces:
        builder = BRepOffsetAPI_MakePipe(spine, face)
        builder.Build()
        if not builder.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, "the sweep failed in the kernel")
        if _volume(builder.Shape()) <= MIN_VOLUME_MM3:
            raise RebuildError("INVALID_INPUT", fid,
                               f"profile {f['profile']!r} lies along the path, so the sweep has "
                               "no volume; the profile must cross the path")
        solids.append(builder.Shape())
        names.add(f"{fid}.start", [builder.FirstShape()])
        names.add(f"{fid}.end", [builder.LastShape()])
        _name_sides(names, fid, builder, prof)
    tool, names = with_spline_sides(_compound(solids), names)
    _check(tool, fid)
    combine(replay, fid, f.get("body", "main"), f["operation"], tool, names)


def _blend(replay: Replay, f: dict[str, Any], kind: str) -> None:
    """A fillet or a chamfer on named edges of one body.

    The kernel blends each named edge together with the edges tangent to
    it: one contour. Every new face along a reference's contours is named
    after that reference, `f.face[<id>]`, and all of them `f.face`. The
    faces the blend trims keep their names (Appendix B, 4.3 and 5.1).
    """
    fid = f["id"]
    ids = [ref["id"] for ref in f["edges"]]
    repeated = sorted({rid for rid in ids if ids.count(rid) > 1})
    if repeated:
        # Names use the ids, so one id on two entries names two blends.
        raise RebuildError("INVALID_INPUT", fid,
                           f"edge reference id {repeated[0]!r} is used twice; ids are unique")
    body = replay.body(f.get("body", "main"), fid)
    builder: Any
    if kind == "fillet":
        builder = BRepFilletAPI_MakeFillet(body.shape)
    else:
        builder = BRepFilletAPI_MakeChamfer(body.shape)
    owner: dict[int, str] = {}  # contour index -> the reference that started it
    named: list[tuple[TopoDS_Edge, str]] = []
    for ref in f["edges"]:
        rid = ref["id"]
        edges, faces_a, _ = shared_edges(
            lambda name: replay.named(body, name, "all", fid),
            ref["edge"], ref.get("expect", "one"), fid)
        for edge in edges:
            same = next((r for e, r in named if e.IsSame(edge)), None)
            if same is not None and same != rid:
                raise RebuildError("INVALID_INPUT", fid,
                                   f"edge references {same!r} and {rid!r} name the same edge")
            chain = builder.Contour(edge)
            if chain:
                if owner[chain] != rid:
                    raise RebuildError(
                        "INVALID_INPUT", fid,
                        f"edge references {owner[chain]!r} and {rid!r} lie on one tangent "
                        f"chain, which the kernel {kind}s as one; name it once")
                continue
            named.append((edge, rid))
            if kind == "fillet":
                builder.Add(f["radius_mm"], edge)
            elif "distance2_mm" in f:
                # `distance` lies on the edge's first face, `distance2` on
                # its second (Appendix B, 4.3).
                first = next(a for a in faces_a if any(edge.IsSame(e) for e in edges_of(a)))
                builder.Add(f["distance_mm"], f["distance2_mm"], edge, first)
            else:
                builder.Add(f["distance_mm"], edge)
            owner[builder.Contour(edge)] = rid
    builder.Build()
    if not builder.IsDone():
        size = "radius" if kind == "fillet" else "distance"
        raise RebuildError("KERNEL_FAILED", fid,
                           f"the {kind} failed in the kernel; a smaller {size} may fit")
    result = builder.Shape()
    _check(result, fid)
    made: dict[str, list[TopoDS_Shape]] = {ref["id"]: [] for ref in f["edges"]}
    for chain, rid in sorted(owner.items()):
        for j in range(1, builder.NbEdges(chain) + 1):
            made[rid].extend(g for g in listed(builder.Generated(builder.Edge(chain, j)))
                             if g.ShapeType() == TopAbs_FACE)
    body.names.carry(BuilderHistory(builder), result, fid)
    present = FaceIndex(result)
    along: dict[str, list[TopoDS_Face]] = {}
    for rid, faces in made.items():
        kept = along[rid] = bound(unique(faces), present)
        if not kept:
            raise RebuildError("KERNEL_FAILED", fid,
                               f"the {kind} made no face for edge reference {rid!r}")
        body.names.add(f"{fid}.face[{rid}]", kept)
        body.names.add(f"{fid}.face", kept)
    body.names.bind(result)
    body.blends.append(Blend.of(fid, kind, body.shape, result, along))
    body.shape = body.checked = result


def do_fillet(replay: Replay, f: dict[str, Any]) -> None:
    if f["radius_mm"] <= 0:
        raise RebuildError("INVALID_INPUT", f["id"], "radius must be above zero")
    _blend(replay, f, "fillet")


def do_chamfer(replay: Replay, f: dict[str, Any]) -> None:
    if f["distance_mm"] <= 0 or f.get("distance2_mm", 1.0) <= 0:
        raise RebuildError("INVALID_INPUT", f["id"], "distances must be above zero")
    _blend(replay, f, "chamfer")


def _refuse_open_blends(replay: Replay) -> None:
    """Refuse the fillet or the chamfer that left a face at which the export
    mesh cannot close (F-101, ACW-196). The kernel calls such a blend done
    and valid, so the part would rebuild and fail only when it is exported.

    The finished bodies are asked, once: a face that a later feature cut
    away harms nothing. An open face that has nothing to do with a blend is
    not refused here."""
    bodies = [body for body in replay.bodies.values() if free_form(body.shape)]
    blends = replay.blends()
    if not blends or not bodies:
        return
    rounded = SurfaceSet(face for blend in blends for face in blend.own)
    left = [(body, open_faces(body.shape, filter(rounded.holds, faces_of(body.shape))))
            for body in bodies]
    if not any(faces for _, faces in left):
        return
    still = SurfaceSet(face for _, faces in left for face in faces)
    for blend in blends:
        changed = ShapeSet(blend.changed)
        opened = [face for face in open_faces(blend.after, blend.own)
                  if changed.find(face) is not None]
        if any(map(still.holds, opened)):
            raise _open_blend(blend, f"the {blend.kind} leaves a face", blend.made, opened)
    for blend in blends:
        surfaces = SurfaceSet(blend.own)
        for body, faces in left:
            pieces = [face for face in faces if surfaces.holds(face)]
            if pieces:
                made = {rid: body.names.faces.get(f"{blend.feature}.face[{rid}]", [])
                        for rid in blend.made}
                raise _open_blend(blend, f"a later feature leaves a piece of the {blend.kind}",
                                  made, pieces)


def _open_blend(blend: Blend, what: str, made: dict[str, list[TopoDS_Face]],
                faces: list[TopoDS_Face]) -> RebuildError:
    """`made` says which faces lie along which edge reference; the message
    names the references whose faces are, or touch, one of `faces`."""
    rims = ShapeSet(edge for face in faces for edge in edges_of(face))
    beside = [repr(rid) for rid, along in made.items()
              if any(rims.find(edge) is not None for face in along for edge in edges_of(face))]
    where = f" beside {', '.join(beside)}" if beside else ""
    size = "radius" if blend.kind == "fillet" else "distance"
    return RebuildError(
        "KERNEL_FAILED", blend.feature,
        f"{what}{where} that cannot be meshed, so the part could not be exported; "
        f"another {size} may fit")


# Two faces whose normals differ by less than this along their shared edge
# meet smoothly (rad).
SMOOTH_RAD = 1e-6


def _smooth_join(shape: TopoDS_Shape,
                 opened: list[TopoDS_Face]) -> tuple[TopoDS_Face, TopoDS_Face] | None:
    """An opened face and a kept face that meet smoothly along an edge."""
    faces = faces_of(shape)
    for face in opened:
        for edge in edges_of(face):
            curve = BRepAdaptor_Curve(edge, face)
            t = (curve.FirstParameter() + curve.LastParameter()) / 2
            n_open = normal_at(edge, face, t)
            for other in faces:
                if other.IsSame(face) or any(other.IsSame(o) for o in opened):
                    continue
                if not any(edge.IsSame(e) for e in edges_of(other)):
                    continue
                n_kept = normal_at(edge, other, t)
                if (n_open.Magnitude() > 0 and n_kept.Magnitude() > 0
                        and n_open.Angle(n_kept) < SMOOTH_RAD):
                    return face, other
    return None


@dataclass
class _Shell:
    """A body hollowed in one way, and what became of its old faces."""

    shape: TopoDS_Shape
    # The faces offset from a face: none for an opened one.
    offsets: Callable[[TopoDS_Shape], list[TopoDS_Shape]]
    # What the names of an inward shell follow.
    history: History


class _Rims:
    """The history of a wall this worker laid itself: it leaves every face but
    the opened ones, which become the rims, alone."""

    keeps_present = True

    def __init__(self, rims: Sequence[tuple[TopoDS_Face, TopoDS_Face]]) -> None:
        self.rims = rims

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return [rim for face, rim in self.rims if face.IsSame(shape)]

    def removed(self, shape: TopoDS_Shape) -> bool:
        return False


class _Outward:
    """An outward shell's history as the names read it.

    Names stay on the outside: a face's name moves to the face offset
    outward from it, and an opened face's name to the rim (Appendix B, 4.3).
    The original faces stay in the result as the inside, yet their names
    move: a face kept is not a face left alone.
    """

    keeps_present = False

    def __init__(self, made: _Shell) -> None:
        self.made = made

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return self.made.offsets(shape) or self.made.history.modified(shape)

    def removed(self, shape: TopoDS_Shape) -> bool:
        return self.made.history.removed(shape)


def _kernel_shell(shape: TopoDS_Shape, opened: Sequence[TopoDS_Face], wall: float,
                  join: GeomAbs_JoinType) -> _Shell:
    """The kernel's own shell. `wall` is negative for a wall that grows inward,
    and `join` says how it closes the gap where two offset faces part."""
    builder = BRepOffsetAPI_MakeThickSolid()
    try:
        builder.MakeThickSolidByJoin(shape, _shapes(opened), wall, 1e-3, BRepOffset_Skin, False,
                                     False, join)
        builder.Build()
    except MemoryError:
        raise
    except Exception as err:  # noqa: BLE001 - the kernel's exceptions share no class
        raise NoWall("the shell failed in the kernel") from err
    if not builder.IsDone():
        raise NoWall("the shell failed in the kernel")

    def offsets(face: TopoDS_Shape) -> list[TopoDS_Shape]:
        return [g for g in listed(builder.Generated(face)) if g.ShapeType() == TopAbs_FACE]

    return _Shell(builder.Shape(), offsets, BuilderHistory(builder))


def _laid_shell(shape: TopoDS_Shape, opened: Sequence[TopoDS_Face], wall: float,
                outward: bool) -> _Shell:
    """The wall laid by this worker, for a body that runs from one flat end to
    another (`acw_geometry.hollow`)."""
    made = hollow(shape, opened, wall, outward)

    def offsets(face: TopoDS_Shape) -> list[TopoDS_Shape]:
        return [offset for old, offset in made.offsets if old.IsSame(face)]

    return _Shell(made.solid, offsets, _Rims(made.rims))


def _unchanged(before: TopoDS_Shape, after: TopoDS_Shape, outward: bool) -> bool:
    """Whether a shell left the body as it was, or gave an inward one more
    material than it had."""
    was, now = rough_volume_of(before), rough_volume_of(after)
    if was is not None and now is not None and now < 0.9 * was:
        return False
    was, now = _volume(before), _volume(after)
    return math.isclose(now, was, rel_tol=1e-9) or (not outward and now > was)


def _hollowed(body: Body, opened: list[TopoDS_Face], thickness: float, outward: bool,
              fid: str) -> _Shell:
    """The body hollowed in the first way that gives the wall asked for.

    The kernel offsets flat and round faces exactly and is asked first where a
    body has no others. On the spline faces of a loft it often fails, or calls
    a wall valid that is missing in places (ACW-200), so there the wall this
    worker lays goes first. The kernel joins two walls that part in one of two
    ways: it runs both on until they meet, or lays a rounding between them.
    The rounding would show on the outside of a part, so only an inward shell
    takes it, and on spline faces, where it is the faster and the surer of the
    two, before the other. Whatever a way gives, its wall is measured.

    On a side through many sections, as a body laid over an imported model has,
    the kernel may not end within minutes. So there it is asked only for a body
    that does not run from one flat end to another, which has no other way
    (ACW-240).
    """
    shape = body.shape
    lid = ShapeSet(opened)
    kept = [face for face in faces_of(shape) if lid.find(face) is None]

    def kernel(join: GeomAbs_JoinType) -> Callable[[], _Shell]:
        return lambda: _kernel_shell(shape, opened, thickness if outward else -thickness, join)

    def laid() -> _Shell:
        return _laid_shell(shape, opened, thickness, outward)

    ways = [kernel(GeomAbs_Intersection), laid]
    if not outward:
        ways.append(kernel(GeomAbs_Arc))
    curved = free_form(shape)
    if curved:
        ways = [*ways[1:], ways[0]]
    slow, tube = curved and intricate(shape), True
    # Why the wall this worker lays does not fit, and what is wrong otherwise.
    tight, wrong = None, None
    for way in ways:
        if slow and tube and way is not laid:
            break
        try:
            made = way()
            _check(made.shape, fid)
        except NoTube:
            tube = False
            continue
        except NoWall as err:
            if way is laid:
                tight = str(err)
            continue
        except RebuildError:
            continue
        # A wall too thick for the body can come back as the body unchanged,
        # with no error: no face offset and the same volume. An inward shell
        # must remove material.
        present = FaceIndex(made.shape)
        if not bound(unique(g for face in kept for g in made.offsets(face)), present) \
                or _unchanged(shape, made.shape, outward):
            continue
        rims = bound(unique(r for face in opened for r in made.history.modified(face)), present)
        fault = wall_fault(shape, kept, made.shape, rims, thickness, outward)
        if fault is None and not curved and crosses(made.shape):
            fault = "its faces run through each other"
        if fault is None:
            return made
        wrong = wrong or fault
    smooth = _smooth_join(shape, opened)
    if smooth is not None:
        # No way can open a face that runs smoothly into a face it keeps, and
        # no other wall helps.
        name_a, name_b = (", ".join(body.names.names_of(x)) or "an unnamed face" for x in smooth)
        raise RebuildError(
            "KERNEL_FAILED", fid,
            f"the kernel cannot open {name_a!r}: it meets {name_b!r} smoothly, as a "
            "rounded rim does; round that edge after the shell")
    second = ", or cut the hollow with a second loft through smaller profiles" if curved else ""
    if tight is not None:
        raise RebuildError("KERNEL_FAILED", fid,
                           f"a wall of {thickness:g} mm does not fit: {tight}; "
                           f"a thinner wall may fit{second}")
    found = f": {wrong}" if wrong else ""
    if curved:
        # Such a wall is only sure in a body of the form `hollow` knows.
        raise RebuildError(
            "KERNEL_FAILED", fid,
            f"no even wall of {thickness:g} mm came out{found}; a body with curved sides "
            f"takes one before other features cut or join it, so add the shell first{second}")
    raise RebuildError("KERNEL_FAILED", fid,
                       f"the shell made no even wall{found}; a thinner wall may fit, or add the "
                       "shell before bosses and holes narrower than twice the wall")


def do_shell(replay: Replay, f: dict[str, Any]) -> None:
    """Hollow a body to a wall, opening the named faces.

    Names stay on the outside of the part. Inward, the faces the shell
    leaves alone keep their names, and the face offset from a face named `N`
    is `f.inner[N]`. Outward, `N` moves to the face offset from it and the
    original face becomes `f.inner[N]`. An opened face becomes the rim and
    keeps its name (Appendix B, 4.3).
    """
    fid = f["id"]
    body = replay.body(f.get("body", "main"), fid)
    thickness = f["thickness_mm"]
    if thickness <= 0:
        raise RebuildError("INVALID_INPUT", fid, "thickness must be above zero")
    direction = f.get("direction", "inward")
    if direction not in ("inward", "outward"):
        raise RebuildError("INVALID_INPUT", fid,
                           f"direction is 'inward' or 'outward', not {direction!r}")
    outward = direction == "outward"
    if not f["open"]:
        raise RebuildError("INVALID_INPUT", fid, "a shell opens one or more faces")
    opened: list[TopoDS_Face] = []
    for ref in f["open"]:
        expect = ref.get("expect", "one")
        if expect not in ("one", "all"):
            raise RebuildError("INVALID_INPUT", fid, f"expect is 'one' or 'all', not {expect!r}")
        opened.extend(replay.named(body, ref["face"], expect, fid))
    made = _hollowed(body, [TopoDS.Face(face) for face in unique(opened)], thickness, outward, fid)
    result = made.shape
    present = FaceIndex(result)
    if outward:
        inner = {name: [face for face in faces if made.offsets(face)]
                 for name, faces in body.names.faces.items()}
        history: History = _Outward(made)
    else:
        inner = {name: [g for face in faces for g in made.offsets(face)]
                 for name, faces in body.names.faces.items()}
        history = made.history
    body.names.carry(history, result, fid)
    for name, faces in inner.items():
        kept = bound(unique(faces), present)
        if kept:
            body.names.add(f"{fid}.inner[{name}]", kept)
    body.names.bind(result)
    body.shape = body.checked = result


def do_boolean(replay: Replay, f: dict[str, Any]) -> None:
    """Add, cut or intersect a helper body into the feature's body.

    The helper body is used up. Its names move into the body, so the body
    answers to the names of both (Appendix B, 4.3).
    """
    fid = f["id"]
    body_name = f.get("body", "main")
    tool_name = f["tool"]
    if f["operation"] not in ("add", "cut", "intersect"):
        raise RebuildError("INVALID_INPUT", fid,
                           f"a boolean adds, cuts or intersects, not {f['operation']!r}")
    if tool_name == body_name:
        raise RebuildError("INVALID_INPUT", fid, "the tool is another body than the feature's")
    replay.body(body_name, fid)
    tool = replay.body(tool_name, fid)
    del replay.bodies[tool_name]
    combine(replay, fid, body_name, f["operation"], tool.shape, tool.names, copyable=False)
    body = replay.body(body_name, fid)
    body.letter_sides.update(tool.letter_sides)
    body.teeth.extend(tool.teeth)
    body.blends.extend(tool.blends)


# How far a placed point may lie from its face's plane (mm).
PLACE_MM = 1e-6

# How far a through hole runs past the part's bounding box (mm).
THROUGH_MARGIN_MM = 1.0

# The least volume a cut copy must take away (mm³).
CUT_MM3 = 1e-6


def _inside(faces: list[TopoDS_Face], point: gp_Pnt) -> bool:
    """Whether `point` lies inside `faces`: in one of them, or on the line
    where two of them meet, as the flat side of a straight loft through several
    profiles has one at each profile. A point on their outline lies outside."""
    states = [BRepClass_FaceClassifier(face, point, PLACE_MM).State() for face in faces]
    if TopAbs_IN in states:
        return True
    beside = [face for face, state in zip(faces, states, strict=True) if state == TopAbs_ON]
    if len(beside) < 2:
        return False
    vertex = BRepBuilderAPI_MakeVertex(point).Vertex()
    here = [edge for face in beside for edge in edges_of(face)
            if BRepExtrema_DistShapeShape(vertex, edge).Value() <= PLACE_MM]
    return bool(here) and all(sum(edge.IsSame(other) for other in here) == 2 for edge in here)


def _around(face: TopoDS_Face, point: gp_Pnt, radius: float) -> bool:
    """Whether `point` is the centre of a round hole through `face` no wider
    than `radius`. A hole of that radius drilled there covers the old one
    and still starts in the face: a bearing seat over the opening of a seat
    on the far side, or a seat over a screw hole (F-503)."""
    outer = BRepTools.OuterWire_s(face)
    for wire in subshapes(face, TopAbs_WIRE):
        if wire.IsSame(outer):
            continue
        curves = [BRepAdaptor_Curve(edge) for edge in edges_of(wire)]
        if curves and all(
                c.GetType() == GeomAbs_Circle
                and c.Circle().Location().Distance(point) <= PLACE_MM
                and c.Circle().Radius() <= radius + PLACE_MM for c in curves):
            return True
    return False


def _starts_in(faces: list[TopoDS_Face], point: gp_Pnt, radius: float | None) -> str | None:
    """Where a hole of `radius` at `point` starts in `faces`: `"in"` when
    the point lies inside one of them, `"around"` when it is the centre of a
    round hole of one that the new hole covers (`_around`), else None."""
    if _inside(faces, point):
        return "in"
    if radius is not None and any(_around(face, point, radius) for face in faces):
        return "around"
    return None


def _lands(shape: TopoDS_Shape, anchor: Anchor) -> str | None:
    """Where `anchor` lands on a planar face of `shape` that faces its way:
    `"in"` or `"around"`, as `_starts_in` says, or None when it lands on
    none."""
    for face in faces_of(shape):
        plane = plane_of(face)
        if plane is None:
            continue
        normal = gp_Dir(*outward_normal(face, plane))
        if normal.IsEqual(anchor.normal, 1e-9) and plane.Distance(anchor.point) <= PLACE_MM:
            landed = _starts_in([face], anchor.point, anchor.radius)
            if landed is not None:
                return landed
    return None


def _at(point: gp_Pnt) -> str:
    return f"({point.X():.6g}, {point.Y():.6g}, {point.Z():.6g}) mm"


def _points(replay: Replay, f: dict[str, Any], frame: Frame,
            reference: str | None) -> list[tuple[str, gp_Pnt]]:
    """The points a feature is placed at, with their ids: its own, in
    `frame`, or a sketch's, which must lie on the frame's plane, or those of
    an interface or of a component that stands beside the part, moved along
    the frame's normal onto its plane (F-118, F-404).
    `reference` is the face the plane comes from, if it is a face's."""
    fid = f["id"]
    if "seat" in f:
        seat = seat_frame(f, frame, reference)
        points = _onto(frame, [(p["id"], seat.point(p["at_mm"])) for p in f["points"]])
    elif "points" in f:
        points = [(p["id"], frame.point(p["at_mm"])) for p in f["points"]]
    elif "sketch" in f:
        sketch, sketch_feature = replay.sketch(f["sketch"], fid)
        points = [(e["id"], sketch.points[e["id"]]) for e in sketch_feature["entities"]
                  if "point" in e]
        origin = gp_Pnt(*frame.origin)
        normal = gp_Vec(*frame.normal)
        plane = "plane" if reference is None else "face's plane"
        for pid, point in points:
            off = abs(gp_Vec(origin, point).Dot(normal))
            if off > PLACE_MM:
                raise RebuildError(
                    "INVALID_INPUT", fid,
                    f"point {pid!r} of sketch {f['sketch']!r} lies {off:.6g} mm off the "
                    f"{plane}", reference=reference)
    else:
        raise RebuildError("INVALID_INPUT", fid,
                           "the feature is placed at points or a sketch's points")
    if not points:
        raise RebuildError("INVALID_INPUT", fid, "the feature has no points")
    return points


def _ahead(frame: Frame, toward: Any, fid: str) -> gp_Vec:
    """The way `toward` degrees from the frame's x axis, one millimetre long."""
    if not isinstance(toward, (int, float)) or isinstance(toward, bool) \
            or not math.isfinite(toward):
        raise RebuildError("INVALID_INPUT", fid, "toward_deg must be an angle in degrees")
    turn = math.radians(toward)
    x, y = gp_Vec(gp_Dir(*frame.x)), gp_Vec(gp_Dir(*frame.y))
    return x.Multiplied(math.cos(turn)).Added(y.Multiplied(math.sin(turn)))


def _pointed(replay: Replay, f: dict[str, Any], frame: Frame, reference: str,
             what: str) -> list[tuple[str, gp_Pnt, gp_Vec]]:
    """The places of the interface that `what` goes at, with their ids and the
    way each points, which the interface's own axes give (F-118). The face has
    to lie in the interface's plane: that is where the two parts meet."""
    seat = seat_frame(f, frame, reference)
    behind = seat_behind(f, frame)
    if abs(behind) > PLACE_MM:
        raise RebuildError(
            "INVALID_INPUT", f["id"],
            f"this face lies {abs(behind):.6g} mm from the interface, and {what} there needs the "
            "face that lies in the interface's plane, where the two parts meet; choose that "
            "face, or move the part or the interface", reference=reference)
    ways = [_ahead(seat, p.get("toward_deg"), f["id"]) for p in f["points"]]
    return [(pid, point, way) for (pid, point), way
            in zip(_points(replay, f, frame, reference), ways, strict=True)]


# The kinds of hole (F-503). The core sends each one's finished numbers,
# from the rules engine and the part's fit table (AD-04).
HOLE_KINDS = ("plain", "clearance", "heat_insert", "tapped", "captive_nut", "bearing_seat")


def _length(f: dict[str, Any], key: str) -> float:
    """A length the core sent, which must be above zero."""
    value = f.get(key)
    if not isinstance(value, (int, float)) or isinstance(value, bool) or value <= 0:
        raise RebuildError("INVALID_INPUT", f["id"], f"{key} must be a length above zero")
    return float(value)


def _through_depth(body: Body) -> float:
    """A length that runs through the whole body from any face."""
    box = Bnd_Box()
    BRepBndLib.Add_s(body.shape, box)
    return math.sqrt(box.SquareExtent()) + THROUGH_MARGIN_MM


def _past_body(body: Body, frame: Frame, sense: float) -> float:
    """How far a cut from `frame` runs along its normal, or against it, until
    it is past the whole body, and longer by the body's diagonal, as a hole
    is: a pattern or a mirror copies the cut, and a copy that runs another
    way is past the body too."""
    box = Bnd_Box()
    BRepBndLib.Add_s(body.shape, box)
    low, high = box.CornerMin(), box.CornerMax()
    corner = [(low.X(), high.X()), (low.Y(), high.Y()), (low.Z(), high.Z())]
    reach = sum(max(sense * n * (end - o) for end in ends)
                for n, o, ends in zip(frame.normal, frame.origin, corner, strict=True))
    return max(reach, 0.0) + math.sqrt(box.SquareExtent()) + THROUGH_MARGIN_MM


# How far past an interface's plane the part has to go on for a face beyond
# the plane to be the one that meets the other part, as the end of a tongue
# is. More than a face misses the plane by, less than any wall.
PAST_INTERFACE_MM = 0.05


def _meets_other_part(f: dict[str, Any], body: Body, frame: Frame, reference: str,
                      points: Sequence[tuple[str, gp_Pnt]]) -> None:
    """Refuse the far face of a part for a pin, or for a hole that stops in
    the part, at an interface (F-118) or a component that stands beside the
    part (F-404): neither reaches the other one from there. The interface's plane then lies behind the face, and the part ends
    at it. The end of a tongue that goes into the other part lies beyond the
    plane too, but the part goes on behind it."""
    behind = seat_behind(f, frame)
    if behind <= PAST_INTERFACE_MM:
        return
    step = gp_Vec(*frame.normal).Multiplied(-behind - PAST_INTERFACE_MM)
    if any(BRepClass3d_SolidClassifier(body.shape, point.Translated(step), 1e-7).State()
           == TopAbs_IN for _, point in points):
        return
    what = seated_at(f)
    other = "component" if what == "component" else "other part"
    raise RebuildError(
        "INVALID_INPUT", f["id"],
        f"this face looks away from the {other}, {behind:.6g} mm from the {what}, so "
        f"nothing made in it gets there; choose the face at the {what}, or turn the part round",
        reference=reference)


def do_hole(replay: Replay, f: dict[str, Any]) -> None:
    """Holes by kind, one at each point, drilled into a planar face (F-503).

    A hole's points lie in the face's frame (Appendix B, 4.2), or are a
    sketch's points, which must lie on the face's plane. Every centre must
    lie inside the face (Appendix B, 5.4). A hole is named after its point:
    `f[<id>].wall`, and `f[<id>].floor` when it is blind.

    Two kinds add a second cut at each point, from the numbers the core
    sends:

    - a captive nut's hexagon pocket at the face, `nut_flats_mm` across
      flats and `nut_depth_mm` deep, around its screw hole. Two corners lie
      on the face frame's first axis, as a standard nut's do. Its sides and
      floor are `f[<id>].nut`.
    - a bearing seat's opening, `opening_d_mm` wide, through the floor of
      the seat. The seat's floor, where the bearing sits, is
      `f[<id>].seat`, and the opening's wall `f[<id>].opening`.

    With an `outline` the hole is not round but as the core draws it around
    each point, in the face's frame: a round side, `f[<id>].wall`, and the
    flat ones of its roof, `f[<id>].roof` (F-505).

    With `bridge_mm` a layer that thick closes the narrower hole over a
    counterbore, so that its ceiling prints as one bridge (F-505): between a
    nut's pocket and its screw hole, over a blind hole's floor where another
    hole runs on, and at the mouth of a hole that runs through. The layer's
    inner side is `f[<id>].bridge`. A bearing seat's shoulder is not closed:
    it is built in steps of that height, `bridge_steps` (`_stepped`),
    whose faces are `f[<id>].bridge`.
    """
    fid = f["id"]
    kind = f.get("kind")
    if kind not in HOLE_KINDS:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a hole is one of {', '.join(HOLE_KINDS)}, not {kind!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = planar_frame(faces, fid, on["face"])
    radius = _length(f, "diameter_mm") / 2
    outline = _corners(f) if "outline" in f else None
    bridge = _length(f, "bridge_mm") if "bridge_mm" in f else 0.0
    steps = _steps(f) if kind == "bearing_seat" and bridge else None
    if "component" in f:
        points = _mounting_points(replay, f, frame, on["face"])
    else:
        points = _points(replay, f, frame, on["face"])
    through = f.get("through", False)
    if "seat" in f and not through:
        _meets_other_part(f, body, frame, on["face"], points)
    depth = _through_depth(body) if through else _length(f, "depth_mm")
    seat = kind == "bearing_seat"
    if seat and through:
        raise RebuildError("INVALID_INPUT", fid, "a bearing seat stops at its shoulder")
    # A hole that runs through starts behind its bridge: at the face, or at
    # the floor of the nut's pocket.
    start = 0.0
    if bridge and through:
        start = bridge + (_length(f, "nut_depth_mm") if kind == "captive_nut" else 0.0)
    outward = gp_Dir(*frame.normal)
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point in points:
        if _starts_in(faces, point, radius) is None:
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"point {pid!r} at {_at(point)} lies off the face it is drilled into",
                reference=on["face"])
        drilled = _drill(fid, pid, frame, point, start, depth, radius, outline)
        names.add(f"{fid}[{pid}].wall", drilled.wall)
        if drilled.roof:
            names.add(f"{fid}[{pid}].roof", drilled.roof)
        if start:
            names.add(f"{fid}[{pid}].bridge", drilled.near)
        floor = None
        if not through:
            # The hole's far end is its floor: a bearing seat's shoulder,
            # where the bearing sits.
            floor = f"{fid}[{pid}].{'seat' if seat else 'floor'}"
            names.add(floor, drilled.far)
        tools.append(drilled.shape)
        if steps is not None:
            shapes, bounds = _stepped(fid, pid, frame, point, depth, radius, steps)
            names.add(f"{fid}[{pid}].bridge", bounds)
            # The first one, a square, leaves four pieces of the seat.
            names.pieces[f"{fid}[{pid}].seat"] = steps.sides[0]
            tools += shapes
        anchors.append(Anchor(
            f"{fid}[{pid}]", point, outward, floor, kind=kind, radius=radius,
            steps_mm=None if steps is None else (depth, steps.height_mm)))
    combine(replay, fid, body_name, "cut", _compound(tools), names, anchors=anchors)
    _floors_kept(replay.body(body_name, fid), anchors, fid)
    if kind == "captive_nut":
        _nut_pockets(replay, f, body_name, frame, points)
    elif seat:
        _seat_openings(replay, f, body_name, frame, points)
    elif bridge and not through:
        _close_over(replay, fid, kind, body_name, frame, points, (depth, bridge, radius, outline))
    if steps is not None:
        _steps_kept(replay.body(body_name, fid), anchors, fid)
    elif bridge:
        _bridged(replay.body(body_name, fid), fid, kind, [pid for pid, _ in points], through)
    replay.holes[fid] = (points, outward)


@dataclass(frozen=True)
class _Drilled:
    """A hole's tool, and the faces that bound it."""

    shape: TopoDS_Shape
    wall: list[TopoDS_Face]
    roof: list[TopoDS_Face]
    # The end toward the face the hole starts from, and the one inside.
    near: list[TopoDS_Face]
    far: list[TopoDS_Face]


def _drill(fid: str, pid: str, frame: Frame, point: gp_Pnt, start: float, depth: float,
           radius: float,
           outline: list[tuple[list[float], list[float] | None, str | None]] | None) -> _Drilled:
    """What a hole at `point` takes from the part, or fills: from `start`
    under the face on, `depth` long. It is round, or has the `outline` the
    core draws around the point in the face's frame."""
    inward = gp_Dir(*frame.normal).Reversed()
    begin = point.Translated(gp_Vec(inward).Multiplied(start))
    if outline is None:
        maker = BRepPrimAPI_MakeCylinder(gp_Ax2(begin, inward), radius, depth)
        maker.Build()
        if not maker.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no hole at {pid!r}")
        cylinder = maker.Cylinder()
        return _Drilled(maker.Shape(), [cylinder.LateralFace()], [], [cylinder.BottomFace()],
                        [cylinder.TopFace()])
    x, y = gp_Vec(gp_Dir(*frame.x)), gp_Vec(gp_Dir(*frame.y))

    def at(place: list[float]) -> gp_Pnt:
        return begin.Translated(x.Multiplied(place[0]).Added(y.Multiplied(place[1])))

    shape, made = _prism(
        fid, f"hole at {pid!r}",
        [(at(place), None if via is None else at(via), role) for place, via, role in outline],
        gp_Vec(inward).Multiplied(depth))
    return _Drilled(shape, made.get("wall", []), made.get("roof", []), made["start"], made["end"])


# How far the corners of a step over a bearing's seat go past the seat's wall,
# in mm. On the wall itself they would share its surface, and the kernel would
# take the seat to be as deep as its first step.
PAST_WALL_MM = 0.02


@dataclass(frozen=True)
class _Steps:
    """The steps a bearing seat's shoulder is built in, from the rules
    engine (F-505). Each is one layer, open in the middle as a regular
    polygon, so the next layer's edge is a row of short, straight bridges."""

    layer_mm: float
    # Each polygon's width across flats, a little less than the opening's
    # diameter: its sides cross the opening instead of only touching it.
    across_mm: float
    # How many sides the opening of each step has, from the seat on.
    sides: list[int]

    @property
    def height_mm(self) -> float:
        return self.layer_mm * len(self.sides)


def _steps(f: dict[str, Any]) -> _Steps:
    """The steps the core sent for a bearing's seat."""
    fid = f["id"]
    spec = f.get("bridge_steps")
    sides = spec.get("sides") if isinstance(spec, dict) else None
    if (not isinstance(sides, list) or not sides
            or not all(type(n) is int and n >= 4 and n % 4 == 0 for n in sides)):
        raise RebuildError("INVALID_INPUT", fid,
                           "bridge_steps gives each step's sides: 4, or a multiple of it")
    across = _length({"id": fid, **spec}, "across_mm")
    if across >= _length(f, "opening_d_mm"):
        raise RebuildError("INVALID_INPUT", fid, "a step must be narrower than the opening")
    # A square's corners lie across / sqrt(2) from its centre.
    if sides[0] != 4 or across / math.sqrt(2) <= f["diameter_mm"] / 2 + PAST_WALL_MM:
        raise RebuildError("INVALID_INPUT", fid,
                           "the first step must be a square that reaches the seat's wall, or "
                           "its layer would hold on to nothing")
    return _Steps(_length(f, "bridge_mm"), across, sides)


def _stepped(fid: str, pid: str, frame: Frame, point: gp_Pnt, depth: float,
             radius: float, steps: _Steps) -> tuple[list[TopoDS_Shape], list[TopoDS_Face]]:
    """The steps over a bearing's seat at `point`, `depth` deep, so that its
    shoulder prints without support when it faces down (F-505), and the faces
    that bound them. The shoulder's first layer leaves a square open, whose
    corners reach the seat's wall: four straight bridges from wall to wall,
    on which the bearing sits. The next one leaves an octagon open, and so on,
    until the round opening hangs over by less than prints."""
    inward = gp_Vec(gp_Dir(*frame.normal).Reversed())
    x, y = gp_Vec(gp_Dir(*frame.x)), gp_Vec(gp_Dir(*frame.y))
    shapes: list[TopoDS_Shape] = []
    faces: list[TopoDS_Face] = []
    for i, sides in enumerate(steps.sides):
        middle = point.Translated(inward.Multiplied(depth + i * steps.layer_mm))

        def at(corner: tuple[float, float], middle: gp_Pnt = middle) -> gp_Pnt:
            away, angle = corner
            return middle.Translated(x.Multiplied(away * math.cos(angle)).Added(
                y.Multiplied(away * math.sin(angle))))

        shape, made = _prism(
            fid, f"step at {pid!r}",
            [(at(corner), None if via is None else at(via), "side")
             for corner, via in _step_outline(steps.across_mm / 2, sides, radius + PAST_WALL_MM)],
            inward.Multiplied(steps.layer_mm))
        shapes.append(shape)
        faces += [*made["start"], *made["side"], *made["end"]]
    return shapes, faces


def _step_outline(half: float, sides: int, reach: float,
                  ) -> list[tuple[tuple[float, float], tuple[float, float] | None]]:
    """A regular polygon whose sides lie `half` from its middle, cut off by a
    circle of radius `reach` where its corners are further out: each corner,
    and the middle of the arc from there to the next one, as a distance from
    the middle and an angle."""
    turn = 2 * math.pi / sides
    corner = half / math.cos(turn / 2)
    if corner <= reach + PAST_WALL_MM / 2:
        return [((corner, (i + 0.5) * turn), None) for i in range(sides)]
    # How far each side goes from its middle until it meets the circle.
    along = math.acos(half / reach)
    out: list[tuple[tuple[float, float], tuple[float, float] | None]] = []
    for i in range(sides):
        out.append(((reach, i * turn - along), None))
        out.append(((reach, i * turn + along), (reach, (i + 0.5) * turn)))
    return out


def _steps_kept(body: Body, anchors: Sequence[Anchor], fid: str) -> None:
    """Stop where a seat's shoulder is no thicker than its steps, or cut away
    behind them: the last one would run out into what lies there."""
    for anchor in anchors:
        if anchor.steps_mm is None:
            continue
        depth, height = anchor.steps_mm
        end = anchor.point.Translated(gp_Vec(anchor.normal).Multiplied(-depth - height))
        planes = [BRepAdaptor_Surface(face)
                  for face in body.names.faces.get(f"{anchor.label}.bridge", [])]
        if not any(plane.GetType() == GeomAbs_Plane
                   and plane.Plane().Axis().Direction().IsParallel(anchor.normal, SQUARE_RAD)
                   and plane.Plane().Distance(end) <= PLACE_MM for plane in planes):
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"the shoulder of hole {anchor.label} has no room for its steps, which are "
                f"{height:.2f} mm high, or twice that where a seat on its other side has steps "
                "too; make the part thicker there, or leave the bridge out")


def _close_over(replay: Replay, fid: str, kind: str, body_name: str, frame: Frame,
                points: list[tuple[str, gp_Pnt]],
                over: tuple[float, float, float,
                            list[tuple[list[float], list[float] | None, str | None]] | None],
                ) -> None:
    """The layer over the floor of a blind hole, which closes what other
    holes cut out there."""
    depth, thickness, radius, outline = over
    _closed_round(replay.body(body_name, fid), fid, [f"{fid}[{pid}]" for pid, _ in points])
    outward = gp_Dir(*frame.normal)
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point in points:
        layer = _drill(fid, pid, frame, point, depth, thickness, radius, outline)
        names.add(f"{fid}[{pid}].floor", layer.near)
        names.add(f"{fid}[{pid}].bridge", layer.far)
        tools.append(layer.shape)
        anchors.append(Anchor(f"{fid}[{pid}]", point, outward, kind=kind, follows=True))
    combine(replay, fid, body_name, "add", _compound(tools), names, anchors=anchors)


def _closed_round(body: Body, fid: str, holes: list[str]) -> None:
    """Stop where a counterbore's floor runs out at the side, over the part's
    edge or into another cut: a layer over it would stand out there, held on
    nothing."""
    walls = ShapeSet(edge for hole in holes for role in ("wall", "roof")
                     for face in body.names.faces.get(f"{hole}.{role}", [])
                     for edge in edges_of(face))
    for hole in holes:
        for floor in body.names.faces.get(f"{hole}.floor", []):
            border = edges_of(BRepTools.OuterWire_s(floor))
            if any(walls.find(edge) is None for edge in border):
                raise RebuildError(
                    "INVALID_INPUT", fid,
                    f"hole {hole} is open at its side, so its bridge has nothing to hold on to "
                    "there; move the hole further into the part, or leave the bridge out")


def _bridged(body: Body, fid: str, kind: str, points: list[str], through: bool) -> None:
    """Stop where a hole's bridge closes nothing: the layer would be there in
    the model's words alone, and nobody would drill it out."""
    counts = body.names.counts()
    for pid in points:
        if counts.get(f"{fid}[{pid}].bridge", 0):
            continue
        where = f"hole {fid}[{pid}] has a bridge that closes nothing"
        if through or kind == "captive_nut":
            raise RebuildError("INVALID_INPUT", fid,
                               f"{where}: the part ends within that layer; make it thicker "
                               "there, or leave the bridge out")
        raise RebuildError("INVALID_INPUT", fid,
                           f"{where}: no narrower hole runs on over its floor at this place in "
                           "the feature list; put this hole after that one, or leave the bridge "
                           "out")


def _nut_pockets(replay: Replay, f: dict[str, Any], body_name: str, frame: Frame,
                 points: list[tuple[str, gp_Pnt]]) -> None:
    """A captive nut's hexagon pocket at each point, around its screw hole."""
    fid = f["id"]
    flats = _length(f, "nut_flats_mm")
    depth = _length(f, "nut_depth_mm")
    if flats / 2 <= f["diameter_mm"] / 2:
        raise RebuildError("INVALID_INPUT", fid,
                           "the nut pocket must be wider than the screw hole")
    # A regular hexagon's corners lie flats / sqrt(3) from its centre.
    corner = flats / math.sqrt(3)
    x, y = gp_Vec(*frame.x), gp_Vec(*frame.y)
    down = gp_Vec(*frame.normal).Multiplied(-depth)
    outward = gp_Dir(*frame.normal)
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point in points:
        polygon = BRepBuilderAPI_MakePolygon()
        for i in range(6):
            angle = math.pi / 3 * i
            along = x.Multiplied(corner * math.cos(angle)).Added(
                y.Multiplied(corner * math.sin(angle)))
            polygon.Add(point.Translated(along))
        polygon.Close()
        face = BRepBuilderAPI_MakeFace(polygon.Wire(), True)
        prism = BRepPrimAPI_MakePrism(face.Face(), down)
        prism.Build()
        if not face.IsDone() or not prism.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no nut pocket at {pid!r}")
        start = prism.FirstShape()
        # The pocket's sides and floor; its start lies in the face.
        made = [face_ for face_ in faces_of(prism.Shape()) if not face_.IsSame(start)]
        name = f"{fid}[{pid}].nut"
        names.add(name, made)
        tools.append(prism.Shape())
        anchors.append(Anchor(f"{fid}[{pid}]", point, outward, pocket=name, kind="captive_nut",
                              follows=True))
    combine(replay, fid, body_name, "cut", _compound(tools), names, anchors=anchors)
    _floors_kept(replay.body(body_name, fid), anchors, fid)


def _hole_centres(replay: Replay, hole: str, frame: Frame, fid: str,
                  reference: str | None) -> list[tuple[str, gp_Pnt]]:
    """The centres of an earlier feature's holes, moved along the holes onto
    the plane of `frame`, under the ids of the hole's points."""
    if hole not in replay.holes:
        raise RebuildError("INVALID_INPUT", fid, f"no earlier hole feature {hole!r}")
    points, along = replay.holes[hole]
    if not along.IsParallel(gp_Dir(*frame.normal), SQUARE_RAD):
        raise RebuildError("INVALID_INPUT", fid,
                           f"the holes of {hole!r} do not run square to the plane the part "
                           "stands on", reference=reference)
    return _onto(frame, points)


def _mounting_points(replay: Replay, f: dict[str, Any], frame: Frame,
                     reference: str) -> list[tuple[str, gp_Pnt]]:
    """The points of an earlier component's mounting interface, moved along
    its axis onto the plane of `frame` (F-404). The core gives them in the
    component's own frame."""
    fid, component = f["id"], f["component"]
    if component not in replay.components:
        raise RebuildError("INVALID_INPUT", fid, f"no earlier component {component!r}")
    stands = replay.components[component].axes
    if not stands.Direction().IsParallel(gp_Dir(*frame.normal), SQUARE_RAD):
        raise RebuildError("INVALID_INPUT", fid,
                           f"component {component!r} is not mounted square to this face, so its "
                           "holes cannot be drilled in it", reference=reference)
    trsf = gp_Trsf()
    trsf.SetDisplacement(gp_Ax3(), stands)
    return _onto(frame, [(p["id"], gp_Pnt(*p["at_mm"], 0.0).Transformed(trsf))
                         for p in f["points"]])


def _onto(frame: Frame, points: list[tuple[str, gp_Pnt]]) -> list[tuple[str, gp_Pnt]]:
    """`points` moved along the normal of `frame` onto its plane."""
    normal = gp_Dir(*frame.normal)
    origin = gp_Pnt(*frame.origin)
    moved = []
    for pid, point in points:
        off = gp_Vec(origin, point).Dot(gp_Vec(normal))
        moved.append((pid, point.Translated(gp_Vec(normal).Multiplied(-off))))
    return moved


def _stand(replay: Replay, fid: str, solids: list[TopoDS_Shape], names: Names) -> None:
    """Add standard parts to the ones `fid` placed. A pattern or a mirror
    can copy them, as it copies what a feature adds or cuts."""
    shape = _compound(solids)
    _check(shape, fid)
    names.bind(shape)
    replay.copies.append(Copyable(
        fid, shape, {name: list(faces) for name, faces in names.faces.items()}, "reference", []))
    held = replay.standard.get(fid)
    if held is None:
        replay.standard[fid] = Body(shape, names)
        return
    held.shape = _compound([*subshapes(held.shape, TopAbs_SOLID),
                            *subshapes(shape, TopAbs_SOLID)])
    held.names.absorb(names)


def do_standard_part(replay: Replay, f: dict[str, Any]) -> None:
    """Standard parts, one at each point, as references beside the bodies.

    A part stands on a base plane or a planar face, at points in its frame
    (Appendix B, 4.2), at a sketch's points or at the centres of earlier
    holes. `offset_mm` moves it along the outward normal and `reverse` turns
    it round the frame's first axis. How each kind seats is in
    `acw_geometry.standard`. A face is named `f[<id>].<role>`.
    """
    fid = f["id"]
    on = f["on"]
    reference = on.get("face")
    frame = _standing(replay, on, fid)
    if "hole" in f:
        points = _hole_centres(replay, f["hole"], frame, fid, reference)
    else:
        points = _points(replay, f, frame, reference)
    normal = gp_Dir(*frame.normal)
    out = normal.Reversed() if f.get("reverse", False) else normal
    lift = gp_Vec(normal).Multiplied(f.get("offset_mm", 0.0))
    part = generate(f)
    names = Names()
    solids = []
    for pid, point in points:
        trsf = gp_Trsf()
        trsf.SetDisplacement(gp_Ax3(), gp_Ax3(point.Translated(lift), out, gp_Dir(*frame.x)))
        mover = BRepBuilderAPI_Transform(part.shape, trsf, True)
        solids.append(mover.Shape())
        for role, faces in part.roles.faces.items():
            names.add(f"{fid}[{pid}].{role}", [mover.ModifiedShape(face) for face in faces])
    _stand(replay, fid, solids, names)


def do_component(replay: Replay, f: dict[str, Any]) -> None:
    """A bought component, as a reference beside the bodies (F-407).

    Its mounting face lies on a base plane or a planar face, with the middle
    at `at_mm` in the plane's frame, and it stands out of the plane, or into
    it with `reverse`. `turn_deg` turns it about the outward normal, from the
    plane's first axis, and `offset_mm` moves it along that normal. How it is
    built is in `acw_geometry.component`: a shock is several solids. A face is
    named `f.<role>`, and a mounting hole's `f[<id>].<role>`.
    """
    fid = f["id"]
    on = f["on"]
    frame = _standing(replay, on, fid)
    normal = gp_Dir(*frame.normal)
    along = gp_Dir(*frame.x).Rotated(gp_Ax1(gp_Pnt(*frame.origin), normal),
                                     math.radians(f.get("turn_deg", 0.0)))
    at = frame.point(f["at_mm"]).Translated(
        gp_Vec(normal).Multiplied(f.get("offset_mm", 0.0)))
    placed = Placed(at, normal.Reversed() if f.get("reverse", False) else normal, along,
                    f["solid"])
    trsf = gp_Trsf()
    trsf.SetDisplacement(gp_Ax3(), placed.axes)
    names, moved = Names(), []
    for part in build_component(f):
        mover = BRepBuilderAPI_Transform(part.shape, trsf, True)
        for role, faces in part.roles.faces.items():
            name = f"{fid}{role}" if role.startswith("[") else f"{fid}.{role}"
            names.add(name, [mover.ModifiedShape(face) for face in faces])
        moved.append(mover.Shape())
    replay.components[fid] = placed
    _stand(replay, fid, moved, names)


def do_import(replay: Replay, f: dict[str, Any]) -> None:
    """A STEP or STL file, as a reference beside the bodies (F-700, F-704).

    It stands on a base plane or a planar face, at `at_mm` in the plane's
    frame. `up` is the axis of the file that points out of the plane, or into
    it with `reverse`, and `origin` what of the file lies at the point: its
    own origin or the middle of its underside. `turn_deg` turns it about the
    outward normal, and `offset_mm` moves it along that normal. A face is
    named `f.face[n]` by its place in the file.

    The file is read where the part is shown, not here, so a check or an
    export of the part does without it.
    """
    fid = f["id"]
    if f["up"] not in UP or f["origin"] not in ORIGINS:
        raise RebuildError("INVALID_INPUT", fid, "up is an axis of the file, such as +Z or -Y, and "
                           "origin is file or base")
    frame = _standing(replay, f["on"], fid)
    normal = gp_Dir(*frame.normal)
    along = gp_Dir(*frame.x).Rotated(gp_Ax1(gp_Pnt(*frame.origin), normal),
                                     math.radians(f.get("turn_deg", 0.0)))
    at = frame.point(f["at_mm"]).Translated(
        gp_Vec(normal).Multiplied(f.get("offset_mm", 0.0)))
    out = normal.Reversed() if f.get("reverse", False) else normal
    replay.imported[fid] = Stands(
        fid, f["file"], f["scale"], f["up"], f["origin"], (at.X(), at.Y(), at.Z()),
        (out.X(), out.Y(), out.Z()), (along.X(), along.Y(), along.Z()))


def _standing(replay: Replay, on: dict[str, Any], fid: str) -> Frame:
    """The frame of the base plane or the planar face a reference stands
    on."""
    reference = on.get("face")
    if reference is not None:
        return planar_frame(replay.faces(reference, _expect(on, fid), fid), fid, reference)
    if on["plane"] not in ("XY", "XZ", "YZ"):
        raise RebuildError("INVALID_INPUT", fid, f"unknown base plane {on['plane']!r}")
    return base_frame(on["plane"], on.get("offset_mm", 0.0))


def _seat_openings(replay: Replay, f: dict[str, Any], body_name: str, frame: Frame,
                   points: list[tuple[str, gp_Pnt]]) -> None:
    """A bearing seat's opening through its shoulder at each point."""
    fid = f["id"]
    radius = _length(f, "opening_d_mm") / 2
    if radius >= f["diameter_mm"] / 2:
        raise RebuildError("INVALID_INPUT", fid,
                           "the opening must be narrower than the seat, or the bearing has "
                           "no shoulder to sit on")
    length = _through_depth(replay.body(body_name, fid))
    outward = gp_Dir(*frame.normal)
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point in points:
        drilled = _drill(fid, pid, frame, point, 0.0, length, radius, None)
        names.add(f"{fid}[{pid}].opening", drilled.wall)
        tools.append(drilled.shape)
        anchors.append(Anchor(f"{fid}[{pid}]", point, outward, kind="bearing_seat",
                              follows=True))
    combine(replay, fid, body_name, "cut", _compound(tools), names, anchors=anchors)


def _floors_kept(body: Body, anchors: Sequence[Anchor], fid: str) -> None:
    """Stop where a blind hole, or a captive nut's pocket, ran out of the
    part: its floor would be gone, and a feature that uses the floor would
    fail far from the cause."""
    counts = body.names.counts()
    for anchor in anchors:
        if anchor.floor is not None and counts.get(anchor.floor, 0) == 0:
            raise RebuildError("INVALID_INPUT", fid, _ran_out(anchor))
        if anchor.pocket is not None and not _has_floor(body, anchor):
            raise RebuildError("INVALID_INPUT", fid, _ran_out(anchor))


def _ran_out(anchor: Anchor) -> str:
    """Why a hole or a slot that ran out of the part is refused, and what to
    do instead. Only a plain or clearance hole's depth is the call's; a
    joint's comes from its layout and the fit."""
    kind = anchor.kind
    what = {"dovetail": "slot", "split_joint": "socket"}.get(kind, "hole")
    gone = f"{what} {anchor.label} runs out of the part"
    if kind in ("plain", "clearance"):
        return f"{gone}, so it has no floor; drill it through, or make it shallower"
    if kind == "pin_hole":
        return (f"{gone}: the part is thinner there than the pin's hole, which runs the "
                "pin's length and the fit deep; make the part thicker there, or the pin "
                "shorter")
    if kind == "dovetail":
        return (f"{gone}: the part is thinner there than the slot, which runs the tail's "
                "depth and the fit deep; make the part thicker there, or the dovetail "
                "shallower")
    if kind == "split_joint":
        return (f"{gone}: the part is thinner there than the socket, which runs the plug's "
                "height and the fit deep; make the part thicker there, or the joint smaller")
    what = {
        "heat_insert": "the insert's hole",
        "tapped": "the screw's thread",
        "captive_nut": "the nut's pocket",
        "bearing_seat": "the bearing's seat",
    }.get(kind, "the hole")
    return (f"{gone}: the part is thinner there than {what}, whose depth the rules engine "
            "decides; make the part thicker there, or choose another kind or size")


def _has_floor(body: Body, anchor: Anchor) -> bool:
    """Whether a pocket named `anchor.pocket` still has a floor: a planar
    face that faces along the pocket's axis."""
    for face in body.names.faces.get(anchor.pocket or "", []):
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() == GeomAbs_Plane and surface.Plane().Axis().Direction().IsParallel(
                anchor.normal, 1e-9):
            return True
    return False


def _copied(replay: Replay, features: list[str], fid: str) -> list[Copyable]:
    """What the listed features added or cut, in order."""
    items: list[Copyable] = []
    for source in features:
        if source not in replay.copied:
            raise RebuildError("INVALID_INPUT", fid, f"feature {source!r} left nothing to copy")
        items.extend(replay.left_by(source))
    return items


# Copies closer to each other than this are placed one after the other (mm).
CLEAR_MM = 0.01


class _Copy:
    """A moved copy of what a feature added, cut or placed, whose names are
    `<prefix>/<name>`."""

    def __init__(self, item: Copyable, trsf: gp_Trsf, prefix: str) -> None:
        self.item = item
        self.trsf = trsf
        self.prefix = prefix
        self.mover = BRepBuilderAPI_Transform(item.shape, trsf, True)
        self.shape = self.mover.Shape()
        self.anchors = [anchor.moved(trsf, prefix) for anchor in item.anchors]
        self._boxes: list[Bnd_Box] | None = None

    def names(self) -> Names:
        """The names of its faces, for an operation to carry on."""
        names = Names()
        for name, faces in self.item.names.items():
            names.add(f"{self.prefix}/{name}", [self.mover.ModifiedShape(face) for face in faces])
        names.pieces = {f"{self.prefix}/{name}": count for name, count in self.item.pieces.items()}
        return names

    @property
    def bridges(self) -> bool:
        """Whether it is the layer over a hole's floor, which rests on what
        stands around it."""
        return self.item.operation == "add" and any(
            name.endswith(".bridge") for name in self.item.names)

    def meets(self, other: _Copy) -> bool:
        """Whether the two may touch each other, by the boxes round their
        solids."""
        return any(not box.IsOut(its) for box in self.boxes() for its in other.boxes())

    def boxes(self) -> list[Bnd_Box]:
        if self._boxes is None:
            self._boxes = []
            for solid in subshapes(self.shape, TopAbs_SOLID):
                box = Bnd_Box()
                BRepBndLib.Add_s(solid, box)
                box.Enlarge(CLEAR_MM / 2)
                self._boxes.append(box)
        return self._boxes


def _place(replay: Replay, fid: str, body_name: str, items: list[Copyable],
           moves: list[tuple[gp_Trsf, str]]) -> None:
    """Add or cut a moved copy of each item for every move, in order. A copy
    of a standard part stands beside the bodies as its original does.

    Every operation of the kernel goes through the whole body, and a car has
    thousands of copies. So those that keep clear of each other go in
    together, which makes the same body (NF-03).
    """
    copies = [[_Copy(item, trsf, prefix) for item in items] for trsf, prefix in moves]
    if not _placed_together(replay, fid, body_name, [copy for move in copies for copy in move]):
        for move in copies:
            _place_in_turn(replay, fid, body_name, move)


def _placed_together(replay: Replay, fid: str, body_name: str, copies: list[_Copy]) -> bool:
    """Places the copies with as few operations as it can, unless something
    about one of them is not plain. The body is as it was then: placed one
    after the other, each copy gets its own look, and its own error."""
    solid = [copy for copy in copies if copy.item.operation != "reference"]
    if any(copy.item.letters is not None or copy.bridges for copy in solid):
        return False
    groups = _clear_groups(solid)
    if len(groups) == len(solid):
        return False
    body = replay.body(body_name, fid)
    shape, names = body.shape, body.names
    body.names = Names()
    body.names.faces, body.names.lost = dict(names.faces), dict(names.lost)
    body.names.pieces = dict(names.pieces)
    try:
        together = all(_place_group(body, fid, group) for group in groups)
    except RebuildError:
        together = False
    if not together:
        body.shape, body.names = shape, names
        return False
    for copy in copies:
        if copy.item.operation == "reference":
            _stand(replay, fid, [copy.shape], copy.names())
        else:
            made = copy.names()
            replay.copies.append(Copyable(fid, copy.shape, made.faces, copy.item.operation,
                                          copy.anchors, pieces=made.pieces))
    return True


def _clear_groups(copies: list[_Copy]) -> list[list[_Copy]]:
    """The copies in groups that each add or cut, and whose copies keep clear
    of each other. A copy goes no earlier than behind the last group with one
    it may touch, so what lies at one place is made in the order of the
    list."""
    groups: list[list[_Copy]] = []
    for copy in copies:
        first = 1 + max((i for i, group in enumerate(groups)
                         if any(copy.meets(other) for other in group)), default=-1)
        for group in groups[first:]:
            if group[0].item.operation == copy.item.operation:
                group.append(copy)
                break
        else:
            groups.append([copy])
    return groups


def _place_group(body: Body, fid: str, group: list[_Copy]) -> bool:
    """Adds or cuts copies that keep clear of each other. False when one does
    not land on the body as it has to (Appendix B, 5.4)."""
    solids = len(subshapes(body.shape, TopAbs_SOLID))
    cuts = []
    for copy in group:
        landed = [_lands(body.shape, anchor) for anchor in copy.anchors if not anchor.follows]
        if None in landed:
            return False
        if not copy.anchors or "in" in landed:
            cuts.append(copy)
    names = Names()
    for copy in group:
        names.absorb(copy.names())
    before = faces_of(body.shape)
    operation = group[0].item.operation
    history = BuilderHistory(_boolean(body, fid, operation, [copy.shape for copy in group], names))
    if operation == "add":
        # In a body of one solid, a copy that lies apart is a second one.
        if solids != 1 or len(subshapes(body.shape, TopAbs_SOLID)) != 1:
            return False
    else:
        # A copy that cuts leaves a face of its own where the body was solid.
        # One that only touches the body leaves faces the body had.
        old = ShapeSet(image for face in before for image in history.modified(face) or [face])
        for copy in cuts:
            images = (image for face in faces_of(copy.shape) if not history.removed(face)
                      for image in history.modified(face) or [face])
            if all(old.find(image) is not None for image in images):
                return False
    _floors_kept(body, [anchor for copy in group for anchor in copy.anchors], fid)
    return True


def _place_in_turn(replay: Replay, fid: str, body_name: str, copies: list[_Copy]) -> None:
    """Adds or cuts the copies of one move, one after the other."""
    placed: list[Anchor] = []
    for copy in copies:
        item, prefix, anchors = copy.item, copy.prefix, copy.anchors
        if item.operation == "reference":
            _stand(replay, fid, [copy.shape], copy.names())
            continue
        placed += anchors
        body = replay.body(body_name, fid)
        letters = None
        if item.letters is not None:
            if copy.trsf.IsNegative():
                raise RebuildError(
                    "INVALID_INPUT", fid,
                    f"nobody could read the mirror image of the text {item.letters.text!r}; "
                    "give the other side a text of its own")
            letters = item.letters.moved(copy.trsf, prefix)
            _copy_on_face(fid, f"copy {prefix} of the text {letters.text!r}", letters, body,
                          body_name)
        # A copy that only covers holes already there, or follows a cut of
        # its own that did, may cut nothing new: a mirrored bearing seat's
        # opening, or a captive nut's screw hole on the far side.
        covers = bool(anchors)
        for anchor in anchors:
            if anchor.follows:
                continue
            landed = _lands(body.shape, anchor)
            if landed is None:
                raise RebuildError(
                    "INVALID_INPUT", fid,
                    f"copy {anchor.label} lands at {_at(anchor.point)}, outside every face "
                    f"of body {body_name!r} that faces its way")
            covers = covers and landed == "around"
        if copy.bridges:
            _closed_round(body, fid, [anchor.label for anchor in anchors])
        must_cut = item.operation == "cut" and not covers
        solids = len(subshapes(body.shape, TopAbs_SOLID))
        volume = _volume(body.shape) if must_cut else 0.0
        combine(replay, fid, body_name, item.operation, copy.shape, copy.names(), anchors=anchors)
        body = replay.body(body_name, fid)
        # Appendix B, 5.4: a copy lands on the body. One that adds must join
        # it, and one that cuts must cut it.
        if item.operation == "add" and len(subshapes(body.shape, TopAbs_SOLID)) > solids:
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"copy {prefix} of {item.feature!r} lies apart from body {body_name!r}; "
                "it would add a loose solid")
        if must_cut and volume - _volume(body.shape) <= CUT_MM3:
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"copy {prefix} of {item.feature!r} cuts nothing from body {body_name!r}; "
                "it lies outside the part")
        _floors_kept(body, anchors, fid)
        if letters is not None:
            replay.copies[-1].letters = letters
            _letters_kept(body, letters, fid, f"copy {prefix} of the text {letters.text!r}")
    if placed:
        _steps_kept(replay.body(body_name, fid), placed, fid)


def do_pattern(replay: Replay, f: dict[str, Any]) -> None:
    """Copies of earlier features along a direction or round an axis.

    Copy `i`, from 1 to count - 1, moves `i` steps, and its faces are named
    `f[i]/<name>`; the originals keep their names (Appendix B, 4.3).
    """
    fid = f["id"]
    body_name = f.get("body", "main")
    if "linear" in f:
        spec = f["linear"]
        along = axis(replay, spec["direction"], fid)
        step = gp_Vec(along.Direction()).Multiplied(spec["spacing_mm"])

        def placed(i: int) -> gp_Trsf:
            trsf = gp_Trsf()
            trsf.SetTranslation(step.Multiplied(i))
            return trsf
    elif "polar" in f:
        spec = f["polar"]
        around = axis(replay, spec["axis"], fid)
        step_rad = math.radians(spec["step_deg"])

        def placed(i: int) -> gp_Trsf:
            trsf = gp_Trsf()
            trsf.SetRotation(around, step_rad * i)
            return trsf
    else:
        raise RebuildError("INVALID_INPUT", fid, "a pattern is linear or polar")
    count = spec["count"]
    if not isinstance(count, int) or count < 1:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a pattern makes one or more instances, not {count!r}")
    items = _copied(replay, f["features"], fid)
    _place(replay, fid, body_name, items,
           [(placed(i), f"{fid}[{i}]") for i in range(1, count)])


def do_mirror(replay: Replay, f: dict[str, Any]) -> None:
    """A mirror image of earlier features across a plane, named `f[1]/<name>`."""
    fid = f["id"]
    plane = f["plane"]
    if "plane" in plane:
        if plane["plane"] not in ("XY", "XZ", "YZ"):
            raise RebuildError("INVALID_INPUT", fid, f"unknown base plane {plane['plane']!r}")
        frame = base_frame(plane["plane"], plane.get("offset_mm", 0.0))
    else:
        faces = replay.faces(plane["face"], _expect(plane, fid), fid)
        frame = planar_frame(faces, fid, plane["face"])
    trsf = gp_Trsf()
    trsf.SetMirror(gp_Ax2(gp_Pnt(*frame.origin), gp_Dir(*frame.normal)))
    items = _copied(replay, f["features"], fid)
    _place(replay, fid, f.get("body", "main"), items, [(trsf, f"{fid}[1]")])


def mirror_in(plane: str) -> gp_Trsf:
    """The mirror image in a base plane through the part's origin."""
    frame = base_frame(plane, 0.0)
    trsf = gp_Trsf()
    trsf.SetMirror(gp_Ax2(gp_Pnt(*frame.origin), gp_Dir(*frame.normal)))
    return trsf


def do_mirror_image(replay: Replay, f: dict[str, Any]) -> None:
    """The whole part as its mirror image in a base plane (ACW-147).

    Every body is turned as it is, so each face is as large as before, to the
    last digit, and keeps its name. So do the standard parts, each of which
    is its own mirror image. A component is bought and stays as it is: it
    stands where its image would stand, its first axis the mirrored way, or
    against it for the ones in `half_turned`, which are alike front to back
    and not side to side.

    A sketch from before is gone with it, and an imported file, which the
    part only was drawn over.
    """
    fid = f["id"]
    plane = f["plane"]
    if plane not in ("XY", "XZ", "YZ"):
        raise RebuildError("INVALID_INPUT", fid, f"unknown base plane {plane!r}")
    # The blends stay behind, so they are looked at before.
    _refuse_open_blends(replay)
    trsf = mirror_in(plane)
    for name, body in replay.bodies.items():
        replay.bodies[name] = _imaged(body, trsf)
    for name, body in replay.standard.items():
        placed = replay.components.get(name)
        if placed is None:
            replay.standard[name] = _imaged(body, trsf)
            continue
        along = placed.along.Transformed(trsf)
        stands = Placed(placed.origin.Transformed(trsf), placed.outward.Transformed(trsf),
                        along.Reversed() if name in f.get("half_turned", ()) else along,
                        placed.solid)
        move = gp_Trsf()
        move.SetDisplacement(placed.axes, stands.axes)
        replay.standard[name] = _imaged(body, move)
        replay.components[name] = stands
        # `settle` packs it again.
        replay.packed.pop(f"components/{name}", None)
    for name, (points, normal) in replay.holes.items():
        replay.holes[name] = ([(pid, point.Transformed(trsf)) for pid, point in points],
                              normal.Transformed(trsf))
        replay.packed.pop(f"holes/{name}", None)
    for name in replay.copied:
        replay.imaged.setdefault(name, []).append(plane)
    replay.sketches.clear()
    replay.imported.clear()


def _imaged(body: Body, trsf: gp_Trsf) -> Body:
    """`body` moved or mirrored by `trsf`, with the names of its faces."""
    mover = BRepBuilderAPI_Transform(body.shape, trsf, True)
    shape = mover.Shape()
    names = Names()
    for name, faces in body.names.faces.items():
        names.add(name, [mover.ModifiedShape(face) for face in faces])
    names.lost = dict(body.names.lost)
    names.pieces = dict(body.names.pieces)
    names.bind(shape)
    return Body(shape, names, letter_sides=body.letter_sides, teeth=body.teeth)


# How far, in mm, the block that a piece is kept with reaches past the part on
# the sides where nothing is cut.
PAST_MM = 10.0


def do_cut_piece(replay: Replay, f: dict[str, Any]) -> None:
    """One piece of the part: what lies between its cuts (F-803).

    Each of `sides` is a plane square to an axis of the part, `at_mm` on it,
    and which side of it the piece keeps. The face it leaves is named
    `f[<cut>].face`. The faces that a cut goes through keep their names, and
    those of the rest of the part are gone.

    Cuts that leave the piece in more lumps than the part has are refused:
    nothing would hold those together on the plate. So are cuts with nothing
    between them, as when the part became shorter. A cut may pass a piece by
    and still say where it ends: the core sends every one that does. A
    standard part or a component goes to the piece its middle lies in. As in
    a mirror image, the sketches and the imported files stay behind.
    """
    fid = f["id"]
    _refuse_open_blends(replay)
    cuts: dict[str, tuple[int, str]] = {}
    low, high = [-math.inf] * 3, [math.inf] * 3
    for side in f["sides"]:
        axis, keeps, at = "XYZ".find(side["across"]), side["side"], float(side["at_mm"])
        if axis < 0 or keeps not in ("before", "after") or side["cut"] in cuts:
            raise RebuildError("INVALID_INPUT", fid, f"unknown side {side!r}")
        cuts[side["cut"]] = axis, keeps
        if keeps == "after":
            low[axis] = max(low[axis], at)
        else:
            high[axis] = min(high[axis], at)
    for name, body in list(replay.bodies.items()):
        lumps = len(subshapes(body.shape, TopAbs_SOLID))
        block, names = block_between(fid, body.shape, low, high, cuts)
        if block is None:
            del replay.bodies[name]
            continue
        _boolean(body, fid, "intersect", [block], names)
        kept = len(subshapes(body.shape, TopAbs_SOLID))
        if kept == 0:
            del replay.bodies[name]
            continue
        if kept > lumps:
            raise RebuildError("INVALID_INPUT", fid,
                               f"the cuts leave this piece in {kept} parts that nothing holds "
                               "together; cut the part somewhere else")
        # What the blends left was looked at, and the cut trims it.
        body.blends.clear()
    if not replay.bodies:
        raise RebuildError("INVALID_INPUT", fid, "nothing of the part lies between the cuts of this piece")
    for name, body in list(replay.standard.items()):
        middle = _centre(volume_of(body.shape))
        if not all(a <= c < b for a, c, b in zip(low, middle, high, strict=True)):
            del replay.standard[name]
            replay.components.pop(name, None)
    replay.sketches.clear()
    replay.imported.clear()


def block_between(fid: str, shape: TopoDS_Shape, low: Sequence[float], high: Sequence[float],
                  cuts: Mapping[str, tuple[int, str]]) -> tuple[TopoDS_Shape | None, Names]:
    """A block round what of `shape` lies between `low` and `high`, whose
    faces at the cuts have their names, or None when nothing does."""
    names = Names()
    box = Bnd_Box()
    BRepBndLib.Add_s(shape, box)
    near, far = box.CornerMin(), box.CornerMax()
    ends = [(near.X(), far.X()), (near.Y(), far.Y()), (near.Z(), far.Z())]
    start = [a if math.isfinite(a) else e[0] - PAST_MM for a, e in zip(low, ends, strict=True)]
    stop = [b if math.isfinite(b) else e[1] + PAST_MM for b, e in zip(high, ends, strict=True)]
    if any(b - a < ON_AXIS_MM or b <= e[0] or a >= e[1]
           for a, b, e in zip(start, stop, ends, strict=True)):
        return None, names
    maker = BRepPrimAPI_MakeBox(gp_Pnt(*start), gp_Pnt(*stop))
    block = maker.Shape()
    sides = {(0, "after"): maker.BackFace, (0, "before"): maker.FrontFace,
             (1, "after"): maker.LeftFace, (1, "before"): maker.RightFace,
             (2, "after"): maker.BottomFace, (2, "before"): maker.TopFace}
    for cut, side in cuts.items():
        names.add(f"{fid}[{cut}].face", [sides[side]()])
    names.bind(block)
    return block, names


# The ends of a pin joint, and of a dovetail (F-503). The core sends each
# one's finished numbers: a female end's from the part's fit table (AD-04).
PIN_ENDS = ("pin", "hole")
DOVETAIL_ENDS = ("tail", "slot")


def _turned(fid: str, what: str, point: gp_Pnt, along: gp_Dir, radial: gp_Dir,
            outline: Sequence[tuple[float, float, str | None]],
            ) -> tuple[TopoDS_Shape, dict[str, list[TopoDS_Face]]]:
    """A solid turned a full turn about the axis through `point` along
    `along`, from a closed outline in the half plane `radial` spans with the
    axis. Each corner is (radius, height, role): `role` names the face that
    the edge from this corner to the next one sweeps, or None for a face
    that gets no name, such as a pin's base, which merges with the face it
    stands on."""
    wire = BRepBuilderAPI_MakeWire()
    edges = []
    corners = [point.Translated(gp_Vec(radial).Multiplied(r).Added(gp_Vec(along).Multiplied(h)))
               for r, h, _ in outline]
    for i, corner in enumerate(corners):
        wire.Add(BRepBuilderAPI_MakeEdge(corner, corners[(i + 1) % len(corners)]).Edge())
        # The edge as the wire holds it, which the face and the sweep use.
        edges.append(wire.Edge())
    face = BRepBuilderAPI_MakeFace(wire.Wire(), True)
    if not face.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    builder = BRepPrimAPI_MakeRevol(face.Face(), gp_Ax1(point, along), 2 * math.pi)
    builder.Build()
    if not builder.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    # As in a full revolve: the sweep's own record has every face, also the
    # ones swept by edges square to the axis.
    present = FaceIndex(builder.Shape())
    sweep = builder.Revol()
    faces: dict[str, list[TopoDS_Face]] = {}
    for edge, (_, _, role) in zip(edges, outline, strict=True):
        if role is None:
            continue
        made = sweep.Shape(edge)
        if not made.IsNull():
            faces[role] = bound(faces_of(made), present)
    return builder.Shape(), faces


def do_pin(replay: Replay, f: dict[str, Any]) -> None:
    """One end of a pin joint, or of an alignment pin, at each point of a
    planar face (F-503).

    The points lie in the face's frame (Appendix B, 4.2), or are a sketch's
    points, which must lie on the face's plane; each must lie inside the
    face. End `pin` adds a pin `diameter_mm` wide that stands `length_mm`
    out of the face, named `f[<id>].outer` round its side and
    `f[<id>].top` at its tip. End `hole` cuts the hole it goes into,
    `length_mm` deep, named `f[<id>].wall` and `f[<id>].floor`. An
    alignment pin's `chamfer_mm` bevels the pin's tip, or the hole's mouth,
    at 45 degrees: `f[<id>].chamfer`.
    """
    fid = f["id"]
    end = f.get("end")
    if end not in PIN_ENDS:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a pin's end is one of {', '.join(PIN_ENDS)}, not {end!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = planar_frame(faces, fid, on["face"])
    radius = _length(f, "diameter_mm") / 2
    length = _length(f, "length_mm")
    chamfer = _length(f, "chamfer_mm") if "chamfer_mm" in f else 0.0
    if chamfer >= radius or chamfer >= length:
        raise RebuildError("INVALID_INPUT", fid,
                           "the chamfer must be smaller than the pin's radius and its length")
    pin = end == "pin"
    outward = gp_Dir(*frame.normal)
    radial = gp_Dir(*frame.x)
    outline: list[tuple[float, float, str | None]]
    if pin:
        outline = [(0.0, 0.0, None), (radius, 0.0, "outer")]
        if chamfer:
            outline.append((radius, length - chamfer, "chamfer"))
        outline += [(radius - chamfer, length, "top"), (0.0, length, None)]
    else:
        outline = [(0.0, 0.0, None)]
        if chamfer:
            outline.append((radius + chamfer, 0.0, "chamfer"))
        outline += [(radius, chamfer, "wall"), (radius, length, "floor"), (0.0, length, None)]
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    points = _points(replay, f, frame, on["face"])
    if "seat" in f:
        _meets_other_part(f, body, frame, on["face"], points)
    for pid, point in points:
        if _starts_in(faces, point, None if pin else radius) is None:
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"point {pid!r} at {_at(point)} lies off the face the "
                f"{'pin stands on' if pin else 'hole is drilled into'}",
                reference=on["face"])
        solid, made = _turned(fid, f"{end} at {pid!r}", point,
                              outward if pin else outward.Reversed(), radial, outline)
        for role, role_faces in made.items():
            names.add(f"{fid}[{pid}].{role}", role_faces)
        tools.append(solid)
        anchors.append(Anchor(f"{fid}[{pid}]", point, outward,
                              None if pin else f"{fid}[{pid}].floor",
                              kind="pin" if pin else "pin_hole",
                              radius=None if pin else radius))
    combine(replay, fid, body_name, "add" if pin else "cut", _compound(tools), names,
            anchors=anchors)
    _floors_kept(replay.body(body_name, fid), anchors, fid)


RUN_ENDS = ("start", "end")


@dataclass(frozen=True)
class Slope:
    """How an end of a run leans, as the core sent it (F-504): how far past
    its flat end the run is drawn, and the planes that cut it off there. A
    plane lies `past` the flat end at the feature's point, and falls back by
    `ahead` and `out` for each millimetre along the way the feature points
    and along the way it is swept from its face."""

    extend: float
    planes: tuple[tuple[float, float, float], ...]


def _slope(f: dict[str, Any], end: Any) -> Slope | None:
    """The slope of the end `end` of a run, or None where both are flat."""
    if end is None:
        return None
    if end not in RUN_ENDS:
        raise RebuildError("INVALID_INPUT", f["id"],
                           f"the end that slopes is one of {', '.join(RUN_ENDS)}, not {end!r}")
    slope = f.get("slope") or {}
    planes = tuple((float(plane["past_mm"]), *map(float, plane["falls"]))
                   for plane in slope.get("planes", []))
    extend = float(slope.get("extend_mm", 0.0))
    if not planes or extend < 0 or not all(
            math.isfinite(number) for number in (extend, *(n for plane in planes for n in plane))):
        raise RebuildError("INVALID_INPUT", f["id"],
                           "an end that slopes needs the planes that cut it off")
    return Slope(extend, planes)


def _sloped(fid: str, what: str, solid: TopoDS_Shape, names: Names, end: str, slope: Slope,
            flat: gp_Pnt, away: gp_Vec, ahead: gp_Vec, up: gp_Vec) -> tuple[TopoDS_Shape, Names]:
    """`solid`, a run drawn past its flat end, cut off at the planes of
    `slope`. `flat` is where the flat end would meet the feature's point,
    `away` the way out of the run there, `ahead` the way the feature points
    and `up` the way it is swept from its face, each one millimetre long.
    The faces the planes leave are named `end`, as the flat one would be."""
    box = Bnd_Box()
    BRepBndLib.Add_s(solid, box)
    size = math.sqrt(box.SquareExtent())
    skins = Names()
    beyond = []
    for past, falls_ahead, falls_up in slope.planes:
        at = flat.Translated(away.Multiplied(past))
        out = gp_Dir(away.Added(ahead.Multiplied(falls_ahead)).Added(up.Multiplied(falls_up)))
        # Large enough to reach past the whole run from there.
        reach = 2.0 * size + abs(past)
        cover = BRepBuilderAPI_MakeFace(gp_Pln(at, out), -reach, reach, -reach, reach)
        prism = BRepPrimAPI_MakePrism(cover.Face(), gp_Vec(out).Multiplied(reach))
        prism.Build()
        if not prism.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
        skins.add(end, [prism.FirstShape()])
        beyond.append(prism.Shape())
    cut = BRepAlgoAPI_Cut()
    cut.SetArguments(_shapes([solid]))
    cut.SetTools(_shapes(beyond))
    cut.Build()
    if not cut.IsDone() or not subshapes(cut.Shape(), TopAbs_SOLID):
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    kept = cut.Shape()
    for part in (names, skins):
        part.carry(BuilderHistory(cut), kept, fid)
    names.absorb(skins)
    names.lost.clear()
    return kept, names


def _runs(replay: Replay, f: dict[str, Any], frame: Frame, body: Body, extend: float,
          ) -> list[tuple[str, gp_Pnt, gp_Pnt, tuple[float, float]]]:
    """Where a dovetail runs: the name each run's faces start with, its two
    ends, and how far it goes on past them."""
    fid, reference = f["id"], f["on"]["face"]
    if "seat" not in f:
        return [(fid, frame.point(f["from_mm"]), frame.point(f["to_mm"]), (extend, extend))]
    half = _length(f, "length_mm") / 2
    before = _through_depth(body) if f.get("open", False) else extend
    return [(f"{fid}[{pid}]", point.Translated(way.Multiplied(-half)),
             point.Translated(way.Multiplied(half)), (before, extend))
            for pid, point, way in _pointed(replay, f, frame, reference, "a dovetail")]


def do_dovetail(replay: Replay, f: dict[str, Any]) -> None:
    """One end of a dovetail on a planar face, from `from_mm` to `to_mm`
    in the face's frame (F-503).

    Its cross-section is a trapezoid, `neck_mm` wide at the face and
    `wide_mm` wide `depth_mm` away from it. End `tail` adds a rail standing
    on the face, widest at its top; end `slot` cuts the slot it slides
    into, widest at its floor, and runs `extend_mm` past each end. The
    middle of the run must lie inside the face. Its faces are
    `f.side[left]` and `f.side[right]`, the flanks on each hand walking
    from `from_mm` to `to_mm` with the face's normal up; `f.top` of a tail
    and `f.floor` of a slot; and `f.start` and `f.end` at its ends, which a
    slot has only where it stops inside the part.

    At an interface (F-118) there is one run, `length_mm` long, through each
    of its `points`, the way that place points, and its faces are
    `f[<id>].side[left]` and so on. With `open` it goes on from its start
    until it is out of the part, so that the tail can slide in.
    """
    fid = f["id"]
    end = f.get("end")
    if end not in DOVETAIL_ENDS:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a dovetail's end is one of {', '.join(DOVETAIL_ENDS)}, not {end!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = planar_frame(faces, fid, on["face"])
    neck = _length(f, "neck_mm") / 2
    wide = _length(f, "wide_mm") / 2
    depth = _length(f, "depth_mm")
    extend = f.get("extend_mm", 0.0)
    if not isinstance(extend, (int, float)) or isinstance(extend, bool) or extend < 0:
        raise RebuildError("INVALID_INPUT", fid, "extend_mm must be a length of zero or more")
    tail = end == "tail"
    normal = gp_Dir(*frame.normal)
    rise = gp_Vec(normal).Multiplied(1.0 if tail else -1.0)
    up = rise.Multiplied(depth)
    leans = f.get("sloped")
    slope = _slope(f, leans)
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for label, start, stop, beyond in _runs(replay, f, frame, body, float(extend)):
        run = gp_Vec(start, stop)
        if run.Magnitude() <= PLACE_MM:
            raise RebuildError("INVALID_INPUT", fid,
                               "a dovetail runs from one point to another, and from and to are "
                               "the same point")
        middle = start.Translated(run.Multiplied(0.5))
        if not _inside(faces, middle):
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"the middle of the dovetail, at {_at(middle)}, lies off the face it "
                f"{'stands on' if tail else 'is cut into'}", reference=on["face"])
        along = gp_Vec(gp_Dir(run))
        left = gp_Vec(normal).Crossed(along)
        past = [slope.extend if slope is not None and leans == end_ else beyond_
                for end_, beyond_ in zip(RUN_ENDS, beyond, strict=True)]
        origin = start.Translated(along.Multiplied(-past[0]))
        corners = [
            (origin.Translated(left.Multiplied(-neck)), None),
            (origin.Translated(left.Multiplied(neck)), "side[left]"),
            (origin.Translated(left.Multiplied(wide).Added(up)), "top" if tail else "floor"),
            (origin.Translated(left.Multiplied(-wide).Added(up)), "side[right]"),
        ]
        solid, made = _prism(fid, str(end), [(corner, None, role) for corner, role in corners],
                             along.Multiplied(run.Magnitude() + sum(past)))
        swept = Names()
        for role, role_faces in made.items():
            swept.add(f"{label}.{role}", role_faces)
        if slope is not None:
            flat, away = (start, along.Reversed()) if leans == "start" else (stop, along)
            solid, swept = _sloped(fid, str(end), solid, swept, f"{label}.{leans}", slope, flat,
                                   away, left, rise)
        for name, named in swept.faces.items():
            names.add(name, named)
        tools.append(solid)
        anchors.append(Anchor(label, middle, normal, None if tail else f"{label}.floor",
                              kind="dovetail"))
    combine(replay, fid, body_name, "add" if tail else "cut",
            tools[0] if len(tools) == 1 else _compound(tools), names, anchors=anchors)
    _floors_kept(replay.body(body_name, fid), anchors, fid)


SNAP_ENDS = ("hook", "catch")


def _prism(fid: str, what: str, outline: Sequence[tuple[gp_Pnt, gp_Pnt | None, str | None]],
           sweep: gp_Vec) -> tuple[TopoDS_Shape, dict[str, list[TopoDS_Face]]]:
    """A prism swept along `sweep` from a closed planar outline. Each corner
    is (point, via, role): the edge from this corner to the next one is a
    straight line, or an arc through `via`, and `role` names the face it
    sweeps, or None for a face that gets no name. The outline's own face is
    named `start`, and the far one `end`."""
    wire = BRepBuilderAPI_MakeWire()
    edges = []
    for i, (corner, via, _) in enumerate(outline):
        after = outline[(i + 1) % len(outline)][0]
        if via is None:
            made = BRepBuilderAPI_MakeEdge(corner, after)
        else:
            made = BRepBuilderAPI_MakeEdge(GC_MakeArcOfCircle(corner, via, after).Value())
        wire.Add(made.Edge())
        edges.append(wire.Edge())
    face = BRepBuilderAPI_MakeFace(wire.Wire(), True)
    if not face.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    prism = BRepPrimAPI_MakePrism(face.Face(), sweep)
    prism.Build()
    if not prism.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    faces: dict[str, list[TopoDS_Face]] = {"start": [prism.FirstShape()],
                                           "end": [prism.LastShape()]}
    for edge, (_, _, role) in zip(edges, outline, strict=True):
        made_faces = listed(prism.Generated(edge))
        if role is not None and made_faces:
            faces.setdefault(role, []).extend(made_faces)
    return prism.Shape(), faces


def do_snap_fit(replay: Replay, f: dict[str, Any]) -> None:
    """One end of a cantilever snap fit at each point of a planar face
    (F-503).

    The points lie in the face's frame, as a hole's do. `toward_deg` is an
    angle in the face's frame from its x axis. End `hook` adds an arm
    standing on the face, `thickness_mm` thick the way the hook points and
    `width_mm` across, filleted at its root with `root_fillet_mm`. Its hook
    stands `undercut_mm` out from the arm toward `toward_deg`, with a square
    underside `length_mm` from the face and a lead that runs `lead_mm` on to
    the arm's tip. Its faces are `f[<id>].side[front]` on the hook's side,
    `.side[back]`, `.side[left]` and `.side[right]` as seen looking the way
    the hook points with the face's normal up, `.top`, `.chamfer` (the
    lead), `.under` (the hook's underside) and `.face[front]` and
    `.face[back]` (the root's fillets). End `catch` cuts a pocket
    `length_mm` long toward `toward_deg`, `width_mm` across and `depth_mm`
    deep, centred on each point: `.side[front]`, `.side[back]`,
    `.side[left]`, `.side[right]`, and `.floor` where it stops inside the
    part, since a thin wall makes it a window.

    At an interface (F-118) each point says itself which way its hook points,
    and a catch lies in the wall that way (`_seated_catch`).
    """
    fid = f["id"]
    end = f.get("end")
    if end not in SNAP_ENDS:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a snap fit's end is one of {', '.join(SNAP_ENDS)}, not {end!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = planar_frame(faces, fid, on["face"])
    hook = end == "hook"
    normal = gp_Dir(*frame.normal)
    up = gp_Vec(normal)
    if "seat" in f:
        places = _pointed(replay, f, frame, on["face"], "a snap fit")
        if not hook:
            _seated_catch(replay, f, body, faces, normal, places)
            return
    else:
        way = _ahead(frame, f.get("toward_deg"), fid)
        places = [(pid, point, way) for pid, point in _points(replay, f, frame, on["face"])]
    width = _length(f, "width_mm")
    if hook:
        thick = _length(f, "thickness_mm")
        fillet = _length(f, "root_fillet_mm")
        length = _length(f, "length_mm")
        undercut = _length(f, "undercut_mm")
        lead = _length(f, "lead_mm")
        if fillet >= length:
            raise RebuildError("INVALID_INPUT", fid,
                               "the root's fillet must be shorter than the arm")
        # A fillet's middle lies this share of its radius in from its ends.
        t, r, s = thick / 2, fillet, 1 - math.sqrt(0.5)
        # (along the hook's direction, up the face's normal), with an arc's
        # middle where the edge to the next corner is one.
        corners = [
            ((-t - r, 0.0), None, None),
            ((t + r, 0.0), (t + r * s, r * s), "face[front]"),
            ((t, r), None, "side[front]"),
            ((t, length), None, "under"),
            ((t + undercut, length), None, "chamfer"),
            ((t, length + lead), None, "top"),
            ((-t, length + lead), None, "side[back]"),
            ((-t, r), (-t - r * s, r * s), "face[back]"),
        ]
    else:
        length = _length(f, "length_mm") / 2
        half = width / 2
        depth = _length(f, "depth_mm")
        corners = [
            ((-length, -half), None, "side[right]"),
            ((length, -half), None, "side[front]"),
            ((length, half), None, "side[left]"),
            ((-length, half), None, "side[back]"),
        ]
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point, ahead in places:
        left = up.Crossed(ahead)
        if _starts_in(faces, point, None) is None:
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"point {pid!r} at {_at(point)} lies off the face the "
                f"{'arm stands on' if hook else 'catch is cut into'}",
                reference=on["face"])
        if hook:
            # The outline stands in the plane of the hook's direction and the
            # normal, on the arm's right side; the sweep runs to its left.
            base = point.Translated(left.Multiplied(-width / 2))

            def at(u: float, v: float, base: gp_Pnt = base, ahead: gp_Vec = ahead) -> gp_Pnt:
                return base.Translated(ahead.Multiplied(u).Added(up.Multiplied(v)))

            outline = [(at(*c), None if via is None else at(*via), role)
                       for c, via, role in corners]
            solid, made = _prism(fid, f"hook at {pid!r}", outline, left.Multiplied(width))
            made["side[right]"] = made.pop("start")
            made["side[left]"] = made.pop("end")
        else:
            def at(u: float, v: float, base: gp_Pnt = point, ahead: gp_Vec = ahead,
                   left: gp_Vec = left) -> gp_Pnt:
                return base.Translated(ahead.Multiplied(u).Added(left.Multiplied(v)))

            outline = [(at(*c), None, role) for c, _, role in corners]
            solid, made = _prism(fid, f"catch at {pid!r}", outline, up.Multiplied(-depth))
            del made["start"]
            made["floor"] = made.pop("end")
        for role, role_faces in made.items():
            names.add(f"{fid}[{pid}].{role}", role_faces)
        tools.append(solid)
        anchors.append(Anchor(f"{fid}[{pid}]", point, normal,
                              kind="snap_hook" if hook else "snap_catch"))
    combine(replay, fid, body_name, "add" if hook else "cut", _compound(tools), names,
            anchors=anchors)


# How far a wall may lie from an interface's place and still be the one its
# hook stands against (mm): more than a face misses its place by, less than
# any gap between two parts.
AT_THE_WALL_MM = 0.05


def _seated_catch(replay: Replay, f: dict[str, Any], body: Body, faces: list[TopoDS_Face],
                  normal: gp_Dir, places: list[tuple[str, gp_Pnt, gp_Vec]]) -> None:
    """The catches of a snap fit at an interface (F-118), cut into the walls
    under the face that meets the other part. The arm of a hook comes down
    from the interface's plane with its front flat against a wall, and each
    place lies where that wall meets the plane, pointing into it.

    The pocket starts `below_mm` down the wall and is `length_mm` long,
    `width_mm` across and `depth_mm` deep. Its faces are those of a catch on
    the wall itself: `f[<id>].side[front]` at its far end the way the arm goes
    in, `.side[back]` where the hook holds, `.side[left]`, `.side[right]` and
    `.floor`. The wall's edge is cut back by `foot_mm` at 45 degrees over the
    same width, `f[<id>].chamfer`, where the arm's root is filleted."""
    fid, reference = f["id"], f["on"]["face"]
    across = _length(f, "width_mm") / 2
    depth, length = _length(f, "depth_mm"), _length(f, "length_mm")
    below, foot = _length(f, "below_mm"), _length(f, "foot_mm")
    up, slack = gp_Vec(normal), AT_THE_WALL_MM
    solid_ = BRepClass3d_SolidClassifier(body.shape)

    def filled(point: gp_Pnt) -> bool:
        solid_.Perform(point, 1e-7)
        return solid_.State() == TopAbs_IN

    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    for pid, point, ahead in places:
        # Looking the way the arm goes in, with the wall's normal up.
        left = ahead.Crossed(up)

        def at(into: float, down: float, side: float = 0.0, point: gp_Pnt = point,
               ahead: gp_Vec = ahead, left: gp_Vec = left) -> gp_Pnt:
            return point.Translated(ahead.Multiplied(into).Added(up.Multiplied(-down))
                                    .Added(left.Multiplied(side)))

        spots = [(down, side * (across - slack)) for down in (
            (foot + below) / 2, below + length - slack) for side in (-1.0, 0.0, 1.0)]
        if not all(filled(at(slack, *spot)) and not filled(at(-slack, *spot)) for spot in spots):
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"no flat wall stands at place {pid!r}, at {_at(point)}, where the hook's arm "
                f"comes down: the place lies on a wall that goes {below + length:.6g} mm down "
                f"from the interface and is {2 * across:.6g} mm wide there, and points into it; "
                "move the place onto the wall, turn it, or make the hook shorter or narrower",
                reference=reference)
        rim = at(foot / 2, 0.0)
        if not _inside(faces, rim):
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"place {pid!r} at {_at(point)} is not on the edge of the face the hook comes "
                "past; choose the face of this part that meets the other one", reference=reference)
        pocket, made = _prism(fid, f"catch at {pid!r}", [
            (at(-slack, below, -across), None, "side[back]"),
            (at(-slack, below, across), None, "side[left]"),
            (at(-slack, below + length, across), None, "side[front]"),
            (at(-slack, below + length, -across), None, "side[right]"),
        ], ahead.Multiplied(depth + slack))
        del made["start"]
        made["floor"] = made.pop("end")
        edge, cut = _prism(fid, f"catch at {pid!r}", [
            (at(-slack, -slack, -across), None, None),
            (at(foot + slack, -slack, -across), None, "chamfer"),
            (at(-slack, foot + slack, -across), None, None),
        ], left.Multiplied(2 * across))
        made["chamfer"] = cut["chamfer"]
        for role, role_faces in made.items():
            names.add(f"{fid}[{pid}].{role}", role_faces)
        tools += [pocket, edge]
        anchors.append(Anchor(f"{fid}[{pid}]", rim, normal, kind="snap_catch"))
    combine(replay, fid, f.get("body", "main"), "cut", _compound(tools), names, anchors=anchors)


SPLIT_ENDS = ("plug", "socket")


def _corners(f: dict[str, Any]) -> list[tuple[list[float], list[float] | None, str | None]]:
    """The outline the core sent: each corner's place and an arc's middle,
    along the way the feature points and up the face's normal, and the role
    of the face its edge sweeps."""
    corners = []
    for corner in f["outline"]:
        places = [corner["at_mm"], corner.get("via_mm")]
        for place in places[: 1 if places[1] is None else 2]:
            if not (isinstance(place, list) and len(place) == 2
                    and all(isinstance(c, (int, float)) and math.isfinite(c) for c in place)):
                raise RebuildError("INVALID_INPUT", f["id"],
                                   "an outline's corner is a place: two finite numbers in mm")
        corners.append((places[0], places[1], corner.get("role")))
    if len(corners) < 3:
        raise RebuildError("INVALID_INPUT", f["id"], "an outline has three corners or more")
    return corners


def _trimmed(fid: str, what: str, solid: TopoDS_Shape, names: Names,
             faces: list[TopoDS_Face], rise: gp_Vec) -> tuple[TopoDS_Shape, Names]:
    """`solid` cut to the outline of the `faces` it stands on, which are
    swept along `rise`, past its top. The faces the outline cuts are named
    `outer`: they go on where the sides of the part end."""
    skins = Names()
    columns = []
    for face in faces:
        column = BRepPrimAPI_MakePrism(face, rise)
        column.Build()
        if not column.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
        ends = (column.FirstShape(), column.LastShape())
        skins.add("outer", [side for side in faces_of(column.Shape())
                            if not any(side.IsSame(end) for end in ends)])
        columns.append(column.Shape())
    common = BRepAlgoAPI_Common()
    common.SetArguments(_shapes([solid]))
    common.SetTools(_shapes(columns))
    common.Build()
    if not common.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    kept = common.Shape()
    if not subshapes(kept, TopAbs_SOLID):
        raise RebuildError("INVALID_INPUT", fid, f"{what} lies off the face it stands on")
    for part in (names, skins):
        part.carry(BuilderHistory(common), kept, fid)
    names.absorb(skins)
    names.lost.clear()
    return kept, names


def do_split_joint(replay: Replay, f: dict[str, Any]) -> None:
    """One end of a joint between the pieces of a split part, at each point
    of a planar face (F-507).

    The points lie in the face's frame, as a hole's do, and each points
    `toward_deg` from the frame's x axis. The core draws the profile: its
    `outline` lies in the plane of that direction and the face's normal, and
    is swept square to both, `length_mm` long with its middle at the point
    and `extend_mm` past each end. End `plug` adds the profile, and with
    `trim` only what lies over the face it stands on; end `socket` cuts it.
    Each face is named after its corner's `role`, `f[<id>].<role>`, the ends
    of the run `.start` and `.end`, and the sides a trimmed plug shares with
    its part `.outer`.

    With `turned`, the outline is half a section instead, from the axis
    outward, and is turned about the face's normal through the point.

    At an interface (F-118) the points and the ways they point are the
    interface's.
    """
    fid = f["id"]
    end = f.get("end")
    if end not in SPLIT_ENDS:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a split joint's end is one of {', '.join(SPLIT_ENDS)}, not {end!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = planar_frame(faces, fid, on["face"])
    extend = f.get("extend_mm", 0.0)
    if not isinstance(extend, (int, float)) or isinstance(extend, bool) or extend < 0:
        raise RebuildError("INVALID_INPUT", fid, "extend_mm must be a length of zero or more")
    turned = f.get("turned", False)
    length = 0.0 if turned else _length(f, "length_mm")
    corners = _corners(f)
    plug = end == "plug"
    out = 1.0 if plug else -1.0
    normal = gp_Dir(*frame.normal)
    if "seat" in f:
        places = _pointed(replay, f, frame, on["face"], "a joint")
    else:
        places = [(p["id"], frame.point(p["at_mm"]), _ahead(frame, p["toward_deg"], fid))
                  for p in f["points"]]
    names = Names()
    tools: list[TopoDS_Shape] = []
    anchors: list[Anchor] = []
    solids = len(subshapes(body.shape, TopAbs_SOLID))
    for spec, (pid, point, ahead) in zip(f["points"], places, strict=True):
        what = f"the {end} at {pid!r}"
        if not _inside(faces, point):
            raise RebuildError(
                "INVALID_INPUT", fid,
                f"point {pid!r} at {_at(point)} lies off the face the joint is on",
                reference=on["face"])
        up = gp_Vec(normal).Multiplied(out)
        left = gp_Vec(normal).Crossed(ahead)
        leans = spec.get("sloped")
        slope = _slope(f, leans)
        past = [slope.extend if slope is not None and leans == end_ else float(extend)
                for end_ in RUN_ENDS]
        base = point.Translated(left.Multiplied(-length / 2 - past[0]))

        def at(place: list[float], base: gp_Pnt = base, ahead: gp_Vec = ahead,
               up: gp_Vec = up) -> gp_Pnt:
            return base.Translated(ahead.Multiplied(place[0]).Added(up.Multiplied(place[1])))

        if turned:
            solid, made = _turned(fid, what, point, gp_Dir(up), gp_Dir(ahead),
                                  [(place[0], place[1], role) for place, _, role in corners])
        else:
            solid, made = _prism(
                fid, what,
                [(at(place), None if via is None else at(via), role)
                 for place, via, role in corners],
                left.Multiplied(length + sum(past)))
        swept = Names()
        for role, role_faces in made.items():
            swept.add(role, role_faces)
        if f.get("trim", False):
            top = max(place[1] for corner in corners for place in corner[:2] if place is not None)
            solid, swept = _trimmed(fid, what, solid, swept, faces, up.Multiplied(top + 1.0))
        if slope is not None:
            away = left.Multiplied(-1.0 if leans == "start" else 1.0)
            solid, swept = _sloped(fid, what, solid, swept, leans, slope,
                                   point.Translated(away.Multiplied(length / 2)), away, ahead, up)
        for role, role_faces in swept.faces.items():
            names.add(f"{fid}[{pid}].{role}", role_faces)
        tools.append(solid)
        floor = f"{fid}[{pid}].floor"
        anchors.append(Anchor(f"{fid}[{pid}]", point, normal,
                              None if plug or floor not in names.faces else floor,
                              kind="split_joint"))
    combine(replay, fid, body_name, "add" if plug else "cut", _compound(tools), names,
            anchors=anchors)
    body = replay.body(body_name, fid)
    if plug and len(subshapes(body.shape, TopAbs_SOLID)) > solids:
        raise RebuildError("INVALID_INPUT", fid,
                           "the joint does not touch the part everywhere: it would add a loose "
                           "solid")
    _floors_kept(body, anchors, fid)


TEXT_STYLES = ("engraved", "raised")

# How much of a letter's area may lie off its face, or its floor be missing,
# before it counts: a thousandth of it, far above what the kernel loses.
LETTER_SHARE = 1e-3
# A text stands upright on a face within 45 degrees of the vertical, a 45
# degree chamfer included: what the wall checks call a wall. This is how far
# up or down the normal of such a face points at most.
WALL_NORMAL_UP = math.sin(math.radians(45.0)) + 1e-9


def _area(shapes: Sequence[TopoDS_Shape]) -> float:
    """The area of `shapes`, in mm^2."""
    total = 0.0
    for shape in shapes:
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(shape, props)
        total += abs(props.Mass())
    return total


def do_text(replay: Replay, f: dict[str, Any]) -> None:
    """Text on a planar face, cut into it or raised on it (ACW-99).

    The core draws the letters, so nothing here knows a font (AD-04, NF-09):
    each of `letters` has its `char` and its `pieces`, a piece an outline
    and the holes in it, round the text's point `at_mm` in the face's frame.
    Style `engraved` cuts them `depth_mm` deep, and their sides are `f.wall`
    and their floors `f.floor`; style `raised` stands them `depth_mm` out of
    the face, with the sides `f.outer` and the tops `f.top`. Every letter
    must lie inside the face, and an engraved one must keep its floor.

    `mirrored` is the plane that a later `mirror_image` mirrors the part in:
    the letters are drawn so that they read right after it.
    """
    fid = f["id"]
    style = f.get("style")
    if style not in TEXT_STYLES:
        raise RebuildError("INVALID_INPUT", fid,
                           f"a text is {' or '.join(TEXT_STYLES)}, not {style!r}")
    body_name = f.get("body", "main")
    body = replay.body(body_name, fid)
    on = f["on"]
    faces = replay.named(body, on["face"], _expect(on, fid), fid)
    frame = _upright(planar_frame(faces, fid, on["face"]), f["at_mm"])
    raised = style == "raised"
    depth = _length(f, "depth_mm")
    sweep = direction(frame, depth if raised else -depth)
    turn = math.radians(f["angle_deg"])
    along = gp_Dir(gp_Vec(*frame.x).Multiplied(math.cos(turn)).Added(
        gp_Vec(*frame.y).Multiplied(math.sin(turn))))
    sides = f"{fid}.{'outer' if raised else 'wall'}"
    names = Names()
    tools: list[TopoDS_Shape] = []
    drawn: list[tuple[str, list[TopoDS_Face]]] = []
    lines = (_read_mirrored(frame, along, f["letters"], f["mirrored"]) if "mirrored" in f
             else frame)
    for letter in f["letters"]:
        pieces = [_piece(fid, lines, letter["char"], piece) for piece in letter["pieces"]]
        for piece in pieces:
            prism = BRepPrimAPI_MakePrism(piece, sweep)
            prism.Build()
            if not prism.IsDone():
                raise _no_letter(fid, letter["char"])
            start, end = prism.FirstShape(), prism.LastShape()
            names.add(f"{fid}.{'top' if raised else 'floor'}", [TopoDS.Face(end)])
            names.add(sides, [side for side in faces_of(prism.Shape())
                              if not side.IsSame(start) and not side.IsSame(end)])
            tools.append(prism.Shape())
        drawn.append((letter["char"], pieces))
    if not tools:
        raise RebuildError("INVALID_INPUT", fid, "the text has no letters")
    letters = Letters(fid, drawn, gp_Dir(*frame.normal), along, sides, depth,
                      None if raised else f"{fid}.floor")
    what = f"the text {fid!r}"
    _on_face(fid, what, letters, faces, on["face"])
    combine(replay, fid, body_name, "add" if raised else "cut", _compound(tools), names)
    replay.copies[-1].letters = letters
    _letters_kept(replay.body(body_name, fid), letters, fid, what)


def _upright(frame: Frame, at: list[float]) -> Frame:
    """The frame a text is drawn in, round its point `at` of the face's
    `frame`. On a wall it stands upright: its lines run level, and up is as
    far up the part as the wall allows, however the wall leans. On any other
    face, such as a top that slopes a little, it runs along the frame's first
    axis (Appendix B, 4.3)."""
    point = frame.point(at)
    origin = (point.X(), point.Y(), point.Z())
    n = frame.normal
    if abs(n[2]) > WALL_NORMAL_UP:
        return Frame(origin, frame.x, frame.y, n)
    level = math.hypot(n[0], n[1])
    x = (-n[1] / level, n[0] / level, 0.0)
    y = (-n[2] * x[1], n[2] * x[0], level)
    return Frame(origin, x, y, n)


def _read_mirrored(frame: Frame, along: gp_Dir, letters: list[dict[str, Any]],
                   plane: str) -> Frame:
    """The frame to draw a text's `letters` in, whose lines run `along` in
    `frame`, so that they read right in the mirror image in `plane`.

    The letters are turned over in the room they take, from left to right or
    from top to bottom, whichever leaves the text in the image running and
    standing the way it does here: a wall's stays upright, and one on a deck
    reads from the same side of the car."""
    across = gp_Dir(*frame.normal).Crossed(along)
    through = gp_Dir(*base_frame(plane, 0.0).normal)
    over = across if abs(across.Dot(through)) > abs(along.Dot(through)) + SQUARE_RAD else along
    way = (over.X(), over.Y(), over.Z())
    reach = [gp_Vec(gp_Pnt(*frame.origin), frame.point(at)).Dot(gp_Vec(over))
             for letter in letters for piece in letter["pieces"]
             for at in _corners_of(piece["outline"])]
    shift = min(reach, default=0.0) + max(reach, default=0.0)

    def turned(axis: tuple[float, float, float]) -> tuple[float, float, float]:
        far = 2 * sum(a * w for a, w in zip(axis, way, strict=True))
        return axis[0] - far * way[0], axis[1] - far * way[1], axis[2] - far * way[2]

    o, n = frame.origin, frame.normal
    # Turned over, the axes make a frame that looks the other way.
    return Frame((o[0] + shift * way[0], o[1] + shift * way[1], o[2] + shift * way[2]),
                 turned(frame.x), turned(frame.y), (-n[0], -n[1], -n[2]))


def _corners_of(loop: dict[str, Any]) -> list[list[float]]:
    """The points a letter's outline runs through: the ends of its lines, and
    the ends and the middles of its arcs."""
    return [loop["from_mm"], *(curve[i:i + 2] for curve in loop["curves"]
                               for i in range(0, len(curve), 2))]


def _no_letter(fid: str, char: str) -> RebuildError:
    return RebuildError("KERNEL_FAILED", fid, f"the kernel made no letter {char!r}")


def _piece(fid: str, frame: Frame, char: str, piece: dict[str, Any]) -> TopoDS_Face:
    """One piece of a letter as a flat face: its outline with its holes."""
    what = f"letter {char!r}"
    maker = BRepBuilderAPI_MakeFace(frame.plane(), _loop(fid, frame, piece["outline"], what), True)
    for hole in piece["holes"]:
        maker.Add(_loop(fid, frame, hole, what))
    if not maker.IsDone():
        raise _no_letter(fid, char)
    return maker.Face()


def _loop(fid: str, frame: Frame, loop: dict[str, Any], what: str = "outline") -> TopoDS_Wire:
    """An outline the core drew, of a letter or a gear: lines, given by their
    end, and arcs, by a point on them and their end, each from where the last
    one stopped. `what` names it where the kernel cannot make it."""
    wire = BRepBuilderAPI_MakeWire()
    at = start = frame.point(loop["from_mm"])
    curves = loop["curves"]
    for i, curve in enumerate(curves):
        # The last curve comes back to the first point itself.
        to = start if i == len(curves) - 1 else frame.point(curve[-2:])
        if len(curve) == 2:
            edge = BRepBuilderAPI_MakeEdge(at, to)
        else:
            arc = GC_MakeArcOfCircle(at, frame.point(curve[:2]), to)
            if not arc.IsDone():
                raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
            edge = BRepBuilderAPI_MakeEdge(arc.Value())
        if not edge.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
        wire.Add(edge.Edge())
        at = to
    if not wire.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel made no {what}")
    return wire.Wire()


def _copy_on_face(fid: str, what: str, letters: Letters, body: Body, body_name: str) -> None:
    """Stop where a copy of a text does not lie wholly on the faces of its
    body that lie in its plane and face its way."""
    at = BRepAdaptor_Surface(letters.drawn[0][1][0]).Plane().Location()
    faces = []
    for face in faces_of(body.shape):
        plane = plane_of(face)
        if plane is None:
            continue
        if (gp_Dir(*outward_normal(face, plane)).IsEqual(letters.normal, 1e-9)
                and plane.Distance(at) <= PLACE_MM):
            faces.append(face)
    if not faces:
        raise RebuildError("INVALID_INPUT", fid,
                           f"{what} lands outside every face of body {body_name!r} that faces "
                           "its way")
    _on_face(fid, what, letters, faces, None)


def _on_face(fid: str, what: str, letters: Letters, faces: list[TopoDS_Face],
             reference: str | None) -> None:
    """Stop where a letter reaches past the face, or lies over a hole in it:
    a raised one would hang in the air, and a cut one lose its shape. Text
    longer than its face says how long both are."""
    pieces = [piece for _, drawn in letters.drawn for piece in drawn]
    if _area([_covered(pieces, faces)]) >= _area(pieces) * (1 - LETTER_SHARE):
        return
    off = [char for char, drawn in letters.drawn
           if _area([_covered(drawn, faces)]) < _area(drawn) * (1 - LETTER_SHARE)]
    up = letters.normal.Crossed(letters.along)
    long, high = (_extent(pieces, way) for way in (letters.along, up))
    face_long, face_high = (_extent(faces, way) for way in (letters.along, up))
    size = f"{what} is {long:.4g} mm wide and {high:.4g} mm high"
    if long > face_long or high > face_high:
        raise RebuildError(
            "INVALID_INPUT", fid,
            f"{size}, and its face only {face_long:.4g} mm by {face_high:.4g} mm along it; "
            "make the text smaller or shorter, or turn it", reference=reference)
    raise RebuildError(
        "INVALID_INPUT", fid,
        f"{size}, and {_these(off)} past the edge of its face or over a hole in it; move the "
        "text, turn it or make it smaller", reference=reference)


def _these(chars: list[str]) -> str:
    if len(chars) == 1:
        return f"its letter {chars[0]!r} reaches"
    return f"its letters {', '.join(repr(c) for c in chars)} reach"


def _covered(pieces: list[TopoDS_Face], faces: list[TopoDS_Face]) -> TopoDS_Shape:
    """What of `pieces` lies on `faces`, which lie in one plane with them."""
    common = BRepAlgoAPI_Common()
    common.SetArguments(_shapes(list(pieces)))
    common.SetTools(_shapes(list(faces)))
    common.Build()
    if not common.IsDone():
        raise Standard_Failure("the letters could not be laid on the face")
    return common.Shape()


def _extent(faces: Sequence[TopoDS_Shape], way: gp_Dir) -> float:
    """How far `faces` reach along `way`."""
    trsf = gp_Trsf()
    trsf.SetTransformation(gp_Ax3(gp_Pnt(), way))
    box = box_of([BRepBuilderAPI_Transform(_compound(list(faces)), trsf, True).Shape()])
    return box.CornerMax().Z() - box.CornerMin().Z()


def do_gear(replay: Replay, f: dict[str, Any]) -> None:
    """A spur gear, printed with a body or bought (F-410).

    The core draws the outline of the teeth and sizes the bore, so nothing
    here knows a tooth form (AD-04): `outline` is lines and arcs round the
    gear's axis, and `bore` the diameter of its hole and, for a shaft with a
    flat, the width across that flat. The gear stands on `on` as a component
    does, and `reverse` builds it into the plane.

    Its first face is `f.start`, the other `f.end`, the sides of its teeth
    are all `f.teeth`, and the bore is `f.bore` with the flat `f.flat`. A
    `bought` gear is a reference beside the bodies.
    """
    fid = f["id"]
    base = _standing(replay, f["on"], fid)
    normal = gp_Dir(*base.normal)
    along = gp_Dir(*base.x).Rotated(gp_Ax1(gp_Pnt(*base.origin), normal),
                                    math.radians(f.get("turn_deg", 0.0)))
    across = normal.Crossed(along)
    at = base.point(f["at_mm"]).Translated(gp_Vec(normal).Multiplied(f.get("offset_mm", 0.0)))
    frame = Frame((at.X(), at.Y(), at.Z()), (along.X(), along.Y(), along.Z()),
                  (across.X(), across.Y(), across.Z()), base.normal)
    maker = BRepBuilderAPI_MakeFace(frame.plane(), _loop(fid, frame, f["outline"]), True)
    if "bore" in f:
        maker.Add(_bore(fid, frame, f["bore"]))
    if not maker.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, "the kernel made no face of the gear")
    face = maker.Face()
    width = _length(f, "width_mm")
    prism = BRepPrimAPI_MakePrism(face, direction(frame, -width if f.get("reverse", False) else width))
    prism.Build()
    if not prism.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, "the kernel made no gear")
    solid = prism.Shape()
    names = Names()
    names.add(f"{fid}.start", [prism.FirstShape()])
    names.add(f"{fid}.end", [prism.LastShape()])
    teeth = BRepTools.OuterWire_s(face)
    names.add(f"{fid}.teeth",
              [side for edge in _edges(teeth) for side in listed(prism.Generated(edge))])
    for wire in subshapes(face, TopAbs_WIRE):
        if not wire.IsSame(teeth):
            for edge in _edges(wire):
                round_ = BRepAdaptor_Curve(edge).GetType() == GeomAbs_Circle
                names.add(f"{fid}.{'bore' if round_ else 'flat'}", listed(prism.Generated(edge)))
    if f.get("bought", False):
        _stand(replay, fid, [solid], names)
        return
    body = f.get("body", "main")
    combine(replay, fid, body, f["operation"], solid, names, copyable=False)
    replay.body(body, fid).teeth.append(f"{fid}.teeth")


def _bore(fid: str, frame: Frame, bore: dict[str, Any]) -> TopoDS_Wire:
    """The outline of a gear's bore: a circle, or for a shaft with a flat the
    rest of one, closed by a line on the side of the frame's first axis. It
    runs clockwise, as a hole's outline does."""
    radius = _length(bore, "diameter_mm") / 2
    across = bore.get("across_flat_mm")
    if across is None:
        axes = gp_Ax2(gp_Pnt(*frame.origin), gp_Dir(*frame.normal).Reversed(), gp_Dir(*frame.x))
        edge = BRepBuilderAPI_MakeEdge(gp_Circ(axes, radius))
        return BRepBuilderAPI_MakeWire(edge.Edge()).Wire()
    flat = across - radius
    if not 0 < flat < radius:
        raise RebuildError("INVALID_INPUT", fid, "the flat of the bore lies between its middle "
                           "and its wall")
    half = math.sqrt(radius * radius - flat * flat)
    return _loop(fid, frame, {
        "from_mm": [flat, -half], "curves": [[-radius, 0.0, flat, half], [flat, -half]]})


def _letters_kept(body: Body, letters: Letters, fid: str, what: str) -> None:
    """Notes the letters' sides on the body. Stops where an engraved letter
    lost its floor: the part is thinner there than the letter is deep, or
    hollow under it."""
    body.letter_sides[letters.sides] = letters.depth_mm
    if letters.floor is None:
        return
    drawn = _area([piece for _, pieces in letters.drawn for piece in pieces])
    if _area(body.names.faces.get(letters.floor, [])) < drawn * (1 - LETTER_SHARE):
        raise RebuildError(
            "INVALID_INPUT", fid,
            f"{what} runs out of the part: the part is thinner there than the text is deep; "
            "make the text shallower or the part thicker")


HANDLERS: dict[str, Callable[[Replay, dict[str, Any]], None]] = {
    "sketch": do_sketch,
    "extrude": do_extrude,
    "revolve": do_revolve,
    "loft": do_loft,
    "sweep": do_sweep,
    "fillet": do_fillet,
    "chamfer": do_chamfer,
    "shell": do_shell,
    "boolean": do_boolean,
    "pattern": do_pattern,
    "mirror": do_mirror,
    "hole": do_hole,
    "standard_part": do_standard_part,
    "component": do_component,
    "import": do_import,
    "pin": do_pin,
    "alignment_pin": do_pin,
    "dovetail": do_dovetail,
    "snap_fit": do_snap_fit,
    "split_joint": do_split_joint,
    "text": do_text,
    "gear": do_gear,
    "mirror_image": do_mirror_image,
    "cut_piece": do_cut_piece,
}


# ---- The whole part --------------------------------------------------------


def _centre(props: GProp_GProps) -> list[float]:
    """The centre of a body's volume or surface, in mm."""
    centre = props.CentreOfMass()
    return [centre.X(), centre.Y(), centre.Z()]


def _inertia(props: GProp_GProps) -> list[float]:
    """The inertia tensor about the centre, along the model's axes, for a
    density of 1: Ixx, Iyy, Izz, Ixy, Ixz, Iyz. The kernel gives the
    products with their sign as a tensor holds them, Ixy = -∫xy."""
    m = props.MatrixOfInertia()
    return [m.Value(1, 1), m.Value(2, 2), m.Value(3, 3),
            m.Value(1, 2), m.Value(1, 3), m.Value(2, 3)]


def measure(shape: TopoDS_Shape) -> dict[str, Any]:
    """Volume, area, bounding box and topology counts of a body, and what
    the mass estimate needs (F-600): the centre and the inertia of the
    volume, and of the surface, each for a density of 1. The core weighs
    them with the material's density, the walls and the infill."""
    volume, area = volume_of(shape), area_of(shape)
    box = box_of([shape])
    low, high = box.CornerMin(), box.CornerMax()
    xmin, ymin, zmin = low.X(), low.Y(), low.Z()
    xmax, ymax, zmax = high.X(), high.Y(), high.Z()
    return {
        "volume_mm3": volume.Mass(),
        "area_mm2": area.Mass(),
        "bbox_mm": {
            "min": [xmin, ymin, zmin],
            "max": [xmax, ymax, zmax],
            "size": [xmax - xmin, ymax - ymin, zmax - zmin],
        },
        "solids": len(subshapes(shape, TopAbs_SOLID)),
        "faces": len(faces_of(shape)),
        "edges": len(edges_of(shape)),
        "centre_mm": _centre(volume),
        "inertia_mm5": _inertia(volume),
        "area_centre_mm": _centre(area),
        "area_inertia_mm4": _inertia(area),
    }


def _made_by(fid: str, replay: Replay) -> list[str]:
    prefixes = (f"{fid}.", f"{fid}[")
    return sorted({
        name for body in replay.solids() for name in body.names.faces
        if name.startswith(prefixes)
    })


# A state is written to the disk when the features since the last one that
# was took this long, in seconds. What is built again faster than that costs
# more to write and to read than it saves.
SAVE_AFTER_S = 0.2


def replay(params: dict[str, Any]) -> tuple[Replay, list[dict[str, Any]]]:
    """Build every feature of `params` in order; the replay and what each made.

    It goes on after the last feature whose state is kept: that feature and
    all before it are the same as when it was kept. The state after every
    feature is kept in turn, except after a sketch, which is drawn again in
    less time than it takes to read a state. How long the features took
    decides only which states reach the disk, never what is built (NF-09).
    """
    features = params["features"]
    after = keys(features)
    state, start = Replay(), 0
    for i in range(len(features), 0, -1):
        kept = KEPT.get(after[i - 1])
        if kept is not None:
            state, start = Replay.resumed(kept, features[:i]), i
            break
    since = time.perf_counter()
    for i in range(start, len(features)):
        f = features[i]
        _build(state, i, f)
        if f["type"] != "sketch":
            now = time.perf_counter()
            save = now - since >= SAVE_AFTER_S
            KEPT.put(after[i], state.kept(), save=save)
            if save:
                since = now
    return state, state.features


def _states(features: list[dict[str, Any]]) -> Iterator[tuple[str, Replay]]:
    """The part as each feature but a sketch left it, with that feature. What
    the last `replay` kept is not built again."""
    after = keys(features)
    state = Replay()
    for i, f in enumerate(features):
        kept = KEPT.get(after[i]) if f["type"] != "sketch" else None
        if kept is None:
            _build(state, i, f)
        else:
            state = Replay.resumed(kept, features[:i + 1])
        if f["type"] != "sketch":
            yield f["id"], state


def _cuts_nothing(before: TopoDS_Shape, after: TopoDS_Shape) -> bool:
    """Whether a cut left the body as it was. Nearly every cut adds a face, so
    the volumes, which take the kernel long on a smooth body, are asked for
    only when it did not."""
    if len(subshapes(after, TopAbs_FACE)) > len(subshapes(before, TopAbs_FACE)):
        return False
    volume = _volume(before)
    return volume - _volume(after) <= max(CUT_MM3, volume * SHARE)


def _touches(state: Replay) -> Touches:
    return Touches(body.shape for body in state.bodies.values())


def _refuse_touching(finished: Replay, features: list[dict[str, Any]]) -> None:
    """Refuse the feature that left two sides of a body with nothing but an
    edge in common (F-101, ACW-197; `acw_geometry.touch`). The kernel calls
    such a body valid, so the part would rebuild and fail only when it is
    exported.

    The finished part is asked: two sides may touch for a moment, until a
    later feature joins them or cuts one away. The same goes for a helper
    body, which a `boolean` has yet to use up. The feature at fault is the
    first one after which they touch there all the way to the end."""
    part = finished.bodies.get("main")
    left = Touches(body.shape for body in ([part] if part else finished.bodies.values()))
    if not left:
        return
    # Points on those edges, with the feature each goes back to. An edge that
    # a later feature made longer has its middle on what came later, so the
    # middles of the edges on the way count as well.
    since: dict[Point, str] = {}
    for fid, state in _states(features):
        now = _touches(state)
        points = dict.fromkeys([*since, *left.middles, *now.middles]) if now else {}
        since = {point: since.get(point, fid) for point in points if now.hold(point)}
    since = {point: fid for point, fid in since.items() if left.hold(point)}
    made = set(since.values())
    first = next(i for i, f in enumerate(features) if f["id"] in made)
    fid = features[first]["id"]
    # That feature's own state again, for what the error says of the edge.
    state, _ = replay({"features": features[:first + 1]})
    from_it = [point for point, feature in since.items() if feature == fid]
    where, named, count = "", None, 0
    for body in state.bodies.values():
        now = Touches([body.shape])
        for i in sorted({i for point in from_it if (i := now.at(point)) is not None}):
            if not count:
                where = place(now.edges[i])
                named = reference(body.shape, body.names, now.edges[i], fid)
            count += 1
    along = f"an edge, {where}" if count == 1 else f"{count} edges, one of them {where}"
    raise RebuildError(
        "KERNEL_FAILED", fid,
        f"two sides of the part meet only along {along}, a joint without a width: let them "
        "overlap, or keep them apart", reference=named)


def _build(state: Replay, i: int, f: Any) -> None:
    """Build feature `i` of the part, `f`, on what `state` holds."""
    if not isinstance(f, dict):
        raise RebuildError("INVALID_INPUT", f"features[{i}]", "a feature is an object")
    fid = f.get("id", "?")
    kind = f.get("type")
    handler = HANDLERS.get(kind)  # type: ignore[arg-type]
    if handler is None:
        raise RebuildError("INVALID_INPUT", fid,
                           f"this worker build does not replay {kind!r} features yet")
    cut = state.bodies.get(f.get("body", "main")) if f.get("operation") == "cut" else None
    before = cut.shape if cut else None
    try:
        handler(state, f)
        for body in state.bodies.values():
            body.check(fid)
        idle = cut is not None and before is not None and _cuts_nothing(before, cut.shape)
        if kind != "sketch":
            state.settle(fid)
    except (RebuildError, MemoryError):  # Too little memory is no fault of the feature.
        raise
    except KeyError as err:
        raise RebuildError("INVALID_INPUT", fid, f"the request lacks {err}") from err
    except Standard_Failure as err:
        raise RebuildError("KERNEL_FAILED", fid, f"the kernel failed: {err}") from err
    except Exception as err:  # noqa: BLE001 - reported where the rebuild stopped
        raise RebuildError("KERNEL_FAILED", fid,
                           f"the worker failed: {type(err).__name__}: {err}") from err
    made = {"id": fid, "faces_made": _made_by(fid, state)}
    if fid in state.swings:
        made["swing"] = state.swings[fid]
    if fid in state.followed:
        made["guides"] = state.followed[fid]
    if idle:
        made["cuts_nothing"] = True
    state.features.append(made)


def _mesh(name: str, body: Body, folder: Path, made: dict[str, Mesh]) -> dict[str, Any]:
    """The `mesh` of the result of the body `name`, or the `mesh_error` that
    says why there is none. The reason names no path, which may hold a user
    name. The mesh itself goes to `made`."""
    try:
        mesh = tessellate(body.shape)
        made[name] = mesh
        handle = write(mesh, folder)
    except OSError as err:
        return {"mesh_error": f"the mesh could not be written: {err.strerror or type(err).__name__}"}
    except MemoryError:
        raise
    except Exception as err:  # noqa: BLE001 - a view never stops a rebuild
        return {"mesh_error": f"the mesh could not be made: {type(err).__name__}"}
    return {"mesh": {
        "handle": handle,
        "triangles": mesh.triangles,
        "faces": [body.names.names_of(face) for face in mesh.faces],
        # Which faces meet: the core names an edge by its two faces (F-110).
        "edges": [list(pair) for pair in mesh.edges],
    }}


def _reach(state: Replay, result: dict[str, Any], made: dict[str, Mesh]) -> list[float] | None:
    """How far the part of `result` reaches over the plate each way round, as
    it lies, when it is long enough for that to count (F-802). `made` holds the
    meshes there are already. A body that does not mesh leaves the part
    without, and then its box counts."""
    lies = result.get("orientation", {"up": (0.0, 0.0, 1.0)})
    if "up" not in lies or not state.bodies:
        return None
    boxes = [lies["bbox_mm"]] if "bbox_mm" in lies else \
        [body["bbox_mm"] for body in result["bodies"].values()]
    if all(max(box["max"][i] for box in boxes) - min(box["min"][i] for box in boxes) <= LONG_MM
           for i in (0, 1)):
        return None
    # orient.py builds on this module.
    from acw_geometry.orient import rotation  # noqa: PLC0415

    try:
        meshes = [made.get(name) or tessellate(body.shape)
                  for name, body in sorted(state.bodies.items())]
    except MemoryError:
        raise
    except Exception:  # noqa: BLE001 - what it says is a help, and stops no rebuild
        return None
    return reach_of([(mesh.points, mesh.stray_mm) for mesh in meshes], rotation(tuple(lies["up"])))


def _imports(state: Replay, folder: Path | None) -> dict[str, Any]:
    """The imported files of the part, each under its feature."""
    out = {}
    for fid, stands in sorted(state.imported.items()):
        try:
            out[fid] = stands.body().described(folder)
        except Unreadable as err:
            raise RebuildError("INVALID_INPUT", fid, str(err)) from err
    return out


def rebuild_part(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the features of `params` and describe the result. With a
    `mesh_dir`, each body's display mesh is written there and the body gains
    its handle and the names of its faces in the mesh's order. A mesh is a
    view, so one that cannot be made or written leaves `mesh_error` in its
    place and the rebuild still counts (AD-17). Too little memory is a
    `MemoryError` wherever it shows: it says nothing about the part.

    Standard parts are no bodies of the part: `standard_parts` describes
    them the same way, under the feature that placed them, when there are
    any (F-401). An imported file is described there too, with `imported`
    and without a volume, since it may be no solid (F-700).

    `frames` says beside a body's `names` which plane or axis each named
    face lies on, by which the core places the part (F-111).

    A feature that left two sides of a body touching along an edge stops the
    rebuild, and so does a fillet or a chamfer that left a face the export
    could not mesh, although the kernel calls both valid.

    A smooth loft's entry in `features` has its `swing`: how far its surface
    swings out where it does so most for the loft's thickness, and between
    which two profiles (`acw_geometry.swing`). Where that cannot be measured
    there is no `swing`, and the rebuild still counts.

    A cut that takes nothing away from its body has `cuts_nothing` in its
    entry: it lies beside the body, and the core says so.

    With an `orientation`, the result says beside the bodies as modeled how
    the part prints: which way is up and the box of the turned part, or why
    it cannot lie that way, which stops no rebuild (F-506). `reach_mm` says
    of a long part how far it reaches over the plate each way round, as it
    lies (F-802, `reach.py`).

    With a `cut`, the result describes the block it asks for in place of the
    part: the bodies as they lie on the plate, and nothing beside them
    (F-513, `cutout.py`)."""
    folder = mesh_folder(params["mesh_dir"]) if params.get("mesh_dir") is not None else None
    state, features = replay(params)
    _refuse_touching(state, params["features"])
    _refuse_open_blends(state)

    made: dict[str, Mesh] = {}

    def described(solids: dict[str, Body]) -> dict[str, Any]:
        out = {}
        for name, body in sorted(solids.items()):
            out[name] = {**measure(body.shape), "names": body.names.counts(),
                         "frames": frames(body.names)}
            if folder is not None:
                out[name].update(_mesh(name, body, folder, made))
        return out

    if "cut" in params:
        # cutout.py builds on this module.
        from acw_geometry.cutout import cut_out  # noqa: PLC0415

        return {"part": params["part"], "bodies": described(cut_out(state, params)),
                "features": features, "references": list(state.references.values())}
    result = {"part": params["part"], "bodies": described(state.bodies), "features": features,
              "references": list(state.references.values())}
    own = dict(made)
    if state.standard or state.imported:
        result["standard_parts"] = {**described(state.standard), **_imports(state, folder)}
    if params.get("orientation") is not None:
        # orient.py builds on this module.
        from acw_geometry import orient  # noqa: PLC0415

        result["orientation"] = orient.described(state, params["orientation"])
    reach = _reach(state, result, own)
    if reach is not None:
        result["reach_mm"] = reach
    return result
