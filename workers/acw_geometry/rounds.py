"""Holes, pins and round edges, measured as one checks them with a caliper (F-109).

- **Across.** The diameter of a round face or edge that goes round more than
  half: a caliper finds two opposite sides there. What goes round less, such
  as a fillet or the end of a slot, has a radius and no diameter.
- **Along.** How deep a hole goes, or how long a pin is: how far its round
  wall reaches along the axis, with what leads into it. A chamfer or a
  countersink at a hole's mouth, a pin's chamfered tip and every rounding
  count; the cone a drill leaves at the bottom does not. A round edge
  has the depth or the length of the wall it ends.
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
from OCP.GeomAbs import (
    GeomAbs_Circle,
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Sphere,
    GeomAbs_Torus,
)
from OCP.gp import gp_Ax1, gp_Ax3, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import edges_of, faces_of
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
    _goes_round(sum(wall.LastUParameter() - wall.FirstUParameter() for wall in walls))
    return {"diameter_mm": 2 * radii[0], **_along(faces, radii[0], body)}


def across_edge(edge: TopoDS_Edge, beside: list[TopoDS_Face],
                body: TopoDS_Shape) -> dict[str, float]:
    """The diameter of a round edge, with the depth or the length of the wall
    it ends, which is one of the faces `beside` it."""
    curve = BRepAdaptor_Curve(edge)
    if curve.GetType() != GeomAbs_Circle:
        raise NotRound("a diameter needs a hole, a pin or a round edge")
    _goes_round(curve.LastParameter() - curve.FirstParameter())
    radius = curve.Circle().Radius()
    place = edge_place(edge)
    for face in beside:
        wall, at = BRepAdaptor_Surface(face), face_place(face)
        if (wall.GetType() == GeomAbs_Cylinder and place and at and same_place(place, at)
                and abs(wall.Cylinder().Radius() - radius) <= SAME_POINT_MM):
            return {"diameter_mm": 2 * radius, **_along([face], radius, body)}
    return {"diameter_mm": 2 * radius}


def _goes_round(turn: float) -> None:
    if turn <= HALF_ROUND:
        raise NotRound("it goes round by half or less, so it has a radius, not a diameter")


def _along(walls: list[TopoDS_Face], radius: float, body: TopoDS_Shape) -> dict[str, float]:
    """How deep the hole with `walls` goes, or how long the pin is."""
    axis = BRepAdaptor_Surface(walls[0]).Cylinder().Axis()
    turned = gp_Trsf()
    turned.SetTransformation(gp_Ax3(axis.Location(), axis.Direction()))
    # Seen from here on with the axis as the Z axis.
    upright = TopLoc_Location(turned)
    ends = [edge for wall in walls for edge in edges_of(wall)]
    beside = [face for face in faces_of(body)
              if not any(face.IsSame(wall) for wall in walls)
              and any(edge.IsSame(end) for edge in edges_of(face) for end in ends)]
    standing = [TopoDS.Face(wall.Moved(upright)) for wall in walls]
    hollow = _hollow(standing[0])
    low, high, _ = _reach(standing)
    for face in (TopoDS.Face(face.Moved(upright)) for face in beside):
        if not _turns_about_z(face) or _hollow(face) != hollow:
            continue
        bottom, top, wide = _reach([face])
        # A hole's mouth opens and a pin's tip closes. A cone the other way
        # is what a drill leaves at the bottom, or what the pin stands on.
        if (BRepAdaptor_Surface(face).GetType() == GeomAbs_Cone
                and (wide > radius + SAME_POINT_MM) != hollow):
            continue
        low, high = min(low, bottom), max(high, top)
    return {"depth_mm" if hollow else "length_mm": round(high - low, DECIMALS)}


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
    else:
        return False
    at = axis.Location()
    return (math.hypot(at.X(), at.Y()) <= SAME_POINT_MM
            and axis.Direction().IsParallel(gp_Dir(0, 0, 1), SAME_WAY_RAD))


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


def _reach(faces: list[TopoDS_Face]) -> tuple[float, float, float]:
    """From where to where `faces` reach along the Z axis, and how far out
    from it."""
    box = Bnd_Box()
    for face in faces:
        BRepBndLib.AddOptimal_s(face, box, False, False)
    low, high = box.CornerMin(), box.CornerMax()
    return low.Z(), high.Z(), max(high.X(), high.Y(), -low.X(), -low.Y())
