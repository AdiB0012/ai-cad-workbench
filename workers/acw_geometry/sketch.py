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

Each entity becomes one edge that keeps the entity's id: a line, an arc, a
circle, or a smooth curve through the control points the core worked out
(ACW-103). Entities that meet share one vertex, so the loops they close are
wires without any repair, and the kernel's history can name every face swept
from an edge after its entity (Appendix B, 5.1, rule 2).
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from itertools import product
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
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
from OCP.Geom import Geom_BSplineCurve
from OCP.gp import gp_Ax2, gp_Ax3, gp_Circ, gp_Dir, gp_Pln, gp_Pnt, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.ShapeFix import ShapeFix_Face
from OCP.TopAbs import TopAbs_IN, TopAbs_REVERSED
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape, TopoDS_Vertex, TopoDS_Wire

from acw_geometry.errors import RebuildError
from acw_geometry.flat import plane_of
from acw_geometry.freeform import area_of
from acw_geometry.stitch import doubles, ints, row
from acw_geometry.touch import where_loops_touch

# Two sketch points closer than this are one point (mm).
JOIN_MM = 1e-6
# Shorter edges and smaller radii are refused (mm).
MIN_MM = 1e-4
# How far something may lean from the normal of the plane it goes on (rad).
SQUARE_RAD = 1e-9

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


def given_frame(given: dict[str, Any]) -> Frame:
    """A frame the core worked out: its origin, its first axis and its
    normal, such as a tilted plane's (Appendix B, 4.2)."""
    x, normal = _vec3(given["x"]), _vec3(given["normal"])
    return Frame(_vec3(given["origin_mm"]), x, _cross(normal, x), normal)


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
    plane = plane_of(face)
    if plane is None:
        raise RebuildError("INVALID_INPUT", feature,
                           "this face is not flat, and only a flat one holds a sketch or a feature",
                           reference=reference)
    normal = outward_normal(face, plane)
    loc = plane.Location()
    origin = _scale(normal, _dot((loc.X(), loc.Y(), loc.Z()), normal))
    x = _sub((1.0, 0.0, 0.0), _scale(normal, normal[0]))
    if math.sqrt(_dot(x, x)) < 1e-9:
        x = _sub((0.0, 1.0, 0.0), _scale(normal, normal[1]))
    x = _unit(x)
    return Frame(origin, x, _cross(normal, x), normal)


def _vec3(numbers: list[float]) -> Vec3:
    a, b, c = numbers
    return (a, b, c)


def seat_frame(feature: dict[str, Any], frame: Frame, reference: str | None) -> Frame:
    """Where an interface lies in the part, for a feature that takes a side
    of it on the plane of `frame` (F-118), or a component that stands beside
    the part, for its mounting holes (F-404). The core gives its middle, its
    first axis and the way it faces. The plane must be square to that way, or
    the two sides would not meet."""
    seat = feature["seat"]
    normal = _vec3(seat["normal"])
    if not gp_Dir(*normal).IsParallel(gp_Dir(*frame.normal), SQUARE_RAD):
        what = seated_at(feature)
        raise RebuildError("INVALID_INPUT", feature["id"],
                           f"the {what} does not lie flat on this face; choose a face that "
                           f"looks the way the {what} does, or the opposite way",
                           reference=reference)
    return given_frame(seat)


def seated_at(feature: dict[str, Any]) -> str:
    """What a message calls the thing whose place a feature follows."""
    return "component" if feature["seat"].get("of") == "component" else "interface"


def seat_behind(feature: dict[str, Any], frame: Frame) -> float:
    """How far the interface's plane lies behind the plane of `frame`, less
    than zero when it lies in front."""
    return _dot(_sub(frame.origin, _vec3(feature["seat"]["origin_mm"])), frame.normal)


def seated(feature: dict[str, Any], frame: Frame, reference: str | None) -> dict[str, Any]:
    """A sketch that draws an interface's outline, with its entities in the
    sketch's own `frame`, so that everything after it finds an ordinary
    sketch. They come around the interface's middle."""
    seat = seat_frame(feature, frame, reference)

    def moved(uv: list[float]) -> list[float]:
        at = seat.point(uv)
        off = _sub((at.X(), at.Y(), at.Z()), frame.origin)
        return [_dot(off, frame.x), _dot(off, frame.y)]

    entities = []
    for entity in feature["entities"]:
        (kind, shape), = ((k, v) for k, v in entity.items() if k != "id")
        entities.append({"id": entity["id"], kind: {
            k: moved(v) if isinstance(v, list) else v for k, v in shape.items()}})
    own = {k: v for k, v in feature.items() if k != "seat"}
    return {**own, "entities": entities}


@dataclass
class Sketch:
    """A sketch's frame and one edge per entity, keyed by entity id."""

    id: str
    frame: Frame
    edges: dict[str, TopoDS_Edge] = field(default_factory=dict)
    points: dict[str, gp_Pnt] = field(default_factory=dict)


class _Vertices:
    """One vertex per distinct sketch point, so entities that meet share it."""

    # The side of the cells that the points are sorted into, in mm.
    CELL_MM = 0.01

    def __init__(self) -> None:
        self.count = 0
        self.cells: dict[tuple[int, ...], list[tuple[int, gp_Pnt, TopoDS_Vertex]]] = {}

    def at(self, p: gp_Pnt) -> TopoDS_Vertex:
        # The cells that lie nearer than JOIN_MM, of which there is one but
        # for a point beside the border of its cell.
        spans = [range(math.floor((c - JOIN_MM) / self.CELL_MM),
                       math.floor((c + JOIN_MM) / self.CELL_MM) + 1) for c in (p.X(), p.Y(), p.Z())]
        near = [known for cell in product(*spans) for known in self.cells.get(cell, ())
                if p.Distance(known[1]) < JOIN_MM]
        if near:
            return min(near, key=lambda known: known[0])[2]
        vertex = BRepBuilderAPI_MakeVertex(p).Vertex()
        cell = tuple(math.floor(c / self.CELL_MM) for c in (p.X(), p.Y(), p.Z()))
        self.cells.setdefault(cell, []).append((self.count, p, vertex))
        self.count += 1
        return vertex


def _spline(spline: dict[str, Any], frame: Frame) -> Geom_BSplineCurve:
    """The smooth cubic curve the core drew: its control points, and its knots,
    each once. An open one starts at its first control point and ends at its
    last. A closed one is periodic, so it has no kink where it comes round."""
    poles = row([frame.point(uv) for uv in spline["poles_mm"]])
    knots, closed = spline["knots"], spline["closed"]
    ends = 1 if closed else 4
    mults = ints([ends, *[1] * (len(knots) - 2), ends])
    return Geom_BSplineCurve(poles, doubles(knots), mults, 3, closed)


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
        elif "spline" in entity:
            curve = _spline(entity["spline"], frame)
            if curve.IsPeriodic():
                maker = BRepBuilderAPI_MakeEdge(curve)
            else:
                maker = BRepBuilderAPI_MakeEdge(curve, vertices.at(curve.StartPoint()),
                                                vertices.at(curve.EndPoint()))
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


def _shapes(sketch: Sketch) -> dict[str, str | None]:
    """The shape that each curve is a side of: `a` for `a.north`, which the
    core drew. None for a line or an arc of its own, and for a circle."""
    sides = {eid.partition(".")[0] for eid in sketch.edges if "." in eid}
    # The round side of a circle with a roof has the circle's own id.
    return {eid: shape if (shape := eid.partition(".")[0]) in sides else None
            for eid in sketch.edges}


def _loops(sketch: Sketch, feature: str) -> list[list[str]]:
    """The sketch's entities grouped into closed loops, in sketch order.

    A shape is a loop by itself. Lines and arcs close a loop where they come
    back to a point, so two loops that share a point are two all the same."""
    shapes = _shapes(sketch)
    # The points where entities meet, for each shape apart, and the two of
    # each entity by their place in that list.
    points: list[tuple[str | None, TopoDS_Vertex, list[str]]] = []
    ends: dict[str, tuple[int, int]] = {}
    # The places in that list of the points with one hash.
    places: dict[tuple[str | None, int], list[int]] = {}

    def meet(eid: str, vertex: TopoDS_Vertex) -> int:
        shape = shapes[eid]
        alike = places.setdefault((shape, hash(vertex)), [])
        at = next((i for i in alike if points[i][1].IsSame(vertex)), len(points))
        if at == len(points):
            points.append((shape, vertex, []))
            alike.append(at)
        points[at][2].append(eid)
        return at

    for eid, edge in sketch.edges.items():
        first, last = _ends(edge)
        ends[eid] = (meet(eid, first), meet(eid, last))
    for _, vertex, eids in points:
        if len(eids) % 2:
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
        # The entities on the way and the point each starts at. Where the way
        # comes back to a point, what lies between is a loop.
        way: list[str] = []
        starts: list[int] = []
        eid, here = start, ends[start][0]
        while True:
            way.append(eid)
            starts.append(here)
            used.add(eid)
            a, b = ends[eid]
            here = b if here == a else a
            if here in starts:
                back = starts.index(here)
                loops.append(way[back:])
                del way[back:], starts[back:]
                if not way:
                    break
            eid = next(e for e in points[here][2] if e not in used)
    rank = {eid: i for i, eid in enumerate(sketch.edges)}
    return sorted(loops, key=lambda loop: min(rank[eid] for eid in loop))


def _measures(face: TopoDS_Shape) -> tuple[float, float]:
    """The area of `face` and the length of its outline."""
    outline = GProp_GProps()
    BRepGProp.LinearProperties_s(face, outline)
    return abs(area_of(face).Mass()), outline.Mass()


def _overlap(one: TopoDS_Face, other: TopoDS_Face) -> bool:
    """Whether two loops that meet cross each other, by the faces they bound.
    If they only touch, those have no area in common, or one holds all of the
    other. Loops that are the same cross all the way round."""
    common = BRepAlgoAPI_Common(one, other)
    if not common.IsDone():
        return True
    (small, outline), (large, _) = sorted((_measures(one), _measures(other)))
    # Two points closer than JOIN_MM are one, so an outline is no more exact.
    slack = outline * JOIN_MM
    both, _ = _measures(common.Shape())
    return both > slack and not (both >= small - slack and large - small > slack)


def profile(sketch: Sketch, feature: str) -> Profile:
    """The faces of a sketch's closed loops; nested loops become holes.

    A loop inside an odd number of other loops is a hole in the smallest
    loop around it. Loops lie apart or one inside another: loops that cross
    are refused, since the faces they would bound overlap, and so are loops
    that touch, since nothing would be left between them. Point entities take
    no part.
    """
    if not sketch.edges:
        raise RebuildError("INVALID_INPUT", feature, f"sketch {sketch.id!r} has no curves")
    plane = sketch.frame.plane()
    loops = []
    shapes = _shapes(sketch)
    drawn: list[dict[str, TopoDS_Edge]] = []
    called: list[str] = []
    for eids in _loops(sketch, feature):
        maker = BRepBuilderAPI_MakeWire()
        for eid in eids:
            maker.Add(sketch.edges[eid])
        if not maker.IsDone():
            raise RebuildError("KERNEL_FAILED", feature, f"loop {eids} could not be joined")
        wire = maker.Wire()
        face = BRepBuilderAPI_MakeFace(plane, wire, True).Face()
        loops.append((wire, face, _measures(face)[0], sketch.edges[eids[0]]))
        drawn.append({eid: sketch.edges[eid] for eid in eids})
        called.append(shapes[eids[0]] or eids[0])

    # A box is wider than its loop, never narrower. The kernel is asked only of
    # loops whose boxes meet: a logo has hundreds that do not.
    boxes = [Bnd_Box() for _ in loops]
    for box, loop in zip(boxes, loops, strict=True):
        BRepBndLib.Add_s(loop[0], box, False)
        box.Enlarge(JOIN_MM)

    for i in range(len(loops)):
        for j in range(i + 1, len(loops)):
            if boxes[i].IsOut(boxes[j]):
                continue
            gap = BRepExtrema_DistShapeShape(loops[i][0], loops[j][0])
            if not gap.IsDone():
                raise RebuildError("KERNEL_FAILED", feature,
                                   f"sketch {sketch.id!r}: the gap between two loops failed")
            if gap.Value() >= JOIN_MM:
                continue
            two = f"sketch {sketch.id!r}: the loops through {called[i]!r} and {called[j]!r}"
            if _overlap(loops[i][1], loops[j][1]):
                raise RebuildError(
                    "INVALID_INPUT", feature,
                    f"{two} cross; loops lie apart or one inside the other",
                )
            # As for two features that leave two sides with nothing but an
            # edge in common, the reference names the faces that would meet
            # there, the later loop's first (`acw_geometry.touch.reference`).
            touch = where_loops_touch(drawn[j], drawn[i])
            first, second = (f"{feature}.side[{eid}]" for eid in touch.entities)
            raise RebuildError(
                "KERNEL_FAILED", feature,
                f"{two} touch {touch.where}, so nothing would be left between them: keep them "
                "apart, or draw them as one outline", reference=f"edge({first}, {second})")

    def inside(inner: int, outer: int) -> bool:
        if loops[inner][2] >= loops[outer][2] or boxes[inner].IsOut(boxes[outer]):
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
