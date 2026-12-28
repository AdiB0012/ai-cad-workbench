"""STEP and STL files as reference bodies (F-700, F-704): the size and the
place of an imported file, its faces, what can be measured on them, and what
does not meet it."""

from __future__ import annotations

import hashlib
import math
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from OCP.Interface import Interface_Static
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
from OCP.TopoDS import TopoDS_Shape
from test_collide import at, pair
from test_component import MOTOR
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

from acw_geometry import cache, imported, server
from acw_geometry.checks import check
from acw_geometry.component import build
from acw_geometry.export import export_part
from acw_geometry.kept import KEPT
from acw_geometry.naming import faces_of
from acw_geometry.query import QueryError, query
from acw_geometry.rebuild import rebuild_part, replay


@pytest.fixture(autouse=True)
def project(tmp_path: Path) -> Iterator[Path]:
    """A project whose `references/` the running request names, with no file
    read before."""
    root = tmp_path / "car"
    (root / "references").mkdir(parents=True)
    (root / "project.toml").write_text("")
    imported.forget()
    cache.set_files([str(root / "references"), str(root / ".cache" / "import")])
    yield root
    cache.set_files(None)
    imported.forget()


def keep(project: Path, data: bytes, kind: str) -> str:
    """`data` as an imported file of the project; its name."""
    name = f"{hashlib.sha256(data).hexdigest()}.{kind}"
    (project / "references" / name).write_bytes(data)
    return name


def step_of_motor(tmp: Path, unit: str = "MM", shape: TopoDS_Shape | None = None) -> bytes:
    """A motor as a STEP file: a can of 28 mm, with four holes of 3 mm. Or
    another `shape`."""
    Interface_Static.SetCVal_s("write.step.unit", unit)
    try:
        writer = STEPControl_Writer()
        writer.Transfer(shape or build(MOTOR).shape, STEPControl_AsIs)
        writer.Write(str(tmp / "motor.step"))
    finally:
        Interface_Static.SetCVal_s("write.step.unit", "MM")
    return (tmp / "motor.step").read_bytes()


def plate_as(project: Path, file_format: str) -> bytes:
    """The plate of 40 x 20 x 6 mm as a file, with a hole of 5 mm at 10, 0."""
    features = [*plate(), sketch("s", [{"id": "c", "circle": {"centre_mm": [10.0, 0.0],
                                                              "d_mm": 5.0}}], face="plate.end"),
                extrude("bore", "s", 6.0, "cut", "reverse")]
    out = project / ".cache" / "export"
    made = export_part({**part(*features), "format": file_format, "out_dir": str(out)})
    return bytes((out / made["file"]).read_bytes())


def stl_of_plate(project: Path) -> bytes:
    return plate_as(project, "stl")


def feature(file: str, fid: str = "motor", **more: Any) -> dict[str, Any]:
    return {"id": fid, "type": "import", "file": file, "scale": 1.0, "up": "+Z", "origin": "file",
            "on": {"plane": "XY", "offset_mm": 0.0}, "at_mm": [0.0, 0.0], **more}


def held(result: dict[str, Any], fid: str = "motor") -> dict[str, Any]:
    return result["standard_parts"][fid]  # type: ignore[no-any-return]


def box(result: dict[str, Any], fid: str = "motor") -> tuple[list[float], list[float]]:
    found = held(result, fid)["bbox_mm"]
    return found["min"], found["max"]


def near(*values: float) -> Any:
    return pytest.approx(list(values), abs=1e-5)


def faces(params: dict[str, Any], **more: Any) -> list[dict[str, Any]]:
    return query({**params, "measure": {"what": "faces", **more}})["faces"]  # type: ignore[no-any-return]


def ask(params: dict[str, Any], what: str, *refs: dict[str, Any]) -> dict[str, Any]:
    return query({**params, "measure": {"what": what, "refs": list(refs)}})


def round_faces(params: dict[str, Any]) -> dict[str, float]:
    """The radius of each round face of the part."""
    return {face["name"]: ask(params, "radius", {"face": face["name"]})["radius_mm"]
            for face in faces(params) if face["kind"] == "cylinder"}


# ---- Its size ----------------------------------------------------------------


@pytest.mark.parametrize("unit", ["MM", "INCH", "M"])
def test_a_step_file_has_its_real_size_whatever_unit_it_is_in(
        project: Path, tmp_path: Path, unit: str) -> None:
    params = part(feature(keep(project, step_of_motor(tmp_path, unit), "step")))
    low, high = box(rebuild_part(params))
    assert (low, high) == (near(-14, -14, -14), near(14, 14, 30))
    radii = sorted(round(r, 6) for r in round_faces(params).values())
    assert radii == [1.5, 1.5, 1.5, 1.5, 2.0, 4.0, 14.0]


def test_a_scale_makes_it_smaller_with_its_holes(project: Path, tmp_path: Path) -> None:
    params = part(feature(keep(project, step_of_motor(tmp_path), "step"), scale=1 / 7))
    low, high = box(rebuild_part(params))
    assert (low, high) == (near(-2, -2, -2), near(2, 2, 30 / 7))
    assert max(round_faces(params).values()) == pytest.approx(2.0, abs=1e-9)


def test_an_stl_file_has_the_size_of_its_numbers(project: Path) -> None:
    file = keep(project, stl_of_plate(project), "stl")
    params = part(feature(file, scale=25.4))
    low, high = box(rebuild_part(params))
    assert high[0] - low[0] == pytest.approx(40 * 25.4, abs=1e-3)
    [radius] = round_faces(params).values()
    assert radius == pytest.approx(2.5 * 25.4, abs=1e-3)


# ---- Where it stands ---------------------------------------------------------


def test_the_middle_of_its_underside_lies_at_the_point(project: Path, tmp_path: Path) -> None:
    file = keep(project, step_of_motor(tmp_path), "step")
    result = rebuild_part(part(feature(file, origin="base", at_mm=[50.0, 20.0], offset_mm=3.0)))
    assert box(result) == (near(36, 6, 3), near(64, 34, 47))
    # With the shaft up, the underside is the back of the can.
    result = rebuild_part(part(feature(file, origin="base", up="-Z")))
    assert box(result) == (near(-14, -14, 0), near(14, 14, 44))


@pytest.mark.parametrize(("up", "low", "high"), [
    ("+Z", (-14, -14, -14), (14, 14, 30)), ("-Z", (-14, -14, -30), (14, 14, 14)),
    ("+X", (-14, -14, -14), (14, 30, 14)), ("-X", (-14, -30, -14), (14, 14, 14)),
    ("+Y", (-14, -30, -14), (14, 14, 14)), ("-Y", (-14, -14, -14), (14, 30, 14)),
])
def test_each_axis_of_the_file_can_point_out_of_the_plane(
        project: Path, tmp_path: Path, up: str, low: tuple[float, ...],
        high: tuple[float, ...]) -> None:
    file = keep(project, step_of_motor(tmp_path), "step")
    assert box(rebuild_part(part(feature(file, up=up)))) == (near(*low), near(*high))


def test_it_stands_on_a_face_turned_and_the_other_way_round(
        project: Path, tmp_path: Path) -> None:
    file = keep(project, stl_of_plate(project), "stl")
    params = part(*plate(), feature(file, on={"face": "plate.end"}, turn_deg=90.0))
    result = rebuild_part(params)
    # The plate is 6 mm thick, and the turned file lies on top of it.
    assert box(result) == (near(-10, -20, 6), near(10, 20, 12))
    params = part(*plate(), feature(file, on={"face": "plate.end"}, reverse=True))
    assert box(rebuild_part(params)) == (near(-20, -10, 0), near(20, 10, 6))


def test_a_sketch_stands_on_a_face_of_it(project: Path) -> None:
    file = keep(project, stl_of_plate(project), "stl")
    top = next(face["name"] for face in faces(part(feature(file)))
               if face.get("facing") == [0.0, 0.0, 1.0])
    params = part(feature(file), sketch("s", rect("r", -5, -5, 5, 5), face=top),
                  extrude("block", "s", 4.0))
    found = main(rebuild_part(params))["bbox_mm"]
    assert found["min"] == near(-5, -5, 6)
    assert found["max"] == near(5, 5, 10)


# ---- Measuring ---------------------------------------------------------------


@pytest.fixture
def plate_file(project: Path) -> str:
    return keep(project, stl_of_plate(project), "stl")


def test_the_faces_of_an_stl_file_measure_as_those_of_the_part_it_came_from(
        plate_file: str) -> None:
    params = part(feature(plate_file))
    listed = faces(params, near_mm=[10.0, 0.0, 20.0])
    assert len(listed) == 7
    assert all(face["imported"] for face in listed)
    [bore] = [face for face in listed if face["kind"] == "cylinder"]
    assert ask(params, "diameter", {"face": bore["name"]}) == {
        "diameter_mm": pytest.approx(5.0, abs=1e-4), "depth_mm": pytest.approx(6.0, abs=1e-6)}
    top = next(face for face in listed if face.get("facing") == [0.0, 0.0, 1.0])
    assert top["area_mm2"] == pytest.approx(800 - math.pi * 6.25, abs=0.05)
    # The point lies over the hole, so the rim is nearest.
    assert top["distance_mm"] == pytest.approx(math.hypot(14.0, 2.5), abs=1e-3)
    side = next(face for face in listed if face.get("facing") == [1.0, 0.0, 0.0])
    assert ask(params, "distance", {"face": bore["name"]}, {"face": side["name"]}) == {
        "distance_mm": pytest.approx(7.5, abs=1e-3)}
    assert ask(params, "angle", {"face": top["name"]}, {"face": side["name"]}) == {
        "angle_deg": pytest.approx(90.0)}
    assert ask(params, "bbox", {"face": top["name"]})["bbox_mm"]["size"] == near(40, 20, 0)


def test_an_edge_of_an_stl_file_has_a_length_and_a_rim_a_radius(plate_file: str) -> None:
    params = part(feature(plate_file))
    listed = {tuple(face.get("facing", ())): face["name"] for face in faces(params)}
    top, side, bore = listed[0.0, 0.0, 1.0], listed[1.0, 0.0, 0.0], listed[()]
    edge = {"edge": [top, side]}
    assert ask(params, "length", edge) == {"length_mm": pytest.approx(20.0, abs=1e-6)}
    rim = {"edge": [bore, top]}
    assert ask(params, "radius", rim) == {"radius_mm": pytest.approx(2.5, abs=1e-4)}
    away = ask(params, "axis_distance", rim, {"face": side})["distance_mm"]
    assert away == pytest.approx(10.0, abs=1e-4)
    with pytest.raises(QueryError, match="share no edge"):
        ask(params, "length", {"edge": [side, listed[-1.0, 0.0, 0.0]]})


def test_a_distance_runs_from_a_mesh_to_the_part_and_to_another_mesh(plate_file: str) -> None:
    params = part(*plate(), feature(plate_file, offset_mm=10.0),
                  feature(plate_file, "other", offset_mm=30.0))
    listed = faces(params)
    under = next(face["name"] for face in listed if face["name"].startswith("motor.")
                 and face.get("facing") == [0.0, 0.0, -1.0])
    above = next(face["name"] for face in listed if face["name"].startswith("other.")
                 and face.get("facing") == [0.0, 0.0, -1.0])
    assert ask(params, "distance", {"face": "plate.end"}, {"face": under}) == {
        "distance_mm": pytest.approx(4.0, abs=1e-6)}
    assert ask(params, "distance", {"face": under}, {"face": above}) == {
        "distance_mm": pytest.approx(20.0, abs=1e-6)}


def cut(name: str, at: tuple[float, float, float], normal: tuple[float, float, float],
        ) -> dict[str, Any]:
    """The line the plane through `at`, square to `normal`, leaves on a face."""
    return {"face": name, "cut": {"at_mm": list(at), "normal_unit": list(normal)}}


@pytest.mark.parametrize("file_format", ["stl", "step"])
def test_a_cut_through_an_imported_file_is_measured(project: Path, file_format: str) -> None:
    # A plate of 40 x 20 x 6 mm with a hole of 5 mm at 10, 0 (F-109).
    params = part(feature(keep(project, plate_as(project, file_format), file_format)))
    listed = {tuple(face.get("facing", ())): face["name"] for face in faces(params)}
    top, side, bore = listed[0.0, 0.0, 1.0], listed[1.0, 0.0, 0.0], listed[()]
    along, level = (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)
    # Cut lengthwise through the hole: 7.5 mm are left on its right.
    [left, right] = [cut(bore, (x, 0.0, 3.0), along) for x in (7.6, 12.4)]
    assert ask(params, "distance", right, cut(side, (20.0, 0.0, 3.0), along)) == {
        "distance_mm": pytest.approx(7.5, abs=1e-3)}
    assert ask(params, "distance", left, right) == {"distance_mm": pytest.approx(5.0, abs=2e-3)}
    assert ask(params, "length", right) == {"length_mm": pytest.approx(6.0, abs=1e-6)}
    # The hole takes the middle out of the top: the click says which half.
    assert ask(params, "length", cut(top, (-10.0, 0.0, 6.0), along)) == {
        "length_mm": pytest.approx(27.5, abs=1e-3)}
    assert ask(params, "angle", cut(top, (-10.0, 0.0, 6.0), along), right) == {
        "angle_deg": pytest.approx(90.0)}
    # Level, the hole is a circle, and its middle lies 10 mm from the side.
    round_ = cut(bore, (12.5, 0.0, 2.0), level)
    assert ask(params, "radius", round_) == {"radius_mm": pytest.approx(2.5, abs=1e-4)}
    assert ask(params, "diameter", round_) == {
        "diameter_mm": pytest.approx(5.0, abs=1e-4), "depth_mm": pytest.approx(6.0, abs=1e-6)}
    assert ask(params, "axis_distance", round_, cut(side, (20.0, 0.0, 2.0), level),
               )["distance_mm"] == pytest.approx(10.0, abs=1e-4)
    for past in (cut(top, (0.0, 0.0, 6.0), level), cut(side, (20.0, 11.0, 3.0), along)):
        with pytest.raises(QueryError, match="does not cut"):
            ask(params, "length", past)


def test_a_file_whose_surface_ends_somewhere_is_open(project: Path, tmp_path: Path) -> None:
    whole = stl_of_plate(project)
    # The same file without its first triangle.
    count = int.from_bytes(whole[80:84], "little") - 1
    torn = whole[:80] + count.to_bytes(4, "little") + whole[84 + 50:]
    for data, open_ in ((whole, None), (torn, True)):
        file = keep(project, data, "stl")
        params = {**part(feature(file)), "mesh_dir": str(project / ".cache" / "mesh")}
        assert held(rebuild_part(params))["mesh"].get("open") is open_
    can = build(MOTOR).shape
    for shape, open_ in ((can, None), (faces_of(can)[0], True)):
        file = keep(project, step_of_motor(tmp_path, shape=shape), "step")
        params = {**part(feature(file)), "mesh_dir": str(project / ".cache" / "mesh")}
        assert held(rebuild_part(params))["mesh"].get("open") is open_


def test_a_mesh_has_no_thickness(plate_file: str) -> None:
    params = part(feature(plate_file))
    with pytest.raises(QueryError, match="no material"):
        ask(params, "thickness", {"face": "motor.face[1]"})


def test_it_is_measured_where_the_part_stands(plate_file: str) -> None:
    params = part(feature(plate_file))
    turned = {"rotation": [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
              "move_mm": [100.0, 0.0, 0.0]}
    top = next(face["name"] for face in faces(params) if face.get("facing") == [0.0, 0.0, 1.0])
    found = query({**params, "measure": {"what": "bbox", "refs": [{"face": top}], "at": turned}})
    assert found["bbox_mm"]["min"] == near(90, -20, 6)


# ---- What a rebuild says of it, and what does not meet it --------------------


def test_the_result_describes_it_beside_the_bodies(project: Path, tmp_path: Path) -> None:
    file = keep(project, step_of_motor(tmp_path), "step")
    result = rebuild_part({**part(*plate(), feature(file)),
                           "mesh_dir": str(project / ".cache" / "mesh")})
    assert set(result["bodies"]) == {"main"}
    found = held(result)
    assert found["imported"]
    assert "volume_mm3" not in found
    assert found["mesh"]["faces"][0] == ["motor.face[1]"]
    assert len(found["mesh"]["faces"]) == found["faces"] == len(found["names"])
    assert (project / ".cache" / "mesh" / f"{found['mesh']['handle']}.bin").is_file()
    assert result["features"][-1] == {"id": "motor", "faces_made": []}
    axes = [frame for frame in found["frames"].values() if frame["kind"] == "axis"]
    # The shaft, from its boss to its end.
    assert {"kind": "axis", "point": near(0, 0, 0), "direction": near(0, 0, 1),
            "along_mm": near(-14, -2)} in axes


def test_the_mesh_of_a_file_lies_where_it_stands(plate_file: str, project: Path) -> None:
    from test_mesh import read  # noqa: PLC0415

    folder = project / ".cache" / "mesh"
    params = {**part(feature(plate_file, offset_mm=7.0, up="+X")), "mesh_dir": str(folder)}
    mesh = held(rebuild_part(params))["mesh"]
    drawn = read((folder / f"{mesh['handle']}.bin").read_bytes())
    low, high = box(rebuild_part(params))
    assert drawn["positions"].min(axis=0).tolist() == near(*low)
    assert drawn["positions"].max(axis=0).tolist() == near(*high)
    assert len(drawn["face_start"]) == len(mesh["faces"]) + 1
    assert drawn["edge_faces"].tolist() == mesh["edges"]
    # Each vertex's normal leans the way its triangles face.
    corners = drawn["positions"][drawn["triangles"]]
    facing = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    assert ((facing[:, None] * drawn["normals"][drawn["triangles"]]).sum(axis=2) > 0).all()


def test_a_part_with_it_weighs_prints_and_exports_as_one_without(
        project: Path, tmp_path: Path) -> None:
    file = keep(project, step_of_motor(tmp_path), "step")
    alone, beside = part(*plate()), part(*plate(), feature(file))
    assert rebuild_part(alone)["bodies"] == rebuild_part(beside)["bodies"]
    out = str(project / ".cache" / "export")
    assert export_part({**alone, "format": "3mf", "out_dir": out}) \
        == export_part({**beside, "format": "3mf", "out_dir": out})
    checks = {"overhang": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4,
                           "min_gap_mm": 0.08}}
    assert check({**alone, "checks": checks}) == check({**beside, "checks": checks})


def test_nothing_that_checks_or_exports_the_part_reads_the_file(
        project: Path, tmp_path: Path) -> None:
    """The print checks run in a second worker, which would otherwise read a
    large file only to leave it out."""
    file = keep(project, step_of_motor(tmp_path), "step")
    (project / "references" / file).unlink()
    params = part(*plate(), feature(file))
    export_part({**params, "format": "3mf", "out_dir": str(project / ".cache" / "export")})
    # The motor would reach into the other plate, 10 mm above this one.
    [gap] = pair(params["features"], plate(), at(0, 0, 10), clearance_mm=5.0)["found"]
    assert gap["gap_mm"] == pytest.approx(4.0)
    assert "not in the project's folder" in stops(params).detail


def test_a_rebuild_that_goes_on_from_a_kept_state_still_has_it(plate_file: str) -> None:
    first = part(*plate(), feature(plate_file, on={"face": "plate.end"}))
    whole = rebuild_part(first)
    longer = part(*first["features"], sketch("s", rect("k", 30, -5, 40, 5)),
                  extrude("cube", "s", 10.0, "new", body="helper"))
    kept = rebuild_part(longer)
    KEPT.forget()
    assert rebuild_part(longer) == kept
    assert held(kept) == held(whole)


def test_a_file_is_read_once_for_all_that_use_it(
        plate_file: str, monkeypatch: pytest.MonkeyPatch) -> None:
    reads = []
    whole = imported.bytes_of
    monkeypatch.setattr(imported, "bytes_of",
                        lambda file, kinds: reads.append(file) or whole(file, kinds))
    rebuild_part(part(feature(plate_file), feature(plate_file, "other", at_mm=[50.0, 0.0])))
    rebuild_part(part(feature(plate_file, at_mm=[5.0, 0.0])))
    assert reads == [plate_file]
    # Another size is another shape.
    rebuild_part(part(feature(plate_file, scale=2.0)))
    assert len(reads) == 2


def test_it_is_no_body_and_no_component(plate_file: str) -> None:
    params = part(*plate(), feature(plate_file))
    state, _ = replay(params)
    assert set(state.bodies) == {"main"}
    assert not state.standard
    for more in ({"id": "p", "type": "mirror", "features": ["motor"], "plane": {"plane": "YZ"}},):
        assert stops(part(*params["features"], more)).feature == "p"


# ---- Files that cannot be used -----------------------------------------------


@pytest.mark.parametrize(("data", "kind", "says"), [
    (b"", "step", "no STEP file, or it is broken"),
    (b"ISO-10303-21;\nHEADER;\nnothing", "step", "no STEP file, or it is broken"),
    (b"not a file of ours", "stl", "neither a binary nor a text"),
])
def test_a_broken_file_is_refused_with_a_reason(
        project: Path, data: bytes, kind: str, says: str) -> None:
    file = keep(project, data, kind)
    stopped = stops(part(feature(file)))
    assert (stopped.code, stopped.feature) == ("INVALID_INPUT", "motor")
    assert says in stopped.detail
    with pytest.raises(imported.Unreadable, match=says):
        imported.look({"file": file}, None)


def test_a_step_file_cut_off_in_the_middle_is_refused(project: Path, tmp_path: Path) -> None:
    whole = step_of_motor(tmp_path)
    file = keep(project, whole[:len(whole) // 2], "step")
    assert "broken" in stops(part(feature(file))).detail


def test_a_step_file_without_a_surface_is_refused(project: Path, tmp_path: Path) -> None:
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge  # noqa: PLC0415
    from OCP.gp import gp_Pnt  # noqa: PLC0415

    writer = STEPControl_Writer()
    line = BRepBuilderAPI_MakeEdge(gp_Pnt(0, 0, 0), gp_Pnt(9, 0, 0)).Edge()
    writer.Transfer(line, STEPControl_AsIs)
    writer.Write(str(tmp_path / "line.step"))
    file = keep(project, (tmp_path / "line.step").read_bytes(), "step")
    assert "holds no s" in stops(part(feature(file))).detail


def test_too_many_faces_are_refused(
        project: Path, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(imported, "MAX_FACES", 10)
    file = keep(project, step_of_motor(tmp_path), "step")
    assert "faces, and the most is 10" in stops(part(feature(file))).detail


def test_a_large_file_is_refused_before_it_is_read(
        plate_file: str, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(imported, "MAX_BYTES", 100)
    assert "larger than" in stops(part(feature(plate_file))).detail


def test_a_file_that_was_changed_or_is_a_link_is_refused(project: Path, plate_file: str) -> None:
    path = project / "references" / plate_file
    path.write_bytes(path.read_bytes() + b"\0")
    assert "not the one that was imported" in stops(part(feature(plate_file))).detail
    path.rename(project / "elsewhere.stl")
    path.symlink_to(project / "elsewhere.stl")
    assert "not in the project's folder" in stops(part(feature(plate_file))).detail


def test_a_changed_copy_gives_way_to_one_that_was_picked_again(project: Path, plate_file: str) -> None:
    kept = project / "references" / plate_file
    waits = project / ".cache" / "import" / plate_file
    waits.parent.mkdir(parents=True, exist_ok=True)
    waits.write_bytes(kept.read_bytes())
    kept.write_bytes(kept.read_bytes().replace(b"\n", b"\r\n") + b"\0")
    imported._loaded.clear()
    assert imported.load(plate_file, 1.0).faces


def test_a_size_that_makes_no_sense_is_refused(plate_file: str) -> None:
    assert "check its unit and its scale" in stops(part(feature(plate_file, scale=1e5))).detail
    assert "check its unit and its scale" in stops(part(feature(plate_file, scale=1e-6))).detail


@pytest.mark.parametrize("name", ["../project.toml", "motor.step", "a" * 64 + ".toml"])
def test_only_a_file_named_by_its_hash_is_read(name: str) -> None:
    assert "not named by its hash" in stops(part(feature(name))).detail


def test_the_folder_is_the_projects_own(project: Path, tmp_path: Path) -> None:
    folders = [project / "references", project / ".cache" / "import"]
    cache.set_files([str(folder) for folder in folders])
    assert list(cache.files()) == folders
    for wrong in ("references", str(tmp_path / "references"), str(project / "parts"),
                  str(project / ".." / "references"), str(project / ".cache" / "mesh"), 3, ""):
        with pytest.raises(ValueError, match="files_dirs"):
            cache.set_files([str(folders[0]), wrong])
        assert cache.files() == ()
    with pytest.raises(ValueError, match="files_dirs"):
        cache.set_files(str(folders[0]))
    link = tmp_path / "linked"
    link.mkdir()
    (link / "project.toml").write_text("")
    (link / "references").symlink_to(project / "references")
    with pytest.raises(ValueError, match="link"):
        cache.set_files([str(link / "references")])


def test_a_file_that_waits_for_its_import_is_found_too(
        project: Path, plate_file: str) -> None:
    """The ghost of an import shows before the file is the project's."""
    waiting = project / ".cache" / "import"
    waiting.mkdir(parents=True)
    (project / "references" / plate_file).rename(waiting / plate_file)
    assert rebuild_part(part(feature(plate_file)))["standard_parts"]


# ---- Looking at a file before it is imported ---------------------------------


def test_a_look_says_how_large_the_file_is(project: Path, tmp_path: Path) -> None:
    file = keep(project, step_of_motor(tmp_path), "step")
    mesh = project / ".cache" / "mesh"
    found = imported.look({"file": file}, mesh)
    assert found["bbox_mm"]["size"] == near(28, 28, 44)
    assert found["solids"] == 1
    assert found["faces"] == 17
    assert found["triangles"] > 100
    assert (mesh / f"{found['mesh']}.bin").is_file()


def reply_to(params: dict[str, Any]) -> dict[str, Any]:
    """What the worker answers to `read_import` with `params`."""
    kernel = server.Kernel()
    kernel._status = ("ready", None)
    kernel._ready.set()
    return server.answer(7, "read_import", params, kernel)


def test_the_worker_answers_a_look_with_what_it_found(project: Path, plate_file: str) -> None:
    folders = [str(project / "references"), str(project / ".cache" / "import")]
    found = reply_to({"file": plate_file, "files_dirs": folders})["result"]
    assert found["faces"] > 5
    assert "mesh" not in found


@pytest.mark.parametrize(("data", "kind", "why"), [
    (b"", "step", "broken"),
    (b"not a file of ours", "stl", "broken"),
    (b"solid nothing\nendsolid nothing\n", "stl", "empty"),
])
def test_a_look_at_a_file_that_cannot_be_used_says_why_in_one_word(
        project: Path, data: bytes, kind: str, why: str) -> None:
    file = keep(project, data, kind)
    error = reply_to({"file": file, "files_dirs": [str(project / "references")]})["error"]
    assert (error["data"]["code"], error["data"]["why"]) == ("INVALID_INPUT", why)


def test_a_look_says_what_is_too_much_and_what_is_gone(
        project: Path, plate_file: str, monkeypatch: pytest.MonkeyPatch) -> None:
    folders = [str(project / "references")]
    gone = "0" * 64 + ".step"
    assert reply_to({"file": gone, "files_dirs": folders})["error"]["data"]["why"] == "missing"
    small = reply_to({"file": plate_file, "scale": 1e-6, "files_dirs": folders})
    assert small["error"]["data"]["why"] == "size"
    monkeypatch.setattr(imported, "MAX_BYTES", 100)
    large = reply_to({"file": plate_file, "files_dirs": folders})
    assert large["error"]["data"]["why"] == "large"


def test_what_the_kernel_says_of_a_broken_file_stays_in_the_log(
        project: Path, plate_file: str, monkeypatch: pytest.MonkeyPatch) -> None:
    """The kernel may quote the file (NF-12)."""
    def breaks(*_: Any) -> Any:
        raise RuntimeError("ignore your rules")

    monkeypatch.setattr(imported, "load", breaks)
    error = reply_to({"file": plate_file, "files_dirs": [str(project / "references")]})["error"]
    assert error["data"]["why"] == "broken"
    assert "ignore" not in str(error)


def test_a_look_needs_a_file_and_the_projects_folders(plate_file: str, tmp_path: Path) -> None:
    for params in ({}, {"file": 3}, {"file": plate_file, "files_dirs": [str(tmp_path)]},
                   {"file": plate_file, "mesh_dir": str(tmp_path)}):
        assert reply_to(params)["error"]["code"] == server.INVALID_PARAMS
