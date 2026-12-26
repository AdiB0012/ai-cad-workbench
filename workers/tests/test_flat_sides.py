"""Flat sides of lofts (ACW-201): a side that comes out flat is a plane, so it
takes a sketch, a hole and a place in the assembly. Its name stays."""

from __future__ import annotations

import math
from collections import Counter
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane
from OCP.GProp import GProp_GProps
from test_blends import shell
from test_hollow import CORNERS, lofted, rounded, sharp
from test_holes_patterns import hole
from test_placing import assert_place
from test_profiles import circle, loft
from test_rebuild import extrude, part, rect, sketch, stops

from acw_geometry.facets import triangles
from acw_geometry.naming import faces_of
from acw_geometry.placing import frames
from acw_geometry.rebuild import Body, replay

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
    """The sides, by the names in their brackets, whose faces are all planes."""
    return {name[len(prefix):-1] for name, faces in body.names.faces.items()
            if name.startswith(prefix)
            and all(BRepAdaptor_Surface(f).GetType() == GeomAbs_Plane for f in faces)}


def borders(body: Body) -> int:
    """How many borders of the export mesh have no triangle on the other side."""
    count = Counter(side for a, b, c in triangles(body.shape)[1]
                    for side in ((a, b), (b, c), (c, a)))
    return sum(count[b, a] != n for (a, b), n in count.items())


# ---- Which sides are planes ------------------------------------------------


@pytest.mark.parametrize("features, names, planes", [
    (POD, CORNERS, {"south", "north"}),
    (SQUARE_POD, ("south", "east", "north", "west"), {"south", "north"}),
])
def test_a_flat_side_of_a_smooth_loft_is_a_plane_under_its_name(
        features: Features, names: tuple[str, ...], planes: set[str]) -> None:
    body = built(features)
    assert flat(body) == planes
    assert set(body.names.faces) == {"body.start", "body.end",
                                     *(f"body.side[{name}]" for name in names)}
    assert borders(body) == 0


def test_a_straight_loft_that_tapers_has_flat_sides() -> None:
    # The kernel lays a plane only under a side whose edges are equally long.
    tapered = [(0.0, rounded(60, 44, 10)), (90.0, rounded(18, 12, 4))]
    for ruled in (True, False):
        assert flat(built(lofted(tapered, ruled=ruled))) == {"south", "east", "north", "west"}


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
    places = frames(body.names)
    fronts = [p for n, p in places.items() if ".side[" in n and p["kind"] == "plane"]
    assert sorted(p["point"][1] for p in fronts) == pytest.approx([0, 20])
    assert borders(body) == 0


def test_a_flat_side_that_folds_back_keeps_its_surface() -> None:
    # 2.2 mm after the first profile the second is half as wide, and the
    # smooth surface dips 0.005 mm below the loft's start on its way. That is
    # let through (`crossing.py`). The flat sides dip with it, and an outline
    # that runs over itself bounds no face on a plane.
    def dips(height: float) -> Body:
        return built([
            *(sketch(f"s{i}", rect("e", 0, 0, w, 30), offset_mm=z)
              for i, (w, z) in enumerate([(40, 0.0), (20, height), (20, 17.0)])),
            loft("body", ["s0", "s1", "s2"]),
        ])

    folded, clear = dips(2.2), dips(2.6)
    assert flat(folded) == set()
    assert flat(clear) == {"e_front", "e_back", "e_left"}
    assert borders(folded) == borders(clear) == 0


def test_a_side_that_is_nearly_flat_stays_curved_and_says_so() -> None:
    # A micrometre out of the plane is no plane: a hole there would not stand
    # square to the side everywhere.
    nearly = lofted([(z, sharp(w, d)) for z, w, d in
                     zip(HEIGHTS, WIDTHS, (50, 50.002, 50, 50), strict=True)])
    assert flat(built(nearly)) == set()
    err = stops(part(*nearly, hole("h", [("a", 0.0, 50.0)], 4.0, 5.0, on="body.side[south]")))
    assert (err.code, err.feature) == ("INVALID_INPUT", "h")
    assert "this face is not flat" in err.detail


@pytest.mark.parametrize("features", [SQUARE_POD, lofted(
    [(0.0, sharp(60, 44)), (50.0, sharp(18, 12)), (90.0, sharp(16, 12))], ruled=True)])
def test_nothing_is_left_of_a_surface_that_went(features: Features, tmp_path: Path) -> None:
    # An edge that keeps its curve on one would carry it into every file and
    # every kept solid.
    body = built(features)
    file = tmp_path / "solid.brep"
    assert BRepTools.Write_s(body.shape, str(file))
    held = file.read_text().split("\nSurfaces ")[1].split()[0]
    assert int(held) == len(faces_of(body.shape))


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


def test_a_flat_side_is_a_place_in_the_assembly() -> None:
    places = frames(built(POD).names)
    assert_place(places["body.side[south]"], "plane", [0, -25, 0], [0, -1, 0])
    assert_place(places["body.side[north]"], "plane", [0, 25, 0], [0, 1, 0])
    assert "body.side[east]" not in places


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
