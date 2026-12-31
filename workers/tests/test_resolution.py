"""How far an export's triangles lie from the surfaces (F-702, ACW-156): at
every resolution the mesh keeps to the distance the app shows for it."""

from __future__ import annotations

import io
import json
import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Plane
from OCP.gp import gp_Pnt
from OCP.ShapeAnalysis import ShapeAnalysis_Surface
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Shape
from test_blends import edge, fillet
from test_facets import square
from test_loft import through
from test_profiles import circle
from test_rebuild import extrude, part, plate, sketch

from acw_geometry import facets, frame
from acw_geometry.errors import RebuildError
from acw_geometry.export import export_part, export_plate, export_sizes, model_bytes
from acw_geometry.facets import followed, stray_mm
from acw_geometry.naming import faces_of
from acw_geometry.rebuild import measure, replay
from acw_geometry.resolution import FINEST, Resolution, resolution_request
from acw_geometry.server import INVALID_PARAMS, Kernel, serve

GOLDEN = Path(__file__).parents[2] / "golden"
STANDARD = Resolution(0.05, 15.0)
COARSE = Resolution(0.1, 30.0)
# Where a triangle is looked at: every place on a grid but its corners.
GRID = [(a / 4, b / 4, (4 - a - b) / 4) for a in range(5) for b in range(5 - a) if max(a, b, 4 - a - b) < 4]
# The most triangles of one face that are looked at, spread over all of them.
LOOKED_AT = 120


def asked(resolution: Resolution) -> dict[str, float]:
    return {"max_error_mm": resolution.max_error_mm, "max_turn_deg": resolution.max_turn_deg}


def golden(name: str) -> dict[str, Any]:
    folder, request = name.split("/")
    found = json.loads((GOLDEN / folder / "requests" / f"{request}.json").read_text())
    return dict(found.get("params", found))


def body(request: dict[str, Any]) -> TopoDS_Shape:
    return replay(request)[0].bodies["main"].shape


def farthest_mm(shape: TopoDS_Shape) -> float:
    """How far the mesh on `shape` lies from it, by the kernel's own search
    for the nearest point, on a grid finer than the one `stray_mm` uses."""
    worst = 0.0
    for face in faces_of(shape):
        if BRepAdaptor_Surface(face, False).GetType() == GeomAbs_Plane:
            continue
        location = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face, location)
        nearest = ShapeAnalysis_Surface(BRep_Tool.Surface_s(face))
        count = mesh.NbTriangles()
        for i in range(1, count + 1, max(1, count // LOOKED_AT)):
            corners = [mesh.Node(n).Transformed(location.Transformation()) for n in mesh.Triangle(i).Get()]
            at = [(p.X(), p.Y(), p.Z()) for p in corners]
            for share in GRID:
                x, y, z = (sum(s * p[axis] for s, p in zip(share, at, strict=True)) for axis in range(3))
                nearest.ValueOfUV(gp_Pnt(x, y, z), 1e-6)
                worst = max(worst, nearest.Gap())
    return worst


@pytest.mark.parametrize("name", [
    "bracket/base_plate",  # round holes
    "shapes/knob",  # roundings of a round rim, which the kernel strays from the most
    "shapes/rounded_plate_wider",
    "profiles/guide",
    "profiles/hub",
    "profiles/intake",  # free-form
    "curves/duct",  # free-form, where the kernel alone strays by 0.027 mm at the finest
    "shells/nose",
    "gears/spur",  # the flanks of teeth
])
def test_the_mesh_keeps_to_the_distance_that_is_shown(name: str) -> None:
    request = golden(name)
    shown = export_sizes({**request, "resolutions": [asked(r) for r in (FINEST, STANDARD, COARSE)]})["sizes"]
    shape = body(request)
    for resolution, size in zip((FINEST, STANDARD, COARSE), shown, strict=True):
        _, tris = followed(shape, resolution)
        assert facets._closed(tris) and len(tris) == size["triangles"]
        assert farthest_mm(shape) <= size["max_error_mm"]
        # A coarser one always keeps to what it was asked for.
        assert resolution == FINEST or size["max_error_mm"] == resolution.max_error_mm
    assert shown[0]["triangles"] > shown[1]["triangles"] > shown[2]["triangles"]


def test_the_kernel_alone_would_stray_almost_twice_as_far() -> None:
    # Why the mesh is measured: the kernel takes the distance as a wish. It
    # strays by 0.094 mm on Windows and by a little over 0.1 on Linux.
    shape = body(golden("shapes/knob"))
    facets._lay(shape, STANDARD)
    assert farthest_mm(shape) > 1.8 * STANDARD.max_error_mm
    followed(shape, STANDARD)
    assert farthest_mm(shape) <= STANDARD.max_error_mm


def test_what_is_measured_is_no_less_than_what_is_there() -> None:
    for name in ("shapes/knob", "profiles/guide", "profiles/intake"):
        shape = body(golden(name))
        for resolution in (FINEST, STANDARD, COARSE):
            facets._lay(shape, resolution)
            # The test's own search looks at some of the triangles only.
            there = farthest_mm(shape)
            assert there * facets.MEASURED_SHARE <= stray_mm(shape) <= there * 1.2


@pytest.mark.parametrize("fails", [False, True])
def test_a_mesh_that_does_not_close_is_made_finer(monkeypatch: pytest.MonkeyPatch, fails: bool) -> None:
    shape = body(part(*plate()))
    real, made = facets._mesh, []

    def torn(shape: TopoDS_Shape, resolution: Resolution = FINEST) -> Any:
        made.append(resolution)
        if fails and resolution != FINEST:
            raise RebuildError("KERNEL_FAILED", None, "a face of the part could not be meshed")
        points, tris, owners = real(shape, resolution)
        return (points, tris, owners) if resolution == FINEST else (points, tris[1:], owners[1:])

    monkeypatch.setattr(facets, "_mesh", torn)
    _, tris = followed(shape, COARSE)
    assert facets._closed(tris)
    assert made[-1] == FINEST and len(made) > 3
    errors = [r.max_error_mm for r in made]
    assert errors == sorted(errors, reverse=True) and errors[0] < COARSE.max_error_mm


def test_a_rounding_the_kernel_makes_roughly_says_how_far_it_strays() -> None:
    # Beside such a fillet the kernel's own tolerance is 0.08 mm, so the finest
    # mesh cannot keep to 0.01 mm, and the answer does not say that it does.
    request = part(*through([square(20), [circle("c", [0, 0], 16)]], 20.0),
                   fillet("rim", [edge("top", ["l.end", "l.side[e_right]"], "all")], 1.5))
    [fine, coarse] = export_sizes({**request, "resolutions": [asked(FINEST), asked(COARSE)]})["sizes"]
    shape = body(request)
    followed(shape)
    assert FINEST.max_error_mm < farthest_mm(shape) <= fine["max_error_mm"]
    assert coarse["max_error_mm"] == COARSE.max_error_mm


def test_every_mesh_closes_and_holds_the_same_volume() -> None:
    for name in ("shapes/knob", "shapes/slotted_plate", "profiles/guide", "text/skid_right"):
        shape = body(golden(name))
        for resolution in (STANDARD, COARSE):
            model_bytes("part", {"main": shape}, "3mf", None, resolution)
            points, tris = followed(shape, resolution)
            volume = sum(
                points[a][0] * (points[b][1] * points[c][2] - points[b][2] * points[c][1])
                + points[a][1] * (points[b][2] * points[c][0] - points[b][0] * points[c][2])
                + points[a][2] * (points[b][0] * points[c][1] - points[b][1] * points[c][0])
                for a, b, c in tris) / 6
            exact = measure(shape)
            assert abs(volume - exact["volume_mm3"]) <= resolution.max_error_mm * exact["area_mm2"]


def export_folder_of(tmp_path: Path) -> Path:
    project = tmp_path / "plate"
    project.mkdir(exist_ok=True)
    (project / "project.toml").write_text("schema_version = 1\n")
    return project / ".cache" / "export"


@pytest.mark.parametrize("file_format", ["3mf", "stl"])
def test_the_sizes_are_those_of_the_files(tmp_path: Path, file_format: str) -> None:
    folder = export_folder_of(tmp_path)
    request = golden("bracket/base_plate")
    levels = (FINEST, STANDARD, COARSE)
    sizes = export_sizes({**request, "resolutions": [asked(r) for r in levels]})["sizes"]
    for resolution, size in zip(levels, sizes, strict=True):
        result = export_part({**request, "format": file_format, "out_dir": str(folder),
                              "resolution": asked(resolution)})
        assert (result["triangles"], result["bytes"]) == (size["triangles"], size["bytes"][file_format])
        assert (folder / result["file"]).stat().st_size == size["bytes"][file_format]


def test_without_a_resolution_the_file_is_the_finest_byte_for_byte(tmp_path: Path) -> None:
    folder = export_folder_of(tmp_path)
    request = {**golden("shapes/knob"), "format": "3mf", "out_dir": str(folder)}
    plain = export_part(request)
    assert export_part({**request, "resolution": asked(FINEST)}) == plain
    assert export_part({**request, "resolution": asked(STANDARD)})["file"] != plain["file"]
    # The exact solids of a STEP file have no triangles to choose.
    step = {**request, "format": "step"}
    assert export_part({**step, "resolution": asked(COARSE)}) == export_part(step)


def test_a_plate_is_written_at_the_resolution_too(tmp_path: Path) -> None:
    folder = export_folder_of(tmp_path)
    knob = {**golden("shapes/knob"), "name": "Knob",
            "pieces": [{"center_mm": [x, 50.0], "turn_deg": 0} for x in (50.0, 150.0)]}
    request = {"parts": [knob], "metadata": {"name": "Plate 1"}, "out_dir": str(folder)}
    plain = export_plate(request)
    assert export_plate({**request, "resolution": asked(FINEST)}) == plain
    alone = export_part({**golden("shapes/knob"), "format": "3mf", "out_dir": str(folder),
                         "resolution": asked(COARSE)})
    coarse = export_plate({**request, "resolution": asked(COARSE)})
    assert coarse["triangles"] == 2 * alone["triangles"] < plain["triangles"]


def test_a_round_hole_has_the_sides_the_core_works_out() -> None:
    # `Resolution::sides` in acw-core gives the same numbers for the picture
    # of a hole that the window shows.
    def sides(d_mm: float, resolution: Resolution) -> int:
        points, _ = followed(body(part(
            *plate(),
            sketch("round", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": d_mm}}], face="plate.end"),
            extrude("hole", "round", 6.0, "cut", "reverse"),
        )), resolution)
        return sum(1 for x, y, z in points
                   if z == 6.0 and math.isclose(math.hypot(x, y), d_mm / 2, abs_tol=1e-6))

    assert [sides(3.4, r) for r in (FINEST, STANDARD, COARSE)] == [144, 48, 24]
    assert [sides(12.0, r) for r in (FINEST, STANDARD, COARSE)] == [144, 48, 26]
    assert [sides(18.0, r) for r in (FINEST, STANDARD, COARSE)] == [144, 48, 32]


# ---- The request ---------------------------------------------------------


@pytest.mark.parametrize("bad", [
    None, 0.05, {}, {"max_error_mm": 0.05}, {**asked(STANDARD), "name": "standard"},
    {"max_error_mm": 0.005, "max_turn_deg": 15}, {"max_error_mm": 0.05, "max_turn_deg": 1},
    {"max_error_mm": 2, "max_turn_deg": 15}, {"max_error_mm": 0.05, "max_turn_deg": 90},
    {"max_error_mm": math.nan, "max_turn_deg": 15}, {"max_error_mm": "0.05", "max_turn_deg": 15},
    {"max_error_mm": True, "max_turn_deg": 15},
])
def test_a_malformed_resolution_is_refused(tmp_path: Path, bad: Any) -> None:
    with pytest.raises(ValueError, match="resolution"):
        resolution_request(bad)
    # Before the kernel has loaded, so the answer does not wait for it.
    request = {**part(*plate()), "format": "stl", "out_dir": str(export_folder_of(tmp_path))}
    lying = {**part(*plate()), "name": "Plate", "pieces": [{"center_mm": [50.0, 50.0], "turn_deg": 0}]}
    whole = {"parts": [lying], "metadata": {}, "out_dir": request["out_dir"], "resolution": bad}
    for call in (("export", {**request, "resolution": bad}), ("export_plate", whole),
                 ("export_sizes", {**request, "resolutions": [bad]})):
        assert reply(*call)["error"]["code"] == INVALID_PARAMS


def test_the_sizes_need_resolutions_and_a_body() -> None:
    for bad in (None, [], [asked(FINEST)] * 9):
        assert reply("export_sizes", {**part(*plate()), "resolutions": bad})["error"]["code"] == INVALID_PARAMS
    assert reply("export_sizes", {"part": "plate"})["error"]["code"] == INVALID_PARAMS
    with pytest.raises(Exception, match="no body to export"):
        export_sizes({**part(), "resolutions": [asked(FINEST)]})


def reply(method: str, params: Any) -> dict[str, Any]:
    out = io.BytesIO()
    inp = io.BytesIO()
    frame.write(inp, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    inp.seek(0)
    serve(inp, out, Kernel())
    out.seek(0)
    return dict(json.loads(frame.read_body(out) or b"{}"))
