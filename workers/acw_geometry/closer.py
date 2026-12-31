"""How far a face's triangles lie from its surface, and more triangles where
that is too far (F-109, F-112, F-702, ACW-198, ACW-205, ACW-262).

The kernel's mesher looks at its own mesh of a face eleven times, adds points
where it strays, and then stops, however far it still strays: 0.9 mm on a
straight loft between two circles that are not in line, where 0.01 was asked
for. On a face with a rough edge it does not even try: it takes twice the
largest tolerance of the face's edges and corners for the distance.

`refine` goes on from there. A side between two triangles of a face is split
where its middle strays, at the point of the surface with the middle of its
parameters, and a triangle whose own middle strays is split along the worst of
its sides. Both triangles at a side are split together, so a mesh that closed
still does. The outline stays as it is, since the face beside it has the same
points there.

A point of the outline lies on the edge's curve. Where the kernel joined two
faces that do not quite meet, as beside some fillets, that is not on both of
them, and no closed mesh can be nearer to both than they are to each other. So
the way from the surface to such a point does not count as straying here, or
the triangles beside it would be split for ever. `stray` counts it.

`mesh_closely` is the kernel's mesher with `refine` after it, for every mesh
that stands for the true surfaces: the view, the print checks, and what sorts
out or measures how parts lie to each other. The export looks at more
(`facets.py`).
"""

from __future__ import annotations

import math
from collections.abc import Callable
from dataclasses import dataclass

import numpy as np
from numpy.typing import NDArray
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import (
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_Torus,
)
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.gp import gp_Ax3, gp_Pnt, gp_Pnt2d, gp_Trsf, gp_Vec
from OCP.Poly import Poly_Triangle, Poly_Triangulation
from OCP.TopAbs import TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import faces_of

# Mesh points closer than this are one point: OpenCascade meshes a shared
# edge once, but each face holds its own copy of the edge's points.
WELD_DIGITS = 6
# The steps from a point of the mesh to the nearest one of a free-form face.
NEAREST_STEPS = 4
# Where `stray` looks at a triangle: its middle and those of its sides.
LOOKED_AT = ((1 / 3, 1 / 3, 1 / 3), (0.5, 0.5, 0.0), (0.0, 0.5, 0.5), (0.5, 0.0, 0.5))
# How often `refine` goes over a face at most. Each time a side is cut in half
# it strays a quarter as far, or half as far where the surface has a crease.
ROUNDS = 12

Floats = NDArray[np.float64]
Ints = NDArray[np.int64]
Flags = NDArray[np.bool_]


@dataclass(frozen=True)
class _Mesh:
    """The mesh a face carries, in the part's coordinates."""

    surface: BRepAdaptor_Surface
    kept: Poly_Triangulation
    moved: gp_Trsf
    corners: Floats
    # The parameters of the corners on the surface.
    places: Floats
    tris: Ints


def _carried(face: TopoDS_Face) -> _Mesh | None:
    """The mesh of `face`, or None where it has none, or is flat: the points of
    a flat face lie in it."""
    surface = BRepAdaptor_Surface(face, False)
    location = TopLoc_Location()
    kept = BRep_Tool.Triangulation_s(face, location)
    if surface.GetType() == GeomAbs_Plane or kept is None or kept.NbTriangles() == 0:
        return None
    moved = location.Transformation()
    numbers = range(1, kept.NbNodes() + 1)
    return _Mesh(
        surface, kept, moved,
        np.array([(p.X(), p.Y(), p.Z()) for p in (kept.Node(i).Transformed(moved) for i in numbers)]),
        np.array([(p.X(), p.Y()) for p in (kept.UVNode(i) for i in numbers)]),
        np.array([kept.Triangle(i).Get() for i in range(1, kept.NbTriangles() + 1)],
                 dtype=np.int64) - 1)


# ---- A mesh for a whole shape ----------------------------------------------


def mesh_closely(shape: TopoDS_Shape, most_mm: float, turn_rad: float) -> None:
    """Meshes `shape` within `most_mm` of its surfaces, and `rough_mm` more
    beside its edges. Facets of a round face that lie beside each other turn by
    at most `turn_rad`. A mesh the shape carries may stay if it is as close."""
    BRepMesh_IncrementalMesh(shape, most_mm, False, turn_rad, False)
    for face in faces_of(shape):
        kept = BRep_Tool.Triangulation_s(face, TopLoc_Location())
        # The kernel notes how far it last found its mesh of a face to stray.
        # So a face that needs nothing costs nothing.
        if kept is not None and kept.Deflection() > most_mm:
            refine(face, most_mm)


def rough_mm(shape: TopoDS_Shape) -> float:
    """How far an edge or a corner of `shape` may lie from the faces it
    joins, by the kernel's own tolerance for the worst of them."""
    return max(BRep_Tool.MaxTolerance_s(shape, kind) for kind in (TopAbs_EDGE, TopAbs_VERTEX))


# ---- How far a mesh strays -------------------------------------------------


def stray(face: TopoDS_Face) -> float:
    """How far the triangles of `face` lie from its surface, at the worst of the
    points looked at. Never less than it is there: a point the nearest one is
    not found for counts as far as the one tried."""
    mesh = _carried(face)
    if mesh is None:
        return 0.0

    def looked_at(of_corners: Floats) -> Floats:
        return np.concatenate([np.einsum("i,tij->tj", np.array(share), of_corners[mesh.tris])
                               for share in LOOKED_AT])

    points = looked_at(mesh.corners)
    from_exact = _from_exact(mesh.surface)
    if from_exact is not None:
        return float(from_exact(points).max())
    places = looked_at(mesh.places)
    far = np.linalg.norm(points - _lies(mesh.surface, places), axis=1)
    worst = 0.0
    # Only the points that could still be the worst take the way to the nearest.
    for i in np.argsort(-far, kind="stable"):
        if far[i] <= worst:
            break
        worst = max(worst, _nearest(mesh.surface, points[i], places[i], float(far[i])))
    return worst


def _far(surface: BRepAdaptor_Surface, points: Floats, places: Floats, most_mm: float) -> Floats:
    """How far each of `points`, laid at the parameters `places`, lies from
    `surface`. One within `most_mm` may lie nearer than this says."""
    from_exact = _from_exact(surface)
    if from_exact is not None:
        return from_exact(points)
    far: Floats = np.linalg.norm(points - _lies(surface, places), axis=1)
    for i in np.flatnonzero(far > most_mm):
        far[i] = _nearest(surface, points[i], places[i], float(far[i]))
    return far


def _lies(surface: BRepAdaptor_Surface, places: Floats) -> Floats:
    """The points of `surface` at the parameters `places`."""
    return np.array([(p.X(), p.Y(), p.Z())
                     for p in (surface.Value(u, v) for u, v in places.tolist())]).reshape(-1, 3)


def _nearest(surface: BRepAdaptor_Surface, point: Floats, place: Floats, far: float) -> float:
    """How far `point` lies from `surface`. `far` away is the surface at `place`,
    which is near the point, and not the nearest: from there the way goes along
    the tangents."""
    at, (u, v) = gp_Pnt(*point.tolist()), place.tolist()
    foot, along_u, along_v = gp_Pnt(), gp_Vec(), gp_Vec()
    for _ in range(NEAREST_STEPS):
        surface.D1(u, v, foot, along_u, along_v)
        off = gp_Vec(foot, at)
        far = min(far, off.Magnitude())
        uu, uv, vv = along_u.Dot(along_u), along_u.Dot(along_v), along_v.Dot(along_v)
        whole = uu * vv - uv * uv
        if whole <= 1e-12 * uu * vv or whole == 0.0:
            break  # At the tip of a surface there is no way along it.
        to_u, to_v = off.Dot(along_u), off.Dot(along_v)
        # Beyond the face there is no surface to lie near.
        u = min(max(u + (to_u * vv - to_v * uv) / whole, surface.FirstUParameter()),
                surface.LastUParameter())
        v = min(max(v + (to_v * uu - to_u * uv) / whole, surface.FirstVParameter()),
                surface.LastVParameter())
    return far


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


# ---- More triangles --------------------------------------------------------


def refine(face: TopoDS_Face, most_mm: float) -> bool:
    """Splits the triangles that `face` carries until they lie within `most_mm`
    of its surface, but for the outline. Says whether any was split."""
    mesh = _carried(face)
    if mesh is None:
        return False
    surface, corners, places, tris = mesh.surface, mesh.corners, mesh.places, mesh.tris
    sides, of, inner = _sides(tris)
    lies = corners.copy()
    rim = np.unique(sides[~inner])
    lies[rim] = _lies(surface, places[rim])
    new = np.ones(len(tris), dtype=bool)
    for _ in range(ROUNDS):
        cut = np.flatnonzero(_to_split(surface, lies, places, tris, (sides, of, inner), new, most_mm))
        middles = places[sides[cut]].mean(axis=1)
        points = _lies(surface, middles)
        # Two points in one place would make one of two sides.
        same = _welded(np.concatenate([corners, points]))
        apart = np.bincount(same)[same[len(corners):]] == 1
        cut, middles, points = cut[apart], middles[apart], points[apart]
        if not len(cut):
            break
        at = np.full(len(sides), -1)
        at[cut] = np.arange(len(corners), len(corners) + len(cut))
        corners, lies, places = (np.concatenate(pair) for pair in
                                 ((corners, points), (lies, points), (places, middles)))
        tris, new = _split(tris, at[of], lies)
        sides, of, inner = _sides(tris)
    if len(corners) == len(mesh.corners):
        return False
    _carry(mesh, corners, places, tris)
    return True


def _carry(mesh: _Mesh, corners: Floats, places: Floats, tris: Ints) -> None:
    """Gives the face of `mesh` the triangles `tris`, and the points that came
    after its own. Its edges keep the points they have."""
    back = mesh.moved.Inverted()
    mesh.kept.ResizeNodes(len(corners), True)
    mesh.kept.ResizeTriangles(len(tris), True)
    for i in range(len(mesh.corners), len(corners)):
        mesh.kept.SetNode(i + 1, gp_Pnt(*corners[i].tolist()).Transformed(back))
        mesh.kept.SetUVNode(i + 1, gp_Pnt2d(*places[i].tolist()))
    for i, (a, b, c) in enumerate((tris + 1).tolist(), start=1):
        mesh.kept.SetTriangle(i, Poly_Triangle(a, b, c))


def _to_split(surface: BRepAdaptor_Surface, lies: Floats, places: Floats, tris: Ints,
              around: tuple[Ints, Ints, Flags], new: Flags, most_mm: float) -> Flags:
    """Which of the sides of `tris` are to be split. `around` is what `_sides`
    gives. Only the triangles that are `new` are looked at: the others were
    found good."""
    sides, of, inner = around

    def far(points: Ints) -> Floats:
        """How far the middle of each of these sides or triangles strays."""
        return _far(surface, lies[points].mean(axis=1), places[points].mean(axis=1), most_mm)

    asked = np.unique(of[new])
    asked = asked[inner[asked]]
    strays = np.zeros(len(sides))
    strays[asked] = far(sides[asked])
    split = strays > most_mm
    whole = np.flatnonzero(new & ~split[of].any(axis=1))
    bent = whole[far(tris[whole]) > most_mm]
    worst = of[bent, strays[of[bent]].argmax(axis=1)]
    split[worst[inner[worst]]] = True
    # With a side goes the longest one of its triangles, but for the outline's
    # (Rivara, "Algorithms for refining triangular grids", 1984). The middle of
    # a long side can lie on the surface while the rest strays to both sides of
    # it: left whole, it would get ever thinner triangles.
    length = np.where(inner, np.linalg.norm(lies[sides[:, 0]] - lies[sides[:, 1]], axis=1), 0.0)
    longest = of[np.arange(len(of)), length[of].argmax(axis=1)]
    while True:
        more = longest[split[of].any(axis=1)]
        more = more[inner[more] & ~split[more]]
        if not len(more):
            return split
        split[more] = True


def _welded(points: Floats) -> Ints:
    """A number for each of `points`, the same for those that are one point."""
    _, same = np.unique(np.round(points, WELD_DIGITS), axis=0, return_inverse=True)
    return same.reshape(-1)


def _sides(tris: Ints) -> tuple[Ints, Ints, Flags]:
    """The sides of `tris`, each once, as pairs of points; the sides of each
    triangle, from its first point on; and which of them lie inside the face,
    between two triangles."""
    pairs = np.sort(np.stack([tris, np.roll(tris, -1, axis=1)], axis=2).reshape(-1, 2), axis=1)
    count = int(tris.max()) + 1
    keys, of, times = np.unique(pairs[:, 0] * count + pairs[:, 1],
                                return_inverse=True, return_counts=True)
    return np.stack([keys // count, keys % count], axis=1), of.reshape(-1, 3), times == 2


def _split(tris: Ints, at: Ints, lies: Floats) -> tuple[Ints, Flags]:
    """`tris`, cut at the points `at` their sides, -1 where a side stays whole,
    and which of the triangles are new."""
    cuts = (at >= 0).sum(axis=1)

    def turned(which: Flags, first: Ints) -> list[Ints]:
        """The corners and the cuts of the triangles `which`, each turned so
        that its side `first` comes first."""
        order = (first[which][:, None] + np.arange(3)) % 3
        return [*np.take_along_axis(tris[which], order, axis=1).T,
                *np.take_along_axis(at[which], order, axis=1).T]

    a, b, c, ab, _, _ = turned(cuts == 1, (at >= 0).argmax(axis=1))
    out = [tris[cuts == 0], np.stack([a, ab, c], axis=1), np.stack([ab, b, c], axis=1)]
    a, b, c, _, bc, ca = turned(cuts == 2, (at < 0).argmax(axis=1))
    out.append(np.stack([bc, c, ca], axis=1))
    # What is left has four corners: it is cut along its shorter diagonal.
    short = (np.linalg.norm(lies[a] - lies[bc], axis=1)
             <= np.linalg.norm(lies[b] - lies[ca], axis=1))[:, None]
    out += [np.where(short, np.stack([a, b, bc], axis=1), np.stack([a, b, ca], axis=1)),
            np.where(short, np.stack([a, bc, ca], axis=1), np.stack([b, bc, ca], axis=1))]
    a, b, c, ab, bc, ca = turned(cuts == 3, np.zeros(len(tris), dtype=np.int64))
    out += [np.stack(three, axis=1) for three in ((a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca))]
    return np.concatenate(out), np.arange(sum(map(len, out))) >= len(out[0])
