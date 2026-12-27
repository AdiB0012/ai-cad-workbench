"""Display meshes: the file layout, faces with their names, outward triangles
and normals, edges between faces and which of them are smooth (F-109), and the
same bytes on every rebuild (NF-09)."""

from __future__ import annotations

import hashlib
import math
import os
import struct
import sys
import time
from pathlib import Path
from typing import Any

import numpy as np
import pytest

from acw_geometry import rebuild, server
from acw_geometry.cache import STALE_PART_S, mesh_folder, sweep
from acw_geometry.mesh import (
    FILE_MODE, LINEAR_FLOOR_MM, LINEAR_SHARE, deflection, tessellate, write, write_file,
)
from acw_geometry.rebuild import rebuild_part, replay
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_Sewing
from OCP.BRepFill import BRepFill
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Shape

from test_blends import edge, fillet
from test_loft import through
from test_profiles import arc, line
from test_rebuild import extrude, part, rect, sketch
from test_shapes import request
from test_server import ready_kernel

HEADER = struct.Struct("<4s7I")


def read(data: bytes) -> dict[str, Any]:
    """The sections of a mesh file, as the architecture lays them out."""
    magic, version, v, t, f, e, p, zero = HEADER.unpack_from(data)
    assert (magic, version, zero) == (b"ACWM", 2, 0)
    at = HEADER.size
    out: dict[str, Any] = {}
    for name, dtype, count, width in [
        ("positions", "<f4", v, 3), ("normals", "<f4", v, 3), ("triangles", "<u4", t, 3),
        ("face_start", "<u4", f + 1, 1), ("edge_faces", "<u4", e, 2),
        ("edge_smooth", "<u4", e, 1), ("edge_start", "<u4", e + 1, 1), ("edge_points", "<f4", p, 3),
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
    (tmp_path / "plate" / "project.toml").write_text("")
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
    # The result lists the same edges by their faces, for naming an edge.
    assert body["mesh"]["edges"] == mesh["edge_faces"].tolist()


# ---- Smooth edges --------------------------------------------------------


def smooth(params: dict[str, Any]) -> dict[tuple[str, str], bool]:
    """Whether each two faces of the part meet smoothly, by their first names."""
    body = replay(params)[0].bodies["main"]
    made = tessellate(body.shape)
    names = [body.names.names_of(face)[0] for face in made.faces]
    out: dict[tuple[str, str], bool] = {}
    for (a, b), flag in zip(made.edges, read(made.data)["edge_smooth"], strict=True):
        one, other = sorted((names[a], names[b]))
        # Two faces that meet at several edges meet alike at each of them.
        assert out.setdefault((one, other), bool(flag)) == bool(flag)
    return out


def test_the_borders_of_a_rounding_are_smooth_and_a_sharp_edge_is_not() -> None:
    found = smooth(request("rounded_plate"))
    sides = {f"base.side[plate.{s}]" for s in
             ("south", "south_east", "east", "north_east", "north", "north_west", "west", "south_west")}
    # The round corners run into the straight sides, and the rounded rim into
    # the sides, the top and itself.
    assert found["base.side[plate.south]", "base.side[plate.south_east]"]
    assert found["base.end", "rim.face"] and found["rim.face", "rim.face"]
    assert all(found[side, "rim.face"] for side in sides)
    # The bottom has no rounding, and neither has the hole in the east side.
    assert not any(found[side, "base.start"] for side in sides)
    assert not found["base.side[plate.east]", "stop[a].wall"] and not found["stop[a].floor", "stop[a].wall"]


def bent(turn_deg: float) -> dict[str, Any]:
    """A plate whose front runs straight for 10 mm and then turns by `turn_deg`."""
    y = 10.0 * math.tan(math.radians(turn_deg))
    corners = [(0.0, 0.0), (10.0, 0.0), (20.0, y), (20.0, 10.0), (0.0, 10.0)]
    sides = [line(f"e{i}", list(a), list(b))
             for i, (a, b) in enumerate(zip(corners, corners[1:] + corners[:1], strict=True))]
    return part(sketch("s", sides), extrude("p", "s", 5.0))


@pytest.mark.parametrize(("turn_deg", "is_smooth"), [(0.9, True), (1.1, False), (3.0, False)])
def test_a_crease_of_more_than_a_degree_is_a_sharp_edge(turn_deg: float, is_smooth: bool) -> None:
    assert smooth(bent(turn_deg))["p.side[e0]", "p.side[e1]"] is is_smooth


def between(shape: TopoDS_Shape) -> list[bool]:
    """Whether each edge between two faces of `shape` is smooth."""
    mesh = read(tessellate(shape).data)
    return [bool(flag) for (a, b), flag in zip(mesh["edge_faces"], mesh["edge_smooth"], strict=True) if a != b]


@pytest.mark.parametrize(("rise_mm", "is_smooth"), [(0.05, True), (0.25, False)])
def test_a_crease_counts_where_it_is_largest(rise_mm: float, is_smooth: bool) -> None:
    def straight(a: tuple[float, float, float], b: tuple[float, float, float]) -> Any:
        return BRepBuilderAPI_MakeEdge(gp_Pnt(*a), gp_Pnt(*b)).Edge()

    # Two strips 5 mm wide: the first is flat, and the second leaves it flat
    # at x = 0 and twists up to `rise_mm` at x = 10, so by up to 0.6 or 2.9 degrees.
    middle = straight((0, 0, 0), (10, 0, 0))
    sewing = BRepBuilderAPI_Sewing(1e-6)
    sewing.Add(BRepFill.Face_s(straight((0, -5, 0), (10, -5, 0)), middle))
    sewing.Add(BRepFill.Face_s(middle, straight((0, 5, 0), (10, 5, rise_mm))))
    sewing.Perform()
    assert between(sewing.SewedShape()) == [is_smooth]


def test_two_faces_that_fold_back_on_each_other_are_not_smooth() -> None:
    # The arc leaves the base along it, so the wedge between them starts with
    # no angle at all: a knife edge, not a smooth join.
    r = 5.0
    lean = r * math.sqrt(0.5)
    wedge = [arc("arc", [0.0, 0.0], [lean, r - lean], [r, r]),
             line("back", [r, r], [r, 0.0]), line("base", [r, 0.0], [0.0, 0.0])]
    found = smooth(part(sketch("s", wedge), extrude("w", "s", 3.0)))
    assert found["w.side[arc]", "w.side[base]"] is False


def test_the_seam_of_a_round_face_is_smooth() -> None:
    found = smooth(plate(None, hole=True))
    assert found["bore.side[c]", "bore.side[c]"] is True
    assert not found["bore.side[c]", "plate.end"]


def oval(length: float, width: float) -> list[dict[str, Any]]:
    """Two straight sides, and a half circle at either end."""
    e, r = (length - width) / 2.0, width / 2.0
    return [line("front", [-e, -r], [e, -r]), arc("right", [e, -r], [e + r, 0.0], [e, r]),
            line("back", [e, r], [-e, r]), arc("left", [-e, r], [-e - r, 0.0], [-e, -r])]


def test_the_rounded_foot_of_a_loft_is_smooth() -> None:
    # The kernel's own check of an edge calls every border of this foot creased.
    vase = through([oval(60.0, 30.0), oval(50.0, 28.0), oval(64.0, 40.0)])
    found = smooth(part(*vase, fillet("foot", [edge("e", ["l.start", "l.side[front]"])], 3.0)))
    assert found["foot.face", "l.start"] and found["foot.face", "foot.face"]
    for side in ("front", "right", "back", "left"):
        assert found["foot.face", f"l.side[{side}]"]
        assert not found["l.end", f"l.side[{side}]"]
    # The strips between the ovals' corners run into each other too.
    assert found["l.side[front]", "l.side[right]"]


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


def test_earlier_meshing_does_not_change_the_bytes() -> None:
    fresh, _ = replay(plate(None, hole=True))
    meshed, _ = replay(plate(None, hole=True))
    # A finer mesh on the same shape, as a cache of solids could leave it.
    BRepMesh_IncrementalMesh(meshed.bodies["main"].shape, 0.001, False, 0.1, False)
    assert (tessellate(meshed.bodies["main"].shape).data
            == tessellate(fresh.bodies["main"].shape).data)


def test_a_mirrored_body_still_winds_outward() -> None:
    state, _ = replay(plate(None, hole=True))
    mirror = gp_Trsf()
    mirror.SetMirror(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)))
    assert mirror.IsNegative()
    shape = state.bodies["main"].shape.Moved(TopLoc_Location(mirror))
    mesh = read(tessellate(shape).data)
    corners = mesh["positions"][mesh["triangles"]]
    assert corners[..., 2].max() <= 1e-6  # mirrored below the XY plane
    # Away from the hole, every triangle winds outward from the plate's middle.
    solid = np.linalg.norm(corners.mean(axis=1)[:, :2] - [30.0, 20.0], axis=1) > 5.0 + 1e-3
    assert (outward(mesh, np.array([30.0, 20.0, -3.0]))[solid] > 0).all()
    # The top face, once the bottom, faces up; normals stay unit vectors.
    top = np.isclose(mesh["positions"][:, 2], 0.0) & np.isclose(mesh["normals"][:, 2], 1.0)
    assert top.any()
    assert np.allclose(np.linalg.norm(mesh["normals"], axis=1), 1.0, atol=1e-5)


def test_a_rebuild_without_a_mesh_folder_writes_no_mesh() -> None:
    assert "mesh" not in rebuild_part(plate(None))["bodies"]["main"]


@pytest.mark.parametrize("value", [None, "", 3, "relative/.cache/mesh", "/tmp/elsewhere",
                                   "/no/such/project/.cache/mesh"])
def test_the_mesh_folder_must_be_a_project_s_cache(value: object) -> None:
    with pytest.raises(ValueError):
        mesh_folder(value)


def test_a_cache_outside_a_project_is_refused(tmp_path: Path) -> None:
    # An existing folder with the right ending, but no project.
    (tmp_path / "home").mkdir()
    with pytest.raises(ValueError, match="project.toml"):
        mesh_folder(str(tmp_path / "home" / ".cache" / "mesh"))
    folder = project(tmp_path)
    assert mesh_folder(str(folder)) == folder
    # A path that climbs back out of the project.
    climbing = tmp_path / "plate" / ".cache" / ".." / ".." / "plate" / ".cache" / "mesh"
    with pytest.raises(ValueError, match=r"'\.\.'"):
        mesh_folder(str(climbing))


@pytest.mark.skipif(sys.platform == "win32", reason="links need extra rights on Windows")
@pytest.mark.parametrize("linked", [".cache", "mesh"])
def test_a_linked_cache_is_refused(tmp_path: Path, linked: str) -> None:
    folder = project(tmp_path)
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    if linked == ".cache":
        folder.parent.symlink_to(elsewhere, target_is_directory=True)
    else:
        folder.parent.mkdir()
        folder.symlink_to(elsewhere, target_is_directory=True)
    with pytest.raises(ValueError, match="link"):
        mesh_folder(str(folder))


def test_a_mesh_that_cannot_be_written_does_not_stop_the_rebuild(tmp_path: Path) -> None:
    folder = project(tmp_path)
    folder.parent.write_text("not a folder")  # .cache is a file
    body = rebuild_part(plate(folder))["bodies"]["main"]
    assert "mesh" not in body
    assert body["mesh_error"].startswith("the mesh could not be written")
    assert str(tmp_path) not in body["mesh_error"]
    assert body["volume_mm3"] == pytest.approx(60 * 40 * 6)


@pytest.mark.parametrize("short", ["tessellate", "HANDLERS"])
def test_too_little_memory_is_no_fault_of_the_part(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch, short: str) -> None:
    """AD-12, NF-09: the core asks again when nothing runs beside it, and
    keeps neither a failure of the part nor a body without its mesh."""
    def ran_out(*_: Any) -> None:
        raise MemoryError

    ask = plate(project(tmp_path))
    with monkeypatch.context() as patched:
        if short == "HANDLERS":
            patched.setitem(rebuild.HANDLERS, "extrude", ran_out)
        else:
            patched.setattr(rebuild, short, ran_out)
        data = server.rebuild(1, ask, ready_kernel())["error"]["data"]
    assert (data["code"], data["feature"]) == ("WORKER_CRASHED", None)
    assert "mesh" in server.rebuild(2, ask, ready_kernel())["result"]["bodies"]["main"]


def test_two_workers_may_write_the_same_mesh_at_once(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    folder, other = project(tmp_path), b"the same bytes"

    def refused(_temporary: str, target: Path) -> None:
        """As on Windows, while the other worker's file takes the name."""
        if other:
            target.write_bytes(other)
        raise PermissionError(13, "Access is denied")

    monkeypatch.setattr(os, "replace", refused)
    handle = write_file(other, folder, ".bin")
    assert [file.name for file in folder.iterdir()] == [f"{handle}.bin"]
    # A folder that takes no file is still a failure.
    other = b""
    with pytest.raises(PermissionError):
        write_file(b"others", folder, ".bin")
    assert [file.name for file in folder.iterdir()] == [f"{handle}.bin"]


def test_a_short_file_under_a_handle_is_written_again(tmp_path: Path) -> None:
    folder = project(tmp_path)
    state, _ = replay(plate(None))
    mesh = tessellate(state.bodies["main"].shape)
    folder.mkdir(parents=True)
    (folder / f"{mesh.handle}.bin").write_bytes(mesh.data[:10])  # a crash cut it short
    write(mesh, folder)
    assert (folder / f"{mesh.handle}.bin").read_bytes() == mesh.data
    if sys.platform != "win32":
        assert (folder / f"{mesh.handle}.bin").stat().st_mode & 0o777 == FILE_MODE


def test_leftovers_of_a_killed_worker_are_swept(tmp_path: Path) -> None:
    folder = project(tmp_path)
    folder.mkdir(parents=True)
    old, new = folder / ".old.part", folder / ".new.part"
    old.write_bytes(b"cut short")
    new.write_bytes(b"being written")
    then = time.time() - STALE_PART_S - 60
    os.utime(old, (then, then))
    # The first write to a folder sweeps it.
    state, _ = replay(plate(None))
    write(tessellate(state.bodies["main"].shape), folder)
    assert not old.exists()
    assert new.exists()
    # Later, the young leftover is old too.
    sweep(folder, now=time.time() + STALE_PART_S + 60)
    assert not new.exists()


def test_the_worker_refuses_a_folder_outside_a_project_s_cache(tmp_path: Path) -> None:
    request = {**plate(None), "mesh_dir": str(tmp_path / "outside")}
    reply = server.rebuild(1, request, ready_kernel())
    assert reply["error"]["code"] == server.INVALID_PARAMS
    assert ".cache/mesh" in reply["error"]["message"]
    assert not (tmp_path / "outside").exists()
