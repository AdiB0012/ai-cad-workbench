"""Display meshes of a part's bodies (architecture, "Caches and meshes"; AD-05).

After a rebuild the worker tessellates each body and writes the mesh to the
project's `.cache/mesh/` folder. The file is content-addressed: its name is
the SHA-256 of its bytes. JSON-RPC carries only that handle, so messages stay
small and a mesh the viewport has seen loads again for free.

The tolerances are fixed (NF-09): the same body gives the same bytes. Any
triangulation a shape already carries is dropped first, because the mesher
keeps one that is fine enough, and the bytes would then depend on what was
meshed before. The linear deflection is a share of the body's size, so a small part is as smooth
on screen as a large one, with a floor for tiny parts. The mesh is for the
viewport only; export uses its own, finer tolerances (F-702). Where the
kernel leaves a free-form face further off than that, `closer.py` goes on.

The file's layout is in the architecture, "Caches and meshes". Triangles
are grouped by face, so a face is a range of triangles, and an edge is
written as the two faces it lies between.

Faces and edges are numbered in the order the kernel's explorer meets them.
The face numbers index the `faces` list of the rebuild result, which holds
each face's names (Appendix B, 5.1), so the viewport can turn a picked
triangle into a named reference (F-110). An edge on the seam of a single
face lies between that face and itself.

Each edge says whether its two faces meet smoothly there, so the viewport
can draw the border of a rounding lighter than a sharp edge (F-109). The
angle comes from the kernel's surfaces: a mesh has a crease at every edge
of a round face.
"""

from __future__ import annotations

import hashlib
import math
import os
import struct
import tempfile
from dataclasses import dataclass, replace
from pathlib import Path

import numpy as np
from numpy.typing import NDArray
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve2d
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepGProp import BRepGProp_Face
from OCP.BRepLib import BRepLib_ToolTriangulatedShape
from OCP.BRepTools import BRepTools
from OCP.gp import gp, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopAbs import TopAbs_EDGE, TopAbs_REVERSED
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.cache import sweep
from acw_geometry.closer import mesh_closely
from acw_geometry.naming import faces_of

MAGIC = b"ACWM"
VERSION = 2
HEADER = struct.Struct("<4s7I")

# Fixed tolerances (NF-09). The chord may stray from the surface by this
# share of the body's diagonal, but never less than the floor.
LINEAR_SHARE = 0.001
LINEAR_FLOOR_MM = 0.01
ANGULAR_RAD = math.radians(20.0)

# Two faces meet smoothly where the surface turns by at most this along their
# whole edge. It is what Rhino takes unless told otherwise, 1 degree
# (RhinoCommon, `BrepEdge.IsSmoothManifoldEdge`). Much less would call a smooth
# loft creased: where its profiles change fast, two of its strips can stray
# from each other by most of a degree.
CREASE_RAD = math.radians(1.0)
# How many points along an edge the crease is measured at.
CREASE_POINTS = 48

# The mode of a mesh file, so every user of a shared project can read it.
FILE_MODE = 0o644


@dataclass(frozen=True)
class Mesh:
    """A body's mesh as bytes, with its faces in the file's order."""

    data: bytes
    faces: list[TopoDS_Face]
    triangles: int
    # The two faces of each edge, by their numbers, in the file's order.
    edges: list[tuple[int, int]]
    # Its points, and how far the surface may lie outside them, in mm.
    points: NDArray[np.float64]
    stray_mm: float

    @property
    def handle(self) -> str:
        """The SHA-256 of the bytes, which names the file."""
        return hashlib.sha256(self.data).hexdigest()


def deflection(shape: TopoDS_Shape) -> float:
    """The linear deflection for `shape`, in mm."""
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    if box.IsVoid():
        return LINEAR_FLOOR_MM
    diagonal = box.CornerMin().Distance(box.CornerMax())
    return max(LINEAR_FLOOR_MM, LINEAR_SHARE * diagonal)


def edges_between(faces: list[TopoDS_Face]) -> list[tuple[TopoDS_Edge, int, int]]:
    """Each edge once, in the order the faces meet it, with the first two
    faces it lies between. An edge of one face only lies between that face
    and itself. Degenerate edges, such as a cone's tip, are left out."""
    buckets: dict[int, list[list[object]]] = {}
    found: list[list[object]] = []
    for index, face in enumerate(faces):
        explorer = TopExp_Explorer(face, TopAbs_EDGE)
        while explorer.More():
            edge = TopoDS.Edge(explorer.Current())
            explorer.Next()
            if BRep_Tool.Degenerated_s(edge):
                continue
            bucket = buckets.setdefault(hash(edge), [])
            for item in bucket:
                if item[0].IsSame(edge):  # type: ignore[attr-defined]
                    if len(item) < 3 and item[1] != index:
                        item.append(index)
                    break
            else:
                item = [edge, index]
                bucket.append(item)
                found.append(item)
    return [(item[0], item[1], item[2] if len(item) > 2 else item[1])  # type: ignore[misc]
            for item in found]


def _smooth(edge: TopoDS_Edge, first: TopoDS_Face, second: TopoDS_Face) -> bool:
    """Whether the two faces meet at `edge` without a crease along its whole
    length: at each point their outward normals are at most `CREASE_RAD`
    apart. A seam has the same face on both sides.

    The kernel's own `BRepLib.ContinuityOfFaces` does not serve: it calls
    every border of a rounded foot of an oval loft creased, though the
    normals there agree to 1e-4 degrees.
    """
    # The second face meets the edge the other way round, which also gives
    # the other side of a seam.
    turned = TopoDS.Edge(edge.Reversed())
    sides = [(BRepAdaptor_Curve2d(edge, first), BRepGProp_Face(first), gp_Vec()),
             (BRepAdaptor_Curve2d(turned, second), BRepGProp_Face(second), gp_Vec())]
    start, end = sides[0][0].FirstParameter(), sides[0][0].LastParameter()
    point = gp_Pnt()
    measured = False
    for i in range(CREASE_POINTS):
        # Never the ends themselves: a surface may have no normal at its tip.
        t = start + (end - start) * (i + 0.5) / CREASE_POINTS
        for curve, surface, normal in sides:
            uv = curve.Value(t)
            surface.Normal(uv.X(), uv.Y(), point, normal)
        one, other = sides[0][2], sides[1][2]
        if min(one.Magnitude(), other.Magnitude()) <= gp.Resolution_s():
            continue
        if one.Angle(other) > CREASE_RAD:
            return False
        measured = True
    return measured


@dataclass(frozen=True)
class Arrays:
    """A mesh in numbers, before it is packed: each face's own vertices with
    their normals, the triangles by face, and the edges as lines of points."""

    positions: NDArray[np.float64]
    normals: NDArray[np.float64]
    triangles: NDArray[np.int64]
    face_start: list[int]
    # The two faces of each edge, whether they meet smoothly there, and where
    # its points start.
    edges: list[tuple[int, int]]
    edge_smooth: list[int]
    edge_start: list[int]
    points: NDArray[np.float64]
    # How far the surface may lie from the triangles, in mm.
    stray_mm: float = 0.0

    def moved(self, to: gp_Trsf) -> Arrays:
        """The same mesh moved and turned by `to`, which keeps sizes."""
        rows = np.array([[to.Value(i, j) for j in range(1, 5)] for i in range(1, 4)])
        turn, move = rows[:, :3], rows[:, 3]

        def turned(vectors: NDArray[np.float64]) -> NDArray[np.float64]:
            return np.stack([vectors[:, 0] * row[0] + vectors[:, 1] * row[1]
                             + vectors[:, 2] * row[2] for row in turn], axis=1)

        return replace(self, positions=turned(self.positions) + move,
                       normals=turned(self.normals), points=turned(self.points) + move)

    def packed(self) -> bytes:
        """The file's bytes (architecture, "Caches and meshes")."""
        header = HEADER.pack(MAGIC, VERSION, len(self.positions), len(self.triangles),
                             len(self.face_start) - 1, len(self.edges), len(self.points), 0)
        return b"".join([
            header,
            np.asarray(self.positions, dtype="<f4").tobytes(),
            np.asarray(self.normals, dtype="<f4").tobytes(),
            np.asarray(self.triangles, dtype="<u4").tobytes(),
            np.asarray(self.face_start, dtype="<u4").tobytes(),
            np.asarray(self.edges, dtype="<u4").tobytes(),
            np.asarray(self.edge_smooth, dtype="<u4").tobytes(),
            np.asarray(self.edge_start, dtype="<u4").tobytes(),
            np.asarray(self.points, dtype="<f4").tobytes(),
        ])


def tessellate(shape: TopoDS_Shape) -> Mesh:
    """The display mesh of `shape`."""
    faces, mesh = arrays(shape)
    return Mesh(data=mesh.packed(), faces=faces, triangles=len(mesh.triangles), edges=mesh.edges,
                points=mesh.positions, stray_mm=mesh.stray_mm)


def arrays(shape: TopoDS_Shape) -> tuple[list[TopoDS_Face], Arrays]:
    """The faces of `shape` in the mesh's order, and its display mesh."""
    BRepTools.Clean_s(shape)
    stray = deflection(shape)
    mesh_closely(shape, stray, ANGULAR_RAD)
    faces = faces_of(shape)
    positions: list[float] = []
    normals: list[float] = []
    triangles: list[int] = []
    face_start = [0]
    for face in faces:
        location = TopLoc_Location()
        triangulation = BRep_Tool.Triangulation_s(face, location)
        if triangulation is None:
            face_start.append(face_start[-1])
            continue
        # The normals follow the surface's own direction, whatever the
        # face's orientation, and so does the triangles' winding: a reversed
        # face, whose material lies on the other side, turns both round.
        BRepLib_ToolTriangulatedShape.ComputeNormals_s(face, triangulation)
        transform = location.Transformation()
        reversed_ = face.Orientation() == TopAbs_REVERSED
        sign = -1.0 if reversed_ else 1.0
        # A mirroring location turns the winding round once more; the
        # normals, moved as vectors, need nothing.
        swap = reversed_ != transform.IsNegative()
        base = len(positions) // 3
        for i in range(1, triangulation.NbNodes() + 1):
            point = triangulation.Node(i).Transformed(transform)
            positions += (point.X(), point.Y(), point.Z())
            normal = triangulation.Normal(i).Transformed(transform)
            normals += (sign * normal.X(), sign * normal.Y(), sign * normal.Z())
        for i in range(1, triangulation.NbTriangles() + 1):
            a, b, c = triangulation.Triangle(i).Get()
            if swap:
                b, c = c, b
            triangles += (base + a - 1, base + b - 1, base + c - 1)
        face_start.append(len(triangles) // 3)

    edge_faces: list[tuple[int, int]] = []
    edge_smooth: list[int] = []
    edge_start = [0]
    points: list[float] = []
    for edge, first, second in edges_between(faces):
        location = TopLoc_Location()
        triangulation = BRep_Tool.Triangulation_s(faces[first], location)
        polygon = (BRep_Tool.PolygonOnTriangulation_s(edge, triangulation, location)
                   if triangulation is not None else None)
        if polygon is not None:
            transform = location.Transformation()
            nodes = polygon.Nodes()
            for i in range(nodes.Lower(), nodes.Upper() + 1):
                point = triangulation.Node(nodes.Value(i)).Transformed(transform)
                points += (point.X(), point.Y(), point.Z())
        edge_faces.append((first, second))
        edge_smooth.append(int(_smooth(edge, faces[first], faces[second])))
        edge_start.append(len(points) // 3)

    return faces, Arrays(
        positions=np.array(positions, dtype=np.float64).reshape(-1, 3),
        normals=np.array(normals, dtype=np.float64).reshape(-1, 3),
        triangles=np.array(triangles, dtype=np.int64).reshape(-1, 3),
        face_start=face_start, edges=edge_faces, edge_smooth=edge_smooth, edge_start=edge_start,
        points=np.array(points, dtype=np.float64).reshape(-1, 3), stray_mm=stray)


_swept: set[Path] = set()


def write(mesh: Mesh, folder: Path) -> str:
    """Write `mesh` under its handle in `folder` (see `write_file`) and
    return the handle."""
    return write_file(mesh.data, folder, ".bin")


def write_file(data: bytes, folder: Path, suffix: str) -> str:
    """Write `data` in `folder` as `<handle><suffix>`, where the handle is
    the SHA-256 of the bytes, unless a file of its size is there already,
    and return the handle. The bytes go to a temporary file in the same
    folder, reach the disk, and then take the name, so a crash cannot leave
    a short file under a handle. The first write to a folder in a worker's
    life sweeps what killed workers left there."""
    folder.mkdir(parents=True, exist_ok=True)
    if folder not in _swept:
        sweep(folder)
        _swept.add(folder)
    handle = hashlib.sha256(data).hexdigest()
    target = folder / f"{handle}{suffix}"
    if _is_there(target, len(data)):
        return handle
    fd, temporary = tempfile.mkstemp(dir=folder, prefix=".", suffix=".part")
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
        os.chmod(temporary, FILE_MODE)
        try:
            os.replace(temporary, target)
        except PermissionError:
            # Windows refuses it while another worker does the same for the
            # same bytes, as for a screw that several parts have (AD-12).
            if not _is_there(target, len(data)):
                raise
            Path(temporary).unlink(missing_ok=True)
    except BaseException:
        Path(temporary).unlink(missing_ok=True)
        raise
    return handle


def _is_there(file: Path, size: int) -> bool:
    try:
        return file.stat().st_size == size
    except FileNotFoundError:
        return False
