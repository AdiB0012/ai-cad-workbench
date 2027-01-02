"""`export`: a part's bodies as one STEP, 3MF or STL in a cache folder
(F-702): the file under its handle, the same bytes every time (NF-09), one
closed object per body (AC-04), a STEP file that reads back at its size, and
the folders the worker may write to."""

from __future__ import annotations

import hashlib
import io
import math
import re
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import numpy as np
import pytest

from acw_geometry import cache, server
from acw_geometry.cache import export_folder
from acw_geometry.errors import RebuildError
from acw_geometry.export import STEP_TIME_STAMP, export_part, export_plate
from acw_geometry.facets import ANGULAR_DEG, triangles
from acw_geometry.rebuild import replay

from test_checks import outline
from test_rebuild import extrude, part, plate, rect, sketch
from test_server import kernel, ready_kernel

CORE = "{http://schemas.microsoft.com/3dmanufacturing/core/2015/02}"


@pytest.fixture(autouse=True)
def no_app_cache() -> Iterator[None]:
    """Each test starts, and leaves, without an app cache folder."""
    cache.set_app_cache(None)
    yield
    cache.set_app_cache(None)


def project(tmp_path: Path) -> Path:
    """A project folder's export cache, as the core names it."""
    (tmp_path / "plate").mkdir()
    (tmp_path / "plate" / "project.toml").write_text("")
    return tmp_path / "plate" / ".cache" / "export"


def two_bodies() -> dict[str, Any]:
    """A 40 x 20 x 6 mm plate with a 6 mm hole, and a 10 mm cube beside it."""
    return part(
        *plate(),
        sketch("hole_sketch", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 6.0}}],
               face="plate.end"),
        extrude("hole", "hole_sketch", 6.0, "cut", "reverse"),
        sketch("cube_sketch", rect("k", 30, -5, 40, 5)),
        extrude("cube", "cube_sketch", 10.0, body="cube"),
    )


def objects(data: bytes) -> list[ET.Element]:
    model = zipfile.ZipFile(io.BytesIO(data)).read("3D/3dmodel.model")
    root = ET.fromstring(model)
    assert root.get("unit") == "millimeter"
    return root.findall(f"{CORE}resources/{CORE}object")


def mesh_volume(obj: ET.Element) -> float:
    """The volume a 3MF object's triangles enclose; negative when they face
    inward."""
    vertices = np.array([[float(v.get(k)) for k in "xyz"]  # type: ignore[arg-type]
                         for v in obj.iter(f"{CORE}vertex")])
    tris = np.array([[int(t.get(k)) for k in ("v1", "v2", "v3")]  # type: ignore[arg-type]
                     for t in obj.iter(f"{CORE}triangle")])
    a, b, c = vertices[tris[:, 0]], vertices[tris[:, 1]], vertices[tris[:, 2]]
    return float(np.einsum("ij,ij->i", a, np.cross(b, c)).sum() / 6.0)


def test_a_3mf_holds_one_closed_object_per_body_under_its_handle(tmp_path: Path) -> None:
    folder = project(tmp_path)
    result = export_part({**two_bodies(), "format": "3mf", "out_dir": str(folder)})
    data = (folder / result["file"]).read_bytes()
    assert result["file"] == hashlib.sha256(data).hexdigest() + ".3mf"
    assert result["bytes"] == len(data)
    assert set(result["bodies"]) == {"main", "cube"}
    assert result["triangles"] == sum(b["triangles"] for b in result["bodies"].values())
    found = {o.get("name"): o for o in objects(data)}
    assert set(found) == {"main", "cube"}
    for name, obj in found.items():
        assert len(list(obj.iter(f"{CORE}triangle"))) == result["bodies"][name]["triangles"]
        # Outward triangles enclose the body's volume, short only by the
        # facets of the hole's wall.
        assert mesh_volume(obj) == pytest.approx(result["bodies"][name]["volume_mm3"], rel=1e-4)
    assert result["bodies"]["cube"]["volume_mm3"] == pytest.approx(1000.0)
    assert result["bodies"]["main"]["volume_mm3"] == pytest.approx(40 * 20 * 6 - math.pi * 9 * 6)


def test_an_stl_holds_every_body_in_one_binary_file(tmp_path: Path) -> None:
    folder = project(tmp_path)
    result = export_part({**two_bodies(), "format": "stl", "out_dir": str(folder)})
    data = (folder / result["file"]).read_bytes()
    assert result["file"].endswith(".stl")
    (count,) = struct.unpack_from("<I", data, 80)
    assert count == result["triangles"]
    assert len(data) == 84 + 50 * count


def test_a_step_file_reads_back_with_each_body_at_its_size(tmp_path: Path) -> None:
    from build123d import import_step  # noqa: PLC0415 - after the kernel

    folder = project(tmp_path)
    result = export_part({**two_bodies(), "format": "step", "out_dir": str(folder)})
    path = folder / result["file"]
    data = path.read_bytes()
    assert result["file"] == hashlib.sha256(data).hexdigest() + ".step"
    assert result["bytes"] == len(data)
    # The exact solids, not a mesh: no triangles to count.
    assert "triangles" not in result
    assert all(set(body) == {"volume_mm3"} for body in result["bodies"].values())
    text = data.decode("ascii")
    assert text.startswith("ISO-10303-21;")
    assert f"'{STEP_TIME_STAMP}'" in text.split("ENDSEC;")[0]
    assert "SI_UNIT(.MILLI.,.METRE.)" in text
    # Each body's place in the product is numbered from 1 in each file,
    # whatever this worker wrote before.
    assert re.findall(r"NEXT_ASSEMBLY_USAGE_OCCURRENCE\('(\d+)'", text) == ["1", "2"]
    # Another reader of the file finds the part, its bodies by name, and
    # their sizes as built (ACW-52, "Done when").
    back = import_step(str(path))
    assert back.label == "test"
    found = {child.label: child for child in back.children}
    assert set(found) == {"main", "cube"}
    for name, child in found.items():
        assert child.volume == pytest.approx(result["bodies"][name]["volume_mm3"], rel=1e-9)
    box = back.bounding_box()
    assert (box.min.X, box.min.Y, box.min.Z) == pytest.approx((-20.0, -10.0, 0.0), abs=1e-6)
    assert (box.max.X, box.max.Y, box.max.Z) == pytest.approx((40.0, 10.0, 10.0), abs=1e-6)


@pytest.mark.parametrize("file_format", ["step", "3mf", "stl"])
def test_the_same_part_gives_the_same_bytes(tmp_path: Path, file_format: str) -> None:
    folder = project(tmp_path)
    first = export_part({**two_bodies(), "format": file_format, "out_dir": str(folder)})
    data = (folder / first["file"]).read_bytes()
    (folder / first["file"]).unlink()
    second = export_part({**two_bodies(), "format": file_format, "out_dir": str(folder)})
    assert second == first
    assert (folder / second["file"]).read_bytes() == data


def test_a_round_hole_is_meshed_to_the_export_angle() -> None:
    state, _ = replay(part(
        *plate(),
        sketch("hole_sketch", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 6.0}}],
               face="plate.end"),
        extrude("hole", "hole_sketch", 6.0, "cut", "reverse"),
    ))
    points, _ = triangles(state.bodies["main"].shape)
    on_wall = sorted({math.atan2(y, x) for x, y, z in points
                      if math.isclose(math.hypot(x, y), 3.0, abs_tol=1e-6) and z == 6.0})
    gaps = np.diff([*on_wall, on_wall[0] + 2 * math.pi])
    assert gaps.max() <= math.radians(ANGULAR_DEG) + 1e-9
    # The flats lie at most 0.004 mm inside the circle.
    assert 3.0 * (1 - math.cos(gaps.max() / 2)) < 0.004


def test_the_app_cache_takes_work_outside_a_project(tmp_path: Path) -> None:
    app = tmp_path / "app-cache"
    folder = app / ".cache" / "export"
    with pytest.raises(ValueError, match="project.toml"):
        export_folder(str(folder))
    cache.set_app_cache(str(app))
    assert export_folder(str(folder)) == folder
    result = export_part({**part(*plate()), "format": "3mf", "out_dir": str(folder)})
    assert (folder / result["file"]).is_file()
    # Only its .cache: not the folder itself, nor another kind.
    for other in (app, app / "export", app / ".cache" / "brep"):
        with pytest.raises(ValueError):
            export_folder(str(other))


@pytest.mark.parametrize("value", [None, "relative", "relative/.cache/export", "/tmp/elsewhere",
                                   "/no/such/project/.cache/export", "/no/such/.cache/mesh"])
def test_the_export_folder_must_be_a_cache(value: object) -> None:
    with pytest.raises(ValueError):
        export_folder(value)


@pytest.mark.parametrize("value", ["", "relative", "/a/../b"])
def test_the_app_cache_must_be_an_absolute_path(value: str) -> None:
    with pytest.raises(ValueError):
        cache.set_app_cache(value)


@pytest.mark.skipif(sys.platform == "win32", reason="links need extra rights on Windows")
def test_a_linked_export_folder_is_refused(tmp_path: Path) -> None:
    folder = project(tmp_path)
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    folder.parent.mkdir()
    folder.symlink_to(elsewhere, target_is_directory=True)
    with pytest.raises(ValueError, match="link"):
        export_folder(str(folder))


def test_a_part_without_bodies_exports_nothing(tmp_path: Path) -> None:
    folder = project(tmp_path)
    with pytest.raises(RebuildError, match="no body"):
        export_part({"part": "empty", "features": [], "format": "stl", "out_dir": str(folder)})
    assert not folder.exists()


def test_the_server_exports_and_refuses_what_it_cannot_write(tmp_path: Path) -> None:
    folder = project(tmp_path)
    good = {**part(*plate()), "format": "3mf", "out_dir": str(folder)}
    result = server.export(3, good, ready_kernel())["result"]
    assert (folder / result["file"]).is_file()
    stepped = server.export(8, {**good, "format": "step"}, ready_kernel())["result"]
    assert (folder / stepped["file"]).read_bytes().startswith(b"ISO-10303-21;")
    for params in [None, {**good, "part": 1}, {**good, "format": "obj"},
                   {**good, "out_dir": str(tmp_path / "plate")}, {**good, "out_dir": None}]:
        reply = server.export(4, params, ready_kernel())
        assert reply["error"]["code"] == server.INVALID_PARAMS, params
    stopped = server.export(5, {**good, "features": [{"id": "x", "type": "script"}]},
                            ready_kernel())["error"]
    assert stopped["code"] == server.REBUILD_FAILED
    assert stopped["data"]["code"] == "INVALID_INPUT"
    failed = kernel("failed", "ImportError: no OCP")
    failed._ready.set()
    # The worker's own failure, not a finding about the file.
    assert server.export(6, good, failed)["error"]["data"]["code"] == "WORKER_CRASHED"


def test_a_fault_of_the_worker_is_no_finding_about_the_part(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    def broken(_params: object) -> None:
        raise TypeError("a bug")

    monkeypatch.setattr("acw_geometry.export.export_part", broken)
    params = {**part(*plate()), "format": "stl", "out_dir": str(project(tmp_path))}
    data = server.export(9, params, ready_kernel())["error"]["data"]
    assert data["code"] == "WORKER_CRASHED"
    assert data["feature"] is None


def test_a_file_that_cannot_be_written_names_no_path(tmp_path: Path) -> None:
    folder = project(tmp_path)
    folder.parent.mkdir()
    folder.write_text("not a folder")
    reply = server.export(7, {**part(*plate()), "format": "stl", "out_dir": str(folder)},
                          ready_kernel())
    error = reply["error"]
    assert error["data"]["message"].startswith("the file could not be written")
    assert str(tmp_path) not in error["message"]


ACW = "{https://github.com/AdiB0012/ai-cad-workbench/slicer-3mf/1}"


def print_layout_of(centre: list[float] | None = None) -> dict[str, Any]:
    """A `print` field as the core sends it for a P1S and PLA."""
    return {"plate_center_mm": centre or [128.0, 128.0],
            "metadata": {"material": "pla", "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA",
                         "layer_height_mm": "0.2"}}


def model_root(data: bytes) -> ET.Element:
    return ET.fromstring(zipfile.ZipFile(io.BytesIO(data)).read("3D/3dmodel.model"))


def metadata(data: bytes) -> dict[str, str]:
    """The model's metadata by name, with the prefix resolved to its namespace."""
    text = zipfile.ZipFile(io.BytesIO(data)).read("3D/3dmodel.model").decode()
    prefixes = dict(re.findall(r'xmlns:(\w+)="([^"]+)"', text))
    found = {}
    for entry in ET.fromstring(text).findall(f"{CORE}metadata"):
        name = entry.get("name", "")
        if ":" in name:
            prefix, local = name.split(":", 1)
            name = "{" + prefixes[prefix] + "}" + local
        found[name] = entry.text or ""
    return found


def placed_points(root: ET.Element) -> np.ndarray:
    """Every vertex of the build, moved by its item's transform."""
    objects_by_id = {o.get("id"): o for o in root.iter(f"{CORE}object")}
    out = []
    for item in root.iter(f"{CORE}item"):
        values = [float(v) for v in item.get("transform", "1 0 0 0 1 0 0 0 1 0 0 0").split()]
        matrix = np.array(values).reshape(4, 3)
        obj = objects_by_id[item.get("objectid")]
        for v in obj.iter(f"{CORE}vertex"):
            p = np.array([float(v.get(k)) for k in "xyz"])  # type: ignore[arg-type]
            out.append(p @ matrix[:3] + matrix[3])
    return np.array(out)


def test_a_3mf_for_a_slicer_sits_on_the_plate_centred_where_the_core_says(tmp_path: Path) -> None:
    folder = project(tmp_path)
    plain = export_part({**two_bodies(), "format": "3mf", "out_dir": str(folder)})
    result = export_part({**two_bodies(), "format": "3mf", "out_dir": str(folder),
                          "print": print_layout_of()})
    assert result["file"] != plain["file"]
    # The same meshes: placing the part changes no triangle.
    assert result["bodies"] == plain["bodies"]
    root = model_root((folder / result["file"]).read_bytes())
    points = placed_points(root)
    # As modeled the bodies span x -20..40, y -10..10, z 0..10; on the plate
    # their lowest point is at zero and their middle over (128, 128).
    assert points.min(axis=0) == pytest.approx([98.0, 118.0, 0.0], abs=1e-6)
    assert points.max(axis=0) == pytest.approx([158.0, 138.0, 10.0], abs=1e-6)
    # Orientation as modeled: the items move the bodies and turn nothing.
    for item in root.iter(f"{CORE}item"):
        assert item.get("transform", "").split()[:9] == "1 0 0 0 1 0 0 0 1".split()
    # The slicer lists the part, body by body when there are several.
    assert {o.get("name") for o in objects((folder / result["file"]).read_bytes())} == {
        "test main", "test cube"}


def test_a_3mf_for_a_slicer_names_its_maker_and_carries_the_core_s_metadata(
        tmp_path: Path) -> None:
    folder = project(tmp_path)
    result = export_part({**part(*plate()), "format": "3mf", "out_dir": str(folder),
                          "print": print_layout_of()})
    data = (folder / result["file"]).read_bytes()
    found = metadata(data)
    assert found["Application"] == "AI CAD Workbench"
    assert found["Title"] == "test"
    assert found[f"{ACW}material"] == "pla"
    assert found[f"{ACW}made_for"] == "Bambu Lab P1S · 0.4 mm nozzle · PLA"
    assert found[f"{ACW}layer_height_mm"] == "0.2"
    # One body: the object is the part.
    assert [o.get("name") for o in objects(data)] == ["test"]
    # A plate centre that leaves no part below zero: a lowered part rises.
    sunk = {**part(*plate()), "format": "3mf", "out_dir": str(folder),
            "print": print_layout_of([0.0, 0.0])}
    points = placed_points(model_root((folder / export_part(sunk)["file"]).read_bytes()))
    assert points.min(axis=0)[2] == 0.0


def test_a_3mf_for_a_slicer_calls_the_part_what_the_user_does(tmp_path: Path) -> None:
    # D-03: the slicer shows the name, letters and signs as they are; the
    # file is named by the core.
    folder = project(tmp_path)
    layout = print_layout_of()
    layout["metadata"]["name"] = "Räder & Flügel <vorn>"
    whole = export_part({**part(*plate()), "format": "3mf", "out_dir": str(folder),
                         "print": layout})
    data = (folder / whole["file"]).read_bytes()
    assert metadata(data)["Title"] == "Räder & Flügel <vorn>"
    assert [o.get("name") for o in objects(data)] == ["Räder & Flügel <vorn>"]
    apart = export_part({**two_bodies(), "format": "3mf", "out_dir": str(folder), "print": layout})
    assert {o.get("name") for o in objects((folder / apart["file"]).read_bytes())} == {
        "Räder & Flügel <vorn> main", "Räder & Flügel <vorn> cube"}


def test_a_3mf_for_a_slicer_gives_the_same_bytes_every_time(tmp_path: Path) -> None:
    folder = project(tmp_path)
    params = {**two_bodies(), "format": "3mf", "out_dir": str(folder), "print": print_layout_of()}
    first = export_part(params)
    data = (folder / first["file"]).read_bytes()
    (folder / first["file"]).unlink()
    assert export_part(params) == first
    assert (folder / first["file"]).read_bytes() == data
    # Another value is another file.
    other = {**params, "print": {**print_layout_of(), "metadata": {"material": "petg"}}}
    assert export_part(other)["file"] != first["file"]


@pytest.mark.parametrize("bad", [
    None, [], {}, {"plate_center_mm": [128.0, 128.0]},
    {"plate_center_mm": [128.0], "metadata": {}},
    {"plate_center_mm": [128.0, "128"], "metadata": {}},
    {"plate_center_mm": [128.0, True], "metadata": {}},
    {"plate_center_mm": [128.0, float("nan")], "metadata": {}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {"Material": "pla"}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {"a:b": "pla"}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {"material": 1}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {"material": "p\x01la"}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {"material": "x" * 513}},
    {"plate_center_mm": [128.0, 128.0], "metadata": {}, "extra": 1},
    {"plate_center_mm": [128.0, 128.0], "metadata": {}, "turn_deg": 45.5},
    {"plate_center_mm": [128.0, 128.0], "metadata": {}, "turn_deg": 360},
    {"plate_center_mm": [128.0, 128.0], "metadata": {}, "turn_deg": True},
])
def test_the_server_refuses_a_malformed_print_field(tmp_path: Path, bad: object) -> None:
    folder = project(tmp_path)
    params = {**part(*plate()), "format": "3mf", "out_dir": str(folder), "print": bad}
    reply = server.export(10, params, ready_kernel())
    assert reply["error"]["code"] == server.INVALID_PARAMS, bad


def test_only_a_3mf_takes_a_print_field(tmp_path: Path) -> None:
    folder = project(tmp_path)
    for file_format in ("step", "stl"):
        params = {**part(*plate()), "format": file_format, "out_dir": str(folder),
                  "print": print_layout_of()}
        reply = server.export(11, params, ready_kernel())
        assert reply["error"]["code"] == server.INVALID_PARAMS
    good = {**part(*plate()), "format": "3mf", "out_dir": str(folder), "print": print_layout_of()}
    assert (folder / server.export(12, good, ready_kernel())["result"]["file"]).is_file()


def on_a_plate(folder: Path, *parts: dict[str, Any]) -> dict[str, Any]:
    """The params of `export_plate` for `parts`, each with its pieces."""
    return {"parts": list(parts), "metadata": {"name": "Plate 1", "material": "pla"},
            "out_dir": str(folder)}


def pieces(*places: tuple[float, float, int]) -> list[dict[str, Any]]:
    return [{"center_mm": [x, y], "turn_deg": turn} for x, y, turn in places]


def boxes(root: ET.Element) -> list[tuple[str, list[float], list[float]]]:
    """Each build item: the name of its object, and the box it fills."""
    by_id = {o.get("id"): o for o in root.iter(f"{CORE}object")}
    out = []
    for item in root.iter(f"{CORE}item"):
        whole = by_id[item.get("objectid")]
        parts = [by_id[c.get("objectid")] for c in whole.iter(f"{CORE}component")] or [whole]
        values = [float(v) for v in item.get("transform", "").split()]
        matrix = np.array(values).reshape(4, 3)
        points = np.array([[float(v.get(k, "")) for k in "xyz"]
                           for o in parts for v in o.iter(f"{CORE}vertex")])
        placed = points @ matrix[:3] + matrix[3]
        out.append((whole.get("name", ""), placed.min(axis=0).tolist(), placed.max(axis=0).tolist()))
    return out


def test_a_plate_holds_each_part_once_and_each_piece_where_the_core_says(tmp_path: Path) -> None:
    folder = project(tmp_path)
    # As modeled the two bodies span x -20..40, y -10..10, z 0..10.
    flat = {**part(*plate()), "part": "flat", "name": "Räder & <Co>",
            "pieces": pieces((30.0, 20.0, 0), (100.0, 40.0, 90), (100.0, 100.0, 180),
                             (30.0, 100.0, 270))}
    pair = {**two_bodies(), "part": "pair", "name": "Pair", "pieces": pieces((200.0, 60.0, 90))}
    params = on_a_plate(folder, flat, pair)
    result = export_plate(params)
    data = (folder / result["file"]).read_bytes()
    root = model_root(data)
    alone = export_part({**part(*plate()), "format": "3mf", "out_dir": str(folder)})
    size = alone["bodies"]["main"]["volume_mm3"]
    both = export_part({**two_bodies(), "format": "3mf", "out_dir": str(folder)})
    assert result["volume_mm3"] == pytest.approx(
        4 * size + sum(b["volume_mm3"] for b in both["bodies"].values()))
    assert result["triangles"] == 4 * alone["triangles"] + both["triangles"]
    # A part of two bodies is one object, so a slicer keeps the pieces apart.
    names = [o.get("name") for o in root.iter(f"{CORE}object")]
    assert sorted(n for n in names if n) == ["Pair", "Pair cube", "Pair main", "Räder & <Co>"]
    found = boxes(root)
    assert [name for name, _, _ in found] == ["Räder & <Co>"] * 4 + ["Pair"]
    for (_, low, high), piece in zip(found, flat["pieces"] + pair["pieces"], strict=True):
        middle = [(a + b) / 2 for a, b in zip(low, high, strict=True)]
        assert middle[:2] == pytest.approx(piece["center_mm"], abs=1e-4)
        assert low[2] == pytest.approx(0.0, abs=1e-6)
    spans = [[round(b - a, 3) for a, b in zip(low, high, strict=True)] for _, low, high in found]
    assert spans[0] == spans[2] == [spans[1][1], spans[1][0], spans[1][2]]
    assert spans[4] == [20.0, 60.0, 10.0]
    found_data = metadata(data)
    assert found_data["Title"] == "Plate 1"
    assert found_data[f"{ACW}material"] == "pla"
    # The same plate gives the same bytes, and a moved piece another file.
    assert export_plate(params) == result
    flat["pieces"][0]["center_mm"] = [31.0, 20.0]
    assert export_plate(params)["file"] != result["file"]


def test_a_piece_turns_counter_clockwise_about_its_middle(tmp_path: Path) -> None:
    # The cube stands at +X of the plate: turned by 90 degrees, at +Y.
    folder = project(tmp_path)
    for turn, axis, end in ((0, 0, "high"), (90, 1, "high"), (180, 0, "low"), (270, 1, "low")):
        spec = {**two_bodies(), "part": "pair", "name": "Pair",
                "pieces": pieces((100.0, 100.0, turn))}
        data = (folder / export_plate(on_a_plate(folder, spec))["file"]).read_bytes()
        root = model_root(data)
        cube = next(o for o in root.iter(f"{CORE}object") if o.get("name") == "Pair cube")
        (item,) = root.iter(f"{CORE}item")
        matrix = np.array([float(v) for v in item.get("transform", "").split()]).reshape(4, 3)
        points = np.array([[float(v.get(k, "")) for k in "xyz"] for v in cube.iter(f"{CORE}vertex")])
        middle = ((points @ matrix[:3] + matrix[3]).mean(axis=0) - 100.0)[axis]
        assert (middle > 5) if end == "high" else (middle < -5), (turn, middle)


@pytest.mark.parametrize("turn", [45, 133])
def test_what_lies_on_the_slant_lies_over_its_place(tmp_path: Path, turn: int) -> None:
    # ACW-281: the box of an L does not turn with it, so its middle moves.
    folder = project(tmp_path)
    shape = [sketch("s", outline("e", [(0.0, 0.0), (200.0, 0.0), (200.0, 10.0), (10.0, 10.0),
                                       (10.0, 60.0), (0.0, 60.0)])), extrude("main", "s", 5.0)]
    spec = {**part(*shape), "part": "ell", "name": "Ell", "pieces": pieces((120.0, 130.0, turn))}
    plate_file = (folder / export_plate(on_a_plate(folder, spec))["file"]).read_bytes()
    alone = {**part(*shape), "format": "3mf", "out_dir": str(folder),
             "print": {**print_layout_of([120.0, 130.0]), "turn_deg": turn}}
    part_file = (folder / export_part(alone)["file"]).read_bytes()
    cos, sin = math.cos(math.radians(turn)), math.sin(math.radians(turn))
    corners = [(x * cos - y * sin, x * sin + y * cos)
               for x, y in ((0, 0), (200, 0), (200, 10), (10, 60), (0, 60))]
    sides = [max(c[i] for c in corners) - min(c[i] for c in corners) for i in (0, 1)]
    for data in (plate_file, part_file):
        (_, low, high), = boxes(model_root(data))
        assert [(a + b) / 2 for a, b in zip(low, high, strict=True)][:2] == \
            pytest.approx([120.0, 130.0], abs=1e-3)
        assert [b - a for a, b in zip(low, high, strict=True)][:2] == pytest.approx(sides, abs=1e-3)
        assert low[2] == pytest.approx(0.0, abs=1e-6)


def test_a_plate_lays_each_part_down_as_it_prints(tmp_path: Path) -> None:
    folder = project(tmp_path)
    spec = {**two_bodies(), "part": "pair", "name": "Pair", "orientation": {"up": "+X"},
            "pieces": pieces((100.0, 100.0, 0))}
    (_, low, high), = boxes(model_root(
        (folder / export_plate(on_a_plate(folder, spec))["file"]).read_bytes()))
    assert high[2] - low[2] == pytest.approx(60.0)
    lost = {**spec, "orientation": {"face": "nothing.end"}}
    with pytest.raises(RebuildError, match="pair: "):
        export_plate(on_a_plate(folder, lost))


def supports_told(data: bytes) -> dict[str, dict[str, str]]:
    """What the file tells Bambu Studio and OrcaSlicer of each object, by its
    id: their own reader's form (`bbs_3mf.cpp`)."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        told = ET.fromstring(archive.read("Metadata/model_settings.config"))
    assert told.tag == "config"
    return {o.get("id", ""): {m.get("key", ""): m.get("value", "") for m in o}
            for o in told.iter("object")}


def test_a_plate_says_which_of_its_pieces_get_supports(tmp_path: Path) -> None:
    folder = project(tmp_path)
    flat = {**part(*plate()), "part": "flat", "name": 'Räder & "Co"',
            "pieces": pieces((30.0, 20.0, 0), (100.0, 40.0, 90))}
    pair = {**two_bodies(), "part": "pair", "name": "Pair", "pieces": pieces((200.0, 60.0, 90))}
    plain = export_plate(on_a_plate(folder, flat, pair))
    params = on_a_plate(folder, {**flat, "supports": False}, {**pair, "supports": True})
    result = export_plate(params)
    data = (folder / result["file"]).read_bytes()
    root = model_root(data)
    # A slicer gives the settings of an object that lies there twice to one of
    # the two alone, so each piece is an object. The mesh is there once.
    items = [item.get("objectid", "") for item in root.iter(f"{CORE}item")]
    assert len(set(items)) == 3
    assert len(list(root.iter(f"{CORE}mesh"))) == 3
    assert supports_told(data) == {
        items[0]: {"name": 'Räder & "Co"', "enable_support": "0"},
        items[1]: {"name": 'Räder & "Co"', "enable_support": "0"},
        items[2]: {"name": "Pair", "enable_support": "1"},
    }
    # Everything lies where it does in the file that says nothing of supports,
    # which is the one a user opens: that has no slicer settings (F-509).
    asked = (folder / plain["file"]).read_bytes()
    assert boxes(root) == boxes(model_root(asked))
    assert {k: v for k, v in result.items() if k not in ("file", "bytes")} \
        == {k: v for k, v in plain.items() if k not in ("file", "bytes")}
    with zipfile.ZipFile(io.BytesIO(asked)) as archive:
        assert not [name for name in archive.namelist() if name.endswith(".config")]
    assert export_plate(params) == result


def test_the_server_exports_a_plate_and_refuses_a_malformed_one(tmp_path: Path) -> None:
    folder = project(tmp_path)
    spec = {**part(*plate()), "name": "Plate", "pieces": pieces((50.0, 50.0, 0))}
    good = on_a_plate(folder, spec)
    reply = server.export_plate(1, good, ready_kernel())
    assert (folder / reply["result"]["file"]).is_file()
    for bad in [
        None, {}, {**good, "parts": []}, {**good, "parts": [spec, spec]},
        {**good, "metadata": None}, {**good, "metadata": {"A": "b"}},
        {**good, "out_dir": str(tmp_path)}, {**good, "parts": [{**spec, "name": "a\x00"}]},
        {**good, "parts": [{**spec, "pieces": []}]}, {**good, "parts": [{**spec, "part": 3}]},
        {**good, "parts": [{**spec, "pieces": pieces((50.0, 50.0, 360))}]},
        {**good, "parts": [{**spec, "pieces": pieces((float("inf"), 50.0, 0))}]},
        {**good, "parts": [{**spec, "pieces": pieces(*[(50.0, 50.0, 0)] * 301)}]},
        {**good, "parts": [{**spec, "pieces": [{"center_mm": [1.0, 2.0]}]}]},
        {**good, "parts": [{**spec, "orientation": {"up": "sideways"}}]},
        {**good, "parts": [{**spec, "supports": 1}]},
        {**good, "parts": [{**spec, "supports": True}, {**spec, "part": "other"}]},
    ]:
        assert server.export_plate(2, bad, ready_kernel())["error"]["code"] \
            == server.INVALID_PARAMS, bad
    stopped = server.export_plate(
        3, {**good, "parts": [{**spec, "features": [{"id": "x", "type": "script"}]}]},
        ready_kernel())["error"]
    assert stopped["code"] == server.REBUILD_FAILED
    assert stopped["data"]["code"] == "INVALID_INPUT"
