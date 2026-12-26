"""The line a cutting plane leaves on a face (F-109).

The window's section view cuts the model open, and the user measures on the
cut: the thickness of a wall between two of its lines, the depth of a hole
from the line of its wall. The window knows which face a line lies on and
where it was clicked; the line itself is worked out here from the kernel's
surfaces, never from the mesh.

A plane may leave several lines on one face, as on the wall of a hole that is
cut lengthwise. The one nearest to the click counts, and all of it: the kernel
gives a line in pieces where it crosses the seam of a round face, and the
window draws it as one.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GeomAbs import GeomAbs_Line, GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face

from acw_geometry.naming import edges_of
from acw_geometry.placing import SAME_POINT_MM, SAME_WAY_RAD, edge_place, same_place

# A normal shorter than this has no direction.
SHORTEST = 1e-6

# Two pieces of a line whose ends lie this close, in mm, are one line. The
# kernel's lines on free surfaces are this exact at the least.
JOINED_MM = 1e-4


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


def line_on(faces: Sequence[TopoDS_Face], at_mm: Sequence[float], normal: Sequence[float],
            ) -> tuple[list[TopoDS_Edge], TopoDS_Face] | None:
    """The line that the plane through `at_mm`, square to `normal`, leaves on
    one of `faces`, with that face: the pieces of the line nearest to `at_mm`,
    or None when the plane goes past the faces or lies on them."""
    point = gp_Pnt(*at_mm)
    plane = gp_Pln(point, gp_Dir(*normal))
    vertex = BRepBuilderAPI_MakeVertex(point).Vertex()
    nearest: tuple[float, TopoDS_Edge, list[TopoDS_Edge], TopoDS_Face] | None = None
    for face in faces:
        if _lies_on(face, plane):
            continue
        section = BRepAlgoAPI_Section(face, plane, False)
        # A line on a free surface is a free curve: with this the kernel gives
        # it as one smooth curve and not as a string of short straight pieces.
        section.Approximation(True)
        section.Build()
        if not section.IsDone():
            continue
        pieces = edges_of(section.Shape())
        for edge in pieces:
            away = BRepExtrema_DistShapeShape(vertex, edge)
            if away.IsDone() and (nearest is None or away.Value() < nearest[0]):
                nearest = (away.Value(), edge, pieces, face)
    if nearest is None:
        return None
    _, first, pieces, face = nearest
    line, rest = [first], [piece for piece in pieces if not piece.IsSame(first)]
    for edge in line:
        # `line` grows while it is walked along: each piece brings the next.
        joined = [_meet(edge, other) for other in rest]
        line += [piece for piece, near in zip(rest, joined, strict=True) if near]
        rest = [piece for piece, near in zip(rest, joined, strict=True) if not near]
    return line, face


def _lies_on(face: TopoDS_Face, plane: gp_Pln) -> bool:
    """Whether `face` is flat and `plane` is its own: it then cuts nothing of it."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Plane:
        return False
    own = surface.Plane()
    return (own.Axis().IsParallel(plane.Axis(), SAME_WAY_RAD)
            and own.Distance(plane.Location()) <= SAME_POINT_MM)


def _meet(one: TopoDS_Edge, other: TopoDS_Edge) -> bool:
    """Whether two pieces of a line share an end."""
    a, b = BRepAdaptor_Curve(one), BRepAdaptor_Curve(other)
    return any(a.Value(s).Distance(b.Value(t)) <= JOINED_MM
               for s in (a.FirstParameter(), a.LastParameter())
               for t in (b.FirstParameter(), b.LastParameter()))


def upright(line: Sequence[TopoDS_Edge], normal: Sequence[float]) -> TopoDS_Face | None:
    """The plane that stands on a straight `line` of a cut, along the cut's
    `normal`, or None for a curved one. On a cut, how far the middle of a hole
    lies from a side is its distance to this plane."""
    places = [edge_place(edge) for edge in line]
    curve = BRepAdaptor_Curve(line[0])
    if curve.GetType() != GeomAbs_Line or not all(
            place and places[0] and same_place(places[0], place) for place in places):
        return None
    straight = curve.Line()
    across = straight.Direction().Crossed(gp_Dir(*normal))
    return BRepBuilderAPI_MakeFace(gp_Pln(straight.Location(), across)).Face()
