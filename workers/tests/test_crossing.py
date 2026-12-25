"""Lofts whose sides run through each other (F-101, ACW-228): made another way
where one works, and refused with what helps where none does."""

from __future__ import annotations

import math
from typing import Any

import numpy as np
import pytest
from test_loft import built, through
from test_match import Entities, flat, outline, polygon, volume
from test_profiles import circle, loft
from test_rebuild import part, sketch, stops

from acw_geometry import loft as lofts
from acw_geometry.crossing import Floats, _close, crossing
from acw_geometry.facets import triangles
from acw_geometry.kept import KEPT
from acw_geometry.rebuild import Body

Features = list[dict[str, Any]]


def rounds(sizes: list[tuple[float, float, float]], ruled: bool = False) -> Features:
    """Round profiles, each with its diameter, its height and how far it
    stands to the side, and the loft `l` through them."""
    ids = [f"s{i}" for i in range(len(sizes))]
    return [*(sketch(sid, [circle("c", [x, 0.0], d)], offset_mm=z)
              for sid, (d, z, x) in zip(ids, sizes, strict=True)), loft("l", ids, ruled=ruled)]


def layers_that_cross(body: Body) -> int:
    """How many of 80 layers, as a slicer cuts them from the exported mesh,
    have an outline that crosses itself."""
    points, tris = triangles(body.shape)
    corners = np.array(points)[np.array(tris)]
    heights = corners[..., 2]
    low, high = heights.min(), heights.max()
    count = 0
    # Between the points of the mesh, whose heights are round numbers.
    for z in low + (high - low) * (np.arange(80) + 0.4937) / 80:
        cut = corners[(heights.min(axis=1) < z) & (heights.max(axis=1) > z)]
        ends = np.roll(cut, -1, axis=1)
        met = (cut[..., 2] < z) != (ends[..., 2] < z)
        near, far = cut[met], ends[met]
        share = (z - near[:, 2]) / (far[:, 2] - near[:, 2])
        a, b = (near + (far - near) * share[:, None])[:, :2].reshape(-1, 2, 2).transpose(1, 0, 2)
        apart = beside(a, b, a) * beside(a, b, b) < -1e-9
        count += bool((apart & apart.T).any())
    return count


def beside(a: Floats, b: Floats, points: Floats) -> Floats:
    """How far each point, one a column, lies to a side of each line from `a`
    to `b`, one a row."""
    way = (b - a) / np.maximum(np.linalg.norm(b - a, axis=1, keepdims=True), 1e-12)
    to = points[None] - a[:, None]
    side: Floats = way[:, None, 0] * to[..., 1] - way[:, None, 1] * to[..., 0]
    return side


# ---- Another match makes the loft ------------------------------------------


C_SHAPE = outline([(0, 0), (40, 0), (40, 2), (2, 2), (2, 18), (40, 18), (40, 20), (0, 20)])
L_SHAPE = outline([(0, 0), (40, 0), (40, 2), (2, 2), (2, 20), (0, 20)])
THIN = [polygon(14, 10), flat(53.5, 1.1), flat(23.8, 2.1, 90)]


@pytest.mark.parametrize(("sections", "ruled", "mm3"), [
    ([C_SHAPE, L_SHAPE], True, 7581), (THIN, False, 9820)])
def test_where_the_kernels_match_crosses_the_loft_is_made_without(
        monkeypatch: pytest.MonkeyPatch, sections: list[Entities], ruled: bool,
        mm3: float) -> None:
    features = through(sections, ruled=ruled)
    assert volume(features) == pytest.approx(mm3, rel=1e-3)
    assert layers_that_cross(built(features)) == 0
    # On the kernel's match the walls cross, and nothing else said so.
    KEPT.forget()
    monkeypatch.setattr(lofts, "crossing", lambda net, sides: None)
    assert layers_that_cross(built(features)) > 0


# ---- Lofts that cross themselves whatever the match -------------------------


@pytest.mark.parametrize("sizes", [
    # The smooth surface runs past the first profile and out through its cap.
    [(40, 0, 0), (20, 2, 0), (20, 7, 0)],
    # The waist swings in past the middle and out on the other side.
    [(40, 0, 0), (20, 3, 0), (20, 60, 0)]])
def test_profiles_spaced_unevenly_can_need_straight_sides(
        sizes: list[tuple[float, float, float]]) -> None:
    err = stops(part(*rounds(sizes)))
    assert err.code == "KERNEL_FAILED"
    assert err.detail.startswith("the loft runs through itself between ")
    assert "; give it straight sides, or make it as lofts that meet at these two" in err.detail
    cones = sum(math.pi / 12 * (to - at) * (a * a + a * b + b * b)
                for (a, at, _), (b, to, _) in zip(sizes, sizes[1:], strict=False))
    assert volume(rounds(sizes, ruled=True)) == pytest.approx(cones, rel=1e-4)


def test_a_waist_that_stays_open_is_made() -> None:
    assert layers_that_cross(built(rounds([(40, 0, 0), (20, 10, 0), (20, 60, 0)]))) == 0


@pytest.mark.parametrize("ruled", [False, True])
def test_two_stretches_that_meet_are_both_named(ruled: bool) -> None:
    def upright(sid: str, x: float, z: float) -> dict[str, Any]:
        return sketch(sid, [circle("c", [x, 0], 10)], offset_mm=z)

    def across(sid: str, x: float, z: float) -> dict[str, Any]:
        return sketch(sid, [circle("c", [0, z], 10)], plane="YZ", offset_mm=x)

    # A tube up, over, down and back through its own first stretch.
    loop = [upright("a", 0, 0), upright("b", 0, 60), across("c", 30, 85), upright("d", 60, 60),
            across("e", 30, 30)]
    assert volume([*loop, loft("l", list("abcde"), ruled=ruled)]) > 0
    err = stops(part(*loop, across("f", -30, 30), loft("l", list("abcdef"), ruled=ruled)))
    assert (err.code, err.detail) == (
        "KERNEL_FAILED",
        "the loft runs through itself: the sides from 'a' to 'b' meet those from 'e' to 'f'; "
        "move these profiles apart, or make it as separate lofts")


def test_a_side_through_a_flat_end_is_found() -> None:
    def between(offset: float) -> Features:
        return [sketch("a", flat(40, 10)), sketch("b", flat(40, 20), plane="YZ", offset_mm=offset),
                loft("l", ["a", "b"])]

    # The second profile stands in the first one's plane, 4 mm inside its edge.
    err = stops(part(*between(16)))
    assert (err.code, err.detail) == (
        "KERNEL_FAILED",
        "the loft runs through itself; the plane of 'b' cuts through 'a', so move or turn one "
        "of them until it does not")
    assert volume(between(20)) > 0


@pytest.mark.parametrize("ruled", [False, True])
def test_profiles_beside_each_other_in_one_plane_are_named(ruled: bool) -> None:
    def last(x: float, z: float, diameter: float = 10) -> Features:
        return [sketch("a", [circle("c", [0, 0], 20)]),
                sketch("b", [circle("c", [0, 0], 30)], offset_mm=20),
                sketch("d", [circle("c", [x, 0], diameter)], offset_mm=z)]

    # Straight sides from `b` to `d` would be a fin without thickness, so a
    # smooth loft is not told to take them.
    for x in (12, 40):
        err = stops(part(*last(x, 20), loft("l", ["a", "b", "d"], ruled=ruled)))
        assert (err.code, err.detail) == (
            "KERNEL_FAILED",
            "loft profiles 'b' and 'd' lie beside each other in one plane, so the sides between "
            "them would enclose nothing; move one of them out of that plane")
    # What it advises makes the loft.
    assert volume([*last(40, 50), loft("l", ["a", "b", "d"], ruled=ruled)]) > 0


@pytest.mark.parametrize("x", [0, 9, 10])
def test_a_profile_inside_the_one_before_makes_a_rim(x: float) -> None:
    # The last one touches the circle around it from inside.
    features = [sketch("a", [circle("c", [0, 0], 20)]),
                sketch("b", [circle("c", [0, 0], 30)], offset_mm=20),
                sketch("d", [circle("c", [x, 0], 10)], offset_mm=20),
                loft("l", ["a", "b", "d"], ruled=True)]
    assert volume(features) == pytest.approx(math.pi / 12 * 20 * (400 + 600 + 900), rel=1e-4)


# ---- Lofts that only come close ----------------------------------------------


def test_a_step_that_shrinks_to_nothing_and_grows_the_other_way_is_no_crossing() -> None:
    up = outline([(0, 0), (40, 0), (40, 14), (20, 14), (20, 10), (0, 10)])
    down = outline([(0, 0), (40, 0), (40, 10), (20, 10), (20, 14), (0, 14)])
    assert volume(through([up, down], ruled=True)) == pytest.approx(480 * 30)


@pytest.mark.parametrize("ruled", [False, True])
def test_a_thin_wing_with_a_sharp_trailing_edge_is_made(ruled: bool) -> None:
    def wing(chord: float, x: float) -> Entities:
        over = [(0.0, 0.0), (0.05, 0.03), (0.2, 0.06), (0.5, 0.05), (1.0, 0.0)]
        under = [(0.5, -0.012), (0.2, -0.02), (0.05, -0.015)]
        return outline([(x + chord * a, chord * b) for a, b in over + under])

    features = through([wing(60, 0), wing(50, 6), wing(30, 20)], ruled=ruled)
    assert volume(features) > 0
    assert layers_that_cross(built(features)) == 0


# ---- The net ----------------------------------------------------------------


def tube(heights: Any, radii: Any) -> Any:
    """The net of a round tube on its side faces, one height and one radius a
    ring. Both are functions of the share of the way along."""
    def net(points: int, rings: int) -> Floats:
        along = np.linspace(0, 1, rings + 1)
        turn = np.linspace(0, 2 * math.pi, points, endpoint=False)
        r, z = radii(along)[:, None], heights(along)[:, None]
        return np.stack([r * np.cos(turn), r * np.sin(turn), z + 0 * turn], axis=2)
    return net


def test_a_side_counts_as_through_a_flat_end_past_a_hair() -> None:
    def dips(mm: float) -> Any:
        # From the rim of the end at height 0 inward, down by `mm` and up again.
        low = 0.25
        return tube(lambda s: np.where(s < low, -mm * np.sin(math.pi * s / low), 40 * (s - low)),
                    lambda s: 20 - 12 * np.minimum(s / low, 1))

    assert crossing(dips(0.0), 1) is None
    assert crossing(dips(0.005), 1) is None
    assert crossing(dips(0.02), 1) == (0, 0)
    assert crossing(dips(5.0), 1) == (0, 0)


def test_a_net_that_turns_inside_out_crosses_itself() -> None:
    def waist(mm: float) -> Any:
        return tube(lambda s: 60 * s, lambda s: mm + (20 - mm) * abs(2 * s - 1))

    assert crossing(waist(0.5), 1) is None
    # Every ring is a circle still, and the sides meet in one point only.
    assert crossing(tube(lambda s: 60 * s, lambda s: 20 - 40 * s), 1) == (0, 0)


def test_what_only_a_coarse_net_finds_does_not_count() -> None:
    calm, crossed = (tube(lambda s: 60 * s, r) for r in (lambda s: 20 + 0 * s,
                                                         lambda s: 20 - 40 * s))
    asked = []

    def net(points: int, rings: int) -> Floats:
        asked.append((points, rings))
        found: Floats = (crossed if len(asked) == 1 else calm)(points, rings)
        return found

    assert crossing(net, 1) is None
    assert len(asked) == 2 and asked[1] > asked[0]


@pytest.mark.parametrize("count", [5, 16, 33, 200])
def test_the_cells_that_come_close_are_all_found_once(count: int) -> None:
    rng = np.random.default_rng(228)
    low = rng.uniform(0, 40, (9, count, 3))
    high = low + rng.uniform(1, 9, low.shape)
    meet = ((low[:, :, None, None] <= high) & (low <= high[:, :, None, None])).all(axis=-1)
    row, one, other, two = np.nonzero(meet)
    way = (one - two) % count
    share_a_corner = (other - row <= 1) & ((way <= 1) | (way == count - 1))
    wanted = {pair for pair, leave in zip(zip(row, one, other, two, strict=True),
                                          (other < row) | share_a_corner, strict=True) if not leave}
    found = [(a, i, b, j) for rows, others, places, beside in _close(low, high)
             for a, b, i, j in zip(rows, others, places, beside, strict=True)]
    assert len(found) == len(set(found))
    assert set(found) == wanted and wanted
