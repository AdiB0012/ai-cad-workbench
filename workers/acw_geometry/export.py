"""Export: a part's bodies as one STEP, 3MF or STL file (F-702;
architecture, "Worker API").

The worker replays the request's features, as `rebuild_part` does, and
writes one file into the cache folder the request names: the exact solids
for STEP, or each body meshed for 3MF and STL as closely as the request's
`resolution` asks for, and at the finest without one (`facets.py`).
Like a display mesh, the file is content-addressed: its name is the SHA-256
of its bytes and the format's extension. JSON-RPC carries only that name;
the core copies the file to where it belongs. The worker writes nothing
else (architecture rule 7).

A 3MF holds one object per body, named after it, with UUIDs derived from
the part and the body, so the same part gives the same bytes. An STL holds
every body in one binary file. Every body must mesh to a closed, outward
surface, so a slicer opens the file without repair (AC-04).

A 3MF for a slicer (`print` in the request, F-509) holds the same meshes,
named after the part. Its build items place the bodies on the plate as
they were modeled to each other: the lowest point on the plate, and the
middle of their box over the point of the plate the core names. The file
names this app as its maker, and the core's metadata goes under the app's
own namespace, which slicers leave alone.

With an `orientation`, the bodies are turned the way the part prints before
they are written, in every format (F-506, `orient.py`). A part that cannot
lie that way is not exported.

A STEP file (AP214, millimetres) holds the exact solids: the part as one
product with a child for each body, named after them, so another CAD tool
shows the same names. Its header carries a fixed time stamp instead of the
clock's, so the same part gives the same bytes here too.

`export_sizes` says what a part comes to at several resolutions, and writes
nothing.
"""

from __future__ import annotations

import ctypes
import io
import itertools
import math
import os
import re
import uuid
from pathlib import Path
from typing import Any

from build123d import Compound, Shape, Unit, export_step
from lib3mf import Lib3MF
from OCP.TopoDS import TopoDS_Shape

from acw_geometry.cache import export_folder
from acw_geometry.errors import RebuildError
from acw_geometry.facets import MEASURED_SHARE, WELD_DIGITS, followed, stray_mm
from acw_geometry.mesh import write_file
from acw_geometry.orient import Lost, laid
from acw_geometry.rebuild import measure, replay
from acw_geometry.resolution import FINEST, Resolution, resolution_request
from acw_geometry.slicer import print_layout

# The namespace of the UUIDs in a 3MF (RFC 4122, name-based).
UUID_ROOT = uuid.uuid5(uuid.NAMESPACE_URL, "https://github.com/AdiB0012/ai-cad-workbench/export")
# The XML namespace of the metadata a 3MF for a slicer carries (F-509).
PRINT_NAMESPACE = "https://github.com/AdiB0012/ai-cad-workbench/slicer-3mf/1"
# The maker a 3MF for a slicer names. Slicers apply their own settings only
# from files their own name is on, so this one names the app that wrote it.
APPLICATION = "AI CAD Workbench"
# The time stamp in a STEP file's header. ISO 10303-21 asks for one; the
# clock's would make every export of the same part differ (NF-09).
STEP_TIME_STAMP = "1970-01-01T00:00:00"
# The id the kernel gives each body's place in the product counts on from
# the last file the process wrote. Numbered from 1 in each file, the same
# part gives the same bytes in a warm worker as in a fresh one.
_STEP_USAGE_ID = re.compile(rb"NEXT_ASSEMBLY_USAGE_OCCURRENCE\('\d+'")


# A binary STL is a header and its count, then so many bytes a triangle.
STL_HEAD_BYTES = 84
STL_TRIANGLE_BYTES = 50


def _wrapper() -> Any:
    """lib3mf's entry point, from the library the package ships."""
    return Lib3MF.Wrapper(os.path.join(os.path.dirname(Lib3MF.__file__), "lib3mf"))


def _uuid(part: str, *names: str) -> str:
    return str(uuid.uuid5(UUID_ROOT, "/".join((part, *names))))


def _placement(meshes: dict[str, tuple[list[tuple[float, float, float]], Any]],
               centre: list[float]) -> tuple[float, float, float]:
    """The move that puts `meshes` on the plate: their lowest point at zero,
    the middle of their box over `centre`. Rounded like the points, so the
    same part gives the same bytes."""
    points = [p for mesh_points, _ in meshes.values() for p in mesh_points]
    low = [min(p[i] for p in points) for i in range(3)]
    high = [max(p[i] for p in points) for i in range(3)]
    # Adding 0.0 turns a negative zero into zero, so it reads "0" in the file.
    return (round(centre[0] - (low[0] + high[0]) / 2, WELD_DIGITS) + 0.0,
            round(centre[1] - (low[1] + high[1]) / 2, WELD_DIGITS) + 0.0,
            round(-low[2], WELD_DIGITS) + 0.0)


def model_bytes(part: str, bodies: dict[str, TopoDS_Shape], file_format: str,
                layout: dict[str, Any] | None = None,
                resolution: Resolution = FINEST) -> tuple[bytes, dict[str, int]]:
    """The file of `bodies` in `file_format`, meshed at `resolution`, and each
    body's number of triangles. With `layout`, a checked `print` field, the 3MF is the one
    for a slicer: placed on the plate, named as the core's metadata calls
    the part, with that metadata. Raises `RebuildError` when a body does not mesh to a
    closed, outward surface."""
    wrapper = _wrapper()
    model = wrapper.CreateModel()
    model.SetUnit(Lib3MF.ModelUnit.MilliMeter)
    counts: dict[str, int] = {}
    position = Lib3MF.Position
    triangle = Lib3MF.Triangle
    meshes = {name: followed(shape, resolution) for name, shape in sorted(bodies.items())}
    called = part
    if layout is None:
        transform = wrapper.GetIdentityTransform()
    else:
        called = layout["metadata"].get("name", part)
        transform = wrapper.GetTranslationTransform(
            *_placement(meshes, layout["plate_center_mm"]))
        metadata = model.GetMetaDataGroup()
        metadata.AddMetaData("", "Application", APPLICATION, "string", False)
        metadata.AddMetaData("", "Title", called, "string", False)
        for key, text in sorted(layout["metadata"].items()):
            metadata.AddMetaData(PRINT_NAMESPACE, key, text, "string", False)
    for name, (points, tris) in meshes.items():
        mesh = model.AddMeshObject()
        if layout is None:
            mesh.SetName(name)
        else:
            # The slicer lists the part, which is what the user knows.
            mesh.SetName(called if len(meshes) == 1 else f"{called} {name}")
        mesh.SetUUID(_uuid(part, "body", name))
        mesh.SetGeometry([position((ctypes.c_float * 3)(*p)) for p in points],
                         [triangle((ctypes.c_uint * 3)(*t)) for t in tris])
        if not mesh.IsValid() or not mesh.IsManifoldAndOriented():
            raise RebuildError(
                "KERNEL_FAILED", None,
                f"body {name!r} does not mesh to a closed surface, so a slicer would have to"
                " repair it")
        item = model.AddBuildItem(mesh, transform)
        item.SetUUID(_uuid(part, "item", name))
        counts[name] = len(tris)
    model.SetBuildUUID(_uuid(part, "build"))
    writer = model.QueryWriter(file_format)
    return bytes(writer.WriteToBuffer()), counts


def step_bytes(part: str, bodies: dict[str, TopoDS_Shape]) -> bytes:
    """The STEP file of `bodies`: one product named `part`, with a child
    named after each body, in millimetres. The exact solids go in; nothing
    is meshed."""
    children = []
    for name, shape in sorted(bodies.items()):
        child = Shape.cast(shape)
        child.label = name
        children.append(child)
    product = Compound(children=children)
    product.label = part
    out = io.BytesIO()
    if not export_step(product, out, unit=Unit.MM, timestamp=STEP_TIME_STAMP):
        raise RebuildError("KERNEL_FAILED", None, "the kernel could not write the STEP file")
    ids = itertools.count(1)
    return _STEP_USAGE_ID.sub(
        lambda _: b"NEXT_ASSEMBLY_USAGE_OCCURRENCE('%d'" % next(ids), out.getvalue())


def export_part(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the features of `params`, write its bodies as one file in
    `params["format"]` to the folder `params["out_dir"]` names, and describe
    the file. A STEP file holds no triangles, so its result counts none.
    With `params["print"]`, the 3MF is the one for a slicer (F-509).
    `params["resolution"]` asks for fewer triangles, which a STEP file has none
    of."""
    file_format = params["format"]
    folder: Path = export_folder(params["out_dir"])
    layout = print_layout(params["print"]) if "print" in params else None
    if layout is not None and file_format != "3mf":
        raise ValueError("print takes the 3mf format")
    state, _features = replay(params)
    try:
        shapes = {name: body.shape
                  for name, body in laid(state, params.get("orientation")).items()}
    except Lost as lost:
        raise RebuildError(lost.code, None, lost.detail, reference=lost.reference) from lost
    if not shapes:
        raise RebuildError("INVALID_INPUT", None, "the part has no body to export")
    volumes = {name: measure(shapes[name])["volume_mm3"] for name in sorted(shapes)}
    if file_format == "step":
        data = step_bytes(params["part"], shapes)
        counts = None
    else:
        resolution = resolution_request(params["resolution"]) if "resolution" in params else FINEST
        data, counts = model_bytes(params["part"], shapes, file_format, layout, resolution)
    handle = write_file(data, folder, f".{file_format}")
    result: dict[str, Any] = {
        "part": params["part"],
        "format": file_format,
        "file": f"{handle}.{file_format}",
        "bytes": len(data),
        "bodies": {name: {"volume_mm3": volumes[name]} for name in sorted(shapes)},
    }
    if counts is not None:
        result["triangles"] = sum(counts.values())
        for name in sorted(shapes):
            result["bodies"][name]["triangles"] = counts[name]
    return result


def export_sizes(params: dict[str, Any]) -> dict[str, Any]:
    """What the part of `params` comes to at each of `params["resolutions"]`:
    how far its mesh lies from the surfaces at most, its triangles, and the
    bytes of its 3MF and its STL. Nothing is written."""
    asked = [resolution_request(value) for value in params["resolutions"]]
    state, _features = replay(params)
    shapes = {name: body.shape for name, body in state.bodies.items()}
    if not shapes:
        raise RebuildError("INVALID_INPUT", None, "the part has no body to export")
    sizes = []
    for resolution in asked:
        data, counts = model_bytes(params["part"], shapes, "3mf", None, resolution)
        count = sum(counts.values())
        sizes.append({
            "max_error_mm": _at_most(resolution, max(map(stray_mm, shapes.values()))),
            "triangles": count,
            "bytes": {"3mf": len(data), "stl": STL_HEAD_BYTES + STL_TRIANGLE_BYTES * count},
        })
    return {"part": params["part"], "sizes": sizes}


def _at_most(resolution: Resolution, stray: float) -> float:
    """What the mesh of a part keeps to: what `resolution` asks for, or
    `stray` and a little more where even the finest mesh does not. The kernel
    misses its own tolerance there, or the shape's edges are no better."""
    stray /= MEASURED_SHARE
    return resolution.max_error_mm if stray <= resolution.max_error_mm else math.ceil(stray * 1000) / 1000
