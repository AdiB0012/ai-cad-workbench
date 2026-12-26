"""Which point of a loft's profile goes to which point of the next one (F-101,
ACW-226): flat profiles, which the kernel cannot match, and unlike ones."""

from __future__ import annotations

import math
import random
from typing import Any

import numpy as np
import pytest
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from test_loft import built, through
from test_profiles import arc, circle, line, loft
from test_rebuild import centre, main, part, sketch, stops

from acw_geometry.facets import open_faces
from acw_geometry.match import _places
from acw_geometry.rebuild import rebuild_part, replay

Entities = list[dict[str, Any]]
ROUND = [circle("c", [0, 0], 20)]


def outline(points: list[tuple[float, float]]) -> Entities:
    """Straight lines from each point to the next, and back to the first."""
    return [line(f"p{i}", list(a), list(b))
            for i, (a, b) in enumerate(zip(points, points[1:] + points[:1], strict=True))]


def turned(points: list[tuple[float, float]], degrees: float,
           x: float = 0.0, y: float = 0.0) -> Entities:
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return outline([(x + c * a - s * b, y + s * a + c * b) for a, b in points])


def flat(length: float, width: float, degrees: float = 0.0,
         x: float = 0.0, y: float = 0.0) -> Entities:
    a, b = length / 2, width / 2
    return turned([(-a, -b), (a, -b), (a, b), (-a, b)], degrees, x, y)


def polygon(sides: int, radius: float, x: float = 0.0) -> Entities:
    return outline([(x + radius * math.cos(2 * math.pi * i / sides),
                     radius * math.sin(2 * math.pi * i / sides)) for i in range(sides)])


def slot(length: float, width: float, degrees: float = 0.0) -> Entities:
    a, r = (length - width) / 2, width / 2
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    p, q, u, v, w, z = ([c * x - s * y, s * x + c * y] for x, y in (
        (-a, -r), (a, -r), (a + r, 0), (a, r), (-a, r), (-a - r, 0)))
    return [line("s", p, q), arc("e", q, u, v), line("n", v, w), arc("w", w, z, p)]


def volume(features: list[dict[str, Any]]) -> float:
    return float(main(rebuild_part(part(*features)))["volume_mm3"])


# ---- Flat profiles --------------------------------------------------------


def halfway(width: float) -> float:
    """The area halfway between a circle of 20 mm and a rectangle 40 mm long,
    when each side of the rectangle goes to its share of the circle."""
    short, whole = width / (80 + 2 * width), 200
    ring: list[tuple[float, float]] = []
    corners = [(20, -width / 2), (20, width / 2), (-20, width / 2), (-20, -width / 2)]
    angle = -math.pi * short
    for k, share in enumerate((short, 0.5 - short, short, 0.5 - short)):
        (ax, ay), (bx, by) = corners[k], corners[(k + 1) % 4]
        for i in range(whole):
            t = i / whole
            turn = angle + 2 * math.pi * share * t
            ring.append(((10 * math.cos(turn) + ax + t * (bx - ax)) / 2,
                         (10 * math.sin(turn) + ay + t * (by - ay)) / 2))
        angle += 2 * math.pi * share
    x, y = np.array(ring).T
    return float((x * np.roll(y, -1) - y * np.roll(x, -1)).sum() / 2)


@pytest.mark.parametrize("ruled", [False, True])
@pytest.mark.parametrize("width", [10.0, 8.0, 5.0, 2.0, 0.4])
def test_a_loft_goes_through_a_flat_rectangle_between_two_round_ones(
        width: float, ruled: bool) -> None:
    features = through([ROUND, flat(40, width), ROUND], ruled=ruled)
    body = built(features)
    result = main(rebuild_part(part(*features)))
    # One side for each edge of the rectangle, and no more: the seam of the
    # circles is no corner.
    assert result["faces"] == (4 * 2 if ruled else 4) + 2
    assert not open_faces(body.shape)
    # It is as even as its profiles are.
    low, high = result["bbox_mm"]["min"], result["bbox_mm"]["max"]
    assert [a + b for a, b in zip(low, high, strict=True)] == pytest.approx([0, 0, 60], abs=1e-3)
    ends = math.pi * 100 + 40 * width
    if ruled:
        # A straight loft follows Simpson's rule exactly.
        assert result["volume_mm3"] == pytest.approx(
            2 * 30 / 6 * (ends + 4 * halfway(width)), rel=1e-4)
    else:
        assert 0.7 * 30 * ends < result["volume_mm3"] < 1.1 * 30 * ends


@pytest.mark.parametrize("ruled", [False, True])
def test_a_loft_hardly_jumps_where_the_kernel_gives_up(ruled: bool) -> None:
    # The kernel matches the profiles down to a width of 11.75 mm.
    kernel, own = (volume(through([ROUND, flat(40, width), ROUND], ruled=ruled))
                   for width in (11.75, 11.7))
    assert own == pytest.approx(kernel, rel=0.01)


@pytest.mark.parametrize("ruled", [False, True])
@pytest.mark.parametrize("sections", [
    # Here the kernel's match stopped the worker: NCollection_DataMap::Find.
    [flat(40, 0.4, x=8), polygon(11, 8), flat(40, 0.4, x=15), polygon(13, 14)],
    # It finds each two of these alike, and all three inconsistent.
    [flat(35, 1.3), ROUND, flat(55, 0.8, 133)],
    # And these it makes, but with a profile turned round.
    [flat(37, 1.1, 91), [circle("c", [-5, 6], 39)]],
    [flat(50.6, 0.8, 182), polygon(6, 18)],
    [flat(43, 2.2), [circle("c", [0, 0], 25)], polygon(3, 15), ROUND],
])
def test_a_loft_from_a_flat_profile_does_not_twist(sections: list[Entities], ruled: bool) -> None:
    features = through(sections, ruled=ruled)
    solids = [main(rebuild_part(part(sketch("s", section), {
        "id": "x", "type": "extrude", "profile": "s", "distance_mm": 1.0,
        "direction": "normal", "operation": "new", "body": "main"}))) for section in sections]
    areas = [solid["volume_mm3"] for solid in solids]
    # Between two profiles without notches, points that go straight to their
    # partners sweep out at least a cone's volume (Brunn and Minkowski). A
    # twisted loft has a waist: the third one held 72 % of this.
    cone = sum(30 / 3 * (a + math.sqrt(a * b) + b)
               for a, b in zip(areas, areas[1:], strict=False))
    assert volume(features) > 0.97 * cone
    assert not open_faces(built(features).shape)


@pytest.mark.parametrize("ruled", [False, True])
def test_a_twisted_blade_on_a_round_root_keeps_its_edges(ruled: bool) -> None:
    sections = [ROUND, *(slot(40 - 3 * i, 5, 5.0 * i) for i in range(3))]
    result = main(rebuild_part(part(*through(sections, ruled=ruled))))
    assert result["faces"] == (4 * 3 if ruled else 4) + 2
    assert result["names"]["l.side[c]"] == result["faces"] - 2


def test_a_straight_loft_can_turn_a_corner() -> None:
    # A flat duct from the floor to a wall, 40 mm up and aside. The kernel
    # turned the second profile round, and no volume was left.
    result = main(rebuild_part(part(
        sketch("a", flat(20, 2, 90, x=40)),
        sketch("b", [{"id": e["id"], kind: {at: [p[0], p[1] + 40] for at, p in e[kind].items()}}
                     for e in slot(20, 3) for kind in ("line", "arc") if kind in e], plane="YZ"),
        loft("l", ["a", "b"]),
    )))
    # As much as the plate that leans at 45 degrees between the two.
    assert result["volume_mm3"] == pytest.approx(40 * 20 * 2.5, rel=0.05)
    assert result["faces"] == 6


@pytest.mark.parametrize("ruled", [False, True])
def test_each_side_is_named_after_the_curve_it_starts_from(ruled: bool) -> None:
    features = through([slot(40, 3), ROUND, flat(30, 2, 90)], ruled=ruled)
    made, _ = replay(part(*features))
    faces = made.bodies["main"].names.faces
    assert set(faces) == {"l.start", "l.end", *(f"l.side[{e}]" for e in "senw")}
    assert (centre(faces["l.start"][0])[2], centre(faces["l.end"][0])[2]) == (0, 60)
    for eid, edge in made.sketch("s0", "test")[0].edges.items():
        curve = BRepAdaptor_Curve(edge)
        for share in (0.1, 0.5, 0.9):
            at = curve.FirstParameter() + share * (curve.LastParameter() - curve.FirstParameter())
            point = BRepBuilderAPI_MakeVertex(curve.Value(at)).Vertex()
            assert min(BRepExtrema_DistShapeShape(point, face).Value()
                       for face in faces[f"l.side[{eid}]"]) < 1e-6


def test_a_straight_loft_can_run_back_as_the_wall_of_a_cup() -> None:
    result = main(rebuild_part(part(
        sketch("a", [circle("c", [0, 0], 30)]),
        sketch("b", [circle("c", [0, 0], 30)], offset_mm=30.0),
        sketch("c", [circle("c", [0, 0], 26)], offset_mm=30.0),
        sketch("d", [circle("c", [0, 0], 26)], offset_mm=2.0),
        loft("l", ["a", "b", "c", "d"], ruled=True),
    )))
    assert result["volume_mm3"] == pytest.approx(math.pi * (15**2 * 30 - 13**2 * 28))


# ---- Profiles that are too unlike -----------------------------------------


C_SHAPE = outline([(0, 0), (40, 0), (40, 1.5), (1.5, 1.5), (1.5, 14.5), (40, 14.5), (40, 16),
                   (0, 16)])
T_SHAPE = outline([(0, -25), (2.5, -25), (2.5, 25), (0, 25), (0, 1.5), (-12, 1.5), (-12, -1.5),
                   (0, -1.5)])


@pytest.mark.parametrize("ruled", [False, True])
def test_profiles_too_unlike_are_named_with_what_helps(ruled: bool) -> None:
    err = stops(part(*through([ROUND, C_SHAPE, T_SHAPE], ruled=ruled)))
    assert (err.code, err.feature) == ("KERNEL_FAILED", "l")
    assert err.detail == (
        "loft profiles 's1' and 's2' are too unlike: the sides between them would run through "
        "each other; loft the profiles without their notches, and cut those with a loft of "
        "their own")


# ---- Lofts that run through themselves ------------------------------------


def test_a_smooth_loft_whose_long_sides_pass_through_each_other_is_refused() -> None:
    # Between the two rectangles the smooth surface swings in by more than
    # half of their 2 mm. A solid with a volume and a closed mesh comes of it.
    sections = [ROUND, flat(40, 2), flat(40, 2), ROUND]
    err = stops(part(*through(sections)))
    assert (err.code, err.detail) == (
        "KERNEL_FAILED",
        "the loft runs through itself between 's1' and 's2'; give it straight sides, or make it "
        "as lofts that meet at these two")
    # What it advises makes the loft.
    assert volume(through(sections, ruled=True)) > 0
    for piece in (sections[:2], sections[1:3], sections[2:]):
        assert volume(through(piece)) > 0
    # Twice as thick, the same swing leaves a wall.
    assert volume(through([ROUND, flat(40, 4), flat(40, 4), ROUND])) > 0


def test_a_straight_loft_through_a_plane_that_cuts_a_profile_says_so() -> None:
    corners = [(35.2, 5.0), (51.7, -3.5), (50.8, 15.1)]
    leaning = [
        line("s", [8.9, -24.0], [-0.8, 1.1]), arc("e", [-0.8, 1.1], [-5.8, 3.4], [-8.0, -1.7]),
        line("n", [-8.0, -1.7], [1.6, -26.8]), arc("w", [1.6, -26.8], [6.6, -29.0], [8.9, -24.0])]

    def between(offset: float) -> dict[str, Any]:
        return part(sketch("a", outline(corners)),
                    sketch("b", leaning, plane="YZ", offset_mm=offset), loft("l", ["a", "b"]))

    err = stops(between(41.8))
    assert (err.code, err.detail) == (
        "KERNEL_FAILED",
        "the loft runs through itself; the plane of 'b' cuts through 'a', so move or turn one "
        "of them until it does not")
    assert main(rebuild_part(between(60.0)))["volume_mm3"] > 0


# ---- The places of the cuts ------------------------------------------------


def in_one_order(row: list[float]) -> bool:
    ways = [(b - a) % 1 for a, b in zip(row, row[1:] + row[:1], strict=True)]
    return min(ways) > 1e-6 and sum(ways) == pytest.approx(1)


def near(places: list[float], place: float) -> bool:
    return any(abs((p - place + 0.5) % 1 - 0.5) < 1e-12 for p in places)


def test_every_corner_is_a_cut_and_the_cuts_keep_their_order() -> None:
    rng = random.Random(226)
    for _ in range(500):
        corners = []
        for _ in range(rng.randint(2, 5)):
            count = rng.choice((0, 2, 3, 4, 4, 5, 6, 7, 12))
            start, ways = rng.random(), [rng.choice((0.02, 0.3, 1.0)) for _ in range(count)]
            corners.append([(start + sum(ways[:k]) / sum(ways)) % 1 for k in range(count)])
        if not any(corners):
            continue
        rows = _places(corners)
        assert len({len(row) for row in rows}) == 1
        for row, own in zip(rows, corners, strict=True):
            assert len(row) == 1 or in_one_order(row)
            assert all(near(row, corner) for corner in own)


def test_a_corner_goes_to_the_one_clearly_beside_it() -> None:
    # The third corner of the first lies in the middle between two others.
    first, second = _places([[0.1, 0.4, 0.7], [0.1, 0.4, 0.69, 0.71]])
    assert first == second == pytest.approx([0.1, 0.4, 0.69, 0.7, 0.71])
    # A little to one side, and it belongs to that one.
    first, second = _places([[0.1, 0.4, 0.7], [0.1, 0.4, 0.68, 0.705]])
    assert first == pytest.approx([0.1, 0.4, 0.675, 0.7], abs=0.01)
    assert second == [0.1, 0.4, 0.68, 0.705]


def test_a_cut_that_comes_to_lie_on_a_corner_is_that_corner() -> None:
    # The second profile's corner at 0.25 moves to 0.27 on the third, where
    # that one has a corner. It is too far from it to be joined at first.
    rows = _places([[0.0, 0.17, 0.34, 0.6], [], [0.0, 0.17, 0.25, 0.34, 0.6],
                    [0.0, 0.18, 0.27, 0.36, 0.6, 0.8]])
    assert {len(row) for row in rows} == {6}
    assert all(in_one_order(row) for row in rows)
