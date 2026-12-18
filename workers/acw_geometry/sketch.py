"""Sketches: their frame, their entities' edges and the faces of their loops.

A sketch lies on a base plane or a planar face (Appendix B, 4.2). Its frame
is fixed by rules, never by the kernel:

- On a base plane, the plane's first letter is the first axis and its
  second letter the second axis; the normal is their cross product. `XY`
  faces +Z, `XZ` faces −Y and `YZ` faces +X. An offset moves the plane along
  its normal.
- On a face, the origin is the part origin projected onto the face plane,
  the first axis is the part X axis projected onto the plane (the Y axis if
  X is normal to it), and the second axis is the face normal crossed with
  the first.

Each entity becomes one edge that keeps the entity's id. Entities that meet
share one vertex, so the loops they close are wires without any repair, and
the kernel's history can name every face swept from an edge after its
entity (Appendix B, 5.1, rule 2).
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakeVertex,
    BRepBuilderAPI_MakeWire,
)
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.GC import GC_MakeArcOfCircle
from OCP.GeomAbs import GeomAbs_Plane
from OCP.gp import gp_Ax2, gp_Ax3, gp_Circ, gp_Dir, gp_Pln, gp_Pnt, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.ShapeFix import ShapeFix_Face
from OCP.TopAbs import TopAbs_IN, TopAbs_REVERSED
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Vertex, TopoDS_Wire

from acw_geometry.errors import RebuildError

# Two sketch points closer than this are one point (mm).
JOIN_MM = 1e-6
# Shorter edges and smaller radii are refused (mm).
MIN_MM = 1e-4

Vec3 = tuple[float, float, float]

BASE_PLANES: dict[str, tuple[Vec3, Vec3]] = {
    "XY": ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0)),
    "XZ": ((1.0, 0.0, 0.0), (0.0, 0.0, 1.0)),
    "YZ": ((0.0, 1.0, 0.0), (0.0, 0.0, 1.0)),
}


def _cross(a: Vec3, b: Vec3) -> Vec3:
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _dot(a: Vec3, b: Vec3) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _scale(a: Vec3, k: float) -> Vec3:
    return (a[0] * k, a[1] * k, a[2] * k)


def _sub(a: Vec3, b: Vec3) -> Vec3:
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _unit(a: Vec3) -> Vec3:
    n = math.sqrt(_dot(a, a))
    return _scale(a, 1.0 / n)


@dataclass(frozen=True)
class Frame:
    """A sketch's origin and axes in part coordinates."""

    origin: Vec3
    x: Vec3
    y: Vec3
    normal: Vec3

    def point(self, uv: list[float]) -> gp_Pnt:
        """A sketch point in part coordinates."""
        u, v = uv
        o, x, y = self.origin, self.x, self.y
        return gp_Pnt(o[0] + u * x[0] + v * y[0], o[1] + u * x[1] + v * y[1],
                      o[2] + u * x[2] + v * y[2])

    def plane(self) -> gp_Pln:
        """The sketch plane, facing along the frame's normal."""
        return gp_Pln(gp_Ax3(gp_Pnt(*self.origin), gp_Dir(*self.normal), gp_Dir(*self.x)))

    def same_plane(self, other: Frame) -> bool:
        """Whether `other` lies on this frame's plane and faces the same way.

        Face frames follow from the plane alone (Appendix B, 4.2), so two
        pieces of one split face give the same frame.
        """
        d = _sub(self.origin, other.origin)
        n = _sub(self.normal, other.normal)
        return math.sqrt(_dot(d, d)) < JOIN_MM and math.sqrt(_dot(n, n)) < 1e-9


def base_frame(plane: str, offset_mm: float) -> Frame:
    """The frame of a base plane moved `offset_mm` along its normal."""
    x, y = BASE_PLANES[plane]
    normal = _cross(x, y)
    return Frame(_scale(normal, offset_mm), x, y, normal)


def outward_normal(face: TopoDS_Face, plane: gp_Pln) -> Vec3:
    """The outward normal of a planar face of a solid.

    A plane faces along its axis only when its frame is right-handed; a
    mirror leaves a left-handed one, which faces the other way. A face
    reversed in its solid faces against its plane.
    """
    d = plane.Axis().Direction()
    normal: Vec3 = (d.X(), d.Y(), d.Z())
    if not plane.Direct():
        normal = _scale(normal, -1.0)
    if face.Orientation() == TopAbs_REVERSED:
        normal = _scale(normal, -1.0)
    return normal


def face_frame(face: TopoDS_Face, feature: str, reference: str) -> Frame:
    """The frame of a sketch on a planar face, by the rules of Appendix B, 4.2."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Plane:
        raise RebuildError("INVALID_INPUT", feature, "a sketch needs a planar face",
                           reference=reference)
    plane = surface.Plane()
    normal = outward_normal(face, plane)
    loc = plane.Location()
    origin = _scale(normal, _dot((loc.X(), loc.Y(), loc.Z()), normal))
    x = _sub((1.0, 0.0, 0.0), _scale(normal, normal[0]))
    if math.sqrt(_dot(x, x)) < 1e-9:
        x = _sub((0.0, 1.0, 0.0), _scale(normal, normal[1]))
    x = _unit(x)
    return Frame(origin, x, _cross(normal, x), normal)


@dataclass
class Sketch:
    """A sketch's frame and one edge per entity, keyed by entity id."""

    id: str
    frame: Frame
    edges: dict[str, TopoDS_Edge] = field(default_factory=dict)
    points: dict[str, gp_Pnt] = field(default_factory=dict)


class _Vertices:
    """One vertex per distinct sketch point, so entities that meet share it."""

    def __init__(self) -> None:
        self.known: list[tuple[gp_Pnt, TopoDS_Vertex]] = []

    def at(self, p: gp_Pnt) -> TopoDS_Vertex:
        for q, vertex in self.known:
            if p.Distance(q) < JOIN_MM:
                return vertex
        vertex = BRepBuilderAPI_MakeVertex(p).Vertex()
        self.known.append((p, vertex))
        return vertex


def build_sketch(feature: dict[str, Any], frame: Frame) -> Sketch:
    """The edges and points of a resolved sketch feature."""
    fid = feature["id"]
    sketch = Sketch(fid, frame)
    vertices = _Vertices()
    for entity in feature["entities"]:
        eid = entity["id"]
        if "line" in entity:
            a = frame.point(entity["line"]["from_mm"])
            b = frame.point(entity["line"]["to_mm"])
            if a.Distance(b) < MIN_MM:
                raise RebuildError("INVALID_INPUT", fid, f"line {eid!r} has no length")
            maker = BRepBuilderAPI_MakeEdge(vertices.at(a), vertices.at(b))
        elif "arc" in entity:
            arc = entity["arc"]
            a, m, b = (frame.point(arc[k]) for k in ("from_mm", "through_mm", "to_mm"))
            curve = GC_MakeArcOfCircle(a, m, b)
            if not curve.IsDone():
                raise RebuildError("INVALID_INPUT", fid,
                                   f"arc {eid!r}: its three points lie on one line")
            maker = BRepBuilderAPI_MakeEdge(curve.Value(), vertices.at(a), vertices.at(b))
        elif "circle" in entity:
            circle = entity["circle"]
            r = circle["d_mm"] / 2
            if r < MIN_MM:
                raise RebuildError("INVALID_INPUT", fid, f"circle {eid!r} has no size")
            axis = gp_Ax2(frame.point(circle["centre_mm"]), gp_Dir(*frame.normal),
                          gp_Dir(*frame.x))
            maker = BRepBuilderAPI_MakeEdge(gp_Circ(axis, r))
        elif "point" in entity:
            sketch.points[eid] = frame.point(entity["point"]["at_mm"])
            continue
        else:
            raise RebuildError("INVALID_INPUT", fid, f"entity {eid!r} has no known kind")
        if not maker.IsDone():
            raise RebuildError("KERNEL_FAILED", fid, f"entity {eid!r} could not be made")
        sketch.edges[eid] = maker.Edge()
    return sketch


@dataclass
class Profile:
    """The faces a sketch's closed loops bound, and the entity of each edge."""

    faces: list[TopoDS_Face]
    edges: dict[str, TopoDS_Edge]


def _ends(edge: TopoDS_Edge) -> tuple[TopoDS_Vertex, TopoDS_Vertex]:
    first, last = TopoDS_Vertex(), TopoDS_Vertex()
    TopExp.Vertices_s(edge, first, last)
    return first, last


def _loops(sketch: Sketch, feature: str) -> list[list[str]]:
    """The sketch's entities grouped into closed loops, in sketch order."""
    ends = {eid: _ends(edge) for eid, edge in sketch.edges.items()}
    at_vertex: list[tuple[TopoDS_Vertex, list[str]]] = []
    for eid, (a, b) in ends.items():
        if a.IsSame(b):
            continue  # a circle closes on itself
        for v in (a, b):
            slot = next((s for s in at_vertex if s[0].IsSame(v)), None)
            if slot is None:
                at_vertex.append((v, [eid]))
            else:
                slot[1].append(eid)
    for vertex, eids in at_vertex:
        if len(eids) != 2:
            p = BRep_Tool.Pnt_s(vertex)
            where = f"({p.X():.4g}, {p.Y():.4g}, {p.Z():.4g})"
            raise RebuildError(
                "INVALID_INPUT", feature,
                f"sketch {sketch.id!r} is not closed: {len(eids)} entities meet at {where}"
                f" ({', '.join(eids)}); every point of a profile joins exactly two",
            )
    loops: list[list[str]] = []
    used: set[str] = set()
    for start in sketch.edges:
        if start in used:
            continue
        loop = [start]
        used.add(start)
        a, b = ends[start]
        current = b
        while not current.IsSame(a):
            slot = next(s for s in at_vertex if s[0].IsSame(current))
            nxt = next(e for e in slot[1] if e not in used)
            loop.append(nxt)
            used.add(nxt)
            na, nb = ends[nxt]
            current = nb if na.IsSame(current) else na
        loops.append(loop)
    return loops


def profile(sketch: Sketch, feature: str) -> Profile:
    """The faces of a sketch's closed loops; nested loops become holes.

    A loop inside an odd number of other loops is a hole in the smallest
    loop around it. Loops lie apart or one inside another: loops that cross
    or touch are refused, since the faces they would bound overlap. Point
    entities take no part.
    """
    if not sketch.edges:
        raise RebuildError("INVALID_INPUT", feature, f"sketch {sketch.id!r} has no curves")
    plane = sketch.frame.plane()
    loops = []
    firsts: list[str] = []
    for eids in _loops(sketch, feature):
        maker = BRepBuilderAPI_MakeWire()
        for eid in eids:
            maker.Add(sketch.edges[eid])
        if not maker.IsDone():
            raise RebuildError("KERNEL_FAILED", feature, f"loop {eids} could not be joined")
        wire = maker.Wire()
        face = BRepBuilderAPI_MakeFace(plane, wire, True).Face()
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(face, props)
        loops.append((wire, face, abs(props.Mass()), sketch.edges[eids[0]]))
        firsts.append(eids[0])

    for i in range(len(loops)):
        for j in range(i + 1, len(loops)):
            gap = BRepExtrema_DistShapeShape(loops[i][0], loops[j][0])
            if not gap.IsDone():
                raise RebuildError("KERNEL_FAILED", feature,
                                   f"sketch {sketch.id!r}: the gap between two loops failed")
            if gap.Value() < JOIN_MM:
                raise RebuildError(
                    "INVALID_INPUT", feature,
                    f"sketch {sketch.id!r}: the loops through {firsts[i]!r} and {firsts[j]!r}"
                    " cross or touch; loops lie apart or one inside the other",
                )

    def inside(inner: int, outer: int) -> bool:
        if loops[inner][2] >= loops[outer][2]:
            return False
        curve = BRepAdaptor_Curve(loops[inner][3])
        p = curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2)
        return BRepClass_FaceClassifier(loops[outer][1], p, 1e-7).State() == TopAbs_IN

    around = [[j for j in range(len(loops)) if j != i and inside(i, j)] for i in range(len(loops))]
    faces = []
    for i, (wire, _face, _area, _edge) in enumerate(loops):
        if len(around[i]) % 2:
            continue  # a hole
        maker = BRepBuilderAPI_MakeFace(plane, wire, True)
        for j in range(len(loops)):
            if len(around[j]) == len(around[i]) + 1 and i in around[j]:
                maker.Add(loops[j][0])
        fix = ShapeFix_Face(maker.Face())
        fix.FixOrientation()
        faces.append(fix.Face())
    return Profile(faces, dict(sketch.edges))


def path_wire(sketch: Sketch, feature: str) -> TopoDS_Wire:
    """A path sketch's curves as one open chain, for a sweep.

    The chain starts at the free end of the sketch's first curve: its `from`
    point when both ends are free. So the path's direction is the user's,
    never the kernel's.
    """
    if not sketch.edges:
        raise RebuildError("INVALID_INPUT", feature, f"path {sketch.id!r} has no curves")
    ends = {eid: _ends(edge) for eid, edge in sketch.edges.items()}
    at_vertex: list[tuple[TopoDS_Vertex, list[str]]] = []
    for eid, (a, b) in ends.items():
        if a.IsSame(b):
            raise RebuildError("INVALID_INPUT", feature,
                               f"path {sketch.id!r}: {eid!r} is closed; a path is open")
        for v in (a, b):
            slot = next((s for s in at_vertex if s[0].IsSame(v)), None)
            if slot is None:
                at_vertex.append((v, [eid]))
            else:
                slot[1].append(eid)
    if any(len(eids) > 2 for _, eids in at_vertex):
        raise RebuildError("INVALID_INPUT", feature,
                           f"path {sketch.id!r} branches; a path is one open chain")
    first = next(iter(sketch.edges))
    a, b = ends[first]
    free = [v for v, eids in at_vertex if len(eids) == 1]
    if any(a.IsSame(v) for v in free):
        current = a
    elif any(b.IsSame(v) for v in free):
        current = b
    else:
        raise RebuildError(
            "INVALID_INPUT", feature,
            f"path {sketch.id!r} is closed, or its first curve {first!r} is not at one end",
        )
    # Each curve with whether the chain runs against its own direction.
    chain: list[tuple[str, bool]] = []
    while True:
        slot = next(s for s in at_vertex if s[0].IsSame(current))
        nxt = next((e for e in slot[1] if all(e != c for c, _ in chain)), None)
        if nxt is None:
            break
        na, nb = ends[nxt]
        backwards = not na.IsSame(current)
        chain.append((nxt, backwards))
        current = na if backwards else nb
    if len(chain) != len(sketch.edges):
        raise RebuildError("INVALID_INPUT", feature,
                           f"path {sketch.id!r} is not one chain: its curves do not all join")
    maker = BRepBuilderAPI_MakeWire()
    for eid, backwards in chain:
        edge = sketch.edges[eid]
        maker.Add(TopoDS.Edge(edge.Reversed()) if backwards else edge)
    if not maker.IsDone():
        raise RebuildError("KERNEL_FAILED", feature, f"path {sketch.id!r} could not be joined")
    return maker.Wire()


def direction(frame: Frame, sense: float) -> gp_Vec:
    """The frame normal as a vector, scaled by `sense`."""
    n = frame.normal
    return gp_Vec(n[0] * sense, n[1] * sense, n[2] * sense)
