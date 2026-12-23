"""How far a smooth loft swings out between its profiles (F-101, ACW-188)."""

from __future__ import annotations

import math
from typing import Any

import numpy as np
import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeWire
from OCP.gp import gp_Ax2, gp_Circ, gp_Dir, gp_Pln, gp_Pnt
from test_loft import SLOT, through, tube
from test_profiles import circle, loft
from test_rebuild import part, rect, sketch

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


# ---- The calm curve --------------------------------------------------------


def slopes(at: list[float], values: list[float]) -> list[float]:
    points = np.zeros((len(at), 1, 3))
    points[:, 0, 0] = values
    found: list[float] = calm_slopes(np.array(at), points)[:, 0, 0].tolist()
    return found


def test_the_calm_curve_keeps_a_line_and_an_even_parabola() -> None:
    assert slopes([0, 1, 3, 4], [5, 7, 11, 13]) == pytest.approx([2, 2, 2, 2])
    assert slopes([0, 1, 2, 3, 4], [0, 1, 4, 9, 16]) == pytest.approx([0, 2, 4, 6, 8])


def test_the_calm_curve_keeps_a_straight_run_straight_beside_a_turn() -> None:
    found = slopes([0, 1, 2, 3, 4, 5], [0, 0, 0, 3, 6, 9])
    assert found[:2] == pytest.approx([0, 0], abs=0.1)
    assert found[3:] == pytest.approx([3, 3, 3], abs=0.1)


def test_profiles_in_one_spot_have_no_slope() -> None:
    assert slopes([0, 1, 2, 3], [4, 4, 4, 4]) == [0, 0, 0, 0]


# ---- Lofts that swing out ---------------------------------------------------


@pytest.mark.parametrize(("features", "between", "stray_mm"), [
    # One profile out of line: the loft waves in the straight run beside it.
    (through(tube([0.0, 20.0, 0.0, 0.0, 0.0, 0.0, 0.0])), ["s2", "s3"], 1.85),
    (through(tube([0.0, 0.0, 0.0, 0.0, 0.0, 20.0, 0.0])), ["s3", "s4"], 1.85),
    # A sudden step to the side: a wave before it and one after it.
    (through(tube([0.0, 0.0, 0.0, 20.0, 20.0, 20.0])), ["s3", "s4"], 1.65),
    # A long gap beside a short one: the straight belly of a bottle bulges.
    (bottle([(60, 0), (60, 80), (30, 100), (30, 130)]), ["s0", "s1"], 10.5),
    (bottle([(60, 0), (60, 80), (30, 100)]), ["s0", "s1"], 9.1),
])
def test_a_loft_that_swings_out_names_the_place(
        features: list[dict[str, Any]], between: list[str], stray_mm: float) -> None:
    found = swing(features)
    assert found is not None
    assert share(found) > LIMIT
    assert found["stray_mm"] == pytest.approx(stray_mm, rel=0.02)
    if between == ["s3", "s4"] and len(features) == 7:
        # The two waves of the step are alike, so either may be named.
        assert found["between"] in (between, ["s1", "s2"])
    else:
        assert found["between"] == between


def test_the_number_is_what_one_sees_of_the_bulge() -> None:
    # The belly is 60 mm across at both of its profiles.
    result = rebuild_part(part(*bottle([(60, 0), (60, 80), (30, 100), (30, 130)])))
    wide = result["bodies"]["main"]["bbox_mm"]["size"][0]
    found = result["features"][-1]["swing"]
    assert found["stray_mm"] == pytest.approx((wide - 60) / 2, rel=0.01)


def test_what_the_warning_advises_calms_the_loft() -> None:
    belly = [(60.0, 0.0), (60.0, 80.0), (30.0, 100.0), (30.0, 130.0)]
    assert share(swing(bottle(belly))) > LIMIT
    # Another profile between the two.
    assert share(swing(bottle([*belly[:1], (60, 60), *belly[1:]]))) < LIMIT
    # The same profiles spaced evenly.
    assert share(swing(bottle([(60, 0), (60, 43), (30, 87), (30, 130)]))) < LIMIT
    # Two lofts that meet where the belly ends.
    assert share(swing(bottle([(60, 0), (60, 40), (60, 80)]))) == 0
    assert share(swing(bottle([(60, 80), (30, 100), (30, 130)]))) < LIMIT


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
    return smooth_loft(wires, planes[0], planes[-1], []).swing


@pytest.mark.parametrize("degrees", [
    [0, 15, 30, 45, 60, 75, 90], [0, 30, 60, 90], [0, 45, 90], [0, 90, 180], [0, 10, 20, 60, 90],
])
def test_a_tube_bent_evenly_is_calm(degrees: list[float]) -> None:
    # From the straight line between two profiles it strays up to 9 mm.
    found = bend(degrees)
    assert found.mm / found.thickness_mm < 0.03
    assert found.stray_mm >= found.mm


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


def test_straight_sides_have_no_swing() -> None:
    sections = tube([0.0, 20.0, 0.0, 0.0])
    assert swing(through(sections, ruled=True)) is None
    assert swing(through(sections[:2])) is None


def test_the_thickness_is_the_diameter_of_a_tube_and_twice_that_of_a_plate() -> None:
    found = swing(through(tube([0.0, 0.0, 0.0])))
    assert found is not None
    assert found == {"mm": 0.0, "stray_mm": 0.0, "thickness_mm": pytest.approx(20, rel=0.01),
                     "between": ["s0", "s1"]}
    plate = swing(through([rect("e", 0, 0, 100, 2)] * 3))
    assert plate is not None
    assert plate["thickness_mm"] == pytest.approx(4, rel=0.03)


@pytest.mark.parametrize("scale", [0.1, 10.0])
def test_a_loft_of_another_size_swings_out_as_much_for_its_thickness(scale: float) -> None:
    sizes = [(60, 0), (60, 80), (30, 100), (30, 130)]
    found = share(swing(bottle([(d * scale, z * scale) for d, z in sizes])))
    assert found == pytest.approx(share(swing(bottle(sizes))), rel=0.01)
