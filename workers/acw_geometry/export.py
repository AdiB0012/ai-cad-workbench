"""Export: a part's bodies as one 3MF or STL file (F-702; architecture,
"Worker API").

The worker replays the request's features, as `rebuild_part` does, meshes
each body with the export tolerances and writes one file into the cache
folder the request names. Like a display mesh, the file is
content-addressed: its name is the SHA-256 of its bytes and the format's
extension. JSON-RPC carries only that name; the core copies the file to
where it belongs. The worker writes nothing else (architecture rule 7).

The tolerances are fixed and finer than the viewport's (NF-09): a facet
strays from the surface by at most `LINEAR_MM`, and neighbouring facets
differ by at most `ANGULAR_DEG`. On a 6 mm hole the angle decides: 72
facets, whose flats lie 0.003 mm inside the circle. Any triangulation a
shape carries is dropped first, so the bytes depend on the body alone.

A 3MF holds one object per body, named after it, with UUIDs derived from
the part and the body, so the same part gives the same bytes. An STL holds
every body in one binary file. Every body must mesh to a closed, outward
surface, so a slicer opens the file without repair (AC-04).
"""

from __future__ import annotations

import ctypes
import math
import os
import uuid
from pathlib import Path
from typing import Any

from lib3mf import Lib3MF
from OCP.BRep import BRep_Tool
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Shape

from acw_geometry.cache import export_folder
from acw_geometry.errors import RebuildError
from acw_geometry.mesh import write_file
from acw_geometry.naming import faces_of
from acw_geometry.rebuild import measure, replay

# Fixed export tolerances (NF-09).
LINEAR_MM = 0.01
ANGULAR_DEG = 5.0
# Mesh points closer than this are one point: OpenCascade meshes a shared
# edge once, but each face holds its own copy of the edge's points.
WELD_DIGITS = 6
# The namespace of the UUIDs in a 3MF (RFC 4122, name-based).
UUID_ROOT = uuid.uuid5(uuid.NAMESPACE_URL, "https://github.com/AdiB0012/ai-cad-workbench/export")


def _wrapper() -> Any:
    """lib3mf's entry point, from the library the package ships."""
    return Lib3MF.Wrapper(os.path.join(os.path.dirname(Lib3MF.__file__), "lib3mf"))


def triangles(shape: TopoDS_Shape) -> tuple[list[tuple[float, float, float]], list[tuple[int, int, int]]]:
    """The export mesh of `shape`: welded points, and triangles that wind
    counter-clockwise seen from outside."""
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, LINEAR_MM, False, math.radians(ANGULAR_DEG), False)
    points: list[tuple[float, float, float]] = []
    index: dict[tuple[float, float, float], int] = {}
    out: list[tuple[int, int, int]] = []
    for face in faces_of(shape):
        location = TopLoc_Location()
        triangulation = BRep_Tool.Triangulation_s(face, location)
        if triangulation is None:
            raise RebuildError("KERNEL_FAILED", "export", "a face of the part could not be meshed")
        transform = location.Transformation()
        # A reversed face, or a mirroring location, turns the winding round.
        swap = (face.Orientation() == TopAbs_REVERSED) != transform.IsNegative()
        local = []
        for i in range(1, triangulation.NbNodes() + 1):
            p = triangulation.Node(i).Transformed(transform)
            key = (round(p.X(), WELD_DIGITS), round(p.Y(), WELD_DIGITS), round(p.Z(), WELD_DIGITS))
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
    return points, out


def _uuid(part: str, *names: str) -> str:
    return str(uuid.uuid5(UUID_ROOT, "/".join((part, *names))))


def model_bytes(part: str, bodies: dict[str, TopoDS_Shape], file_format: str) -> tuple[bytes, dict[str, int]]:
    """The file of `bodies` in `file_format`, and each body's number of
    triangles. Raises `RebuildError` when a body does not mesh to a closed,
    outward surface."""
    wrapper = _wrapper()
    model = wrapper.CreateModel()
    model.SetUnit(Lib3MF.ModelUnit.MilliMeter)
    counts: dict[str, int] = {}
    position = Lib3MF.Position
    triangle = Lib3MF.Triangle
    for name, shape in sorted(bodies.items()):
        points, tris = triangles(shape)
        mesh = model.AddMeshObject()
        mesh.SetName(name)
        mesh.SetUUID(_uuid(part, "body", name))
        mesh.SetGeometry([position((ctypes.c_float * 3)(*p)) for p in points],
                         [triangle((ctypes.c_uint * 3)(*t)) for t in tris])
        if not mesh.IsValid() or not mesh.IsManifoldAndOriented():
            raise RebuildError(
                "KERNEL_FAILED", "export",
                f"body {name!r} does not mesh to a closed surface, so a slicer would have to"
                " repair it")
        item = model.AddBuildItem(mesh, wrapper.GetIdentityTransform())
        item.SetUUID(_uuid(part, "item", name))
        counts[name] = len(tris)
    model.SetBuildUUID(_uuid(part, "build"))
    writer = model.QueryWriter(file_format)
    return bytes(writer.WriteToBuffer()), counts


def export_part(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the features of `params`, write its bodies as one file in
    `params["format"]` to the folder `params["out_dir"]` names, and describe
    the file."""
    file_format = params["format"]
    folder: Path = export_folder(params["out_dir"])
    state, _features = replay(params)
    shapes = {name: body.shape for name, body in state.bodies.items()}
    if not shapes:
        raise RebuildError("INVALID_INPUT", "export", "the part has no body to export")
    data, counts = model_bytes(params["part"], shapes, file_format)
    handle = write_file(data, folder, f".{file_format}")
    return {
        "part": params["part"],
        "format": file_format,
        "file": f"{handle}.{file_format}",
        "bytes": len(data),
        "triangles": sum(counts.values()),
        "bodies": {
            name: {"triangles": counts[name], "volume_mm3": measure(shapes[name])["volume_mm3"]}
            for name in sorted(shapes)
        },
    }
