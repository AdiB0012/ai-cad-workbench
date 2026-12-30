"""The box around a body with smooth sides (F-101): it reaches as far as the
body does, no further where something was cut away, and not less far where the
side bulges between two places the kernel looks at."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
from OCP.BRepLib import BRepLib
from OCP.BRepTools import BRepTools
from OCP.Geom import Geom_BSplineSurface
from OCP.Geom2d import Geom2d_Line
from OCP.gp import gp_Dir2d, gp_Pnt, gp_Pnt2d
from OCP.TopoDS import TopoDS_Shape
from test_curves import bow
from test_cut_piece import cut, piece
from test_profiles import Z_AXIS, line, loft, revolve
from test_rebuild import main, part, rect, sketch

from acw_geometry.bounds import box_of
from acw_geometry.rebuild import rebuild_part
from acw_geometry.stitch import doubles, ints, net


def corners(params: dict[str, Any]) -> list[float]:
    box = main(rebuild_part(params))["bbox_mm"]
    return [*box["min"], *box["max"]]


def near(*expected: float) -> Any:
    return pytest.approx(list(expected), abs=1e-6)


def barrel() -> dict[str, Any]:
    """Round, 16 mm wide at both ends and 30 mm in the middle, 30 mm tall."""
    rings = [{**sketch(f"s{i}", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": d}}]),
              "on": {"plane": "XY", "offset_mm": 15.0 * i}} for i, d in enumerate([16.0, 30.0, 16.0])]
    return part(*rings, loft("body", ["s0", "s1", "s2"]))


def test_a_bulge_is_as_wide_as_it_is_on_every_side() -> None:
    # The kernel's own box leaves 0.03 mm of it out on one side.
    assert corners(barrel()) == near(-15, -15, 0, 15, 15, 30)


def test_a_smooth_body_ends_where_it_was_cut() -> None:
    # The kernel's own box ends at 7.5: there the side had been.
    assert corners(piece(barrel(), cut(4.0, "before"))) == near(-15, -15, 0, 4, 15, 30)
    # What is left of the widest ring reaches as far as the cut lets it.
    y = math.sqrt(15.0**2 - 4.0**2)
    assert corners(piece(barrel(), cut(4.0, "after"))) == near(4, -y, 0, 15, y, 30)


def test_a_long_crest_is_found_and_stays_quick() -> None:
    # The sides are as high all along, so there is no single highest place.
    sizes = [(10.0, 8.0), (14.0, 12.0), (9.0, 7.0), (13.0, 5.0)]
    rings = [{**sketch(f"s{i}", rect("r", -x, -y, x, y)), "on": {"plane": "XY", "offset_mm": 12.0 * i}}
             for i, (x, y) in enumerate(sizes)]
    whole = corners(part(*rings, loft("body", ["s0", "s1", "s2", "s3"])))
    assert whole[0] == pytest.approx(-whole[3], abs=1e-6)
    assert whole[1] == pytest.approx(-whole[4], abs=1e-6)
    assert whole[3] > 14.0
    assert whole[4] > 12.0


def test_a_turned_curve_reaches_as_far_out_as_the_curve() -> None:
    # A quarter of the way along a cubic toward x = 18 on both sides it is
    # furthest out in the middle, at 8 + 3/4 of the 10 mm.
    outline = [line("foot", [0.0, 0.0], [8.0, 0.0]),
               bow("side", [8.0, 0.0], [18.0, 10.0], [18.0, 20.0], [8.0, 30.0]),
               line("top", [8.0, 30.0], [0.0, 30.0]), line("axis", [0.0, 30.0], [0.0, 0.0])]
    vase = part({**sketch("s", outline), "on": {"plane": "XZ", "offset_mm": 0.0}},
                revolve("body", "s", Z_AXIS))
    assert corners(vase) == near(-15.5, -15.5, 0, 15.5, 15.5, 30)
    assert corners(piece(vase, cut(3.0, "before"))) == near(-15.5, -15.5, 0, 3, 15.5, 30)


def spline(heights: list[list[float]], degrees: tuple[int, int], knots: tuple[list[int], list[int]],
           ) -> Geom_BSplineSurface:
    """A surface over a square net of control points, 10 mm apart."""
    poles = net([[gp_Pnt(10.0 * i, 10.0 * j, z) for j, z in enumerate(row)] for i, row in enumerate(heights)])
    at = [doubles([float(i) for i in range(len(times))]) for times in knots]
    return Geom_BSplineSurface(poles, *at, *(ints(times) for times in knots), *degrees)


def surface(*of: Any) -> TopoDS_Shape:
    """A sheet as large as such a surface."""
    return BRepBuilderAPI_MakeFace(spline(*of), 1e-7).Shape()


@pytest.mark.parametrize(("sheet", "top"), [
    # A tent with one pole: two creases cross at the top.
    (surface([[0, 0, 0], [0, 9, 0], [0, 0, 0]], (1, 1), ([2, 1, 2], [2, 1, 2])), 9.0),
    # A ridge that is a parabola: the middle of three control points.
    (surface([[0, 0, 0], [0, 9, 0], [0, 0, 0]], (1, 2), ([2, 1, 2], [3, 3])), 4.5),
    # A crest along the line where two pieces meet, level but for the last bit.
    (surface([[0, 0, 0], [0, 9, 0], [0, 9 + 1e-15, 0], [0, 0, 0]], (2, 2), ([3, 1, 3], [3, 3])), 4.5),
    # A smooth hill: a quarter of the middle control point.
    (surface([[0, 0, 0], [0, 9, 0], [0, 0, 0]], (2, 2), ([3, 3], [3, 3])), 2.25),
])
def test_the_top_of_a_sheet_is_found_on_a_crease_too(sheet: TopoDS_Shape, top: float) -> None:
    box = box_of([sheet])
    assert box.CornerMax().Z() == pytest.approx(top, abs=1e-6)
    assert box.CornerMin().Z() == pytest.approx(0.0, abs=1e-6)


def test_a_sheet_that_reaches_a_hair_past_its_surface_is_measured() -> None:
    # As some programs write it into a STEP file: the rim starts at u = -0.0005,
    # and the surface at 0.
    hill = spline([[0, 0, 0], [0, 9, 0], [0, 0, 0]], (2, 2), ([3, 3], [3, 3]))
    rim = [gp_Pnt2d(u, v) for u, v in [(-0.0005, 0.0), (1.0, 0.0), (1.0, 1.0), (-0.0005, 1.0)]]
    wire = BRepBuilderAPI_MakeWire()
    for start, end in zip(rim, rim[1:] + rim[:1], strict=True):
        side = Geom2d_Line(start, gp_Dir2d(end.X() - start.X(), end.Y() - start.Y()))
        wire.Add(BRepBuilderAPI_MakeEdge(side, hill, 0.0, start.Distance(end)).Edge())
    sheet = BRepBuilderAPI_MakeFace(hill, wire.Wire()).Face()
    BRepLib.BuildCurves3d_s(sheet)
    assert BRepTools.UVBounds_s(sheet)[0] == pytest.approx(-0.0005, abs=1e-6)
    box = box_of([sheet])
    assert box.CornerMax().Z() == pytest.approx(2.25, abs=1e-6)
    assert box.CornerMin().X() == pytest.approx(-0.01, abs=1e-4)
    assert box.CornerMax().X() == pytest.approx(20.0, abs=1e-6)
