"""The export mesh of a body, and the faces that cannot have one (F-702,
F-101).

The tolerances are fixed and finer than the viewport's (NF-09): a facet
strays from the surface by at most `LINEAR_MM`, and neighbouring facets
differ by at most `ANGULAR_DEG`. The kernel cuts a round edge by half of
both. On a 6 mm hole the angle decides: 144 facets, whose flats lie 0.0007 mm
inside the circle. Any triangulation a shape carries is dropped first, so the
mesh depends on the body alone.

The kernel takes the distance as a wish. It stops refining a free-form face
after eleven rounds, however far it still strays, and strays by about twice as
much on a rounding of a round rim. So `refine` (`closer.py`) splits the
triangles that stray until they keep to it. Only the points along the edges
stay the kernel's: beside an edge it made roughly, as at some fillets, a facet
can stray by as much as that edge's own tolerance.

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
triangles (`Resolution`, `followed`). A coarser mesh is measured (`stray_mm`),
and made again with finer tolerances where its edges stray too far or it does
not close. The finest one is the last resort, as `open_faces` has found that
it closes.
"""

from __future__ import annotations

import itertools
import math
from collections import Counter
from collections.abc import Iterable
from contextlib import suppress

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

from acw_geometry.closer import WELD_DIGITS, refine, stray
from acw_geometry.errors import RebuildError
from acw_geometry.naming import ShapeSet, edges_of, faces_of
from acw_geometry.resolution import FINEST, Resolution

# Fixed export tolerances (NF-09).
LINEAR_MM = FINEST.max_error_mm
ANGULAR_DEG = FINEST.max_turn_deg
# Surfaces that are no free-form ones.
EXACT = (GeomAbs_Plane, GeomAbs_Cylinder, GeomAbs_Cone, GeomAbs_Sphere, GeomAbs_Torus)

# A coarser mesh starts with this share of the distance it may stray, and each
# further try takes the second share of the last one's tolerances.
FIRST_SHARE = 0.9
NEXT_SHARE = 0.7
# `stray` looks at four points of each triangle, so the farthest one can
# lie between them. A mesh passes with this much room.
MEASURED_SHARE = 0.95

Point = tuple[float, float, float]
Triangle = tuple[int, int, int]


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
    """The export mesh of `shape` at its finest: welded points, and triangles
    that wind counter-clockwise seen from outside."""
    points, tris, _ = _mesh(shape)
    return points, tris


def _mesh(shape: TopoDS_Shape, resolution: Resolution = FINEST,
          ) -> tuple[list[Point], list[Triangle], list[TopoDS_Face]]:
    """`triangles` at `resolution`, and the face each triangle belongs to.
    `shape` carries the same mesh afterwards."""
    faces = faces_of(shape)
    _lay(shape, resolution)
    most_mm = resolution.max_error_mm * MEASURED_SHARE
    refined = [face for face in faces if refine(face, most_mm)]
    mesh = _sound(faces)
    if refined and not _closed(mesh[1]):
        # The kernel's own may still close.
        _lay(shape, resolution)
        mesh = _sound(faces)
    return mesh


def _lay(shape: TopoDS_Shape, resolution: Resolution) -> None:
    """Has the kernel mesh `shape` anew."""
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, resolution.max_error_mm, False,
                             math.radians(resolution.max_turn_deg), False)


def _sound(faces: list[TopoDS_Face]) -> tuple[list[Point], list[Triangle], list[TopoDS_Face]]:
    """`read`, without the triangles that lie flat on each other."""
    points, tris, owners = read(faces)
    flaps = _flaps(tris)
    if flaps:
        kept = [i for i in range(len(tris)) if i not in flaps]
        tris, owners = [tris[i] for i in kept], [owners[i] for i in kept]
    return points, tris, owners


def read(faces: list[TopoDS_Face]) -> tuple[list[Point], list[Triangle], list[TopoDS_Face]]:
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
    """How far the mesh that `shape` carries lies from its surfaces, as `stray`
    measures it."""
    return max((stray(face) for face in faces_of(shape)), default=0.0)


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
    _, tris, _ = read(faces)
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
