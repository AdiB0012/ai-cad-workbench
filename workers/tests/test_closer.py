"""A mesh follows free-form faces as closely as it says (F-109, F-112, F-702,
ACW-198, ACW-205, ACW-262): where the kernel's mesher stops too early, the
worker splits the triangles itself, and the mesh still closes."""

from __future__ import annotations

import math
from collections.abc import Callable
from typing import Any

import numpy as np
import pytest
from OCP.BRep import BRep_Tool
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape
from test_blends import edge, fillet
from test_facets import mesh_volume, square
from test_loft import built, through
from test_profiles import circle
from test_rebuild import extrude, rect, sketch
from test_resolution import COARSE, STANDARD, farthest_mm

from acw_geometry import closer, collide, facets, mesh, near, skin
from acw_geometry.closer import mesh_closely, refine, rough_mm, stray
from acw_geometry.export import model_bytes
from acw_geometry.facets import followed, stray_mm
from acw_geometry.naming import faces_of
from acw_geometry.rebuild import Body, measure
from acw_geometry.resolution import FINEST, Resolution


# Straight lofts through circles, each a diameter and its centre, and how far
# apart these stand. The first is that of ACW-205.
LOFTS: dict[str, tuple[list[tuple[float, float, float]], float]] = {
    "two": ([(26.6, 0, 0), (21.6, -1.7, 4.7)], 44.0),
    "three": ([(26.6, 0, 0), (21.6, -1.7, 4.7), (30, 3, 0)], 30.0),
    "five": ([(20, 0, 0), (24, 5, 0), (18, 5, 5), (26, 0, 5), (20, 0, 0)], 25.0),
}


def lofted(name: str) -> list[dict[str, Any]]:
    """The features of the loft `name`."""
    of, gap_mm = LOFTS[name]
    return through([[circle("c", [x, y], d)] for d, x, y in of], gap_mm, ruled=True)


def leaning() -> TopoDS_Shape:
    """The loft of ACW-205."""
    return built(lofted("two")).shape


def in_a_dent() -> tuple[Any, Any, Any]:
    """A point on the side of the loft of ACW-205, the way out of it there and
    the way up the side. The kernel's own mesh lies 0.7 mm inside the loft
    there, at the distances the checks of two parts ask for."""
    ((d0, *_), (d1, x1, y1)), high = LOFTS["two"]
    share, around = 5.5 / high, math.radians(18.9)
    ray = np.array([math.cos(around), math.sin(around), 0.0])
    foot = share * np.array([x1, y1, high]) + (d0 + (d1 - d0) * share) / 2 * ray
    up = np.array([x1, y1, high]) + (d1 - d0) / 2 * ray
    out = np.cross([-ray[1], ray[0], 0.0], up)
    return foot, out / np.linalg.norm(out), up / np.linalg.norm(up)


def rough_loft() -> Body:
    """The loft of ACW-198. Its fillet ends in two corner pieces that miss the
    faces beside them by 0.04 mm."""
    return built([*through([square(16), [circle("c", [0, 0], 28)]], 10.0),
                  fillet("r", [edge("up", ["l.end", "l.side[e_left]"], "all")], 0.3)])


def closes(shape: TopoDS_Shape, resolution: Resolution = FINEST) -> int:
    """The number of triangles of the export mesh, which needs no repair
    (AC-04): `model_bytes` refuses one that is not closed."""
    return model_bytes("test", {"main": shape}, "3mf", None, resolution)[1]["main"]


@pytest.mark.parametrize("name", LOFTS)
def test_a_straight_loft_through_circles_out_of_line_has_no_dents(name: str) -> None:
    body = built(lofted(name)).shape
    # The kernel alone leaves dents of 0.5 to 0.9 mm, and knows it.
    facets._lay(body, FINEST)
    assert stray_mm(body) > 0.1
    for resolution in (FINEST, STANDARD, COARSE):
        closes(body, resolution)
        assert farthest_mm(body) <= resolution.max_error_mm
    # So a coarser file is still a smaller one.
    assert closes(body, COARSE) < closes(body, STANDARD) < closes(body, FINEST)


def test_beside_a_rough_fillet_only_the_edges_own_gap_is_left() -> None:
    # A closed mesh has to bridge the gap beside the two corner pieces.
    shape = rough_loft().shape
    kernel = _kernel_count(shape)
    before = [stray(face) for face in faces_of(shape)]
    # No split closes the gap, so none is made for it.
    assert closes(shape) < 1.1 * kernel
    after = [stray(face) for face in faces_of(shape)]
    assert max(before) > 0.05
    rough = [rough_mm(face) for face in faces_of(shape)]
    assert all(mm <= FINEST.max_error_mm + own for mm, own in zip(after, rough, strict=True))
    # That gap shows on the two corner pieces alone: the sides follow as closely
    # as anywhere else, though they have the same rough edges.
    assert sum(mm > FINEST.max_error_mm for mm in after) == 2
    assert sum(own > 0.04 for own in rough) > 2
    assert mesh_volume(shape) == pytest.approx(measure(shape)["volume_mm3"], rel=5e-4)


@pytest.mark.parametrize("features", [
    # The middle of a long side lies on the surface, and its quarters do not.
    # Split beside it alone, the triangles there would only get thinner.
    [*through([square(30), [circle("c", [0, 0], 20)]], 10.0, ruled=True),
     fillet("r", [edge("up", ["l.side[e_front]", "l.side[e_right]"], "all"),
                  edge("top", ["l.end", "l.side[e_left]"], "all")], 3.0)],
    # Points a millionth of a millimetre apart: two of them, split at their
    # middles, would become one, and a side there would have four triangles.
    [*through([square(16), [circle("c", [0, 0], 12)]], 10.0),
     fillet("r", [edge("top", ["l.end", "l.side[e_left]"], "all")], 3.0),
     sketch("k", rect("e", -40, -40, 40, 40), offset_mm=15.0),
     extrude("cut", "k", 100.0, "cut")],
], ids=["long sides", "close points"])
def test_a_rounded_loft_follows_its_surfaces_and_closes(features: list[dict[str, Any]]) -> None:
    shape = built(features).shape
    kernel = _kernel_count(shape)
    assert closes(shape) > kernel  # The refined mesh is the one that is written.
    strays = [stray(face) for face in faces_of(shape)]
    assert all(mm <= FINEST.max_error_mm + rough_mm(face)
               for mm, face in zip(strays, faces_of(shape), strict=True))
    # Only the two corner pieces of the fillet stray further than the rest.
    assert sum(mm > FINEST.max_error_mm for mm in strays) == 2


def _kernel_count(shape: TopoDS_Shape) -> int:
    facets._lay(shape, FINEST)
    return len(facets.read(faces_of(shape))[1])


def test_a_turned_or_mirrored_body_is_split_the_same_way() -> None:
    # The points a face carries are in its own coordinates, not in the part's.
    turned, mirrored = gp_Trsf(), gp_Trsf()
    turned.SetRotation(gp_Ax1(gp_Pnt(3, 4, 5), gp_Dir(1, 2, 3)), 0.7)
    turned.SetTranslationPart(gp_Vec(100, -50, 20))
    mirrored.SetMirror(gp_Ax2(gp_Pnt(7, 0, 0), gp_Dir(1, 0, 0)))
    as_modeled = closes(leaning())
    volume_mm3 = measure(leaning())["volume_mm3"]
    for move in (turned, mirrored):
        shape = leaning().Located(TopLoc_Location(move), False)
        _, tris = followed(shape)
        assert facets._closed(tris)
        assert len(tris) == pytest.approx(as_modeled, rel=0.05)
        assert farthest_mm(shape) <= FINEST.max_error_mm
        assert mesh_volume(shape) == pytest.approx(volume_mm3, rel=2e-3)


def test_a_face_that_follows_is_left_alone() -> None:
    shape = leaning()
    followed(shape)
    assert not any(refine(face, FINEST.max_error_mm) for face in faces_of(shape))


def test_the_same_part_gives_the_same_bytes() -> None:
    assert model_bytes("a", {"main": leaning()}, "stl") == model_bytes("a", {"main": leaning()}, "stl")


def test_a_mesh_that_splitting_would_open_stays_the_kernels(monkeypatch: pytest.MonkeyPatch) -> None:
    shape = leaning()
    kernel = _kernel_count(shape)

    def torn(face: TopoDS_Face, most_mm: float) -> bool:
        mesh = closer._carried(face)
        if mesh is None:
            return False
        closer._carry(mesh, mesh.corners, mesh.places, mesh.tris[1:])
        return True

    monkeypatch.setattr(facets, "refine", torn)
    _, tris = facets.triangles(shape)
    assert facets._closed(tris) and len(tris) == kernel
    # And the shape carries that mesh, so what is measured is what is written.
    assert len(facets.read(faces_of(shape))[1]) == kernel


# ---- The other meshes of the worker ----------------------------------------


def _as_the_view(body: Body) -> float:
    mesh.arrays(body.shape)
    return mesh.deflection(body.shape)


def _as_the_print_checks(body: Body) -> float:
    return skin.skin_of([body]).deflection_mm


def _as_the_collision_check(body: Body) -> float:
    strays = collide._item(None, "main", body.shape, collide._Called(body)).strays
    assert strays is not None
    return strays / collide.SORT_ROOM


@pytest.mark.parametrize("made", [_as_the_view, _as_the_print_checks, _as_the_collision_check])
@pytest.mark.parametrize("name", LOFTS)
def test_no_other_mesh_has_dents_either(name: str, made: Callable[[Body], float]) -> None:
    # The kernel alone strays by 0.7 mm on the second and the third.
    body = built(lofted(name))
    asked = made(body)
    assert farthest_mm(body.shape) <= asked + 1e-6


def test_what_is_split_keeps_its_edges_and_leaves_no_hole() -> None:
    body = built(lofted("three"))
    _, drawn = mesh.arrays(body.shape)
    BRepTools.Clean_s(body.shape)
    BRepMesh_IncrementalMesh(body.shape, mesh.deflection(body.shape), False, mesh.ANGULAR_RAD, False)
    _, tris, _ = facets.read(faces_of(body.shape))
    assert len(drawn.triangles) > len(tris)
    # The view draws an edge along the points of the faces beside it.
    points = {tuple(p) for p in np.round(drawn.positions, 6).tolist()}
    assert all(tuple(p) in points for p in np.round(drawn.points, 6).tolist())
    # And across each side of a triangle the print checks find the next one.
    assert (skin.skin_of([body]).across >= 0).all()


@pytest.mark.parametrize("name", [*LOFTS, "rough"])
def test_the_kernel_knows_how_far_its_own_mesh_strays(name: str) -> None:
    # `mesh_closely` looks only at the faces the kernel says are off.
    shape = (rough_loft() if name == "rough" else built(lofted(name))).shape
    for most_mm in (0.02, 0.05, 0.1):
        BRepTools.Clean_s(shape)
        BRepMesh_IncrementalMesh(shape, most_mm, False, 0.35, False)
        for face in faces_of(shape):
            says = BRep_Tool.Triangulation_s(face, TopLoc_Location()).Deflection()
            assert says > most_mm or stray(face) <= most_mm * 1.05 + rough_mm(face)


def test_a_face_the_kernel_meshed_well_is_not_looked_at(monkeypatch: pytest.MonkeyPatch) -> None:
    shape = built([sketch("s", [circle("c", [0, 0], 20.0)]), extrude("e", "s", 10.0)]).shape

    def none(face: TopoDS_Face, most_mm: float) -> bool:
        raise AssertionError("a round face and two flat ones need no split")

    monkeypatch.setattr(closer, "refine", none)
    mesh_closely(shape, 0.05, 0.35)
    assert stray_mm(shape) <= 0.05


def test_the_room_for_a_mesh_takes_in_what_its_edges_are_off() -> None:
    # No split mends that, so what sorts out by the mesh has to look further.
    body = rough_loft()
    rough = rough_mm(body.shape)
    assert rough > 0.04
    strays = collide._item(None, "main", body.shape, collide._Called(body)).strays
    assert strays is not None and strays >= near.STRAY_MM + rough
    assert stray_mm(body.shape) <= strays
