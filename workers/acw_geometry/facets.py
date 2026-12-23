"""The export mesh of a body, and the faces that cannot have one (F-702,
F-101).

The tolerances are fixed and finer than the viewport's (NF-09): a facet
strays from the surface by at most `LINEAR_MM`, and neighbouring facets
differ by at most `ANGULAR_DEG`. On a 6 mm hole the angle decides: 72
facets, whose flats lie 0.003 mm inside the circle. Any triangulation a
shape carries is dropped first, so the mesh depends on the body alone.

Where a fillet runs out into a point, its two borders lie closer together
than the mesh's points, and the kernel fills the gap between them with
triangles that lie flat on each other. `triangles` leaves such pairs out.

The kernel can also call a fillet or a chamfer done and valid whose corner
cannot be meshed (ACW-196). `open_faces` finds such faces without the cost of
an export. The mesh of a body closes when each face's triangles fill the
face's outline, and faces that share an edge have the same points along it.
Both are settled in the mesher's first step, which lays triangles between the
points of the outlines. What takes its time is the next one, which refines the
inside until the facets follow the surface, and `open_faces` leaves it out.
It asks about free-form faces and those around them: planes, cylinders,
cones, spheres and tori among themselves have exact outlines, which the
mesher copes with even where a face is a strip a ten-thousandth of a
millimetre wide.
"""

from __future__ import annotations

import itertools
import math

from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import (
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_Torus,
)
from OCP.gp import gp_Pnt
from OCP.IMeshTools import IMeshTools_Parameters
from OCP.TopAbs import TopAbs_EDGE, TopAbs_REVERSED
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.errors import RebuildError
from acw_geometry.naming import ShapeSet, edges_of, faces_of

# Fixed export tolerances (NF-09).
LINEAR_MM = 0.01
ANGULAR_DEG = 5.0
# Mesh points closer than this are one point: OpenCascade meshes a shared
# edge once, but each face holds its own copy of the edge's points.
WELD_DIGITS = 6
# Surfaces that are no free-form ones.
EXACT = (GeomAbs_Plane, GeomAbs_Cylinder, GeomAbs_Cone, GeomAbs_Sphere, GeomAbs_Torus)

Point = tuple[float, float, float]
Triangle = tuple[int, int, int]


def triangles(shape: TopoDS_Shape) -> tuple[list[Point], list[Triangle]]:
    """The export mesh of `shape`: welded points, and triangles that wind
    counter-clockwise seen from outside."""
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, LINEAR_MM, False, math.radians(ANGULAR_DEG), False)
    points: list[Point] = []
    index: dict[Point, int] = {}
    out: list[Triangle] = []
    for face in faces_of(shape):
        location = TopLoc_Location()
        triangulation = BRep_Tool.Triangulation_s(face, location)
        if triangulation is None:
            raise RebuildError("KERNEL_FAILED", None, "a face of the part could not be meshed")
        transform = location.Transformation()
        # A reversed face, or a mirroring location, turns the winding round.
        swap = (face.Orientation() == TopAbs_REVERSED) != transform.IsNegative()
        local = []
        for i in range(1, triangulation.NbNodes() + 1):
            key = _welded(triangulation.Node(i).Transformed(transform))
            if key not in index:
                index[key] = len(points)
                points.append(key)
            local.append(index[key])
        for i in range(1, triangulation.NbTriangles() + 1):
            a, b, c = (local[n - 1] for n in triangulation.Triangle(i).Get())
            if swap:
                b, c = c, b
            if a != b and b != c and c != a:
                out.append((a, b, c))
    return points, _without_flaps(out)


def _without_flaps(tris: list[Triangle]) -> list[Triangle]:
    """`tris` without the pairs that have the same three points and face each
    other. Nothing lies between two such triangles, but each of their edges
    would belong to four triangles, and a slicer would have to repair the
    file (AC-04)."""
    found: dict[Triangle, list[int]] = {}
    for i, t in enumerate(tris):
        a, b, c = sorted(t)
        found.setdefault((a, b, c), []).append(i)
    if len(found) == len(tris):
        return tris
    dropped: set[int] = set()
    for (a, b, c), same in found.items():
        up = [i for i in same if tris[i] in ((a, b, c), (b, c, a), (c, a, b))]
        down = [i for i in same if i not in up]
        for pair in zip(up, down, strict=False):  # What is left over stays.
            dropped.update(pair)
    return [t for i, t in enumerate(tris) if i not in dropped]


def open_faces(shape: TopoDS_Shape) -> list[TopoDS_Face]:
    """The faces of `shape` at which its export mesh would not close: free-form
    ones, or their neighbours, whose triangles are missing, leave a hole or
    miss the points of the face beside them. The export's own tolerances cut
    the outlines, so the answer is the one an export would come to."""
    faces = faces_of(shape)
    rims = ShapeSet(edge for face in faces if not _exact(face) for edge in edges_of(face))
    if not rims.items:
        return []
    builder = BRep_Builder()
    group = TopoDS_Compound()
    builder.MakeCompound(group)
    near = [face for face in faces
            if any(rims.find(edge) is not None for edge in edges_of(face))]
    for face in near:
        builder.Add(group, face)
    parameters = IMeshTools_Parameters()
    parameters.Deflection = LINEAR_MM
    parameters.Angle = math.radians(ANGULAR_DEG)
    parameters.ControlSurfaceDeflection = False
    BRepTools.Clean_s(group)
    BRepMesh_IncrementalMesh(group, parameters)
    out = ShapeSet()
    # Each edge met so far, by its hash, with its face and its points.
    met: dict[int, list[tuple[TopoDS_Edge, TopoDS_Face, list[Point]]]] = {}
    for face in near:
        outline = _outline(face)
        if outline is None:
            out.add(face)
            continue
        for edge, points in outline:
            others = met.setdefault(hash(edge), [])
            for other, beside, theirs in others:
                if other.IsSame(edge) and theirs != points:
                    out.add(beside)
                    out.add(face)
            others.append((edge, face, points))
    BRepTools.Clean_s(group)
    return [TopoDS.Face(face) for face in out.items]


def _exact(face: TopoDS_Face) -> bool:
    return BRepAdaptor_Surface(face, False).GetType() in EXACT


def _outline(face: TopoDS_Face) -> list[tuple[TopoDS_Edge, list[Point]]] | None:
    """The edges of `face`, each with its points in the face's mesh. None when
    the mesh does not fill them: an edge that only one triangle has must lie
    on the outline, and the outline must be such edges."""
    location = TopLoc_Location()
    triangulation = BRep_Tool.Triangulation_s(face, location)
    if triangulation is None:
        return None
    transform = location.Transformation()
    # Pairs of points, each once: a side that two triangles share drops out.
    sides: set[tuple[int, int]] = set()
    for i in range(1, triangulation.NbTriangles() + 1):
        a, b, c = triangulation.Triangle(i).Get()
        sides ^= {(a, b) if a < b else (b, a), (b, c) if b < c else (c, b),
                  (c, a) if c < a else (a, c)}
    out = []
    explorer = TopExp_Explorer(face, TopAbs_EDGE)
    while explorer.More():
        edge = TopoDS.Edge(explorer.Current())
        explorer.Next()
        polygon = BRep_Tool.PolygonOnTriangulation_s(edge, triangulation, location)
        if polygon is None:
            return None
        nodes = [polygon.Node(i) for i in range(1, polygon.NbNodes() + 1)]
        sides ^= {(min(pair), max(pair)) for pair in itertools.pairwise(nodes)}
        out.append((edge, [_welded(triangulation.Node(n).Transformed(transform)) for n in nodes]))
    return None if sides else out


def _welded(p: gp_Pnt) -> Point:
    return (round(p.X(), WELD_DIGITS), round(p.Y(), WELD_DIGITS), round(p.Z(), WELD_DIGITS))
