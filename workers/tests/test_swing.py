"""How far a smooth loft swings out between its profiles (F-101, ACW-188)."""

from __future__ import annotations

import math
from typing import Any

import numpy as np
import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeWire
from OCP.gp import gp_Ax2, gp_Circ, gp_Dir, gp_Pln, gp_Pnt
from test_loft import SLOT, through, tube
from test_profiles import circle, line, loft
from test_rebuild import part, rect, sketch

from acw_geometry.kept import KEPT
from acw_geometry.loft import smooth_loft
from acw_geometry.rebuild import rebuild_part
from acw_geometry.swing import Swing, calm_slopes

# The core warns past this share of the thickness (`acw-tools`,
# `geometry::swing::LIMIT`).
LIMIT = 0.05


def swing(features: list[dict[str, Any]]) -> dict[str, Any] | None:
    made = next(f for f in rebuild_part(part(*features))["features"] if f["id"] == "l")
    return made.get("swing")


def share(found: dict[str, Any] | None) -> float:
    assert found is not None
    return float(found["mm"] / found["thickness_mm"])


def stack(sections: list[tuple[float, float, float]]) -> list[dict[str, Any]]:
    """Round profiles, each with its diameter, its height and how far it
    stands to the side, and the loft `l` through them."""
    ids = [f"s{i}" for i in range(len(sections))]
    return [*(sketch(sid, [circle("c", [x, 0.0], d)], offset_mm=z)
              for sid, (d, z, x) in zip(ids, sections, strict=True)), loft("l", ids)]


def bottle(sizes: list[tuple[float, float]]) -> list[dict[str, Any]]:
    return stack([(d, z, 0.0) for d, z in sizes])


# ---- The calm surface -------------------------------------------------------


def slopes(at: list[float], values: list[float]) -> list[float]:
    """The slope at each profile of round profiles that stand to the side by
    `values`, as every point of them has it."""
    ring = [[10 * math.cos(a), 10 * math.sin(a), 0.0] for a in np.linspace(0, 6, 12)]
    points = np.array([ring] * len(at)) + [[[v, 0.0, z]] for v, z in zip(values, at, strict=True)]
    found = calm_slopes(np.array(at), points)
    assert np.ptp(found, axis=1) == pytest.approx(0, abs=1e-9)
    assert found[:, 0, 1:] == pytest.approx(np.array([[0.0, 1.0]] * len(at)))
    values_there: list[float] = found[:, 0, 0].tolist()
    return values_there


def test_the_calm_surface_keeps_a_line_and_an_even_arch() -> None:
    assert slopes([0, 1, 3, 4], [5, 7, 11, 13]) == pytest.approx([2, 2, 2, 2])
    assert slopes([0, 1, 2], [0, 5, 0]) == pytest.approx([10, 0, -10])


def test_the_calm_surface_is_level_where_a_run_is_level_or_turns_back() -> None:
    assert slopes([0, 1, 2, 3], [0, 0, 5, 5]) == pytest.approx([0, 0, 0, 0])
    assert slopes([0, 1, 2, 3], [0, 4, 1, 3])[1:3] == pytest.approx([0, 0])


def test_the_calm_surface_takes_the_parabola_but_never_too_steep_for_the_flatter_side() -> None:
    # z = x², at even and at uneven places.
    assert slopes([0, 1, 2, 3], [0, 1, 4, 9]) == pytest.approx([0, 2, 4, 6])
    assert slopes([0, 1, 4], [0, 1, 16]) == pytest.approx([0, 2, 8])
    # Three times the flatter side at most.
    assert slopes([0, 1, 2], [0, 1, 10])[1] == pytest.approx(3)


def test_a_run_that_turns_straight_back_is_level_whichever_way_it_goes() -> None:
    # The cosine between the two ways is -1, and rounds to a digit past it for
    # many of these.
    ways = np.array([[math.cos(a), math.sin(a), 0.0] for a in np.linspace(0, 6, 200)])
    points = np.array([20 * ways, 14 * ways, 20 * ways]) + [[[0.0, 0.0, z]] for z in (0, 30, 60)]
    with np.errstate(all="raise"):
        found = calm_slopes(np.array([0.0, 30.0, 60.0]), points)
    assert found[1] == pytest.approx(np.tile([0.0, 0.0, 1.0], (200, 1)))


def test_profiles_in_one_spot_have_no_slope() -> None:
    assert calm_slopes(np.arange(4.0), np.ones((4, 5, 3))).tolist() == np.zeros((4, 5, 3)).tolist()


# ---- Lofts that swing out ---------------------------------------------------


@pytest.mark.parametrize(("features", "between", "mm"), [
    # One profile out of line: the loft waves in the straight run beside it.
    (through(tube([0.0, 20.0, 0.0, 0.0, 0.0, 0.0, 0.0])), ["s2", "s3"], 1.83),
    (through(tube([0.0, 0.0, 0.0, 0.0, 0.0, 20.0, 0.0])), ["s3", "s4"], 1.83),
    # A sudden step to the side: a wave before it and one after it.
    (through(tube([0.0, 0.0, 0.0, 20.0, 20.0, 20.0])), ["s1", "s2"], 1.65),
    # A straight run, then a turn.
    (through(tube([0.0, 0.0, 20.0])), ["s0", "s1"], 1.89),
    (through(tube([20.0, 0.0, 0.0])), ["s1", "s2"], 1.89),
    (through(tube([0.0, 0.0, 0.0, 20.0])), ["s2", "s3"], 1.62),
    # A long gap beside a short one: the straight belly of a bottle bulges.
    (bottle([(60, 0), (60, 80), (30, 100), (30, 130)]), ["s0", "s1"], 10.4),
    (bottle([(60, 0), (60, 60), (30, 90), (30, 120)]), ["s0", "s1"], 5.09),
    (bottle([(60, 0), (60, 60), (30, 90)]), ["s0", "s1"], 4.3),
    (bottle([(60, 0), (60, 70), (30, 100)]), ["s0", "s1"], 5.29),
    (bottle([(60, 0), (60, 75), (30, 100)]), ["s0", "s1"], 6.95),
    # The belly is held, and the neck gets too thin.
    (bottle([(60, 0), (60, 40), (60, 80), (30, 100), (30, 130)]), ["s3", "s4"], 2.9),
])
def test_a_loft_that_swings_out_names_the_place(
        features: list[dict[str, Any]], between: list[str], mm: float) -> None:
    found = swing(features)
    assert found is not None
    assert share(found) > LIMIT
    assert found["mm"] == pytest.approx(mm, rel=0.02)
    assert found["between"] == between


@pytest.mark.parametrize("shoulder", [60, 70, 80])
def test_the_number_is_what_one_sees_of_the_bulge(shoulder: float) -> None:
    # The belly is 60 mm across at both of its profiles.
    result = rebuild_part(part(*bottle([(60, 0), (60, shoulder), (30, 100), (30, 130)])))
    wide = result["bodies"]["main"]["bbox_mm"]["size"][0]
    found = result["features"][-1]["swing"]
    assert found["between"] == ["s0", "s1"]
    assert found["mm"] == pytest.approx((wide - 60) / 2, rel=0.03)


def test_what_the_warning_advises_calms_the_loft() -> None:
    assert share(swing(bottle([(60, 0), (60, 80), (30, 100), (30, 130)]))) > LIMIT
    # Another profile in each straight run, close to where the shape turns.
    held = bottle([(60, 0), (60, 70), (60, 80), (30, 100), (30, 110), (30, 130)])
    assert share(swing(held)) < LIMIT
    # A profile where the long gap lay, so that the gaps are more even.
    turned = [(60, 0), (60, 70), (30, 100)]
    assert share(swing(bottle(turned))) > LIMIT
    assert share(swing(bottle([(60, 0), (60, 50), (30, 100)]))) < LIMIT
    # Two lofts that meet where the belly ends.
    assert share(swing(bottle([(60, 0), (60, 40), (60, 80)]))) == 0


# ---- Calm lofts -------------------------------------------------------------


def bend(degrees: list[float], radius_mm: float = 40.0) -> Swing:
    """The swing of a tube of 20 mm bent round the Y axis, through a round
    profile at each angle."""
    wires, planes = [], []
    for angle in map(math.radians, degrees):
        along = gp_Dir(-math.sin(angle), 0, math.cos(angle))
        across = gp_Dir(math.cos(angle), 0, math.sin(angle))
        middle = gp_Pnt(radius_mm * across.X(), 0, radius_mm * across.Z())
        edge = BRepBuilderAPI_MakeEdge(gp_Circ(gp_Ax2(middle, along, across), 10.0)).Edge()
        wires.append(BRepBuilderAPI_MakeWire(edge).Wire())
        planes.append(gp_Pln(middle, along))
    found = smooth_loft(wires, planes[0], planes[-1], []).swing
    assert found is not None
    return found


@pytest.mark.parametrize("degrees", [
    [0, 15, 30, 45, 60, 75, 90], [0, 30, 60, 90], [0, 45, 90], [0, 90, 180], [0, 60, 120, 180],
    # Spaced unevenly, but on one arc.
    [0, 10, 20, 60, 90], [0, 30, 90], [0, 45, 55, 90],
])
def test_a_tube_bent_evenly_is_calm(degrees: list[float]) -> None:
    # From the straight line between two profiles it strays up to 9 mm.
    found = bend(degrees)
    assert found.mm / found.thickness_mm < 0.031


def test_gentle_shapes_stay_calm() -> None:
    wave = [20 * math.sin(i * math.pi / 6) for i in range(13)]
    for features in [
        through(tube([0.0] * 5)),
        through(tube([0.0, 5.0, 10.0, 15.0, 20.0])),
        through(tube(wave)),
        # An arch through three even profiles.
        through(tube([0.0, 20.0, 0.0])),
        # A vase, a nose and the belly of a bottle.
        bottle([(50, 0), (70, 30), (76, 60), (60, 90), (40, 120), (36, 140), (48, 160)]),
        bottle([(4, 0), (24, 20), (36, 50), (44, 90), (48, 140)]),
        bottle([(40, 0), (60, 50), (60, 100), (40, 150)]),
        through([SLOT, [circle("c", [0, 0], 20)], SLOT]),
    ]:
        assert share(swing(features)) < 0.03


@pytest.mark.parametrize("profiles", [3, 4, 5, 6])
def test_a_thin_fin_with_a_smooth_taper_stays_calm(profiles: int) -> None:
    # Its limit is 0.2 mm, so the calm surface must bend as the fin does.
    widths = [100 - 60 * (i / (profiles - 1)) ** 2 for i in range(profiles)]
    assert share(swing(through([rect("e", 0, 0, width, 2) for width in widths]))) < 0.02


@pytest.mark.parametrize("sizes", [
    # The loft and the calm surface cross within a gap.
    [(60, 0), (30, 30), (60, 60), (30, 120), (60, 130)],
    [(60, 0), (40, 20), (40, 80), (30, 90)],
])
def test_a_swing_to_both_sides_of_a_gap_is_seen(sizes: list[tuple[float, float]]) -> None:
    assert share(swing(bottle(sizes))) > LIMIT


# ---- Profiles with corners ---------------------------------------------------


def cornered(corners: int, sizes: list[tuple[float, float]]) -> list[dict[str, Any]]:
    """Regular polygons, each with the diameter of the circle through its
    corners and its height, and the loft `l` through them."""
    ids = [f"s{i}" for i in range(len(sizes))]
    turns = [2 * math.pi * k / corners for k in range(corners + 1)]
    rings = [[[d / 2 * math.cos(t), d / 2 * math.sin(t)] for t in turns] for d, _ in sizes]
    return [*(sketch(sid, [line(f"e{k}", ring[k], ring[k + 1]) for k in range(corners)],
                     offset_mm=z)
              for sid, ring, (_, z) in zip(ids, rings, sizes, strict=True)), loft("l", ids)]


@pytest.mark.parametrize("corners", [4, 12, 16])
@pytest.mark.parametrize("middle", [28, 52])
def test_a_waist_or_a_belly_between_equal_profiles_with_corners_is_measured(
        corners: int, middle: float) -> None:
    # ACW-204: the measure failed, and took the loft with it.
    even = [(40, 0), (middle, 30), (40, 60)]
    assert share(swing(cornered(corners, even))) == share(swing(bottle(even))) == 0
    # As a round loft of that shape does, it warns where the gaps are uneven.
    uneven = [(40, 0), (middle, 60), (40, 80)]
    found, round_one = swing(cornered(corners, uneven)), swing(bottle(uneven))
    assert found is not None and round_one is not None
    assert found["between"] == round_one["between"] == ["s0", "s1"]
    assert share(found) == pytest.approx(share(round_one), rel=0.05)
    assert share(found) > LIMIT


def test_a_measure_that_fails_stops_no_loft(
        monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]) -> None:
    features = bottle([(60, 0), (60, 80), (30, 100)])
    measured = rebuild_part(part(*features))

    def broken(*_: Any) -> Swing:
        raise ValueError("a bug in the measure")

    KEPT.forget()
    monkeypatch.setattr("acw_geometry.loft.worst_swing", broken)
    result = rebuild_part(part(*features))
    assert "swing" in measured["features"][-1]
    assert "swing" not in result["features"][-1]
    assert result["bodies"] == measured["bodies"]
    # The log says why, for a problem report.
    assert "ValueError: a bug in the measure" in capsys.readouterr().err


def test_straight_sides_have_no_swing() -> None:
    sections = tube([0.0, 20.0, 0.0, 0.0])
    assert swing(through(sections, ruled=True)) is None
    assert swing(through(sections[:2])) is None


def test_the_thickness_is_the_diameter_of_a_tube_and_twice_that_of_a_plate() -> None:
    found = swing(through(tube([0.0, 0.0, 0.0])))
    assert found is not None
    assert found == {"mm": 0.0, "thickness_mm": pytest.approx(20, rel=0.01),
                     "between": ["s0", "s1"]}
    plate = swing(through([rect("e", 0, 0, 100, 2)] * 3))
    assert plate is not None
    assert plate["thickness_mm"] == pytest.approx(4, rel=0.03)


@pytest.mark.parametrize("scale", [0.1, 10.0])
def test_a_loft_of_another_size_swings_out_as_much_for_its_thickness(scale: float) -> None:
    sizes = [(60, 0), (60, 80), (30, 100), (30, 130)]
    found = share(swing(bottle([(d * scale, z * scale) for d, z in sizes])))
    assert found == pytest.approx(share(swing(bottle(sizes))), rel=0.01)
