"""Faces and solids put together from spline surfaces that share their edges.

Every face is the whole of its surface, and two faces that meet use one edge.
So a solid closes without a gap and without the kernel sewing its faces or
cutting surfaces with each other. The smooth loft (`loft.py`) and the wall of a
hollowed body (`hollow.py`) are made this way.
"""

from __future__ import annotations

from collections.abc import Sequence

from OCP.BRep import BRep_Builder
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
from OCP.collections import Array1_double, Array1_gp_Pnt, Array1_int, Array2_gp_Pnt
from OCP.Geom import Geom_BSplineCurve, Geom_BSplineSurface
from OCP.Geom2d import Geom2d_Line
from OCP.gp import gp_Dir2d, gp_Pln, gp_Pnt, gp_Pnt2d
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FORWARD, TopAbs_Orientation, TopAbs_REVERSED
from OCP.TopoDS import (
    TopoDS,
    TopoDS_Edge,
    TopoDS_Face,
    TopoDS_Shell,
    TopoDS_Solid,
    TopoDS_Vertex,
    TopoDS_Wire,
)

from acw_geometry.naming import subshapes

# The kernel's confusion tolerance (mm).
TOLERANCE_MM = 1e-7


class NotClosed(Exception):
    """The kernel found no closed outline for a flat end."""


def doubles(values: Sequence[float]) -> Array1_double:
    out = Array1_double(1, len(values))
    for i, value in enumerate(values, 1):
        out.SetValue(i, value)
    return out


def row(points: Sequence[gp_Pnt]) -> Array1_gp_Pnt:
    out = Array1_gp_Pnt(1, len(points))
    for i, point in enumerate(points, 1):
        out.SetValue(i, point)
    return out


def net(lines: Sequence[Sequence[gp_Pnt]]) -> Array2_gp_Pnt:
    out = Array2_gp_Pnt(1, len(lines), 1, len(lines[0]))
    for i, line in enumerate(lines, 1):
        for j, point in enumerate(line, 1):
            out.SetValue(i, j, point)
    return out


def ints(values: Sequence[int]) -> Array1_int:
    out = Array1_int(1, len(values))
    for i, value in enumerate(values, 1):
        out.SetValue(i, value)
    return out


def _straight(u: float, v: float, du: float, dv: float) -> Geom2d_Line:
    return Geom2d_Line(gp_Pnt2d(u, v), gp_Dir2d(du, dv))


def corner(point: gp_Pnt) -> TopoDS_Vertex:
    vertex = TopoDS_Vertex()
    BRep_Builder().MakeVertex(vertex, point, TOLERANCE_MM)
    return vertex


def edge(curve: Geom_BSplineCurve, a: TopoDS_Vertex, b: TopoDS_Vertex) -> TopoDS_Edge:
    build, edge = BRep_Builder(), TopoDS_Edge()
    build.MakeEdge(edge, curve, TOLERANCE_MM)
    build.Add(edge, a.Oriented(TopAbs_FORWARD))
    build.Add(edge, b.Oriented(TopAbs_REVERSED))
    build.Range(edge, curve.FirstParameter(), curve.LastParameter())
    return edge


def side(surface: Geom_BSplineSurface, low: TopoDS_Edge, high: TopoDS_Edge,
          near: TopoDS_Edge, far: TopoDS_Edge) -> TopoDS_Face:
    """The whole of `surface` as a face. `low` and `high` run along the first
    and the last section, `near` and `far` along the loft from one to the
    other. On a surface closed on itself, `near` and `far` are one edge."""
    build, face = BRep_Builder(), TopoDS_Face()
    build.MakeFace(face, surface, TOLERANCE_MM)
    first, last = (surface.UKnot(i) for i in (1, surface.NbUKnots()))
    build.UpdateEdge(low, _straight(0, 0, 1, 0), face, TOLERANCE_MM)
    build.UpdateEdge(high, _straight(0, 1, 1, 0), face, TOLERANCE_MM)
    if near.IsSame(far):
        build.UpdateEdge(near, _straight(last, 0, 0, 1), _straight(first, 0, 0, 1), face,
                         TOLERANCE_MM)
    else:
        build.UpdateEdge(near, _straight(first, 0, 0, 1), face, TOLERANCE_MM)
        build.UpdateEdge(far, _straight(last, 0, 0, 1), face, TOLERANCE_MM)
    wire = TopoDS_Wire()
    build.MakeWire(wire)
    for edge, sense in ((low, TopAbs_FORWARD), (far, TopAbs_FORWARD),
                        (high, TopAbs_REVERSED), (near, TopAbs_REVERSED)):
        build.Add(wire, edge.Oriented(sense))
    wire.Closed(True)
    build.Add(face, wire)
    return face


def cap(plane: gp_Pln, ring: Sequence[TopoDS_Edge], sense: TopAbs_Orientation) -> TopoDS_Face:
    """The flat face inside `ring`, turned so that it uses the edges in
    `sense`: the other way than their side faces do."""
    wire = BRepBuilderAPI_MakeWire()
    for edge in ring:
        wire.Add(edge)
    if not wire.IsDone():
        raise NotClosed("an end could not be closed")
    made = BRepBuilderAPI_MakeFace(plane, wire.Wire(), True)
    if not made.IsDone():
        raise NotClosed("an end could not be closed")
    face = made.Face()
    used = next(e for e in subshapes(face, TopAbs_EDGE) if e.IsSame(ring[0]))
    return face if used.Orientation() == sense else TopoDS.Face(face.Reversed())


def solid(faces: Sequence[TopoDS_Face]) -> TopoDS_Solid:
    build = BRep_Builder()
    shell, solid = TopoDS_Shell(), TopoDS_Solid()
    build.MakeShell(shell)
    for face in faces:
        build.Add(shell, face)
    shell.Closed(True)
    build.MakeSolid(solid)
    build.Add(solid, shell)
    return solid
