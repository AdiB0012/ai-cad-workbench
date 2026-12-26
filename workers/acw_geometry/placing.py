"""The planes and axes of a part's named faces, by which it is placed (F-111).

A placement may hold a part by one of its faces: a flat one by its plane, a
round one, a cylinder or a cone, by its axis. So a rebuild says for each
name whose faces share one plane or one axis where that is, as a point and a
direction. The core puts the part in its place with them: the worker never
hears of a placement.

- A plane's direction is its outward normal. An axis has two ways to run,
  and the kernel's choice means nothing, so the largest part of its
  direction is positive; of two as large, the earlier of X, Y and Z.
- The point is the one of the plane or the axis nearest the part's origin,
  so a face that only grows keeps it.
- A name whose faces lie on different planes or axes, or are neither flat
  nor round, is left out. The core tells the two apart by the number of
  faces that carry the name.

`measure@1` finds a hole's axis the same way (F-109), and takes edges too: a
round one has an axis, and a straight one lies on a line.
"""

from __future__ import annotations

import math
from typing import Any

from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.GeomAbs import (
    GeomAbs_Circle,
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Line,
)
from OCP.gp import gp_Ax1
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face

from acw_geometry.flat import plane_of
from acw_geometry.naming import Names
from acw_geometry.sketch import Vec3, outward_normal

# Faces of one name lie on one plane or axis when their points are this near,
# in mm, and their directions within this, in rad.
SAME_POINT_MM = 1e-6
SAME_WAY_RAD = 1e-6

# Two parts of a direction are as large as each other within this.
AS_LARGE = 1e-6

# The kind, point and direction of a plane, an axis or a line.
Place = tuple[str, Vec3, Vec3]


def _dot(a: Vec3, b: Vec3) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _axis_way(way: Vec3) -> Vec3:
    """`way` or its opposite, whichever the module's rule picks."""
    largest = max(abs(c) for c in way)
    first = next(c for c in way if abs(c) >= largest - AS_LARGE)
    return way if first > 0 else (-way[0], -way[1], -way[2])


def _along(kind: str, axis: gp_Ax1) -> Place:
    d, at = axis.Direction(), axis.Location()
    way = _axis_way((d.X(), d.Y(), d.Z()))
    along = _dot((at.X(), at.Y(), at.Z()), way)
    return kind, (at.X() - way[0] * along, at.Y() - way[1] * along,
                  at.Z() - way[2] * along), way


def face_place(face: TopoDS_Face) -> Place | None:
    """The kind, point and direction of a flat or round face."""
    plane = plane_of(face)
    if plane is not None:
        normal = outward_normal(face, plane)
        at = plane.Location()
        away = _dot((at.X(), at.Y(), at.Z()), normal)
        return "plane", (normal[0] * away, normal[1] * away, normal[2] * away), normal
    surface = BRepAdaptor_Surface(face)
    kind = surface.GetType()
    if kind == GeomAbs_Cylinder:
        return _along("axis", surface.Cylinder().Axis())
    if kind == GeomAbs_Cone:
        return _along("axis", surface.Cone().Axis())
    return None


def edge_place(edge: TopoDS_Edge) -> Place | None:
    """The kind, point and direction of a round or straight edge."""
    curve = BRepAdaptor_Curve(edge)
    kind = curve.GetType()
    if kind == GeomAbs_Circle:
        return _along("axis", curve.Circle().Axis())
    if kind == GeomAbs_Line:
        return _along("line", curve.Line().Position())
    return None


def same_place(a: Place, b: Place) -> bool:
    """Whether two planes, axes or lines are one."""
    return (a[0] == b[0] and math.dist(a[1], b[1]) <= SAME_POINT_MM
            and math.dist(a[2], b[2]) <= SAME_WAY_RAD)


def frames(names: Names) -> dict[str, dict[str, Any]]:
    """Each name whose faces share one plane or axis, sorted, with it:
    `{"kind": "plane" | "axis", "point": [...], "direction": [...]}`."""
    found: dict[str, dict[str, Any]] = {}
    for name in sorted(names.faces):
        first, *rest = [face_place(face) for face in names.faces[name]]
        if first is None or not all(p is not None and same_place(first, p) for p in rest):
            continue
        kind, point, way = first
        # Adding zero turns a negative zero into a plain one.
        found[name] = {"kind": kind, "point": [c + 0.0 for c in point],
                       "direction": [c + 0.0 for c in way]}
    return found
