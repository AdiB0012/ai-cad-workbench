"""Which faces are flat, and the plane of each (F-101, ACW-201).

The kernel knows a flat face by its kind of surface, a plane. A loft makes its
sides as spline surfaces, also one that comes out flat, such as the back of a
side pod. Whatever asks for a flat face asks here, so such a side takes a
sketch, a hole, a place in the assembly and a measurement like any other.

The face keeps its spline surface. With a plane in its place, the kernel would
round and chamfer the rim of a loft that gets narrower another way, and fail
at sizes that fit before.
"""

from __future__ import annotations

import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt, gp_Vec
from OCP.TopoDS import TopoDS_Face

# A spline surface is flat when all of it lies this near to one plane, in mm:
# the kernel's own measure for two points in one place.
FLAT_MM = 1e-7


def plane_of(face: TopoDS_Face) -> gp_Pln | None:
    """The plane `face` lies on, or None when it is not flat. As the plane of
    a planar face does, it faces the way the face's surface does."""
    surface = BRepAdaptor_Surface(face)
    kind = surface.GetType()
    if kind == GeomAbs_Plane:
        return surface.Plane()
    if kind != GeomAbs_BSplineSurface:
        return None
    middle, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    surface.D1((surface.FirstUParameter() + surface.LastUParameter()) / 2,
               (surface.FirstVParameter() + surface.LastVParameter()) / 2, middle, du, dv)
    normal = du.Crossed(dv)
    if normal.Magnitude() <= FLAT_MM:
        return None
    way = gp_Dir(normal)
    # The surface stays among its control points, so it is as flat as these.
    spline = surface.BSpline()
    poles = np.array([(p.X(), p.Y(), p.Z())
                      for i in range(1, spline.NbUPoles() + 1)
                      for p in (spline.Pole(i, j) for j in range(1, spline.NbVPoles() + 1))])
    off = (poles - (middle.X(), middle.Y(), middle.Z())) @ (way.X(), way.Y(), way.Z())
    return gp_Pln(middle, way) if np.abs(off).max() <= FLAT_MM else None
