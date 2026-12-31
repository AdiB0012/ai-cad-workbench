"""The export mesh follows free-form faces as closely as it says (F-702,
ACW-198, ACW-205): where the kernel's mesher stops too early, the worker
splits the triangles itself, and the mesh still closes."""

from __future__ import annotations

from typing import Any

import pytest
from OCP.BRep import BRep_Tool
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopAbs import TopAbs_VERTEX
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Face, TopoDS_Shape
from test_blends import edge, fillet
from test_facets import mesh_volume, square
from test_loft import built, through
from test_profiles import circle
from test_rebuild import extrude, rect, sketch
from test_resolution import COARSE, STANDARD, farthest_mm

from acw_geometry import closer, facets
from acw_geometry.closer import refine, stray
from acw_geometry.export import model_bytes
from acw_geometry.facets import followed, stray_mm
from acw_geometry.naming import edges_of, faces_of, subshapes
from acw_geometry.rebuild import measure
from acw_geometry.resolution import FINEST, Resolution


def discs(*of: tuple[float, float, float], gap_mm: float) -> TopoDS_Shape:
    """A straight loft through circles, each a diameter and its centre."""
    return built(through([[circle("c", [x, y], d)] for d, x, y in of], gap_mm, ruled=True)).shape


def leaning() -> TopoDS_Shape:
    """The loft of ACW-205."""
    return discs((26.6, 0, 0), (21.6, -1.7, 4.7), gap_mm=44.0)


def rough_mm(face: TopoDS_Face) -> float:
    """The kernel's own tolerance for the worst edge or corner of `face`."""
    return max(*(BRep_Tool.Tolerance_s(edge) for edge in edges_of(face)),
               *(BRep_Tool.Tolerance_s(TopoDS.Vertex(v)) for v in subshapes(face, TopAbs_VERTEX)))


def closes(shape: TopoDS_Shape, resolution: Resolution = FINEST) -> int:
    """The number of triangles of the export mesh, which needs no repair
    (AC-04): `model_bytes` refuses one that is not closed."""
    return model_bytes("test", {"main": shape}, "3mf", None, resolution)[1]["main"]


@pytest.mark.parametrize("shape", [
    leaning,
    lambda: discs((26.6, 0, 0), (21.6, -1.7, 4.7), (30, 3, 0), gap_mm=30.0),
    lambda: discs((20, 0, 0), (24, 5, 0), (18, 5, 5), (26, 0, 5), (20, 0, 0), gap_mm=25.0),
], ids=["two", "three", "five"])
def test_a_straight_loft_through_circles_out_of_line_has_no_dents(shape: Any) -> None:
    body = shape()
    # The kernel alone leaves dents of 0.5 to 0.9 mm, and knows it.
    facets._lay(body, FINEST)
    assert stray_mm(body) > 0.1
    for resolution in (FINEST, STANDARD, COARSE):
        closes(body, resolution)
        assert farthest_mm(body) <= resolution.max_error_mm
    # So a coarser file is still a smaller one.
    assert closes(body, COARSE) < closes(body, STANDARD) < closes(body, FINEST)


def test_beside_a_rough_fillet_only_the_edges_own_gap_is_left() -> None:
    # The loft of ACW-198. Its fillet ends in two corner pieces that miss the
    # faces beside them by 0.04 mm, which a closed mesh has to bridge.
    shape = built([*through([square(16), [circle("c", [0, 0], 28)]], 10.0),
                   fillet("r", [edge("up", ["l.end", "l.side[e_left]"], "all")], 0.3)]).shape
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
