"""Smooth sides, as a spline in a sketch sweeps them (F-101): the surface they
lie on, and how much a body with such sides holds.

The kernel keeps the side that a spline sweeps as the way it was made: a curve
moved along a line, or turned about an axis. Its sums over such a surface, and
over one that lies beside it as the inner side of a shell does, do not look at
the knots of the curve, so the volume of a plain prism comes out wrong by up to
0.5 % (ACW-103). As a spline surface the side is the same, and the kernel
measures it right. The sides of a loft are spline surfaces too, so whatever
works on those works on these.
"""

from __future__ import annotations

from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.BRepLib import BRepLib
from OCP.BRepTools import BRepTools_Modifier
from OCP.GeomAbs import (
    GeomAbs_BSplineCurve,
    GeomAbs_SurfaceOfExtrusion,
    GeomAbs_SurfaceOfRevolution,
)
from OCP.GProp import GProp_GProps
from OCP.ShapeCustom import ShapeCustom_ConvertToBSpline
from OCP.TopoDS import TopoDS, TopoDS_Shape

from acw_geometry.naming import Names, edges_of, faces_of

# How exact a sum over a body with smooth sides is, as a share of it. A rebuild
# gives the same volume within 1e-4 (NF-09).
SHARE = 1e-6

# The kernel's own measure for two points in one place, in mm.
SAME_MM = 1e-7

SWEPT = (GeomAbs_SurfaceOfExtrusion, GeomAbs_SurfaceOfRevolution)


def with_spline_sides(shape: TopoDS_Shape, names: Names) -> tuple[TopoDS_Shape, Names]:
    """`shape` with a spline surface under each side that a curve sweeps, and
    the names on its faces. A side on a plane, a cylinder or another plain
    surface keeps it."""
    if not _swept(shape):
        return shape, names
    modifier = _modifier(shape)
    made = modifier.ModifiedShape(shape)
    # The kernel rounds the side of a sweep to a spline, and the edges have to
    # say by how much, some 1e-6 mm, or the shape counts as broken.
    BRepLib.SameParameter_s(made, SAME_MM, True)
    renamed = Names()
    for name, faces in names.faces.items():
        renamed.add(name, [TopoDS.Face(modifier.ModifiedShape(face)) for face in faces])
    renamed.pieces = dict(names.pieces)
    return made, renamed


def volume_of(shape: TopoDS_Shape) -> GProp_GProps:
    """The volume of `shape`, its middle and its inertia, for a density of 1."""
    props = GProp_GProps()
    if _smooth(shape):
        # The kernel's quick sum takes too few points on a flat end with a
        # smooth outline. This one adds points until it is as exact as asked.
        BRepGProp.VolumeProperties_s(_measured(shape), props, SHARE, False, False)
    else:
        BRepGProp.VolumeProperties_s(shape, props)
    return props


def area_of(shape: TopoDS_Shape) -> GProp_GProps:
    """The area of `shape`, its middle and its inertia, for a density of 1."""
    props = GProp_GProps()
    if _smooth(shape):
        BRepGProp.SurfaceProperties_s(_measured(shape), props, SHARE, False)
    else:
        BRepGProp.SurfaceProperties_s(shape, props)
    return props


def _smooth(shape: TopoDS_Shape) -> bool:
    return any(BRepAdaptor_Curve(edge).GetType() == GeomAbs_BSplineCurve
               for edge in edges_of(shape))


def _measured(shape: TopoDS_Shape) -> TopoDS_Shape:
    """`shape` for a sum: a copy with spline sides where a part from a file has
    swept ones."""
    return _modifier(shape).ModifiedShape(shape) if _swept(shape) else shape


def _swept(shape: TopoDS_Shape) -> bool:
    return any(BRepAdaptor_Surface(face).GetType() in SWEPT for face in faces_of(shape))


def _modifier(shape: TopoDS_Shape) -> BRepTools_Modifier:
    convert = ShapeCustom_ConvertToBSpline()
    convert.SetExtrusionMode(True)
    convert.SetRevolutionMode(True)
    convert.SetOffsetMode(False)
    convert.SetPlaneMode(False)
    return BRepTools_Modifier(shape, convert)
