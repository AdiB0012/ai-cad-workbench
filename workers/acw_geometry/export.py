"""Export: a part's bodies as one STEP, 3MF or STL file (F-702), or the
outline of one of its flat faces as DXF or SVG (F-703; `outline.py`)
(architecture, "Worker API").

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

The 3MF of a whole plate (`export_plate`, F-511) holds one object per part,
and one build item for each of its pieces. So a part that lies there four
times is in the file once. A part of several bodies is one object made of
them: a slicer that found bodies at different heights would take everything
on the plate for one object. Each piece is turned about Z and centred where
the core says, its lowest point on the plate.

Where the core says which parts get supports, each piece is an object of its
own that refers to the part's mesh, and the file says so of each in the words
of Bambu Studio and OrcaSlicer (`Metadata/model_settings.config`). They read
that from any 3MF, but of an object with several items for its first alone.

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
from xml.sax.saxutils import quoteattr

import numpy as np
from build123d import Compound, Shape, Unit, export_step
from lib3mf import Lib3MF
from OCP.TopoDS import TopoDS_Shape

from acw_geometry.cache import OUTLINE_FORMATS, export_folder
from acw_geometry.cutout import cut_out
from acw_geometry.errors import RebuildError
from acw_geometry.facets import MEASURED_SHARE, WELD_DIGITS, followed, stray_mm
from acw_geometry.mesh import write_file
from acw_geometry.orient import Lost, laid
from acw_geometry.outline import outline
from acw_geometry.outline_file import drawn
from acw_geometry.rebuild import measure, replay
from acw_geometry.resolution import FINEST, Resolution, resolution_request
from acw_geometry.slicer import piece_key, plate_request, print_layout

# The namespace of the UUIDs in a 3MF (RFC 4122, name-based).
UUID_ROOT = uuid.uuid5(uuid.NAMESPACE_URL, "https://github.com/AdiB0012/ai-cad-workbench/export")
# The XML namespace of the metadata a 3MF for a slicer carries (F-509).
PRINT_NAMESPACE = "https://github.com/AdiB0012/ai-cad-workbench/slicer-3mf/1"
# The maker a 3MF for a slicer names. Slicers apply their own settings only
# from files their own name is on, so this one names the app that wrote it.
APPLICATION = "AI CAD Workbench"
# Where Bambu Studio and OrcaSlicer look for the settings of single objects,
# and the relation their own files give it (`bbs_3mf.cpp`).
SETTINGS_FILE = "/Metadata/model_settings.config"
SETTINGS_RELATION = "http://schemas.bambulab.com/package/2021/settings"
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


# The points and the triangles of a body, by the body's name.
Meshes = dict[str, tuple[list[tuple[float, float, float]], Any]]


def _box(meshes: Meshes, turn_deg: int) -> tuple[list[float], list[float]]:
    """The box around `meshes`, turned by `turn_deg` about Z."""
    points = np.array([p for mesh_points, _ in meshes.values() for p in mesh_points])
    x, y, z = points[:, 0], points[:, 1], points[:, 2]
    cos, sin = _way(turn_deg)
    sides = (cos * x - sin * y, sin * x + cos * y, z)
    return [float(side.min()) for side in sides], [float(side.max()) for side in sides]


def _way(turn_deg: int) -> tuple[float, float]:
    """The cosine and the sine of a turn: exact for quarter turns."""
    if turn_deg % 90 == 0:
        return [(1, 0), (0, 1), (-1, 0), (0, -1)][turn_deg // 90 % 4]
    return math.cos(math.radians(turn_deg)), math.sin(math.radians(turn_deg))


def _placement(meshes: Meshes, centre: list[float],
               turn_deg: int = 0) -> tuple[float, float, float]:
    """The move that puts `meshes`, turned by `turn_deg` about Z, on the
    plate: their lowest point at zero, the middle of their box over `centre`.
    Rounded like the points, so the same part gives the same bytes."""
    low, high = _box(meshes, turn_deg)
    x, y = ((low[i] + high[i]) / 2 for i in (0, 1))
    # Adding 0.0 turns a negative zero into zero, so it reads "0" in the file.
    return (round(centre[0] - x, WELD_DIGITS) + 0.0,
            round(centre[1] - y, WELD_DIGITS) + 0.0,
            round(-low[2], WELD_DIGITS) + 0.0)


def _turned(turn_deg: int, move: tuple[float, float, float]) -> Any:
    """The 3MF transform that turns by `turn_deg` about Z and then moves by
    `move`. A 3MF multiplies a point, as a row, with the matrix."""
    cos, sin = _way(turn_deg)
    transform = Lib3MF.Transform()
    for i, row in enumerate(((cos, sin, 0), (-sin, cos, 0), (0, 0, 1), move)):
        for j, value in enumerate(row):
            transform.Fields[i][j] = value
    return transform


def _add_mesh(model: Any, name: str, uid: str, mesh: tuple[list[Any], Any], body: str) -> Any:
    """`mesh` as an object of `model`. Raises `RebuildError` when it is not a
    closed, outward surface."""
    points, tris = mesh
    added = model.AddMeshObject()
    added.SetName(name)
    added.SetUUID(uid)
    added.SetGeometry([Lib3MF.Position((ctypes.c_float * 3)(*p)) for p in points],
                      [Lib3MF.Triangle((ctypes.c_uint * 3)(*t)) for t in tris])
    if not added.IsValid() or not added.IsManifoldAndOriented():
        raise RebuildError(
            "KERNEL_FAILED", None,
            f"body {body!r} does not mesh to a closed surface, so a slicer would have to"
            " repair it")
    return added


def _describe(model: Any, title: str, metadata: dict[str, str]) -> None:
    """Names this app as the maker of `model`, `title` as what it shows, and
    the core's metadata."""
    group = model.GetMetaDataGroup()
    group.AddMetaData("", "Application", APPLICATION, "string", False)
    group.AddMetaData("", "Title", title, "string", False)
    for key, text in sorted(metadata.items()):
        group.AddMetaData(PRINT_NAMESPACE, key, text, "string", False)


def _made_of(model: Any, called: str, key: tuple[str, ...], bodies: dict[str, Any],
             *piece: str) -> Any:
    """An object `called` so that refers to those of `bodies`, for the part
    `key` names, or for one `piece` of it."""
    whole = model.AddComponentsObject()
    whole.SetName(called)
    whole.SetUUID(_uuid(*key, "part", *piece))
    for name, body in bodies.items():
        component = whole.AddComponent(body, _wrapper().GetIdentityTransform())
        component.SetUUID(_uuid(*key, "component", name, *piece))
    return whole


def _tell_supports(model: Any, objects: list[tuple[Any, str, bool]]) -> None:
    """Tells Bambu Studio and OrcaSlicer of each of `objects`, with its name,
    whether it gets supports, where the user's print settings have them on."""
    lines = ['<?xml version="1.0" encoding="UTF-8"?>', "<config>"]
    for added, called, supports in objects:
        # A slicer that finds an object here takes its name from here too.
        lines += [f'  <object id="{added.GetModelResourceID()}">',
                  f'    <metadata key="name" value={quoteattr(called)}/>',
                  f'    <metadata key="enable_support" value="{int(supports)}"/>',
                  "  </object>"]
    lines += ["</config>", ""]
    model.AddCustomContentType("config", "text/xml")
    model.AddAttachment(SETTINGS_FILE, SETTINGS_RELATION).ReadFromBuffer(
        "\n".join(lines).encode())


def model_bytes(part: str, bodies: dict[str, TopoDS_Shape], file_format: str,
                layout: dict[str, Any] | None = None,
                resolution: Resolution = FINEST) -> tuple[bytes, dict[str, int]]:
    """The file of `bodies` in `file_format`, meshed at `resolution`, and each
    body's number of triangles. With `layout`, a checked `print` field, the 3MF
    is the one for a slicer: placed on the plate, named as the core's metadata
    calls the part, with that metadata. Raises `RebuildError` when a body does
    not mesh to a closed, outward surface."""
    wrapper = _wrapper()
    model = wrapper.CreateModel()
    model.SetUnit(Lib3MF.ModelUnit.MilliMeter)
    counts: dict[str, int] = {}
    meshes = {name: followed(shape, resolution) for name, shape in sorted(bodies.items())}
    called = part
    if layout is None:
        transform = wrapper.GetIdentityTransform()
    else:
        called = layout["metadata"].get("name", part)
        turn = layout["turn_deg"]
        transform = _turned(turn, _placement(meshes, layout["plate_center_mm"], turn))
        _describe(model, called, layout["metadata"])
    for name, mesh in meshes.items():
        shown = name
        if layout is not None:
            # The slicer lists the part, which is what the user knows.
            shown = called if len(meshes) == 1 else f"{called} {name}"
        added = _add_mesh(model, shown, _uuid(part, "body", name), mesh, name)
        item = model.AddBuildItem(added, transform)
        item.SetUUID(_uuid(part, "item", name))
        counts[name] = len(mesh[1])
    model.SetBuildUUID(_uuid(part, "build"))
    writer = model.QueryWriter(file_format)
    return bytes(writer.WriteToBuffer()), counts


def plate_bytes(parts: list[tuple[dict[str, Any], dict[str, TopoDS_Shape]]],
                metadata: dict[str, str],
                resolution: Resolution = FINEST) -> tuple[bytes, list[int]]:
    """The 3MF of a plate: each of `parts` as `export_plate` names it, with
    its bodies as they lie, meshed at `resolution`. Also the number of
    triangles of each, for one piece. Raises `RebuildError` as `model_bytes`
    does, with the part."""
    wrapper = _wrapper()
    model = wrapper.CreateModel()
    model.SetUnit(Lib3MF.ModelUnit.MilliMeter)
    _describe(model, metadata.get("name", "Plate"), metadata)
    counts: list[int] = []
    supported: list[tuple[Any, str, bool]] = []
    for spec, bodies in parts:
        part, called = spec["part"], spec["name"]
        key = piece_key(spec)
        meshes = {name: followed(shape, resolution) for name, shape in sorted(bodies.items())}
        try:
            added = {name: _add_mesh(model, called if len(meshes) == 1 else f"{called} {name}",
                                     _uuid(*key, "body", name), mesh, name)
                     for name, mesh in meshes.items()}
        except RebuildError as err:
            raise RebuildError(err.code, None, f"{part}: {err.detail}") from err
        supports = spec.get("supports")
        shared = None
        if supports is None:
            shared = next(iter(added.values())) if len(added) == 1 \
                else _made_of(model, called, key, added)
        for n, piece in enumerate(spec["pieces"], start=1):
            lying = shared
            if supports is not None:
                lying = _made_of(model, called, key, added, str(n))
                supported.append((lying, called, supports))
            move = _placement(meshes, piece["center_mm"], piece["turn_deg"])
            item = model.AddBuildItem(lying, _turned(piece["turn_deg"], move))
            item.SetUUID(_uuid(*key, "piece", str(n)))
        counts.append(sum(len(tris) for _, tris in meshes.values()))
    if supported:
        _tell_supports(model, supported)
    model.SetBuildUUID(_uuid("plate", "build"))
    return bytes(model.QueryWriter("3mf").WriteToBuffer()), counts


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


def _laid_bodies(params: dict[str, Any]) -> dict[str, TopoDS_Shape]:
    """The bodies of the part of `params` as they lie on the plate, or of the
    block its `cut` asks for."""
    state, _features = replay(params)
    if "cut" in params:
        return {name: body.shape for name, body in cut_out(state, params).items()}
    try:
        shapes = {name: body.shape
                  for name, body in laid(state, params.get("orientation")).items()}
    except Lost as lost:
        raise RebuildError(lost.code, None, lost.detail, reference=lost.reference) from lost
    if not shapes:
        raise RebuildError("INVALID_INPUT", None, "the part has no body to export")
    return shapes


def _resolution(params: dict[str, Any]) -> Resolution:
    """How closely the triangles of the file of `params` follow the surfaces."""
    return resolution_request(params["resolution"]) if "resolution" in params else FINEST


def export_part(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the features of `params`, write its bodies as one file in
    `params["format"]` to the folder `params["out_dir"]` names, and describe
    the file. A STEP file holds no triangles, so its result counts none.
    With `params["print"]`, the 3MF is the one for a slicer (F-509), and with
    `params["resolution"]`, a 3MF or STL holds fewer triangles (F-702). A DXF
    or SVG holds the outline of `params["face"]`, as the part is modeled."""
    file_format = params["format"]
    folder: Path = export_folder(params["out_dir"])
    if file_format in OUTLINE_FORMATS:
        shown = outline(replay(params)[0], params["face"])
        data = drawn(shown.loops, shown.size_mm, file_format)
        return {**_file(params, data, folder), "outline": shown.described()}
    layout = print_layout(params["print"]) if "print" in params else None
    if layout is not None and file_format != "3mf":
        raise ValueError("print takes the 3mf format")
    shapes = _laid_bodies(params)
    volumes = {name: measure(shapes[name])["volume_mm3"] for name in sorted(shapes)}
    if file_format == "step":
        data = step_bytes(params["part"], shapes)
        counts = None
    else:
        data, counts = model_bytes(params["part"], shapes, file_format, layout, _resolution(params))
    result: dict[str, Any] = {
        **_file(params, data, folder),
        "bodies": {name: {"volume_mm3": volumes[name]} for name in sorted(shapes)},
    }
    if counts is not None:
        result["triangles"] = sum(counts.values())
        for name in sorted(shapes):
            result["bodies"][name]["triangles"] = counts[name]
    return result


def _file(params: dict[str, Any], data: bytes, folder: Path) -> dict[str, Any]:
    """Writes `data`, the file `params` asks for, and describes it."""
    ending = params["format"]
    return {
        "part": params["part"],
        "format": ending,
        "file": f"{write_file(data, folder, f'.{ending}')}.{ending}",
        "bytes": len(data),
    }


def export_plate(params: dict[str, Any]) -> dict[str, Any]:
    """Write the parts of a plate, each piece where `params` puts it, as one
    3MF for a slicer (F-511), and describe the file. `params["resolution"]`
    is as in `export_part`. An entry with a `cut` is a block of its part
    (F-513). A failure names the part."""
    folder: Path = export_folder(params["out_dir"])
    plate_request(params)
    parts = []
    volume = 0.0
    for spec in params["parts"]:
        try:
            shapes = _laid_bodies(spec)
        except RebuildError as err:
            raise RebuildError(err.code, err.feature, f"{spec['part']}: {err.detail}",
                               reference=err.reference) from err
        one = sum(measure(shape)["volume_mm3"] for shape in shapes.values())
        volume += one * len(spec["pieces"])
        parts.append((spec, shapes))
    data, counts = plate_bytes(parts, params["metadata"], _resolution(params))
    return {
        "format": "3mf",
        "file": f"{write_file(data, folder, '.3mf')}.3mf",
        "bytes": len(data),
        "triangles": sum(count * len(spec["pieces"])
                         for count, spec in zip(counts, params["parts"], strict=True)),
        "volume_mm3": volume,
    }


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
