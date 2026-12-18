"""Display meshes of a part's bodies (architecture, "Caches and meshes"; AD-05).

After a rebuild the worker tessellates each body and writes the mesh to the
project's `.cache/mesh/` folder. The file is content-addressed: its name is
the SHA-256 of its bytes. JSON-RPC carries only that handle, so messages stay
small and a mesh the viewport has seen loads again for free.

The tolerances are fixed (NF-09): the same body gives the same bytes. The
linear deflection is a share of the body's size, so a small part is as smooth
on screen as a large one, with a floor for tiny parts. The mesh is for the
viewport only; export uses its own, finer tolerances (F-702).

A file holds, little-endian, every section 4-byte aligned (layout version 1):

| Section | Type | Count |
| --- | --- | --- |
| magic `ACWM`, version, V, T, F, E, P, 0 | 4 bytes, then u32 | 8 |
| positions in mm | f32 x, y, z | V |
| normals | f32 x, y, z | V |
| triangles, wound counter-clockwise seen from outside | u32 a, b, c | T |
| first triangle of each face, then T | u32 | F + 1 |
| the two faces each edge lies between | u32 a, b | E |
| first point of each edge, then P | u32 | E + 1 |
| edge polyline points in mm | f32 x, y, z | P |

Faces and edges are numbered in the order the kernel's explorer meets them.
The face numbers index the `faces` list of the rebuild result, which holds
each face's names (Appendix B, 5.1), so the viewport can turn a picked
triangle into a named reference (F-110). An edge on the seam of a single
face lies between that face and itself.
"""

from __future__ import annotations

import hashlib
import math
import os
import struct
import tempfile
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepLib import BRepLib_ToolTriangulatedShape
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.TopAbs import TopAbs_EDGE, TopAbs_REVERSED
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import faces_of

MAGIC = b"ACWM"
VERSION = 1
HEADER = struct.Struct("<4s7I")

# Fixed tolerances (NF-09). The chord may stray from the surface by this
# share of the body's diagonal, but never less than the floor.
LINEAR_SHARE = 0.001
LINEAR_FLOOR_MM = 0.01
ANGULAR_RAD = math.radians(20.0)

@dataclass(frozen=True)
class Mesh:
    """A body's mesh as bytes, with its faces in the file's order."""

    data: bytes
    faces: list[TopoDS_Face]
    triangles: int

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


def _edges_between(faces: list[TopoDS_Face]) -> list[tuple[TopoDS_Edge, int, int]]:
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


def tessellate(shape: TopoDS_Shape) -> Mesh:
    """The display mesh of `shape`."""
    BRepMesh_IncrementalMesh(shape, deflection(shape), False, ANGULAR_RAD, False)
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
        BRepLib_ToolTriangulatedShape.ComputeNormals_s(face, triangulation)
        transform = location.Transformation()
        reversed_ = face.Orientation() == TopAbs_REVERSED
        sign = -1.0 if reversed_ else 1.0
        base = len(positions) // 3
        for i in range(1, triangulation.NbNodes() + 1):
            point = triangulation.Node(i).Transformed(transform)
            positions += (point.X(), point.Y(), point.Z())
            normal = triangulation.Normal(i).Transformed(transform)
            normals += (sign * normal.X(), sign * normal.Y(), sign * normal.Z())
        for i in range(1, triangulation.NbTriangles() + 1):
            a, b, c = triangulation.Triangle(i).Get()
            if reversed_:
                b, c = c, b
            triangles += (base + a - 1, base + b - 1, base + c - 1)
        face_start.append(len(triangles) // 3)

    edge_faces: list[int] = []
    edge_start = [0]
    points: list[float] = []
    for edge, first, second in _edges_between(faces):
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
        edge_faces += (first, second)
        edge_start.append(len(points) // 3)

    count = len(triangles) // 3
    header = HEADER.pack(MAGIC, VERSION, len(positions) // 3, count, len(faces),
                         len(edge_faces) // 2, len(points) // 3, 0)
    data = b"".join([
        header,
        np.asarray(positions, dtype="<f4").tobytes(),
        np.asarray(normals, dtype="<f4").tobytes(),
        np.asarray(triangles, dtype="<u4").tobytes(),
        np.asarray(face_start, dtype="<u4").tobytes(),
        np.asarray(edge_faces, dtype="<u4").tobytes(),
        np.asarray(edge_start, dtype="<u4").tobytes(),
        np.asarray(points, dtype="<f4").tobytes(),
    ])
    return Mesh(data=data, faces=faces, triangles=count)


def write(mesh: Mesh, folder: Path) -> str:
    """Write `mesh` under its handle in `folder`, unless it is there already,
    and return the handle. A half-written file never takes the name: the
    bytes go to a temporary file in the same folder, which then replaces it."""
    folder.mkdir(parents=True, exist_ok=True)
    handle = mesh.handle
    target = folder / f"{handle}.bin"
    if target.is_file():
        return handle
    fd, temporary = tempfile.mkstemp(dir=folder, prefix=".", suffix=".part")
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(mesh.data)
        os.replace(temporary, target)
    except BaseException:
        Path(temporary).unlink(missing_ok=True)
        raise
    return handle
