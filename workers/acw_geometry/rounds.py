"""Holes, pins and round edges, measured as one checks them with a caliper (F-109).

- **Across.** The diameter of a round face or edge that goes round more than
  half: a caliper finds two opposite sides there. What goes round less, such
  as a fillet or the end of a slot, has a radius and no diameter.
- **Along.** How deep a hole goes, or how long a pin is: how far its round
  wall reaches along the axis, with the chamfers, the countersinks and the
  roundings at both of its ends. The cone a drill leaves at the bottom does
  not count. A round edge has the depth or the length of the wall it ends.
- **Between axes.** How far apart two axes are, square to them, and that way
  along X, Y and Z. A straight edge counts by its line and a flat face by its
  plane, so a hole can be measured from its centre to a side too. One of the
  two is round at least, and they run side by side: axes that cross or slant
  have no one distance.
"""

from __future__ import annotations

import math
from collections.abc import Iterable

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepGProp import BRepGProp_Face
from OCP.collections import (
    IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as FacesOfEdges,
)
from OCP.GeomAbs import (
    GeomAbs_Circle,
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_Torus,
)
from OCP.gp import gp_Ax1, gp_Ax3, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
from OCP.TopExp import TopExp
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import ShapeSet, edges_of
from acw_geometry.placing import (
    SAME_POINT_MM,
    SAME_WAY_RAD,
    Place,
    edge_place,
    face_place,
    same_place,
)
from acw_geometry.sketch import Vec3

# Lengths worked out from axes keep this many decimals of a millimetre: what
# lies beyond is the noise of the arithmetic.
DECIMALS = 9

# How far a face reaches comes from its box, which the kernel leaves up to
# 1e-7 mm too large.
BOX_DECIMALS = 6

# A rounding that the kernel draws as a free surface keeps to its circles
# within this, in mm.
DRAWN_MM = 1e-4

# A face or edge that goes round by more than half has a diameter.
HALF_ROUND = math.pi + 1e-6


class NotRound(Exception):
    """What was picked cannot be measured this way; the text says why."""


def _dot(a: Vec3, b: Vec3) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _shared(faces: Iterable[TopoDS_Face], edges: Iterable[TopoDS_Edge]) -> Place:
    """The one axis, line or plane that `faces` and `edges` lie on."""
    found = [*map(face_place, faces), *map(edge_place, edges)]
    first = found[0]
    if first is None:
        raise NotRound("it has no axis: pick a hole, a pin, a round or a straight edge, "
                       "or a flat face")
    if not all(p is not None and same_place(first, p) for p in found[1:]):
        raise NotRound("its faces do not share one axis or plane")
    return first


def between_axes(one: tuple[list[TopoDS_Face], list[TopoDS_Edge]],
                 other: tuple[list[TopoDS_Face], list[TopoDS_Edge]]) -> tuple[float, Vec3]:
    """The distance between the axes of two references, each its faces and
    its edges, and how far apart they are along X, Y and Z."""
    a, b = _shared(*one), _shared(*other)
    if "axis" not in (a[0], b[0]):
        raise NotRound("neither has an axis: one of the two is a hole, a pin or a round edge")
    away = (b[1][0] - a[1][0], b[1][1] - a[1][1], b[1][2] - a[1][2])
    along = _dot(a[2], b[2])
    if "plane" in (a[0], b[0]):
        if abs(along) > SAME_WAY_RAD:
            raise NotRound("the axis does not run along the flat face")
        normal = a[2] if a[0] == "plane" else b[2]
        off = _dot(away, normal)
        apart: Vec3 = (normal[0] * off, normal[1] * off, normal[2] * off)
    else:
        if math.dist(a[2], b[2]) > SAME_WAY_RAD:
            raise NotRound("the two axes are not parallel")
        off = _dot(away, a[2])
        apart = (away[0] - a[2][0] * off, away[1] - a[2][1] * off, away[2] - a[2][2] * off)
    x, y, z = (round(abs(c), DECIMALS) for c in apart)
    return round(math.hypot(*apart), DECIMALS), (x, y, z)


def across(faces: list[TopoDS_Face], body: TopoDS_Shape) -> dict[str, float]:
    """The diameter of the hole or pin that `faces` of `body` are the wall
    of, and its depth or its length."""
    walls = [BRepAdaptor_Surface(face) for face in faces]
    if any(wall.GetType() != GeomAbs_Cylinder for wall in walls):
        raise NotRound("a diameter needs a hole, a pin or a round edge")
    _shared(faces, [])
    radii = [wall.Cylinder().Radius() for wall in walls]
    if max(radii) - min(radii) > SAME_POINT_MM:
        raise NotRound("its faces have different diameters")
    _goes_round(_round_about(faces))
    return {"diameter_mm": 2 * radii[0], **_along(faces, radii[0], body)}


def across_edge(edges: list[TopoDS_Edge], beside: list[TopoDS_Face],
                body: TopoDS_Shape) -> dict[str, float]:
    """The diameter of a round edge, or of the round line that `edges` are
    the pieces of, with the depth or the length of the wall it ends, which is
    one of the faces `beside` it."""
    curves = [BRepAdaptor_Curve(edge) for edge in edges]
    if any(curve.GetType() != GeomAbs_Circle for curve in curves):
        raise NotRound("a diameter needs a hole, a pin or a round edge")
    _shared([], edges)
    radius = curves[0].Circle().Radius()
    if any(abs(curve.Circle().Radius() - radius) > SAME_POINT_MM for curve in curves):
        raise NotRound("its edges have different diameters")
    _goes_round(sum(curve.LastParameter() - curve.FirstParameter() for curve in curves))
    place = edge_place(edges[0])
    for face in beside:
        wall, at = BRepAdaptor_Surface(face), face_place(face)
        if (wall.GetType() == GeomAbs_Cylinder and place and at and same_place(place, at)
                and abs(wall.Cylinder().Radius() - radius) <= SAME_POINT_MM):
            return {"diameter_mm": 2 * radius, **_along([face], radius, body)}
    return {"diameter_mm": 2 * radius}


def _goes_round(turn: float) -> None:
    if turn <= HALF_ROUND:
        raise NotRound("it goes round by half or less, so it has a radius, not a diameter")


def _upright(wall: TopoDS_Face) -> TopLoc_Location:
    """The turn and move after which the axis of the round `wall` is the Z axis."""
    axis = BRepAdaptor_Surface(wall).Cylinder().Axis()
    turned = gp_Trsf()
    turned.SetTransformation(gp_Ax3(axis.Location(), axis.Direction()))
    return TopLoc_Location(turned)


def _round_about(walls: list[TopoDS_Face]) -> float:
    """How far round their one axis `walls` go together. Pieces that lie one
    after another along the axis, such as a fillet cut by a notch, cover the
    same way round and count once."""
    upright = _upright(walls[0])
    ways = []
    for wall in walls:
        surface = BRepAdaptor_Surface(TopoDS.Face(wall.Moved(upright)))
        first, last = surface.FirstUParameter(), surface.LastUParameter()
        height = (surface.FirstVParameter() + surface.LastVParameter()) / 2
        turn = last - first
        # A quarter of the way on at most, so the sign of the turn is clear.
        a, b = (surface.Value(u, height) for u in (first, first + turn / 4))
        left = a.X() * b.Y() - a.Y() * b.X() > 0
        if not left:
            a = surface.Value(last, height)
        start = math.atan2(a.Y(), a.X()) % math.tau
        ways += [(start, start + turn), (start - math.tau, start + turn - math.tau)]
    covered, reached = 0.0, 0.0
    for start, end in sorted(ways):
        start, end = max(start, reached), min(end, math.tau)
        if end > start:
            covered, reached = covered + end - start, end
    return covered


def _along(walls: list[TopoDS_Face], radius: float, body: TopoDS_Shape) -> dict[str, float]:
    """How deep the hole with `walls` goes, or how long the pin is.

    From each end of the wall this goes on over what turns about the same
    axis: the chamfer, the countersink and the roundings. Where a hole gets
    narrower, or a pin wider, that counts only down to a flat floor: a
    chamfer round the floor does, the point of a drill, a step to a narrower
    hole and a cone that a pin stands on do not."""
    upright = _upright(walls[0])
    beside = FacesOfEdges()
    TopExp.MapShapesAndAncestors_s(body, TopAbs_EDGE, TopAbs_FACE, beside)

    def onward(face: TopoDS_Face) -> list[TopoDS_Face]:
        return [TopoDS.Face(other) for edge in edges_of(face) if beside.Contains(edge)
                for other in beside.FindFromKey(edge)]

    standing = [TopoDS.Face(wall.Moved(upright)) for wall in walls]
    hollow = _hollow(standing[0])
    low, high = _reach(standing)
    middle = (low + high) / 2
    seen = ShapeSet(walls)
    counted: list[TopoDS_Face] = []
    # Each face to look at, with those before it that wait for a flat floor.
    ahead: list[tuple[TopoDS_Face, list[TopoDS_Face]]] = [
        (face, []) for wall in walls for face in onward(wall)]
    while ahead:
        face, waiting = ahead.pop()
        if seen.find(face) is not None:
            continue
        here = TopoDS.Face(face.Moved(upright))
        if waiting and _is_floor(here, middle):
            counted += waiting
        if not _turns_about_z(here) or _hollow(here) != hollow:
            continue
        seen.add(face)
        against = (BRepAdaptor_Surface(here).GetType() == GeomAbs_Cone
                   and (_widest(here) > radius + SAME_POINT_MM) != hollow)
        if waiting or against:
            waiting = [*waiting, here]
        else:
            counted.append(here)
        ahead += [(other, waiting) for other in onward(face)]
    low, high = _reach([*standing, *counted])
    return {"depth_mm" if hollow else "length_mm": round(high - low, BOX_DECIMALS)}


def _is_floor(face: TopoDS_Face, middle: float) -> bool:
    """Whether `face` is flat, lies square to the Z axis and faces the height
    `middle`, as the floor of a hole faces its mouth."""
    place = face_place(face)
    if place is None or place[0] != "plane":
        return False
    _, point, normal = place
    return math.hypot(normal[0], normal[1]) <= SAME_WAY_RAD and normal[2] * (middle - point[2]) > 0


def _turns_about_z(face: TopoDS_Face) -> bool:
    """Whether `face` is a cone, a rounding or a ball about the Z axis."""
    surface = BRepAdaptor_Surface(face)
    kind = surface.GetType()
    if kind == GeomAbs_Cone:
        axis = surface.Cone().Axis()
    elif kind == GeomAbs_Torus:
        axis = surface.Torus().Axis()
    elif kind == GeomAbs_Sphere:
        axis = gp_Ax1(surface.Sphere().Location(), gp_Dir(0, 0, 1))
    elif kind in (GeomAbs_Plane, GeomAbs_Cylinder):
        return False
    else:
        return _drawn_about_z(surface)
    at = axis.Location()
    return (math.hypot(at.X(), at.Y()) <= SAME_POINT_MM
            and axis.Direction().IsParallel(gp_Dir(0, 0, 1), SAME_WAY_RAD))


def _drawn_about_z(surface: BRepAdaptor_Surface) -> bool:
    """Whether a free surface turns about the Z axis: going round on it, the
    height and the distance to the axis stay. The kernel makes such a one of
    a rounding between a cone and a cylinder."""
    ways_u, ways_v = (
        [first + (last - first) * n / 4 for n in range(5)]
        for first, last in ((surface.FirstUParameter(), surface.LastUParameter()),
                            (surface.FirstVParameter(), surface.LastVParameter())))
    points = [[surface.Value(u, v) for v in ways_v] for u in ways_u]

    def level(ring: list[gp_Pnt]) -> bool:
        heights = [p.Z() for p in ring]
        widths = [math.hypot(p.X(), p.Y()) for p in ring]
        return (max(heights) - min(heights) <= DRAWN_MM
                and max(widths) - min(widths) <= DRAWN_MM)

    return all(map(level, points)) or all(level(list(ring)) for ring in zip(*points, strict=True))


def _hollow(face: TopoDS_Face) -> bool:
    """Whether the material lies outside a face that turns about the Z axis,
    as round a hole: its outward normal then points inwards, to the axis or a
    ball's centre."""
    surface = BRepAdaptor_Surface(face)
    point, normal = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal((surface.FirstUParameter() + surface.LastUParameter()) / 2,
                                (surface.FirstVParameter() + surface.LastVParameter()) / 2,
                                point, normal)
    middle = (surface.Sphere().Location() if surface.GetType() == GeomAbs_Sphere
              else gp_Pnt(0, 0, point.Z()))
    return normal.Dot(gp_Vec(middle, point)) < 0


def _widest(cone: TopoDS_Face) -> float:
    """How far out from the Z axis a cone about it goes."""
    surface = BRepAdaptor_Surface(cone)
    rims = (surface.Value(surface.FirstUParameter(), v)
            for v in (surface.FirstVParameter(), surface.LastVParameter()))
    return max(math.hypot(rim.X(), rim.Y()) for rim in rims)


def _reach(faces: list[TopoDS_Face]) -> tuple[float, float]:
    """From where to where `faces` reach along the Z axis."""
    box = Bnd_Box()
    for face in faces:
        BRepBndLib.AddOptimal_s(face, box, False, False)
    return box.CornerMin().Z(), box.CornerMax().Z()
