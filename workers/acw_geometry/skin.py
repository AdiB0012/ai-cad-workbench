"""The surface of a part's bodies as numbers, for the print checks (F-504).

A skin is the display mesh of every body with what a check needs beside it:
the exact outward normals at the mesh's points, which triangle lies across
each side of a triangle, and what each face is. The mesh takes the display
mesh's fixed tolerances, so the same part gives the same skin (NF-09).

The kernel meshes each face by itself, with its own points along the edges
it shares. Which points are one is read from the edges, never guessed from
how close two points lie: `weld` gives the points that are one the same
number, and `across` pairs the triangles' sides.

Turning a part turns its skin (`turned`), so the ways to lay a part down
are measured without meshing it again (F-506).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, replace

import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepClass3d import BRepClass3d
from OCP.BRepGProp import BRepGProp
from OCP.BRepLib import BRepLib_ToolTriangulatedShape
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Cone, GeomAbs_Cylinder, GeomAbs_Plane, GeomAbs_Sphere, GeomAbs_Torus
from OCP.gp import gp_Ax1, gp_Pnt
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_REVERSED, TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Face, TopoDS_Shape

from acw_geometry.mesh import ANGULAR_RAD, deflection
from acw_geometry.naming import ShapeSet, faces_of
from acw_geometry.rebuild import Body
from acw_geometry.sketch import outward_normal

Vec = tuple[float, float, float]

# A flat face's normal this close to an axis, in each part, is the axis, so
# rounding in the kernel does not tilt a ceiling by a hair.
AXIS_SLACK = 1e-9
# A point of a round face this close to its axis, in mm, is its tip.
TIP_MM = 1e-6
# The triangles of a flat face cover it when their area is off by less than
# this share of it.
COVERS_SHARE = 0.1
# How often a mesh that leaves a flat face open is made finer, and by how much
# each time.
FINER_TRIES = 3
FINER = 4.0


@dataclass(frozen=True)
class SkinFace:
    """What one face of the part is."""

    # The body it belongs to, by its place in the list, and the face itself.
    body: int
    face: TopoDS_Face
    flat: bool
    # The diameter of a round face that curves around empty space, such as a
    # hole's wall; a cone's is its largest. 0 for any other face.
    hollow_d_mm: float
    # The round surface such a face lies on: faces that a cut left of one
    # surface share its number. -1 for any other face.
    round: int
    # Which closed hollow of the part it bounds, or -1 for the outside.
    hollow: int
    # How far a side of a text's letters juts out of the face the text is on,
    # or lies back in it, in mm. 0 for any other face.
    juts_mm: float
    # Whether the mesh covers it.
    covered: bool


@dataclass(frozen=True)
class Skin:
    """The meshed surface of a part."""

    # The points of the mesh, face by face, and the outward normal of the
    # exact surface at each.
    points: np.ndarray
    normals: np.ndarray
    # Which way a hole runs at each point of its round wall: along its axis,
    # or round the ring of a torus. 0 on a sphere and on any other face.
    along: np.ndarray
    # Points that are one on the part carry the same number here.
    weld: np.ndarray
    # The three points of each triangle, counter-clockwise from outside, and
    # the face it lies on.
    corners: np.ndarray
    face_of: np.ndarray
    # For side k of triangle t, from its corner k to the next: the triangle
    # and the side that lie across it, as 3 × triangle + side, or -1.
    across: np.ndarray
    faces: list[SkinFace]
    # How many closed hollows the part has.
    hollows: int
    # How far the mesh may stray from the surface, in mm.
    deflection_mm: float

    def turned(self, rows: Sequence[Vec]) -> Skin:
        """The skin turned by the matrix with these `rows`."""
        turn = np.array(rows)
        return replace(self, points=_turn(self.points, turn), normals=_turn(self.normals, turn),
                       along=_turn(self.along, turn))


def _turn(vectors: np.ndarray, rows: np.ndarray) -> np.ndarray:
    # Written out, so that the sum's order, and with it the last bit, does
    # not depend on the machine.
    x, y, z = vectors[:, 0], vectors[:, 1], vectors[:, 2]
    return np.stack([x * row[0] + y * row[1] + z * row[2] for row in rows], axis=1)


def skin_of(bodies: list[Body]) -> Skin:
    """The skin of `bodies`."""
    points: list[Vec] = []
    normals: list[Vec] = []
    along: list[Vec] = []
    rounds: dict[tuple[float, ...], int] = {}
    corners: list[np.ndarray] = []
    face_of: list[np.ndarray] = []
    faces: list[SkinFace] = []
    joined: list[tuple[int, int]] = []
    hollows = 0
    stray = 0.0
    for place, body in enumerate(bodies):
        shape = body.shape
        fine, open_ = _meshed(shape)
        stray = max(stray, fine)
        inside = _closed_in(shape)
        edges = _Edges()
        # The sides of a text's letters, by the way IsSame tells faces apart.
        sides: dict[int, list[tuple[TopoDS_Face, float]]] = {}
        for name, depth_mm in body.letter_sides.items():
            for side in body.names.faces.get(name, []):
                sides.setdefault(hash(side), []).append((side, depth_mm))
        for face in faces_of(shape):
            shell = next((i for i, held in enumerate(inside) if held.find(face) is not None), None)
            hollow = -1 if shell is None else hollows + shell
            number = len(faces)
            base = len(points)
            found = _face(face, points, normals)
            surface = BRepAdaptor_Surface(face)
            around = 0.0
            if found is not None:
                found = _pointed(surface, found + base, points, normals, base, joined)
                corners.append(found)
                face_of.append(np.full(len(found), number))
                around = _hollow_d(surface, points, normals, base)
                edges.join(face, base, joined)
            alike = -1
            if around > 0.0:
                alike = rounds.setdefault((place, *_round_key(surface)), len(rounds))
                along += [_runs(surface, p) for p in points[base:]]
            else:
                along += [(0.0, 0.0, 0.0)] * (len(points) - base)
            juts = next((mm for side, mm in sides.get(hash(face), []) if side.IsSame(face)), 0.0)
            faces.append(SkinFace(place, face, surface.GetType() == GeomAbs_Plane, around, alike, hollow,
                                  juts, open_.find(face) is None))
        hollows += len(inside)
    triangles = np.concatenate(corners) if corners else np.zeros((0, 3), dtype=np.int64)
    pairs = np.array(joined, dtype=np.int64).reshape(-1, 2)
    weld = groups(len(points), pairs[:, 0], pairs[:, 1])
    return Skin(
        points=np.array(points).reshape(-1, 3),
        normals=np.array(normals).reshape(-1, 3),
        along=np.array(along).reshape(-1, 3),
        weld=weld,
        corners=triangles,
        face_of=np.concatenate(face_of) if face_of else np.zeros(0, dtype=np.int64),
        across=_across(weld[triangles], len(points)),
        faces=faces,
        hollows=hollows,
        deflection_mm=stray,
    )


def _meshed(shape: TopoDS_Shape) -> tuple[float, ShapeSet]:
    """Meshes `shape` with the display mesh's tolerances. Answers how far the
    mesh may stray, and the flat faces it leaves open.

    The mesher draws a face's outline as straight lines first. Where a face
    is narrower than those stray, as a ledge of a tenth of a millimetre round
    a wide body, its two sides can cross, and most of the face stays empty.
    Finer lines set that right."""
    fine = deflection(shape)
    for tries in range(FINER_TRIES):
        # A triangulation the shape carries would make the points depend on
        # what was meshed before (NF-09).
        BRepTools.Clean_s(shape)
        BRepMesh_IncrementalMesh(shape, fine, False, ANGULAR_RAD, False)
        open_ = [face for face in faces_of(shape) if not _covered(face)]
        if not open_ or tries == FINER_TRIES - 1:
            break
        fine /= FINER
    return fine, ShapeSet(open_)


def _covered(face: TopoDS_Face) -> bool:
    """Whether the triangles of `face` cover it. Only a flat face is asked: no
    round one was found open, and a band of one may be a tenth off by its
    straight outline alone."""
    if BRepAdaptor_Surface(face).GetType() != GeomAbs_Plane:
        return True
    mesh = BRep_Tool.Triangulation_s(face, TopLoc_Location())
    if mesh is None or mesh.NbTriangles() == 0:
        return False
    at = [mesh.Node(i) for i in range(1, mesh.NbNodes() + 1)]
    points = np.array([(p.X(), p.Y(), p.Z()) for p in at])
    corners = np.array([mesh.Triangle(t).Get() for t in range(1, mesh.NbTriangles() + 1)]) - 1
    a, b, c = points[corners[:, 0]], points[corners[:, 1]], points[corners[:, 2]]
    across = np.cross(b - a, c - a)
    drawn = float(np.sqrt((across * across).sum(axis=1)).sum()) / 2.0
    held = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, held)
    return abs(drawn - held.Mass()) <= COVERS_SHARE * held.Mass()


def _face(face: TopoDS_Face, points: list[Vec], normals: list[Vec]) -> np.ndarray | None:
    """Adds the mesh points of `face` with their outward normals, and gives
    its triangles by their points, counted from the face's first."""
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is None or mesh.NbTriangles() == 0:
        return None
    moved = location.Transformation()
    reverse = face.Orientation() == TopAbs_REVERSED
    surface = BRepAdaptor_Surface(face)
    flat: Vec | None = None
    if surface.GetType() == GeomAbs_Plane:
        x, y, z = outward_normal(face, surface.Plane())
        flat = _snapped((x, y, z))
    else:
        BRepLib_ToolTriangulatedShape.ComputeNormals_s(face, mesh)
    sign = -1.0 if reverse else 1.0
    for i in range(1, mesh.NbNodes() + 1):
        p = mesh.Node(i).Transformed(moved)
        points.append((p.X(), p.Y(), p.Z()))
        if flat is not None:
            normals.append(flat)
            continue
        n = mesh.Normal(i).Transformed(moved)
        normals.append((sign * n.X(), sign * n.Y(), sign * n.Z()))
    corners = np.array([mesh.Triangle(t).Get() for t in range(1, mesh.NbTriangles() + 1)],
                       dtype=np.int64) - 1
    # A mirroring location turns the winding round, as a reversed face does.
    return corners[:, ::-1] if reverse != moved.IsNegative() else corners


def _pointed(surface: BRepAdaptor_Surface, triangles: np.ndarray, points: list[Vec], normals: list[Vec],
             base: int, joined: list[tuple[int, int]]) -> np.ndarray:
    """The `triangles` of a face whose points start at `base`, with a point
    of its own for each triangle at a sharp tip.

    A cone has no one normal at its tip, and the kernel puts a mean of
    several there, which leans more than the cone does anywhere. The cone's
    normal stays the same all the way down a line from the tip, so each
    triangle takes that of its next corner."""
    kind = surface.GetType()
    if kind == GeomAbs_Cone:
        axis = surface.Cone().Axis()
    elif kind == GeomAbs_Torus:
        axis = surface.Torus().Axis()
    else:
        return triangles
    tips = {base + i for i, p in enumerate(points[base:])
            if gp_Pnt(*p).Distance(_on_axis(axis, gp_Pnt(*p))) <= TIP_MM}
    if not tips:
        return triangles
    kept = []
    for corners in triangles.tolist():
        at = [k for k, corner in enumerate(corners) if corner in tips]
        # Two corners at the tip leave no triangle.
        if len(at) > 1:
            continue
        for k in at:
            tip = corners[k]
            joined.append((tip, len(points)))
            corners[k] = len(points)
            points.append(points[tip])
            normals.append(normals[corners[(k + 1) % 3]])
        kept.append(corners)
    return np.array(kept, dtype=np.int64).reshape(-1, 3)


def _snapped(direction: Vec) -> Vec:
    for axis in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)):
        for way in (axis, (-axis[0], -axis[1], -axis[2])):
            if all(abs(a - b) <= AXIS_SLACK for a, b in zip(direction, way, strict=True)):
                return way
    return direction


def _hollow_d(surface: BRepAdaptor_Surface, points: list[Vec], normals: list[Vec],
              base: int) -> float:
    """The diameter of the round face of `surface`, whose points start at
    `base`, when its outward normals point at its middle; 0 otherwise."""
    kind = surface.GetType()
    if kind not in (GeomAbs_Cylinder, GeomAbs_Cone, GeomAbs_Sphere, GeomAbs_Torus):
        return 0.0
    around = 0.0
    inward = 0.0
    for p, n in zip(points[base:], normals[base:], strict=True):
        middle = _middle(surface, gp_Pnt(*p))
        out = (p[0] - middle.X(), p[1] - middle.Y(), p[2] - middle.Z())
        around = max(around, 2.0 * (out[0] ** 2 + out[1] ** 2 + out[2] ** 2) ** 0.5)
        inward += out[0] * n[0] + out[1] * n[1] + out[2] * n[2]
    if inward >= 0.0:
        return 0.0
    if kind == GeomAbs_Cylinder:
        return float(2.0 * surface.Cylinder().Radius())
    if kind == GeomAbs_Sphere:
        return float(2.0 * surface.Sphere().Radius())
    if kind == GeomAbs_Torus:
        return float(2.0 * surface.Torus().MinorRadius())
    return around


def _round_key(surface: BRepAdaptor_Surface) -> tuple[float, ...]:
    """Numbers that say which round surface this is, the same for every face
    that lies on it."""
    kind = surface.GetType()
    if kind == GeomAbs_Sphere:
        ball = surface.Sphere()
        at, way, sizes = ball.Location(), (0.0, 0.0, 0.0), (ball.Radius(),)
    elif kind == GeomAbs_Cylinder:
        tube = surface.Cylinder()
        at, way = _on_axis(tube.Axis(), gp_Pnt()), _one_way(tube.Axis())
        sizes = (tube.Radius(),)
    elif kind == GeomAbs_Cone:
        cone = surface.Cone()
        at, way, sizes = cone.Apex(), _one_way(cone.Axis()), (abs(cone.SemiAngle()),)
    else:
        ring = surface.Torus()
        at, way = ring.Location(), _one_way(ring.Axis())
        sizes = (ring.MajorRadius(), ring.MinorRadius())
    places = (at.X(), at.Y(), at.Z(), *sizes)
    return (float(kind.value), *(round(place, 4) + 0.0 for place in places),
            *(round(part, 6) + 0.0 for part in way))


def _runs(surface: BRepAdaptor_Surface, p: Vec) -> Vec:
    """Which way the hole with the round wall `surface` runs at `p`."""
    kind = surface.GetType()
    if kind == GeomAbs_Sphere:
        return (0.0, 0.0, 0.0)
    if kind == GeomAbs_Cylinder:
        return _one_way(surface.Cylinder().Axis())
    if kind == GeomAbs_Cone:
        return _one_way(surface.Cone().Axis())
    # Round the ring: square to its axis and to the way out from it.
    axis = surface.Torus().Axis()
    foot = _on_axis(axis, gp_Pnt(*p))
    way = _one_way(axis)
    out = (p[0] - foot.X(), p[1] - foot.Y(), p[2] - foot.Z())
    round_ = (way[1] * out[2] - way[2] * out[1], way[2] * out[0] - way[0] * out[2],
              way[0] * out[1] - way[1] * out[0])
    length = (round_[0] ** 2 + round_[1] ** 2 + round_[2] ** 2) ** 0.5
    if length <= AXIS_SLACK:
        return (0.0, 0.0, 0.0)
    return (round_[0] / length, round_[1] / length, round_[2] / length)


def _one_way(axis: gp_Ax1) -> Vec:
    """The direction of `axis`, turned so that two faces of one hole agree on
    it: its first part that is not 0 is positive."""
    way = axis.Direction()
    parts = (way.X(), way.Y(), way.Z())
    first = next((part for part in parts if abs(part) > AXIS_SLACK), 1.0)
    return parts if first > 0.0 else (-parts[0], -parts[1], -parts[2])


def _middle(surface: BRepAdaptor_Surface, p: gp_Pnt) -> gp_Pnt:
    """The middle that the round `surface` curves around at `p`."""
    kind = surface.GetType()
    if kind == GeomAbs_Sphere:
        return surface.Sphere().Location()
    if kind == GeomAbs_Cylinder:
        return _on_axis(surface.Cylinder().Axis(), p)
    if kind == GeomAbs_Cone:
        return _on_axis(surface.Cone().Axis(), p)
    # The circle in the middle of a torus's tube, at its nearest to p.
    torus = surface.Torus()
    foot, centre = _on_axis(torus.Axis(), p), torus.Location()
    out = (p.X() - foot.X(), p.Y() - foot.Y(), p.Z() - foot.Z())
    reach = (out[0] ** 2 + out[1] ** 2 + out[2] ** 2) ** 0.5
    k = torus.MajorRadius() / reach if reach > 0.0 else 0.0
    return gp_Pnt(centre.X() + k * out[0], centre.Y() + k * out[1], centre.Z() + k * out[2])


def _on_axis(axis: gp_Ax1, p: gp_Pnt) -> gp_Pnt:
    at, way = axis.Location(), axis.Direction()
    t = ((p.X() - at.X()) * way.X() + (p.Y() - at.Y()) * way.Y() + (p.Z() - at.Z()) * way.Z())
    return gp_Pnt(at.X() + t * way.X(), at.Y() + t * way.Y(), at.Z() + t * way.Z())


def _closed_in(shape: TopoDS_Shape) -> list[ShapeSet]:
    """The faces of each closed hollow of `shape`: every shell of a solid
    but its outer one."""
    found = []
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    while solids.More():
        solid = TopoDS.Solid(solids.Current())
        solids.Next()
        shells = []
        explorer = TopExp_Explorer(solid, TopAbs_SHELL)
        while explorer.More():
            shells.append(explorer.Current())
            explorer.Next()
        if len(shells) > 1:
            outer = BRepClass3d.OuterShell_s(solid)
            found += [ShapeSet(faces_of(shell)) for shell in shells if not shell.IsSame(outer)]
    return found


class _Edges:
    """The mesh points along each edge of a body, to join the faces there."""

    def __init__(self) -> None:
        self._met: dict[int, list[tuple[TopoDS_Shape, list[int]]]] = {}

    def join(self, face: TopoDS_Face, base: int, joined: list[tuple[int, int]]) -> None:
        """Adds to `joined` the points of `face`, whose first is `base`,
        that are one with points of the faces before it, or with its own
        along a seam."""
        location = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face, location)
        explorer = TopExp_Explorer(face, TopAbs_EDGE)
        while explorer.More():
            edge = TopoDS.Edge(explorer.Current())
            explorer.Next()
            polygon = BRep_Tool.PolygonOnTriangulation_s(edge, mesh, location)
            if polygon is None:
                continue
            nodes = polygon.Nodes()
            line = [base + nodes.Value(i) - 1 for i in range(nodes.Lower(), nodes.Upper() + 1)]
            # A cone's tip and a sphere's pole are an edge of no length.
            if BRep_Tool.Degenerated_s(edge):
                joined += [(line[0], other) for other in line[1:]]
                continue
            met = self._met.setdefault(hash(edge), [])
            other = next((points for known, points in met if known.IsSame(edge)), None)
            if other is None:
                met.append((edge, line))
            elif len(other) == len(line):
                joined += zip(other, line, strict=True)


def _across(corners: np.ndarray, count: int) -> np.ndarray:
    """Which side lies across each side of the triangles with these welded
    `corners`: the one other side between the same two points. A side that
    three or more triangles share, or none other, has none."""
    start = corners.reshape(-1)
    end = corners[:, [1, 2, 0]].reshape(-1)
    across = np.full(len(start), -1, dtype=np.int64)
    key = np.minimum(start, end) * max(count, 1) + np.maximum(start, end)
    order = np.argsort(key, kind="stable")
    order = order[start[order] != end[order]]
    key = key[order]
    if len(key) == 0:
        return across.reshape(-1, 3)
    first = np.flatnonzero(np.r_[True, key[1:] != key[:-1]])
    twice = first[np.diff(np.r_[first, len(key)]) == 2]
    across[order[twice]] = order[twice + 1]
    across[order[twice + 1]] = order[twice]
    return across.reshape(-1, 3)


def groups(count: int, a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """For `count` things, of which each `a` is joined to its `b`: the lowest
    number each one is joined to, through any others."""
    label = np.arange(count)
    while len(a):
        low = np.minimum(label[a], label[b])
        if bool((label[a] == label[b]).all()):
            break
        np.minimum.at(label, label[a], low)
        np.minimum.at(label, label[b], low)
        while True:
            up = label[label]
            if bool((up == label).all()):
                break
            label = up
    return label
