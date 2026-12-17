"""Replay a small feature list through OCP, naming faces as features make them.

R0 spike code for ACW-17. The feature list is plain dicts, a stand-in for the
JSON feature graph of Appendix B. Every operation keeps its OCP builder, so
names can follow the kernel's history (see ``naming.py``).

A ``Resolver`` turns a reference into faces or edges. The history resolver is
the rule under test; ``IndexResolver`` and ``SignatureResolver`` are the two
common alternatives, kept to show how they fail.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any, Protocol

from build123d import CenterOf, Edge, Face, GeomType, Vector
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakeVertex,
    BRepBuilderAPI_MakeWire,
    BRepBuilderAPI_Transform,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
from OCP.collections import List_TopoDS_Shape
from OCP.gp import gp_Ax2, gp_Circ, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
from OCP.TopAbs import TopAbs_IN
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from naming import (
    BuilderHistory,
    EdgeRef,
    Names,
    Ref,
    RefError,
    ToolsHistory,
    edges_of,
    faces_of,
)

Feature = dict[str, Any]
OUTSIDE_MM = 1.0  # tools start this far outside the face they cut into
THROUGH_MM = 1000.0  # length of a through-hole tool


class KernelError(Exception):
    """An operation the kernel or the spike cannot do (KERNEL_FAILED)."""

    def __init__(self, feature: str, detail: str) -> None:
        super().__init__(f"KERNEL_FAILED in feature {feature!r}: {detail}")
        self.code = "KERNEL_FAILED"
        self.feature = feature
        self.detail = detail


class InputError(Exception):
    """A feature input that does not fit the model (INVALID_INPUT), such as a
    position that lies off the face it was placed on."""

    def __init__(self, feature: str, detail: str) -> None:
        super().__init__(f"INVALID_INPUT in feature {feature!r}: {detail}")
        self.code = "INVALID_INPUT"
        self.feature = feature
        self.detail = detail


# ---- Profiles and prisms --------------------------------------------------


@dataclass
class Profile:
    face: TopoDS_Face
    edges: dict[str, TopoDS_Edge]  # sketch edge id -> edge of the face


def _pnt(v: Vector) -> gp_Pnt:
    return gp_Pnt(v.X, v.Y, v.Z)


def polygon(
    loop: list[tuple[str, tuple[float, float]]], origin: Vector, u: Vector, v: Vector
) -> Profile:
    """A closed polygon. ``loop`` lists (edge id, start point); each edge ends
    where the next one starts. Edge ids come from the sketch, not the kernel."""
    points = [origin + u * x + v * y for _, (x, y) in loop]
    vertices = [BRepBuilderAPI_MakeVertex(_pnt(p)).Vertex() for p in points]
    edges: dict[str, TopoDS_Edge] = {}
    wire = BRepBuilderAPI_MakeWire()
    for i, (edge_id, _) in enumerate(loop):
        edge = BRepBuilderAPI_MakeEdge(vertices[i], vertices[(i + 1) % len(loop)]).Edge()
        edges[edge_id] = edge
        wire.Add(edge)
    return Profile(BRepBuilderAPI_MakeFace(wire.Wire(), True).Face(), edges)


def circle(edge_id: str, centre: Vector, normal: Vector, d_mm: float) -> Profile:
    axis = gp_Ax2(_pnt(centre), gp_Dir(normal.X, normal.Y, normal.Z))
    edge = BRepBuilderAPI_MakeEdge(gp_Circ(axis, d_mm / 2)).Edge()
    wire = BRepBuilderAPI_MakeWire(edge).Wire()
    return Profile(BRepBuilderAPI_MakeFace(wire, True).Face(), {edge_id: edge})


@dataclass
class Prism:
    solid: TopoDS_Shape
    start: TopoDS_Shape
    end: TopoDS_Shape
    side: dict[str, list[TopoDS_Shape]]  # sketch edge id -> generated faces


def prism(profile: Profile, along: Vector) -> Prism:
    builder = BRepPrimAPI_MakePrism(profile.face, gp_Vec(along.X, along.Y, along.Z))
    builder.Build()
    if not builder.IsDone():
        raise RuntimeError("prism failed")
    side = {eid: list(builder.Generated(edge)) for eid, edge in profile.edges.items()}
    return Prism(builder.Shape(), builder.FirstShape(), builder.LastShape(), side)


# ---- Resolvers ------------------------------------------------------------


class Resolver(Protocol):
    def faces(
        self, names: Names, solid: TopoDS_Shape, ref: Ref, feature: str
    ) -> list[TopoDS_Face]: ...
    def edges(
        self, names: Names, solid: TopoDS_Shape, ref: EdgeRef, feature: str
    ) -> list[TopoDS_Edge]: ...


class HistoryResolver:
    """The rule under test: names that follow the kernel's history."""

    def faces(self, names: Names, solid: TopoDS_Shape, ref: Ref, feature: str) -> list[TopoDS_Face]:
        return names.resolve(ref, feature)

    def edges(
        self, names: Names, solid: TopoDS_Shape, ref: EdgeRef, feature: str
    ) -> list[TopoDS_Edge]:
        return names.resolve_edges(ref, solid, feature)


@dataclass(frozen=True)
class Signature:
    kind: str
    direction: tuple[float, float, float]  # face normal or edge tangent
    centre: tuple[float, float, float]


def face_signature(face: TopoDS_Shape) -> Signature:
    f = Face(face)
    normal = f.normal_at() if f.geom_type == GeomType.PLANE else Vector(0, 0, 0)
    c = f.center(CenterOf.MASS)
    return Signature(str(f.geom_type), tuple(normal), tuple(c))


def edge_signature(edge: TopoDS_Shape) -> Signature:
    e = Edge(edge)
    return Signature(str(e.geom_type), tuple(e.tangent_at(0.5)), tuple(e.position_at(0.5)))


@dataclass
class Recording:
    """Indexes and signatures that a baseline rebuild resolved, per reference."""

    index: dict[tuple[str, str], list[int]] = field(default_factory=dict)
    signature: dict[tuple[str, str], list[Signature]] = field(default_factory=dict)


class RecordingResolver(HistoryResolver):
    """Resolves by history and records what index and signature it found."""

    def __init__(self) -> None:
        self.recording = Recording()

    def faces(self, names: Names, solid: TopoDS_Shape, ref: Ref, feature: str) -> list[TopoDS_Face]:
        found = super().faces(names, solid, ref, feature)
        all_faces = faces_of(solid)
        key = (feature, ref.name)
        self.recording.index[key] = [_index(all_faces, f) for f in found]
        self.recording.signature[key] = [face_signature(f) for f in found]
        return found

    def edges(
        self, names: Names, solid: TopoDS_Shape, ref: EdgeRef, feature: str
    ) -> list[TopoDS_Edge]:
        found = super().edges(names, solid, ref, feature)
        all_edges = edges_of(solid)
        key = (feature, ref.name)
        self.recording.index[key] = [_index(all_edges, e) for e in found]
        self.recording.signature[key] = [edge_signature(e) for e in found]
        return found


def _index(shapes: list[Any], shape: TopoDS_Shape) -> int:
    return next(i for i, s in enumerate(shapes) if s.IsSame(shape))


class IndexResolver(HistoryResolver):
    """Picks the face or edge at the index the baseline found. A reference
    the baseline never saw (a feature added later) resolves by history, as an
    index-based tool would pick it correctly when the user adds it."""

    def __init__(self, recording: Recording) -> None:
        self.recording = recording

    def faces(self, names: Names, solid: TopoDS_Shape, ref: Ref, feature: str) -> list[TopoDS_Face]:
        return self._pick(faces_of(solid), (feature, ref.name), feature, ref.name) or super().faces(
            names, solid, ref, feature
        )

    def edges(
        self, names: Names, solid: TopoDS_Shape, ref: EdgeRef, feature: str
    ) -> list[TopoDS_Edge]:
        return self._pick(edges_of(solid), (feature, ref.name), feature, ref.name) or super().edges(
            names, solid, ref, feature
        )

    def _pick(self, shapes: list[Any], key: tuple[str, str], feature: str, ref: str) -> list[Any]:
        if key not in self.recording.index:
            return []
        picked = []
        for i in self.recording.index[key]:
            if i >= len(shapes):
                raise RefError("REF_NOT_FOUND", feature, ref, f"index {i} out of range")
            picked.append(shapes[i])
        return picked


class SignatureResolver(HistoryResolver):
    """Picks the face or edge of the same kind and direction whose centre is
    nearest to the one the baseline found: the usual geometric fallback."""

    def __init__(self, recording: Recording) -> None:
        self.recording = recording

    def faces(self, names: Names, solid: TopoDS_Shape, ref: Ref, feature: str) -> list[TopoDS_Face]:
        key = (feature, ref.name)
        if key not in self.recording.signature:
            return super().faces(names, solid, ref, feature)
        candidates = [(f, face_signature(f)) for f in faces_of(solid)]
        return [
            self._nearest(candidates, s, feature, ref.name, signed=True)
            for s in self.recording.signature[key]
        ]

    def edges(
        self, names: Names, solid: TopoDS_Shape, ref: EdgeRef, feature: str
    ) -> list[TopoDS_Edge]:
        key = (feature, ref.name)
        if key not in self.recording.signature:
            return super().edges(names, solid, ref, feature)
        candidates = [(e, edge_signature(e)) for e in edges_of(solid)]
        return [
            self._nearest(candidates, s, feature, ref.name, signed=False)
            for s in self.recording.signature[key]
        ]

    @staticmethod
    def _nearest(
        candidates: list[tuple[Any, Signature]],
        want: Signature,
        feature: str,
        ref: str,
        signed: bool,
    ) -> Any:
        """Faces must face the same way (``signed``); an edge may run either way."""

        def same_direction(a: tuple[float, ...], b: tuple[float, ...]) -> bool:
            dot = sum(x * y for x, y in zip(a, b, strict=True))
            return a == b or abs((dot if signed else abs(dot)) - 1) < 1e-6

        same_kind = [
            (s, sig)
            for s, sig in candidates
            if sig.kind == want.kind and same_direction(sig.direction, want.direction)
        ]
        if not same_kind:
            raise RefError(
                "REF_NOT_FOUND", feature, ref, "no face or edge of the same kind and direction"
            )
        return min(same_kind, key=lambda c: math.dist(c[1].centre, want.centre))[0]


# ---- Rebuild ----------------------------------------------------------------


@dataclass
class Resolution:
    feature: str
    ref: str
    shapes: list[TopoDS_Shape]


@dataclass
class Rebuild:
    solid: TopoDS_Shape | None = None
    names: Names = field(default_factory=Names)
    resolutions: list[Resolution] = field(default_factory=list)
    error: RefError | KernelError | InputError | None = None
    unified: bool = True

    @property
    def valid(self) -> bool:
        return self.solid is not None and BRepCheck_Analyzer(self.solid).IsValid()


def rebuild(features: list[Feature], resolver: Resolver, unify: bool = True) -> Rebuild:
    """Replay ``features`` in order. Stops at the first failed feature."""
    out = Rebuild(unified=unify)
    for feature in features:
        try:
            OPERATIONS[feature["type"]](out, feature, resolver)
        except (RefError, KernelError, InputError) as err:
            out.error = err
            break
        except Exception as err:  # noqa: BLE001
            # OCP raises its own exception classes (StdFail_NotDone,
            # Standard_Failure, ...) with no common base. Any of them is a
            # kernel failure at this feature, never a crash of the replay.
            out.error = KernelError(feature["id"], f"{type(err).__name__}: {err}")
            break
    return out


def _resolve_faces(
    out: Rebuild, resolver: Resolver, feature: Feature, ref: Ref
) -> list[TopoDS_Face]:
    assert out.solid is not None
    faces = resolver.faces(out.names, out.solid, ref, feature["id"])
    out.resolutions.append(Resolution(feature["id"], ref.name, list(faces)))
    return faces


def _resolve_edges(
    out: Rebuild, resolver: Resolver, feature: Feature, ref: EdgeRef
) -> list[TopoDS_Edge]:
    assert out.solid is not None
    edges = resolver.edges(out.names, out.solid, ref, feature["id"])
    out.resolutions.append(Resolution(feature["id"], ref.name, list(edges)))
    return edges


def _plane(faces: list[TopoDS_Face], feature: str) -> tuple[Vector, Vector]:
    """Origin and outward normal of the plane the referenced faces lie on."""
    first = Face(faces[0])
    if first.geom_type != GeomType.PLANE:
        raise KernelError(feature, f"needs a planar face, got {first.geom_type}")
    normal = first.normal_at()
    for other in faces[1:]:
        f = Face(other)
        if f.geom_type != GeomType.PLANE or (f.normal_at() - normal).length > 1e-9:
            raise KernelError(feature, "referenced fragments are not coplanar")
    return first.center(CenterOf.MASS), normal


def _point_on(
    faces: list[TopoDS_Face], at: Any, origin: Vector, normal: Vector, feature: str
) -> Vector:
    """Where on the face plane a feature sits: ``"mid"`` is the face's centre,
    ``[x, y]`` is a point in part coordinates projected along Z."""
    if at == "mid":
        if len(faces) != 1:
            raise KernelError(feature, '"mid" needs exactly one face')
        return Face(faces[0]).center(CenterOf.MASS)
    if abs(abs(normal.Z) - 1) > 1e-9:
        raise KernelError(feature, "[x, y] positions need a face normal to Z")
    return Vector(at[0], at[1], origin.Z)


def _in_plane_axes(normal: Vector) -> tuple[Vector, Vector]:
    """Two axes in the face plane, by the rule of Appendix B, section 4.2: the
    part X axis projected onto the plane (Y if X is normal to it), and the
    normal crossed with that."""
    for axis in (Vector(1, 0, 0), Vector(0, 1, 0)):
        u = axis - normal * axis.dot(normal)
        if u.length > 1e-9:
            u = u.normalized()
            return u, normal.cross(u).normalized()
    raise ValueError("normal is zero")


def _require_on(point: Vector, faces: list[TopoDS_Face], feature: str, what: str) -> None:
    """Stop the rebuild if ``point`` is not inside one of the referenced faces.

    A face can be the right one while the position on it is not: after an
    upstream edit a point can fall into a slot, an earlier hole, or off the
    face's edge. That must fail loudly, never cut somewhere else.
    """
    p = gp_Pnt(point.X, point.Y, point.Z)
    if not any(BRepClass_FaceClassifier(f, p, 1e-7).State() == TopAbs_IN for f in faces):
        x, y, z = (round(c, 3) for c in point)
        raise InputError(feature, f"{what} at ({x}, {y}, {z}) lies off the referenced face")


def _apply_boolean(
    out: Rebuild, feature: str, op: Callable[[], Any], tools: list[tuple[str, TopoDS_Shape]]
) -> None:
    """Run a boolean, carry existing names through it, then name tool faces."""
    builder = op()
    builder.Build()
    if not builder.IsDone():
        raise KernelError(feature, "boolean failed")
    result = builder.Shape()
    out.names.carry(BuilderHistory(builder), result, feature)
    tool_names = Names()
    for name, face in tools:
        tool_names.add(name, [face])
    tool_names.carry(BuilderHistory(builder), result, feature)
    for name, faces in tool_names.faces.items():
        out.names.add(name, faces)
    out.solid = result
    if out.unified:
        _unify(out, feature)


def _unify(out: Rebuild, feature: str) -> None:
    """Merge coplanar faces as build123d's ``clean()`` does, carrying names."""
    assert out.solid is not None
    upgrader = ShapeUpgrade_UnifySameDomain(out.solid, True, True, True)
    upgrader.Build()
    result = upgrader.Shape()
    out.names.carry(ToolsHistory(upgrader.History()), result, feature)
    out.solid = result


def _cut(out: Rebuild, feature: str, tools: list[Prism], naming: list[dict[str, str]]) -> None:
    named: list[tuple[str, TopoDS_Shape]] = []
    for tool, roles in zip(tools, naming, strict=True):
        for role, name in roles.items():
            if role == "start":
                named.append((name, tool.start))
            elif role == "end":
                named.append((name, tool.end))
            else:  # side[<edge id>]
                eid = role[len("side[") : -1]
                named.extend((name, f) for f in tool.side[eid])

    def op() -> BRepAlgoAPI_Cut:
        builder = BRepAlgoAPI_Cut()
        args, tls = List_TopoDS_Shape(), List_TopoDS_Shape()
        args.Append(out.solid)
        for tool in tools:
            tls.Append(tool.solid)
        builder.SetArguments(args)
        builder.SetTools(tls)
        return builder

    _apply_boolean(out, feature, op, named)


# ---- Feature types ------------------------------------------------------


def op_extrude(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    """The first feature: a sketch loop on XY, extruded up."""
    profile = polygon(f["sketch"], Vector(0, 0, 0), Vector(1, 0, 0), Vector(0, 1, 0))
    p = prism(profile, Vector(0, 0, f["height_mm"]))
    out.solid = p.solid
    out.names.add(f"{f['id']}.bottom", [p.start])
    out.names.add(f"{f['id']}.top", [p.end])
    for eid, faces in p.side.items():
        out.names.add(f"{f['id']}.side[{eid}]", faces)
    out.names.bind(out.solid)


def op_boss(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    faces = _resolve_faces(out, resolver, f, f["on"])
    origin, normal = _plane(faces, f["id"])
    centre = _point_on(faces, f["at_mm"], origin, normal, f["id"])
    _require_on(centre, faces, f["id"], "boss centre")
    p = prism(circle("c", centre, normal, f["d_mm"]), normal * f["height_mm"])
    fid = f["id"]
    named = [(f"{fid}.top", p.end), (f"{fid}.bottom", p.start)]
    named += [(f"{fid}.side", s) for s in p.side["c"]]

    def op() -> BRepAlgoAPI_Fuse:
        return BRepAlgoAPI_Fuse(out.solid, p.solid)

    _apply_boolean(out, fid, op, named)


def _hole_tool(centre: Vector, normal: Vector, d_mm: float, depth: Any) -> Prism:
    length = THROUGH_MM if depth == "through" else depth + OUTSIDE_MM
    start = centre + normal * OUTSIDE_MM
    return prism(circle("c", start, normal, d_mm), normal * -length)


def op_hole(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    faces = _resolve_faces(out, resolver, f, f["on"])
    origin, normal = _plane(faces, f["id"])
    centre = _point_on(faces, f["at"], origin, normal, f["id"])
    _require_on(centre, faces, f["id"], "hole centre")
    tool = _hole_tool(centre, normal, f["d_mm"], f["depth_mm"])
    roles = {"side[c]": f"{f['id']}.wall"}
    if f["depth_mm"] != "through":
        roles["end"] = f"{f['id']}.floor"
    _cut(out, f["id"], [tool], [roles])


def op_hole_pattern(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    """A polar pattern of holes. Instance i is named ``<id>[i]`` by its place
    in the pattern, never by the order the kernel returns faces in."""
    faces = _resolve_faces(out, resolver, f, f["on"])
    origin, normal = _plane(faces, f["id"])
    centre = _point_on(faces, f["at"], origin, normal, f["id"])
    u, v = _in_plane_axes(normal)  # offsets stay in the face plane
    tools, naming = [], []
    for i in range(f["count"]):
        angle = 2 * math.pi * i / f["count"]
        point = centre + (u * math.cos(angle) + v * math.sin(angle)) * f["radius_mm"]
        _require_on(point, faces, f["id"], f"hole {i}")
        tools.append(_hole_tool(point, normal, f["d_mm"], f["depth_mm"]))
        naming.append({"side[c]": f"{f['id']}[{i}].wall", "end": f"{f['id']}[{i}].floor"})
    _cut(out, f["id"], tools, naming)


def op_hole_set(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    """Holes at a list of [x, y] points. Hole i is named ``<id>[i]`` by its
    place in the list."""
    faces = _resolve_faces(out, resolver, f, f["on"])
    origin, normal = _plane(faces, f["id"])
    tools, naming = [], []
    for i, at in enumerate(f["at"]):
        centre = _point_on(faces, at, origin, normal, f["id"])
        _require_on(centre, faces, f["id"], f"hole {i}")
        tools.append(_hole_tool(centre, normal, f["d_mm"], f["depth_mm"]))
        roles = {"side[c]": f"{f['id']}[{i}].wall"}
        if f["depth_mm"] != "through":
            roles["end"] = f"{f['id']}[{i}].floor"
        naming.append(roles)
    _cut(out, f["id"], tools, naming)


def op_slot(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    """A straight slot cut into a face, from one point to another."""
    faces = _resolve_faces(out, resolver, f, f["on"])
    origin, normal = _plane(faces, f["id"])
    a = _point_on(faces, f["from_mm"], origin, normal, f["id"])
    b = _point_on(faces, f["to_mm"], origin, normal, f["id"])
    # The ends may lie past the face's edges; the middle must be on it.
    _require_on((a + b) * 0.5, faces, f["id"], "slot middle")
    along = (b - a).normalized()
    across = normal.cross(along).normalized()
    half = f["width_mm"] / 2
    loop = [
        ("s_start", (0, -half)),
        ("s_right", ((b - a).length, -half)),
        ("s_end", ((b - a).length, half)),
        ("s_left", (0, half)),
    ]
    profile = polygon(loop, a + normal * OUTSIDE_MM, along, across)
    tool = prism(profile, normal * -(f["depth_mm"] + OUTSIDE_MM))
    roles = {"end": f"{f['id']}.floor"} | {
        f"side[{eid}]": f"{f['id']}.side[{eid}]" for eid, _ in loop
    }
    _cut(out, f["id"], [tool], [roles])


def op_fillet(out: Rebuild, f: Feature, resolver: Resolver) -> None:
    edges = _resolve_edges(out, resolver, f, f["edges"])
    builder = BRepFilletAPI_MakeFillet(out.solid)
    for edge in edges:
        builder.Add(f["r_mm"], edge)
    builder.Build()
    if not builder.IsDone():
        raise KernelError(f["id"], "fillet failed")
    result = builder.Shape()
    out.names.carry(BuilderHistory(builder), result, f["id"])
    out.names.add(f"{f['id']}.face", [g for e in edges for g in builder.Generated(e)])
    out.solid = result
    out.names.bind(result)


OPERATIONS: dict[str, Callable[[Rebuild, Feature, Resolver], None]] = {
    "extrude": op_extrude,
    "boss": op_boss,
    "hole": op_hole,
    "hole_pattern": op_hole_pattern,
    "hole_set": op_hole_set,
    "slot": op_slot,
    "fillet": op_fillet,
}


def place(part: Rebuild, offset: Vector) -> Rebuild:
    """Move a rebuilt part into the assembly. Names move with their faces."""
    assert part.solid is not None
    trsf = gp_Trsf()
    trsf.SetTranslation(gp_Vec(offset.X, offset.Y, offset.Z))
    mover = BRepBuilderAPI_Transform(part.solid, trsf, True)
    placed = Rebuild(solid=mover.Shape(), names=Names(dict(part.names.faces)))
    placed.names.carry(BuilderHistory(mover), placed.solid, "placement")
    return placed
