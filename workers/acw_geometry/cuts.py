"""The line a cutting plane leaves on a face (F-109).

The window's section view cuts the model open, and the user measures on the
cut: the thickness of a wall between two of its lines, the depth of a hole
from the line of its wall. The window knows which face a line lies on and
where it was clicked; the line itself is worked out here from the kernel's
surfaces, never from the mesh.

A plane may leave several lines on one face, as on the wall of a hole that is
cut lengthwise. The one nearest to the click counts.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GeomAbs import GeomAbs_Line
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face

from acw_geometry.naming import edges_of

# A normal shorter than this has no direction.
SHORTEST = 1e-6


def refused(cut: object) -> str | None:
    """Why `cut` is not a point on the plane and its normal, or None."""
    if not isinstance(cut, dict) or set(cut) != {"at_mm", "normal_unit"} or not all(
            isinstance(v, list) and len(v) == 3
            and all(isinstance(c, (int, float)) and not isinstance(c, bool) and math.isfinite(c)
                    for c in v) for v in cut.values()):
        return "a cut is a point at_mm on its plane and the plane's normal"
    if math.hypot(*cut["normal_unit"]) < SHORTEST:
        return "the normal of a cut has no direction"
    return None


def line_on(faces: Sequence[TopoDS_Face], at_mm: Sequence[float],
            normal: Sequence[float]) -> tuple[TopoDS_Edge, TopoDS_Face] | None:
    """The line that the plane through `at_mm`, square to `normal`, leaves on
    `faces`, with the face it lies on: the one nearest to `at_mm`, or None
    when the plane goes past them."""
    point = gp_Pnt(*at_mm)
    plane = gp_Pln(point, gp_Dir(*normal))
    vertex = BRepBuilderAPI_MakeVertex(point).Vertex()
    nearest: tuple[float, TopoDS_Edge, TopoDS_Face] | None = None
    for face in faces:
        section = BRepAlgoAPI_Section(face, plane, False)
        # A line on a free surface is a free curve: with this the kernel gives
        # it as one smooth curve and not as a string of short straight pieces.
        section.Approximation(True)
        section.Build()
        if not section.IsDone():
            continue
        for edge in edges_of(section.Shape()):
            away = BRepExtrema_DistShapeShape(vertex, edge)
            if away.IsDone() and (nearest is None or away.Value() < nearest[0]):
                nearest = (away.Value(), edge, face)
    return nearest and nearest[1:]


def upright(line: TopoDS_Edge, normal: Sequence[float]) -> TopoDS_Face | None:
    """The plane that stands on a straight `line` of a cut, along the cut's
    `normal`, or None for a curved one. On a cut, how far the middle of a hole
    lies from a side is its distance to this plane."""
    curve = BRepAdaptor_Curve(line)
    if curve.GetType() != GeomAbs_Line:
        return None
    straight = curve.Line()
    across = straight.Direction().Crossed(gp_Dir(*normal))
    return BRepBuilderAPI_MakeFace(gp_Pln(straight.Location(), across)).Face()
