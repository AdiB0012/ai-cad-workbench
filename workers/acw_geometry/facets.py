"""The export mesh of a body, and the faces that cannot have one (F-702,
F-101).

The tolerances are fixed and finer than the viewport's (NF-09): a facet
strays from the surface by at most `LINEAR_MM`, and neighbouring facets
differ by at most `ANGULAR_DEG`. The kernel cuts a round edge by half of
both. On a 6 mm hole the angle decides: 144 facets, whose flats lie 0.0007 mm
inside the circle. Any triangulation a shape carries is dropped first, so the
mesh depends on the body alone.

Where a fillet runs out into a point, its two borders lie closer together
than the mesh's points, and the kernel fills the gap between them with
triangles that lie flat on each other. `triangles` leaves such pairs out.

The kernel can also call a fillet or a chamfer done and valid whose corner
cannot be meshed (ACW-196). `open_faces` finds such faces without the cost of
an export, in two steps:

1. Each face's triangles must fill the face's outline, and faces that share
   an edge must have the same points along it. Both are settled in the
   mesher's first step, which lays triangles between the points of the
   outlines. What takes its time is the next one, which refines the inside
   until the facets follow the surface, and it is left out.
2. Refined, a face can still lie over itself where it is far narrower than
   the export's tolerance. Then one side belongs to more than two triangles.
   Refining every face would cost as much as an export, so only the faces
   the caller names are: the ones a fillet or a chamfer made.

It asks about free-form faces and those around them: planes, cylinders,
cones, spheres and tori among themselves have exact outlines, which the
mesher copes with even where a face is a strip a ten-thousandth of a
millimetre wide.

These tolerances are the export at its finest. A project may ask for fewer
triangles (`Resolution`, `followed`). The kernel takes the distance as a
wish: on a rounding of a round rim it strays by about twice as much. So a
coarser mesh is measured (`stray_mm`), and made again with finer tolerances
until it keeps to what was asked for and closes. The finest one is the last
resort, as `open_faces` has found that it closes.
"""

from __future__ import annotations

import itertools
import math
from collections import Counter
from collections.abc import Callable, Iterable
from contextlib import suppress

import numpy as np
from numpy.typing import NDArray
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
from OCP.gp import gp_Ax3, gp_Pnt, gp_Vec
from OCP.IMeshTools import IMeshTools_Parameters
from OCP.TopAbs import TopAbs_EDGE, TopAbs_REVERSED
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.errors import RebuildError
from acw_geometry.naming import ShapeSet, edges_of, faces_of
from acw_geometry.resolution import FINEST, Resolution

# Fixed export tolerances (NF-09).
LINEAR_MM = FINEST.max_error_mm
ANGULAR_DEG = FINEST.max_turn_deg
# Mesh points closer than this are one point: OpenCascade meshes a shared
# edge once, but each face holds its own copy of the edge's points.
WELD_DIGITS = 6
# Surfaces that are no free-form ones.
EXACT = (GeomAbs_Plane, GeomAbs_Cylinder, GeomAbs_Cone, GeomAbs_Sphere, GeomAbs_Torus)

# A coarser mesh starts with this share of the distance it may stray, and each
# further try takes the second share of the last one's tolerances.
FIRST_SHARE = 0.9
NEXT_SHARE = 0.7
# `stray_mm` looks at four points of each triangle, so the farthest one can
# lie between them. A mesh passes with this much room.
MEASURED_SHARE = 0.95
# The steps from a point of the mesh to the nearest one of a free-form face.
NEAREST_STEPS = 4
# Where `stray_mm` looks at a triangle: its middle and those of its sides.
LOOKED_AT = ((1 / 3, 1 / 3, 1 / 3), (0.5, 0.5, 0.0), (0.0, 0.5, 0.5), (0.5, 0.0, 0.5))

Point = tuple[float, float, float]
Triangle = tuple[int, int, int]
Floats = NDArray[np.float64]


def followed(shape: TopoDS_Shape,
             resolution: Resolution = FINEST) -> tuple[list[Point], list[Triangle]]:
    """The export mesh of `shape` at `resolution`, as `triangles` gives it.
    One coarser than the finest lies within `max_error_mm` of the surfaces,
    wherever the finest one does."""
    error_mm = resolution.max_error_mm * FIRST_SHARE
    turn_deg = resolution.max_turn_deg
    while error_mm > LINEAR_MM:
        with suppress(RebuildError):  # Finer tolerances may mesh a face these did not.
            points, tris, _ = _mesh(shape, Resolution(error_mm, max(turn_deg, ANGULAR_DEG)))
            if _closed(tris) and stray_mm(shape) <= resolution.max_error_mm * MEASURED_SHARE:
                return points, tris
        error_mm *= NEXT_SHARE
        turn_deg *= NEXT_SHARE
    return triangles(shape)


def triangles(shape: TopoDS_Shape) -> tuple[list[Point], list[Triangle]]:
    """The export mesh of `shape`: welded points, and triangles that wind
    counter-clockwise seen from outside."""
    points, tris, _ = _mesh(shape)
    return points, tris


def _mesh(shape: TopoDS_Shape, resolution: Resolution = FINEST,
          ) -> tuple[list[Point], list[Triangle], list[TopoDS_Face]]:
    """`triangles`, with these tolerances for the kernel, and the face each
    triangle belongs to."""
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, resolution.max_error_mm, False,
                             math.radians(resolution.max_turn_deg), False)
    points, tris, owners = _read(faces_of(shape))
    flaps = _flaps(tris)
    if flaps:
        kept = [i for i in range(len(tris)) if i not in flaps]
        tris, owners = [tris[i] for i in kept], [owners[i] for i in kept]
    return points, tris, owners


def _read(faces: list[TopoDS_Face]) -> tuple[list[Point], list[Triangle], list[TopoDS_Face]]:
    """The triangles that `faces` hold, on welded points, and the face of
    each."""
    points: list[Point] = []
    index: dict[Point, int] = {}
    out: list[Triangle] = []
    owners: list[TopoDS_Face] = []
    for face in faces:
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
        owners.extend([face] * (len(out) - len(owners)))
    return points, out, owners


def _flaps(tris: list[Triangle]) -> set[int]:
    """The places in `tris` of the pairs that have the same three points and
    face each other. Nothing lies between two such triangles, but each of
    their edges would belong to four triangles, and a slicer would have to
    repair the file (AC-04)."""
    found: dict[Triangle, list[int]] = {}
    for i, t in enumerate(tris):
        a, b, c = sorted(t)
        found.setdefault((a, b, c), []).append(i)
    flaps: set[int] = set()
    if len(found) == len(tris):
        return flaps
    for (a, b, c), same in found.items():
        up = [i for i in same if tris[i] in ((a, b, c), (b, c, a), (c, a, b))]
        down = [i for i in same if i not in up]
        for pair in zip(up, down, strict=False):  # What is left over stays.
            flaps.update(pair)
    return flaps


def _closed(tris: list[Triangle]) -> bool:
    """Whether `tris` close: along each side runs one triangle there, and one
    back."""
    sides = {side for a, b, c in tris for side in ((a, b), (b, c), (c, a))}
    return len(sides) == 3 * len(tris) and all((b, a) in sides for a, b in sides)


def stray_mm(shape: TopoDS_Shape) -> float:
    """How far the mesh that `shape` carries lies from its surfaces, at the
    worst of the points looked at. Never less than it is there: a point the
    nearest one is not found for counts as far as the one tried."""
    return max((_stray(face) for face in faces_of(shape)), default=0.0)


def _stray(face: TopoDS_Face) -> float:
    surface = BRepAdaptor_Surface(face, False)
    location = TopLoc_Location()
    triangulation = BRep_Tool.Triangulation_s(face, location)
    # The points of a flat face lie in it.
    if surface.GetType() == GeomAbs_Plane or triangulation is None:
        return 0.0
    transform = location.Transformation()
    count = triangulation.NbNodes()
    corners = np.array([
        (p.X(), p.Y(), p.Z())
        for p in (triangulation.Node(i).Transformed(transform) for i in range(1, count + 1))])
    tris = np.array([triangulation.Triangle(i).Get()
                     for i in range(1, triangulation.NbTriangles() + 1)]).reshape(-1, 3) - 1
    if not len(tris):
        return 0.0

    def looked_at(of_corners: Floats) -> Floats:
        return np.concatenate([np.einsum("i,tij->tj", np.array(share), of_corners[tris])
                               for share in LOOKED_AT])

    points = looked_at(corners)
    from_exact = _from_exact(surface)
    if from_exact is not None:
        return float(from_exact(points).max())
    places = np.array([(p.X(), p.Y())
                       for p in (triangulation.UVNode(i) for i in range(1, count + 1))])
    return _from_free_form(surface, points, looked_at(places))


def _from_exact(surface: BRepAdaptor_Surface) -> Callable[[Floats], Floats] | None:
    """How far points lie from a cylinder, a cone, a sphere or a torus. None
    for any other surface."""
    kind = surface.GetType()
    if kind == GeomAbs_Cylinder:
        cylinder = surface.Cylinder()
        radius = cylinder.Radius()
        return lambda points: np.abs(_around(cylinder.Position(), points)[0] - radius)
    if kind == GeomAbs_Sphere:
        sphere = surface.Sphere()
        radius = sphere.Radius()
        return lambda points: np.abs(np.hypot(*_around(sphere.Position(), points)) - radius)
    if kind == GeomAbs_Torus:
        torus = surface.Torus()
        major, minor = torus.MajorRadius(), torus.MinorRadius()

        def from_torus(points: Floats) -> Floats:
            out, up = _around(torus.Position(), points)
            return np.abs(np.hypot(out - major, up) - minor)

        return from_torus
    if kind == GeomAbs_Cone:
        cone = surface.Cone()
        radius, half = cone.RefRadius(), cone.SemiAngle()

        def from_cone(points: Floats) -> Floats:
            out, up = _around(cone.Position(), points)
            return np.abs(out - radius - up * math.tan(half)) * math.cos(half)

        return from_cone
    return None


def _around(axes: gp_Ax3, points: Floats) -> tuple[Floats, Floats]:
    """How far `points` lie from the main axis of `axes`, and how far up it."""
    origin, axis = axes.Location(), axes.Direction()
    beside = points - np.array([origin.X(), origin.Y(), origin.Z()])
    way = np.array([axis.X(), axis.Y(), axis.Z()])
    up = beside @ way
    return np.linalg.norm(beside - np.outer(up, way), axis=1), up


def _from_free_form(surface: BRepAdaptor_Surface, points: Floats, places: Floats) -> float:
    """How far the worst of `points` lies from `surface`. `places` are the
    parameters they were laid at. The surface there is near a point, and not
    the nearest: from there the way goes along the tangents. Only the points
    that could still be the worst take it."""
    def lies(at: Floats) -> Floats:
        return np.array([(p.X(), p.Y(), p.Z()) for p in (surface.Value(u, v) for u, v in at.tolist())])

    far = np.linalg.norm(points - lies(places), axis=1)
    low = (surface.FirstUParameter(), surface.FirstVParameter())
    high = (surface.LastUParameter(), surface.LastVParameter())
    worst = 0.0
    foot, along_u, along_v = gp_Pnt(), gp_Vec(), gp_Vec()
    for i in np.argsort(-far, kind="stable"):
        if far[i] <= worst:
            break
        nearest = float(far[i])
        u, v = places[i].tolist()
        for _ in range(NEAREST_STEPS):
            surface.D1(u, v, foot, along_u, along_v)
            off = gp_Vec(foot, gp_Pnt(*points[i].tolist()))
            nearest = min(nearest, off.Magnitude())
            uu, uv, vv = along_u.Dot(along_u), along_u.Dot(along_v), along_v.Dot(along_v)
            whole = uu * vv - uv * uv
            if whole <= 1e-12 * uu * vv or whole == 0.0:
                break  # At the tip of a surface there is no way along it.
            to_u, to_v = off.Dot(along_u), off.Dot(along_v)
            # Beyond the face there is no surface to lie near.
            u = min(max(u + (to_u * vv - to_v * uv) / whole, low[0]), high[0])
            v = min(max(v + (to_v * uu - to_u * uv) / whole, low[1]), high[1])
        worst = max(worst, nearest)
    return worst


def open_faces(shape: TopoDS_Shape, refined: Iterable[TopoDS_Face] = ()) -> list[TopoDS_Face]:
    """The faces of `shape` at which its export mesh would not close: free-form
    ones, or their neighbours, whose triangles are missing, leave a hole or
    miss the points of the face beside them. Of the faces in `refined`, also
    the free-form ones that lie over themselves. The export's own tolerances
    cut the outlines, so the answer is the one an export would come to."""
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
    BRepTools.Clean_s(group)
    BRepMesh_IncrementalMesh(group, _parameters(refine=False))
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
    if not out.items:
        # Never at a face found open above: the mesher can take minutes there.
        for face in _doubled(shape, group, [face for face in refined if not _exact(face)]):
            out.add(face)
    BRepTools.Clean_s(group)
    return [TopoDS.Face(face) for face in out.items]


def _parameters(refine: bool) -> IMeshTools_Parameters:
    parameters = IMeshTools_Parameters()
    parameters.Deflection = LINEAR_MM
    parameters.Angle = math.radians(ANGULAR_DEG)
    parameters.ControlSurfaceDeflection = refine
    return parameters


def _doubled(shape: TopoDS_Shape, group: TopoDS_Compound,
             faces: list[TopoDS_Face]) -> list[TopoDS_Face]:
    """The ones of `faces` that lie over themselves in the export mesh of
    `shape`, or that lose their mesh when refined. `group` holds them and the
    faces around them, meshed without refinement: only `faces` are meshed
    again, on the outlines they have."""
    if not faces:
        return []
    for face in faces:
        BRepTools.Clean_s(face)
    BRepMesh_IncrementalMesh(group, _parameters(refine=True))
    lost = [face for face in faces if _outline(face) is None]
    if lost:
        return lost
    _, tris, _ = _read(faces)
    if not _twice(tris):
        return []
    # Rare. A neighbour's triangle may lie flat on the second one, so the
    # whole mesh decides.
    _, tris, owners = _mesh(shape)
    twice = _twice(tris)
    found = ShapeSet(owner for (a, b, c), owner in zip(tris, owners, strict=True)
                     if (a, b) in twice or (b, c) in twice or (c, a) in twice)
    BRepTools.Clean_s(shape)
    return [face for face in faces if found.find(face) is not None]


def _twice(tris: list[Triangle]) -> set[tuple[int, int]]:
    """The sides that two triangles run along in the same direction. In a
    closed mesh one runs along each side there, and another one back."""
    count = Counter(side for a, b, c in tris for side in ((a, b), (b, c), (c, a)))
    return {side for side, n in count.items() if n > 1}


def free_form(shape: TopoDS_Shape) -> bool:
    """Whether `shape` has a face that `open_faces` asks about."""
    return not all(_exact(face) for face in faces_of(shape))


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
    # What is left may be a gap without a width, which the welding closes.
    gaps: set[tuple[Point, Point]] = set()
    for pair in sides:
        p, q = sorted(_welded(triangulation.Node(n).Transformed(transform)) for n in pair)
        if p != q:
            gaps ^= {(p, q)}
    return None if gaps else out


def _welded(p: gp_Pnt) -> Point:
    return (round(p.X(), WELD_DIGITS), round(p.Y(), WELD_DIGITS), round(p.Z(), WELD_DIGITS))
