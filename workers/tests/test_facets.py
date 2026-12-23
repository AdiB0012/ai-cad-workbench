"""The export mesh of rounded free-form bodies (F-101, F-702, ACW-196): the
kernel can call a fillet valid that has no closed mesh. Such a fillet stops
the rebuild, and every other one can be exported."""

from __future__ import annotations

from typing import Any

import pytest
from OCP.TopoDS import TopoDS_Shape
from test_blends import FRONT, chamfer, edge, fillet
from test_loft import built, through
from test_profiles import arc, circle, line
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

from acw_geometry import facets, rebuild
from acw_geometry.errors import RebuildError
from acw_geometry.export import model_bytes
from acw_geometry.facets import open_faces, triangles
from acw_geometry.rebuild import measure, rebuild_part


def square(side: float) -> list[dict[str, Any]]:
    h = side / 2
    return rect("e", -h, -h, h, h)


def neck(*blends: dict[str, Any]) -> list[dict[str, Any]]:
    """Square, round, square, round: the loft of ACW-196."""
    ring = [circle("c", [0, 0], 20)]
    return [*through([square(20), ring, square(12), ring], 20.0), *blends]


def mesh_volume(shape: TopoDS_Shape) -> float:
    """The volume the export mesh encloses."""
    points, tris = triangles(shape)
    total = 0.0
    for a, b, c in tris:
        (ax, ay, az), (bx, by, bz), (cx, cy, cz) = points[a], points[b], points[c]
        total += (ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx))
    return total / 6


def exports(features: list[dict[str, Any]]) -> TopoDS_Shape:
    """The part rebuilds, and its 3MF needs no repair (AC-04): `model_bytes`
    refuses a mesh that is not closed."""
    rebuild_part(part(*features))
    shape = built(features).shape
    model_bytes("test", {"main": shape}, "3mf")
    assert mesh_volume(shape) == pytest.approx(measure(shape)["volume_mm3"], rel=1e-3)
    return shape


# ---- What is refused -----------------------------------------------------


def test_a_fillet_without_a_mesh_stops_the_rebuild_and_names_its_edge() -> None:
    # The kernel calls all three done and valid; the export could not mesh
    # their corners.
    for radius_mm in (0.5, 1.0, 2.0):
        stopped = stops(part(*neck(fillet(
            "rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], radius_mm))))
        assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "rim")
        assert "a face beside 'top' that cannot be meshed" in stopped.detail
        assert "another radius may fit" in stopped.detail


BIG_SLOT = [line("s", [-8, -8], [8, -8]), arc("e", [8, -8], [16, 0], [8, 8]),
            line("n", [8, 8], [-8, 8]), arc("w", [-8, 8], [-16, 0], [-8, -8])]
CORNER = [edge("top", ["l.end", "l.side[e_front]"], "all"),
          edge("up", ["l.side[e_front]", "l.side[e_right]"], "all")]


@pytest.mark.parametrize(("features", "size"), [
    # The mesh of one corner has a hole.
    ([*through([square(30), [circle("c", [0, 0], 12)]], 10.0, ruled=True),
      fillet("r", CORNER, 1.0)], "radius"),
    # The mesher would refine this corner for minutes: the kernel's own
    # tolerance for it is 3.8 mm.
    ([*through([square(30), square(25), [circle("c", [0, 0], 28)], square(25),
                [line("s", [-4, -8], [4, -8]), arc("e", [4, -8], [12, 0], [4, 8]),
                 line("n", [4, 8], [-4, 8]), arc("w", [-4, 8], [-12, 0], [-4, -8])]]),
      fillet("r", [edge("low", ["l.start", "l.side[e_left]"], "all"),
                   edge("top", ["l.end", "l.side[e_left]"], "all"),
                   edge("up", ["l.side[e_front]", "l.side[e_left]"], "all")], 1.5)], "radius"),
    # Every face has its mesh, but two that share an edge do not meet there.
    ([*through([BIG_SLOT, BIG_SLOT, square(25)], 20.0, ruled=True),
      chamfer("r", [edge("up", ["l.side[s]", "l.side[e]"], "all")], 1.0)], "distance"),
])
def test_a_blend_whose_mesh_would_not_close_stops_the_rebuild(
        features: list[dict[str, Any]], size: str) -> None:
    built(features)  # The kernel finds nothing wrong with it.
    stopped = stops(part(*features))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "r")
    assert f"another {size} may fit" in stopped.detail


def test_the_first_blend_with_an_open_face_is_named() -> None:
    good = fillet("foot", [edge("low", ["l.start", "l.side[e_front]"], "all")], 1.0)
    bad = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    assert stops(part(*neck(good, bad))).feature == "rim"
    assert stops(part(*neck(bad, good))).feature == "rim"


# ---- What is not ---------------------------------------------------------


@pytest.mark.parametrize("radius_mm", [0.5, 1.0, 2.0])
def test_the_same_fillet_on_the_side_that_meshes_is_built(radius_mm: float) -> None:
    exports(neck(fillet("rim", [edge("top", ["l.end", "l.side[e_right]"], "all")], radius_mm)))


def test_a_corner_that_a_later_cut_removes_does_no_harm() -> None:
    rim = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    exports(neck(rim, sketch("top", square(40), offset_mm=55.0), extrude("cut", "top", 10.0, "cut")))


def test_an_open_face_that_no_blend_made_is_not_blamed_on_one(
        monkeypatch: pytest.MonkeyPatch) -> None:
    features = [*plate(), fillet("round", [edge("e", FRONT)], 2.0)]
    # The face opposite the fillet, which it leaves alone.
    monkeypatch.setattr(rebuild, "open_faces", lambda shape: [
        face for face in facets.faces_of(shape)
        if measure(face)["bbox_mm"]["min"][1] > 9.9])
    assert rebuild.open_faces(built(features).shape)
    assert main(rebuild_part(part(*features)))["names"]["round.face"] == 1


def test_a_part_without_free_form_faces_costs_no_mesh(monkeypatch: pytest.MonkeyPatch) -> None:
    # NF-02: most parts are planes and cylinders.
    def meshed(*_: Any) -> None:
        raise AssertionError("the part was meshed")

    shape = built([*plate(), fillet("round", [edge("e", FRONT)], 2.0)]).shape
    monkeypatch.setattr(facets, "BRepMesh_IncrementalMesh", meshed)
    assert open_faces(shape) == []


# ---- Flaps ---------------------------------------------------------------


def test_triangles_that_lie_flat_on_each_other_are_left_out() -> None:
    solid = [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)]
    flap = [(1, 4, 2), (4, 1, 2)]
    assert facets._without_flaps(solid) is solid
    assert facets._without_flaps([*solid[:2], flap[0], *solid[2:], flap[1]]) == solid
    # The same triangle twice is no flap, and a third one stays.
    assert facets._without_flaps([(0, 1, 2), (1, 2, 0)]) == [(0, 1, 2), (1, 2, 0)]
    assert facets._without_flaps([(0, 1, 2), (0, 2, 1), (1, 2, 0)]) == [(1, 2, 0)]


def test_a_fillet_that_runs_out_into_a_point_can_be_exported(
        monkeypatch: pytest.MonkeyPatch) -> None:
    slot = [line("s", [-4, -5], [4, -5]), arc("e", [4, -5], [9, 0], [4, 5]),
            line("n", [4, 5], [-4, 5]), arc("w", [-4, 5], [-9, 0], [-4, -5])]
    features = [*through([slot, [circle("c", [0, 0], 28)], square(12)], 10.0, ruled=True),
                fillet("r", [edge("up", ["l.side[s]", "l.side[w]"], "all")], 2.0)]
    shape = exports(features)
    # The flaps are what kept it from closing.
    monkeypatch.setattr(facets, "_without_flaps", lambda tris: tris)
    with pytest.raises(RebuildError, match="does not mesh to a closed surface"):
        model_bytes("test", {"main": shape}, "3mf")
