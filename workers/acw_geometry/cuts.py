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

A face of an STL file has no more than its triangles (F-704). The plane leaves
a row of points on them, and what they run along is the line.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

import numpy as np
from numpy.typing import NDArray
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Line, GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt
from OCP.TopoDS import TopoDS_Edge, TopoDS_Face

from acw_geometry.naming import edges_of
from acw_geometry.placing import SAME_POINT_MM, SAME_WAY_RAD, edge_place, same_place

Floats = NDArray[np.float64]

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


def row_on(triangles: Floats, at_mm: Sequence[float], normal: Sequence[float]) -> Floats | None:
    """The points, in order, of the line that the plane through `at_mm`, square
    to `normal`, leaves on `triangles`: the line nearest to `at_mm`, or None
    when the plane goes past them or they lie on it. A closed line ends at the
    point it starts from."""
    at, way = np.asarray(at_mm, dtype=np.float64), np.asarray(normal, dtype=np.float64)
    above = (triangles - at) @ (way / np.linalg.norm(way))
    if np.abs(above).max(initial=0.0) <= SAME_POINT_MM:
        return None
    cut = np.flatnonzero((above >= 0).any(axis=1) & (above < 0).any(axis=1))
    # Where the plane crosses the sides of the triangles: two of each. A side
    # that two triangles share gives both of them the same point, since it is
    # always worked out from the end below the plane to the one above it.
    ends: list[tuple[bytes, bytes]] = []
    where: dict[bytes, Floats] = {}
    for corners, high in zip(triangles[cut], above[cut], strict=True):
        pair = []
        for i, j in ((0, 1), (1, 2), (2, 0)):
            if (high[i] >= 0) == (high[j] >= 0):
                continue
            low, up = (i, j) if high[i] < 0 else (j, i)
            key = corners[low].tobytes() + corners[up].tobytes()
            where[key] = corners[low] + (corners[up] - corners[low]) * (
                high[low] / (high[low] - high[up]))
            pair.append(key)
        ends.append((pair[0], pair[1]))
    if not ends:
        return None
    a, b = (np.array([where[end[i]] for end in ends]) for i in (0, 1))
    along = b - a
    share = np.clip(((at - a) * along).sum(axis=1)
                    / np.maximum((along * along).sum(axis=1), 1e-300), 0.0, 1.0)
    first = int(np.argmin(np.linalg.norm(a + along * share[:, None] - at, axis=1)))
    beside: dict[bytes, list[int]] = {}
    for i, end in enumerate(ends):
        for key in end:
            beside.setdefault(key, []).append(i)

    def walk(key: bytes) -> list[bytes]:
        """From one end of the first piece to where the line ends, or round."""
        line, piece = [key], first
        while len(beside[key]) == 2:
            piece = next(i for i in beside[key] if i != piece)
            if piece == first:
                break
            key = next(end for end in ends[piece] if end != key)
            line.append(key)
        return line

    one = walk(ends[first][1])
    line = [ends[first][0], *one] if one[-1] == ends[first][0] else [
        *reversed(walk(ends[first][0])), *one]
    points = np.array([where[key] for key in line])
    # The plane may go through a corner of many triangles: one point.
    apart = np.linalg.norm(np.diff(points, axis=0), axis=1) > SAME_POINT_MM
    kept = points[np.append(True, apart)]
    if line[0] == line[-1]:
        kept[-1] = points[0]
    return kept if len(kept) > 1 else None


def rounded(row: Floats, face: TopoDS_Face) -> Floats:
    """The points of `row` on the cylinder that the triangles of `face` fit:
    the plane also cuts the middle of a triangle, which lies a little inside."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Cylinder:
        return row
    axis, radius = surface.Cylinder().Axis(), surface.Cylinder().Radius()
    at = np.array([axis.Location().X(), axis.Location().Y(), axis.Location().Z()])
    way = np.array([axis.Direction().X(), axis.Direction().Y(), axis.Direction().Z()])
    foot = at + np.outer((row - at) @ way, way)
    out = row - foot
    return foot + out * (radius / np.linalg.norm(out, axis=1))[:, None]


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
