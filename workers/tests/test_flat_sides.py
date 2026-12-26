"""Flat sides of lofts (ACW-201): a loft makes its sides as spline surfaces,
and one that comes out flat counts as flat all the same. It takes a sketch, a
hole, a text and a place in the assembly, and keeps its name and its surface."""

from __future__ import annotations

import math
from collections import Counter
from typing import Any

import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.Geom import Geom_BSplineSurface
from OCP.gp import gp_Pnt
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopoDS import TopoDS, TopoDS_Face
from test_blends import shell
from test_hollow import CORNERS, lofted, rounded, sharp
from test_holes_patterns import hole, polar
from test_orient import LIMITS, box_of, lying, way, ways
from test_placing import assert_place
from test_profiles import circle, loft
from test_query import measured
from test_rebuild import extrude, part, rect, sketch, stops
from test_text import WORD, WORD_MM2, text

from acw_geometry import stitch
from acw_geometry.checks import check
from acw_geometry.facets import triangles
from acw_geometry.flat import plane_of
from acw_geometry.naming import faces_of
from acw_geometry.placing import frames
from acw_geometry.rebuild import Body, rebuild_part, replay
from acw_geometry.sketch import outward_normal

Features = list[dict[str, Any]]

# The side pod of the ticket: as deep at every height, so its front and back
# are flat, and 20, 36, 42 and 32 mm wide.
HEIGHTS = (0.0, 40.0, 75.0, 110.0)
WIDTHS = (20.0, 36.0, 42.0, 32.0)
POD = lofted([(z, rounded(w, 50, 6)) for z, w in zip(HEIGHTS, WIDTHS, strict=True)])
SQUARE_POD = lofted([(z, sharp(w, 50)) for z, w in zip(HEIGHTS, WIDTHS, strict=True)])


def built(features: Features) -> Body:
    return replay(part(*features))[0].bodies["main"]


def volume(features: Features) -> float:
    """The volume to a billionth: the kernel's quick way is off by a few
    millionths beside a border that is a spline, which is as much as a hole."""
    found = GProp_GProps()
    BRepGProp.VolumeProperties_s(built(features).shape, found, 1e-9, False, False)
    return float(found.Mass())


def flat(body: Body, prefix: str = "body.side[") -> set[str]:
    """The sides, by the names in their brackets, whose faces are all flat."""
    return {name[len(prefix):-1] for name, faces in body.names.faces.items()
            if name.startswith(prefix) and all(plane_of(face) is not None for face in faces)}


def is_closed(body: Body) -> bool:
    """Whether every border of the mesh has a triangle on its other side."""
    count = Counter(side for a, b, c in triangles(body.shape)[1]
                    for side in ((a, b), (b, c), (c, a)))
    return all(count[b, a] == n for (a, b), n in count.items())


# ---- What counts as flat ---------------------------------------------------


def patch(lift_mm: float, *, turned: bool = False) -> TopoDS_Face:
    """A spline surface of 10 x 10 mm at a height of 3 mm, with one of its
    3 x 3 control points `lift_mm` higher."""
    net = [[gp_Pnt(5.0 * i, 5.0 * j, 3.0 + (lift_mm if i == j == 1 else 0.0))
            for j in range(3)] for i in range(3)]
    ends, times = stitch.doubles([0.0, 1.0]), stitch.ints([3, 3])
    surface = Geom_BSplineSurface(stitch.net(net), ends, ends, times, times, 2, 2)
    face = BRepBuilderAPI_MakeFace(surface, 1e-7).Face()
    return TopoDS.Face(face.Oriented(TopAbs_REVERSED)) if turned else face


@pytest.mark.parametrize("lift_mm, is_flat", [
    (0.0, True), (5e-8, True), (-5e-8, True), (1e-6, False), (-1e-6, False), (1e-3, False)])
def test_a_surface_is_flat_within_a_ten_millionth(lift_mm: float, is_flat: bool) -> None:
    assert (plane_of(patch(lift_mm)) is not None) is is_flat


@pytest.mark.parametrize("turned, up", [(False, 1.0), (True, -1.0)])
def test_the_plane_faces_the_way_the_surface_does(turned: bool, up: float) -> None:
    face = patch(0.0, turned=turned)
    plane = plane_of(face)
    assert plane is not None
    assert plane.Location().Z() == pytest.approx(3.0)
    assert outward_normal(face, plane) == pytest.approx((0.0, 0.0, up))


def test_a_round_face_is_not_flat() -> None:
    cylinder = BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()
    assert sorted(plane_of(face) is not None for face in faces_of(cylinder)) == [False, True, True]


@pytest.mark.parametrize("features, names, expected", [
    (POD, CORNERS, {"south", "north"}),
    (SQUARE_POD, ("south", "east", "north", "west"), {"south", "north"}),
])
def test_a_flat_side_of_a_smooth_loft_counts_as_flat_under_its_name(
        features: Features, names: tuple[str, ...], expected: set[str]) -> None:
    body = built(features)
    assert flat(body) == expected
    assert set(body.names.faces) == {"body.start", "body.end",
                                     *(f"body.side[{name}]" for name in names)}


@pytest.mark.parametrize("ruled", [True, False])
def test_the_sides_of_a_loft_that_gets_narrower_are_flat(ruled: bool) -> None:
    # The kernel makes a plane only of a side whose two edges are equally long.
    tapered = lofted([(0.0, rounded(60, 44, 10)), (90.0, rounded(18, 12, 4))], ruled=ruled)
    assert flat(built(tapered)) == {"south", "east", "north", "west"}


def test_a_shell_has_flat_walls_behind_flat_sides() -> None:
    body = built([*POD, shell("hollow", ["body.start", "body.end"], 1.6)])
    assert flat(body, "hollow.inner[body.side[") == {"south]", "north]"}
    places = frames(body.names)
    assert_place(places["hollow.inner[body.side[south]]"], "plane", [0, -23.4, 0], [0, 1, 0])


def test_a_side_that_bends_in_its_plane_is_flat_too() -> None:
    # From a profile in XY round to one in YZ, between y = 0 and y = 20.
    body = built([
        sketch("s0", rect("e", 0, 0, 10, 20)),
        sketch("s1", rect("e", 0, 30, 20, 40), plane="YZ", offset_mm=30.0),
        sketch("s2", rect("e", 0, 30, 20, 42), plane="YZ", offset_mm=60.0),
        loft("body", ["s0", "s1", "s2"]),
    ])
    sides = [place for name, place in frames(body.names).items() if ".side[" in name]
    assert sorted(place["point"][1] for place in sides) == pytest.approx([0, 20])


def test_a_side_that_is_nearly_flat_is_refused_and_told_why() -> None:
    # A thousandth of a millimetre deeper at one height.
    nearly = lofted([(z, sharp(w, d)) for z, w, d in
                     zip(HEIGHTS, WIDTHS, (50, 50.002, 50, 50), strict=True)])
    assert flat(built(nearly)) == set()
    err = stops(part(*nearly, hole("h", [("a", 0.0, 50.0)], 4.0, 5.0, on="body.side[south]")))
    assert (err.code, err.feature) == ("INVALID_INPUT", "h")
    assert "this face is not flat" in err.detail


# ---- What stands on them ---------------------------------------------------


@pytest.mark.parametrize("pod", [POD, SQUARE_POD])
def test_a_hole_a_pocket_and_a_boss_on_a_flat_side(pod: Features) -> None:
    whole = volume(pod)
    on = "body.side[south]"
    disc = sketch("spot", [circle("c", [3.0, 60.0], 8.0)], face=on)
    area = math.pi * 4.0**2
    for added, change in [
        ([hole("h", [("a", 3.0, 60.0)], 8.0, 5.0, on=on)], -5 * area),
        ([disc, extrude("pocket", "spot", 5.0, "cut", "reverse")], -5 * area),
        ([disc, extrude("boss", "spot", 5.0, "add")], 5 * area),
    ]:
        assert volume([*pod, *added]) - whole == pytest.approx(change, abs=1e-3)
        assert is_closed(built([*pod, *added]))


@pytest.mark.parametrize("added, change", [
    (hole("mark", [("a", 0.0, 60.0)], 6.0, 5.0, on="body.side[south]"), -5 * math.pi * 3.0**2),
    (text(WORD, at=(0.0, 60.0), face="body.side[south]", fid="mark"), -0.6 * WORD_MM2),
])
def test_a_copy_lands_on_the_flat_side_across(added: dict[str, Any], change: float) -> None:
    # Half a turn about Z takes the south side to the north side.
    both = [*POD, added, polar("across", ["mark"], 2, 180.0)]
    assert volume(both) - volume(POD) == pytest.approx(2 * change, abs=1e-2)


def test_a_flat_side_that_folds_back_takes_a_hole_too() -> None:
    # 2.2 mm after the first profile the second is half as wide, and the
    # smooth sides dip 0.005 mm below the loft's start on their way. That is
    # let through (`crossing.py`), and the flat sides fold back over
    # themselves there.
    steep = [*(sketch(f"s{i}", rect("e", 0, 0, w, 30), offset_mm=z)
               for i, (w, z) in enumerate([(40, 0.0), (20, 2.2), (20, 17.0)])),
             loft("body", ["s0", "s1", "s2"])]
    drilled = [*steep, hole("h", [("a", 10.0, 8.0)], 4.0, 5.0, on="body.side[e_front]")]
    assert volume(drilled) - volume(steep) == pytest.approx(-5 * math.pi * 2.0**2, abs=1e-3)
    assert is_closed(built(drilled))


@pytest.mark.parametrize("at, says", [
    # On the line where two faces of the side meet, at the middle profile.
    ((0.0, 50.0), None),
    # The end of that line and a point on the outline are no place for a hole.
    ((9.0, 50.0), "lies off the face"),
    ((0.0, 90.0), "lies off the face"),
])
def test_a_hole_where_the_pieces_of_a_flat_side_meet(at: tuple[float, float],
                                                     says: str | None) -> None:
    # A straight loft through three profiles has two faces on each side, and
    # here both lie in one plane.
    stepped = lofted([(0.0, sharp(60, 50)), (50.0, sharp(18, 50)), (90.0, sharp(30, 50))],
                     ruled=True)
    drilled = [*stepped, hole("h", [("a", *at)], 4.0, 5.0, on="body.side[south]", expect="all")]
    if says is None:
        change = volume(drilled) - volume(stepped)
        assert change == pytest.approx(-5 * math.pi * 2.0**2, abs=1e-3)
    else:
        assert says in stops(part(*drilled)).detail


# ---- What asks for a flat face ---------------------------------------------


def test_a_flat_side_is_a_place_in_the_assembly() -> None:
    places = frames(built(POD).names)
    assert_place(places["body.side[south]"], "plane", [0, -25, 0], [0, -1, 0])
    assert_place(places["body.side[north]"], "plane", [0, 25, 0], [0, 1, 0])
    assert "body.side[east]" not in places


def test_a_part_can_lie_on_its_flat_side() -> None:
    assert box_of(POD, face="body.side[south]")["up"] == pytest.approx([0, 1, 0])
    lies = way(ways(POD), "+Y")
    assert lies["face"] == "body.side[south]"
    # The whole side touches the plate, not a line of it.
    found = GProp_GProps()
    BRepGProp.SurfaceProperties_s(built(POD).names.faces["body.side[south]"][0], found)
    assert lies["contact_mm2"] == pytest.approx(found.Mass(), rel=1e-3)
    # So nothing of it hangs over there.
    down = {**lying(POD, face="body.side[south]"), "checks": LIMITS}
    assert "body.side[south]" not in check(down)["overhang"]["faces"]


def test_a_flat_side_has_an_angle() -> None:
    south, end = {"face": "body.side[south]"}, {"face": "body.end"}
    assert measured("angle", south, end, features=POD)["angle_deg"] == pytest.approx(90)


def test_a_reference_to_a_flat_side_says_how_it_faces() -> None:
    # The core warns when an edit bends or turns a face something stands on.
    drilled = [*POD, hole("h", [("a", 0.0, 60.0)], 4.0, 5.0, on="body.side[south]")]
    [reference] = rebuild_part(part(*drilled))["references"]
    assert (reference["reference"], reference["kind"]) == ("body.side[south]", "plane")
    assert reference["facing"] == pytest.approx([0, -1, 0])


# ---- What stays as it was --------------------------------------------------


@pytest.mark.parametrize("drilled", [False, True])
@pytest.mark.parametrize("kind, size", [("chamfer", 4.25), ("chamfer", 4.75), ("fillet", 4.75)])
def test_the_rim_of_a_loft_that_gets_narrower_takes_a_large_blend(
        kind: str, size: float, drilled: bool) -> None:
    # With a plane in place of the flat side's surface, the kernel makes an
    # invalid shape of these, on a corner of 5 mm.
    features = lofted([(0.0, rounded(40, 50, 5)), (45.0, rounded(30, 50, 5))], ruled=True)
    if drilled:
        features.append(hole("h", [("a", 0.0, 20.0)], 4.0, 5.0, on="body.side[south]"))
    field = "distance_mm" if kind == "chamfer" else "radius_mm"
    rim = {"id": "e", "edge": ["body.end", "body.side[south]"], "expect": "all"}
    body = built([*features, {"id": "rim", "type": kind, "body": "main", "edges": [rim],
                              field: size}])
    assert len(body.names.faces["rim.face"]) == 8
    assert is_closed(body)
