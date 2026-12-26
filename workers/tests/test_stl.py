"""STL files (F-700, F-704): what is read, and the faces found in the
triangles, against solids whose faces are known."""

from __future__ import annotations

import math
import struct
from collections import Counter

import numpy as np
import pytest
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCylinder,
    BRepPrimAPI_MakeSphere,
    BRepPrimAPI_MakeTorus,
)
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from OCP.TopoDS import TopoDS, TopoDS_Shape

from acw_geometry import stl
from acw_geometry.facets import triangles
from acw_geometry.naming import edges_of


def corners(shape: TopoDS_Shape) -> stl.Floats:
    """The triangles an export of `shape` has, as three points each."""
    BRepMesh_IncrementalMesh(shape, 0.01, False, 0.2, False)
    points, faces = triangles(shape)
    return np.array(points)[np.array(faces)]


def binary(found: stl.Floats, header: bytes = b"") -> bytes:
    """`found` as a binary STL file."""
    records = np.zeros(len(found), dtype=stl.RECORD)
    records["corners"] = found
    return header.ljust(80, b" ") + struct.pack("<I", len(found)) + records.tobytes()


def text(found: stl.Floats, digits: int = 6) -> bytes:
    """`found` as a text STL file."""
    lines = ["solid part"]
    for triangle in found:
        lines += ["facet normal 0 0 0", "outer loop",
                  *(f"vertex {x:.{digits}e} {y:.{digits}e} {z:.{digits}e}" for x, y, z in triangle),
                  "endloop", "endfacet"]
    return "\n".join([*lines, "endsolid part"]).encode()


def plate_with_hole() -> TopoDS_Shape:
    """A plate of 40 x 30 x 6 mm with a hole of 9 mm in its middle."""
    box = BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 0), gp_Pnt(20, 15, 6)).Shape()
    hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, 0, -1), gp_Dir(0, 0, 1)), 4.5, 8).Shape()
    return BRepAlgoAPI_Cut(box, hole).Shape()


def kinds(found: stl.Meshed) -> Counter[str]:
    return Counter("free" if fit is None else fit.kind for fit in found.fits)


# ---- Reading -----------------------------------------------------------------


@pytest.mark.parametrize("write", [
    binary, text, lambda c: binary(c, b"solid exported by a tool that starts it like text"),
    lambda c: binary(c) + b"\0\0",
])
def test_binary_and_text_files_give_the_same_triangles(write: object) -> None:
    wanted = corners(plate_with_hole())
    found = stl.read(write(wanted))  # type: ignore[operator]
    assert found.shape == wanted.shape
    assert np.abs(found - wanted).max() < 1e-5


@pytest.mark.parametrize(("data", "says"), [
    (b"", "neither a binary nor a text"),
    (b"PK\x03\x04" + bytes(200), "neither a binary nor a text"),
    (b"solid nothing\nendsolid", "no whole triangles"),
    (b"solid a\nvertex 0 0 0\nvertex 1 0 0\nendsolid", "no whole triangles"),
    (b"solid a\nvertex 0 0\nendsolid", "cannot be read"),
    (b"solid a\nvertex 0 0 x\nendsolid", "cannot be read"),
    (b"solid a\nvertex 0 0 nan\nvertex 1 0 0\nvertex 0 1 0\nendsolid", "has no place"),
])
def test_what_is_no_stl_file_is_refused(data: bytes, says: str) -> None:
    with pytest.raises(stl.StlError, match=says):
        stl.read(data)


def test_a_cut_off_file_is_refused() -> None:
    whole = binary(corners(plate_with_hole()))
    with pytest.raises(stl.StlError, match="neither"):
        stl.read(whole[:len(whole) // 2])


def test_too_many_triangles_are_refused_before_they_are_read() -> None:
    data = bytes(80) + struct.pack("<I", stl.MAX_TRIANGLES + 1)
    data += bytes(50 * (stl.MAX_TRIANGLES + 1))
    with pytest.raises(stl.StlError, match="500,001 triangles, and the most is 500,000"):
        stl.read(data)


def test_triangles_without_a_size_are_refused() -> None:
    with pytest.raises(stl.StlError, match="no size"):
        stl.meshed(np.zeros((4, 3, 3)), 1.0)
    line = np.array([[[0, 0, 0], [1, 0, 0], [2, 0, 0]]], dtype=np.float64)
    with pytest.raises(stl.StlError, match="no area"):
        stl.meshed(line, 1.0)


# ---- Faces -------------------------------------------------------------------


def test_a_plate_with_a_hole_has_six_flat_faces_and_a_round_one() -> None:
    found = stl.meshed(stl.read(binary(corners(plate_with_hole()))), 1.0)
    assert kinds(found) == {"plane": 6, "cylinder": 1}
    [hole] = [fit for fit in found.fits if fit is not None and fit.kind == "cylinder"]
    assert hole.radius == pytest.approx(4.5, abs=1e-5)
    assert hole.hollow
    assert hole.way.tolist() == [0.0, 0.0, 1.0]
    assert hole.point[:2] == pytest.approx([0.0, 0.0], abs=1e-5)
    ways = sorted(tuple(fit.way) for fit in found.fits if fit is not None and fit.kind == "plane")
    assert ways == sorted([(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)])


def test_the_scale_counts_for_every_size() -> None:
    found = stl.meshed(stl.read(binary(corners(plate_with_hole()))), 1 / 7)
    [hole] = [fit for fit in found.fits if fit is not None and fit.kind == "cylinder"]
    assert hole.radius == pytest.approx(4.5 / 7, abs=1e-6)
    assert np.ptp(found.points, axis=0) == pytest.approx([40 / 7, 30 / 7, 6 / 7], abs=1e-6)


def test_a_pin_is_round_and_not_hollow() -> None:
    pin = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(3, 4, 5), gp_Dir(1, 1, 0)), 2.0, 12.0).Shape()
    found = stl.meshed(stl.read(binary(corners(pin))), 1.0)
    assert kinds(found) == {"plane": 2, "cylinder": 1}
    [side] = [fit for fit in found.fits if fit is not None and fit.kind == "cylinder"]
    assert not side.hollow
    assert side.radius == pytest.approx(2.0, abs=1e-5)
    assert side.way == pytest.approx([math.sqrt(0.5), math.sqrt(0.5), 0.0], abs=1e-6)
    ends = [fit.way for fit in found.fits if fit is not None and fit.kind == "plane"]
    # The noise of the file does not keep the ends from being square to it.
    assert all(abs(abs(end @ side.way) - 1.0) < 1e-12 for end in ends)


def test_a_rounded_edge_is_apart_from_the_flat_faces_beside_it() -> None:
    box = BRepPrimAPI_MakeBox(gp_Pnt(0, 0, 0), gp_Pnt(30, 20, 10)).Shape()
    maker = BRepFilletAPI_MakeFillet(box)
    maker.Add(3.0, TopoDS.Edge(edges_of(box)[0]))
    found = stl.meshed(stl.read(binary(corners(maker.Shape()))), 1.0)
    assert kinds(found) == {"plane": 6, "cylinder": 1}
    [round_] = [fit for fit in found.fits if fit is not None and fit.kind == "cylinder"]
    assert round_.radius == pytest.approx(3.0, abs=1e-3)


def test_a_ball_and_a_ring_are_free_faces() -> None:
    ball = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, 0), 8.0).Shape()
    ring = BRepPrimAPI_MakeTorus(12.0, 3.0).Shape()
    for shape in (ball, ring):
        found = stl.meshed(stl.read(binary(corners(shape))), 1.0)
        assert kinds(found) == {"free": 1}


def test_the_rounded_end_of_a_pin_leaves_its_flat_end_and_its_side() -> None:
    pin = BRepPrimAPI_MakeCylinder(5.0, 12.0).Shape()
    maker = BRepFilletAPI_MakeFillet(pin)
    for edge in edges_of(pin):
        maker.Add(1.0, TopoDS.Edge(edge)) if _at_top(edge) else None
    found = stl.meshed(stl.read(binary(corners(maker.Shape()))), 1.0)
    assert kinds(found) == {"plane": 2, "cylinder": 1, "free": 1}


def _at_top(edge: TopoDS_Shape) -> bool:
    from OCP.BRepAdaptor import BRepAdaptor_Curve  # noqa: PLC0415

    curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
    return all(abs(curve.Value(t).Z() - 12.0) < 1e-9
               for t in (curve.FirstParameter(), curve.LastParameter()))


def test_a_short_arc_that_does_not_settle_its_radius_is_a_free_face() -> None:
    """Corners a little off a circle allow many radii when they lie close
    together, so none is told."""
    angles = np.radians([0.0, 6.0, 12.0, 18.0])
    radii = 10.0 + np.array([0.0, 0.0015, -0.0015, 0.0015])
    rim = np.column_stack([radii * np.cos(angles), radii * np.sin(angles)])
    strips = []
    for (ax, ay), (bx, by) in zip(rim[:-1], rim[1:], strict=True):
        a, b, c, d = (ax, ay, 0.0), (bx, by, 0.0), (bx, by, 5.0), (ax, ay, 5.0)
        strips += [(a, b, c), (a, c, d)]
    assert kinds(stl.meshed(np.array(strips), 1.0)) == {"free": 1}


def test_coarsely_rounded_numbers_still_give_the_round_faces() -> None:
    found = stl.meshed(stl.read(text(corners(plate_with_hole()), digits=4)), 1.0)
    [hole] = [fit for fit in found.fits if fit is not None and fit.kind == "cylinder"]
    assert hole.radius == pytest.approx(4.5, abs=1e-3)


def test_the_same_file_gives_the_same_faces() -> None:
    data = binary(corners(BRepAlgoAPI_Fuse(
        plate_with_hole(), BRepPrimAPI_MakeSphere(gp_Pnt(12, 0, 6), 4.0).Shape()).Shape()))
    one, other = (stl.meshed(stl.read(data), 1.0) for _ in range(2))
    assert np.array_equal(one.triangles, other.triangles)
    assert np.array_equal(one.starts, other.starts)
    assert [border.faces for border in one.borders] == [border.faces for border in other.borders]


# ---- Borders -----------------------------------------------------------------


def test_the_borders_run_between_the_faces_from_end_to_end() -> None:
    found = stl.meshed(stl.read(binary(corners(plate_with_hole()))), 1.0)
    # Twelve edges of the plate and the two rims of the hole.
    assert len(found.borders) == 14
    closed = [border for border in found.borders if border.line[0] == border.line[-1]]
    assert len(closed) == 2
    assert not any(border.smooth for border in found.borders)
    for border in found.borders:
        assert border.faces[0] < border.faces[1]


def test_an_open_surface_has_a_rim_on_one_face() -> None:
    square = np.array([[[0, 0, 0], [10, 0, 0], [10, 10, 0]], [[0, 0, 0], [10, 10, 0], [0, 10, 0]]],
                      dtype=np.float64)
    found = stl.meshed(square, 1.0)
    [rim] = found.borders
    assert rim.faces == (0, 0)
    assert len(rim.line) == 5
