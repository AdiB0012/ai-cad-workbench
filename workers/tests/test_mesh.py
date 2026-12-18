"""Display meshes: the file layout, faces with their names, outward triangles
and normals, edges between faces, and the same bytes on every rebuild (NF-09)."""

from __future__ import annotations

import hashlib
import struct
from pathlib import Path
from typing import Any

import numpy as np
import pytest

from acw_geometry import server
from acw_geometry.cache import mesh_folder
from acw_geometry.mesh import LINEAR_FLOOR_MM, LINEAR_SHARE, deflection, tessellate
from acw_geometry.rebuild import rebuild_part, replay

from test_rebuild import extrude, rect, sketch
from test_server import ready_kernel

HEADER = struct.Struct("<4s7I")


def read(data: bytes) -> dict[str, Any]:
    """The sections of a mesh file, as the architecture lays them out."""
    magic, version, v, t, f, e, p, zero = HEADER.unpack_from(data)
    assert (magic, version, zero) == (b"ACWM", 1, 0)
    at = HEADER.size
    out: dict[str, Any] = {}
    for name, dtype, count, width in [
        ("positions", "<f4", v, 3), ("normals", "<f4", v, 3), ("triangles", "<u4", t, 3),
        ("face_start", "<u4", f + 1, 1), ("edge_faces", "<u4", e, 2),
        ("edge_start", "<u4", e + 1, 1), ("edge_points", "<f4", p, 3),
    ]:
        size = count * width
        array = np.frombuffer(data, dtype=dtype, count=size, offset=at)
        out[name] = array.reshape(count, width) if width > 1 else array
        at += size * 4
    assert at == len(data)
    return out


def project(tmp_path: Path) -> Path:
    """A project folder's mesh cache, as the core names it."""
    (tmp_path / "plate").mkdir()
    return tmp_path / "plate" / ".cache" / "mesh"


def plate(mesh_dir: Path | None, *, hole: bool = False) -> dict[str, Any]:
    features = [sketch("s", rect("e", 0, 0, 60, 40)), extrude("plate", "s", 6.0)]
    if hole:
        features += [
            sketch("h", [{"id": "c", "circle": {"centre_mm": [30.0, 20.0], "d_mm": 10.0}}],
                   face="plate.end"),
            extrude("bore", "h", 6.0, "cut", "reverse"),
        ]
    request: dict[str, Any] = {"part": "plate", "features": features}
    if mesh_dir is not None:
        request["mesh_dir"] = str(mesh_dir)
    return request


def outward(mesh: dict[str, Any], centre: np.ndarray) -> np.ndarray:
    """For each triangle, how far its winding normal points away from `centre`."""
    corners = mesh["positions"][mesh["triangles"]]
    winding = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    return np.einsum("ij,ij->i", winding, corners.mean(axis=1) - centre)


def test_a_plate_s_mesh_holds_its_named_faces_and_edges(tmp_path: Path) -> None:
    folder = project(tmp_path)
    body = rebuild_part(plate(folder))["bodies"]["main"]
    handle = body["mesh"]["handle"]
    data = (folder / f"{handle}.bin").read_bytes()
    # The file is named after its bytes.
    assert handle == hashlib.sha256(data).hexdigest()
    mesh = read(data)

    faces = body["mesh"]["faces"]
    assert sorted(faces) == [["plate.end"], ["plate.side[e_back]"], ["plate.side[e_front]"],
                             ["plate.side[e_left]"], ["plate.side[e_right]"], ["plate.start"]]
    assert len(mesh["face_start"]) == len(faces) + 1
    assert mesh["face_start"][-1] == len(mesh["triangles"]) == body["mesh"]["triangles"]
    assert (np.diff(mesh["face_start"]) > 0).all()

    # Every triangle winds outward, and every vertex normal is a unit vector.
    assert (outward(mesh, np.array([30.0, 20.0, 3.0])) > 0).all()
    assert np.allclose(np.linalg.norm(mesh["normals"], axis=1), 1.0, atol=1e-5)
    # The end face's normals point up; the start face's point down.
    for name, up in (("plate.end", 1.0), ("plate.start", -1.0)):
        index = faces.index([name])
        start, end = mesh["face_start"][index], mesh["face_start"][index + 1]
        used = np.unique(mesh["triangles"][start:end])
        assert np.allclose(mesh["normals"][used], [0.0, 0.0, up], atol=1e-6)

    # Twelve edges, each between two different faces, each a polyline on the box.
    assert len(mesh["edge_faces"]) == 12
    assert (mesh["edge_faces"][:, 0] != mesh["edge_faces"][:, 1]).all()
    assert (np.diff(mesh["edge_start"]) >= 2).all()
    low, high = mesh["edge_points"].min(axis=0), mesh["edge_points"].max(axis=0)
    assert np.allclose(low, [0, 0, 0], atol=1e-5) and np.allclose(high, [60, 40, 6], atol=1e-5)


def test_a_hole_s_wall_faces_into_the_hole_and_its_seam_lies_on_it(tmp_path: Path) -> None:
    folder = project(tmp_path)
    body = rebuild_part(plate(folder, hole=True))["bodies"]["main"]
    mesh = read((folder / f"{body['mesh']['handle']}.bin").read_bytes())
    faces = body["mesh"]["faces"]
    wall = faces.index(["bore.side[c]"])
    start, end = mesh["face_start"][wall], mesh["face_start"][wall + 1]
    used = np.unique(mesh["triangles"][start:end])
    # The wall's normals point at the hole's axis, out of the material.
    towards = np.array([30.0, 20.0]) - mesh["positions"][used][:, :2]
    assert (np.einsum("ij,ij->i", mesh["normals"][used][:, :2], towards) > 0).all()
    # The cylinder's seam edge lies between the wall and itself.
    assert [wall, wall] in mesh["edge_faces"].tolist()


def test_the_same_part_gives_the_same_file(tmp_path: Path) -> None:
    folder = project(tmp_path)
    first = rebuild_part(plate(folder, hole=True))["bodies"]["main"]["mesh"]
    again = rebuild_part(plate(folder, hole=True))["bodies"]["main"]["mesh"]
    assert first == again
    # One file, and no half-written one left behind.
    assert [p.name for p in folder.iterdir()] == [f"{first['handle']}.bin"]
    # Another solid is another file.
    other = rebuild_part(plate(folder))["bodies"]["main"]["mesh"]
    assert other["handle"] != first["handle"]
    assert len(list(folder.iterdir())) == 2


def test_the_tolerance_follows_the_body_s_size() -> None:
    state, _ = replay(plate(None))
    shape = state.bodies["main"].shape
    diagonal = float(np.linalg.norm([60, 40, 6]))
    assert deflection(shape) == pytest.approx(LINEAR_SHARE * diagonal)
    tiny, _ = replay({"part": "t", "features": [sketch("s", rect("e", 0, 0, 1, 1)),
                                                 extrude("x", "s", 1.0)]})
    assert deflection(tiny.bodies["main"].shape) == LINEAR_FLOOR_MM
    # Tessellating a shape twice gives the same bytes.
    assert tessellate(shape).data == tessellate(shape).data


def test_a_rebuild_without_a_mesh_folder_writes_no_mesh() -> None:
    assert "mesh" not in rebuild_part(plate(None))["bodies"]["main"]


@pytest.mark.parametrize("value", [None, "", 3, "relative/.cache/mesh", "/tmp/elsewhere",
                                   "/no/such/project/.cache/mesh"])
def test_the_mesh_folder_must_be_a_project_s_cache(value: object) -> None:
    with pytest.raises(ValueError):
        mesh_folder(value)


def test_the_worker_refuses_a_folder_outside_a_project_s_cache(tmp_path: Path) -> None:
    request = {**plate(None), "mesh_dir": str(tmp_path / "outside")}
    reply = server.rebuild(1, request, ready_kernel())
    assert reply["error"]["code"] == server.INVALID_PARAMS
    assert ".cache/mesh" in reply["error"]["message"]
    assert not (tmp_path / "outside").exists()
