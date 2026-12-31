"""Ledges too narrow to need support (F-504, ACW-207)."""

from __future__ import annotations

import math
from typing import Any

import pytest

from acw_geometry import skin
from test_blends import shell
from test_checks import outline
from test_hollow import NOSE, rounded
from test_orient import way, ways
from test_profiles import Z_AXIS, revolve
from test_rebuild import extrude, plate, rect, sketch
from test_roofs import block, bore, checked, circle, found

# A 0.4 mm nozzle draws a ledge up to 0.8 mm wide, and one that nothing holds
# all round up to 0.4 mm.


def head(shape: list[dict[str, Any]], foot: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """`shape`, 4 mm high, on a `foot` 6 mm high."""
    return [sketch("f", foot), extrude("foot", "f", 6.0),
            sketch("h", shape, offset_mm=6.0), extrude("head", "h", 4.0, operation="add")]


def turned(points: list[tuple[float, float]]) -> list[dict[str, Any]]:
    """The profile `points`, radius and height, turned all round."""
    return [sketch("s", outline("e", points), plane="XZ"), revolve("body", "s", Z_AXIS)]


def hangs(features: list[dict[str, Any]]) -> bool:
    """Whether the part overhangs, and nothing else is found."""
    answer = checked(features)
    faces = found(answer)
    assert not set(faces) - {"overhang"}
    assert answer["overhang"]["angle_deg"] <= 45.0 + 1e-6 or faces
    return bool(faces)


def renamed(edges: list[dict[str, Any]], prefix: str) -> list[dict[str, Any]]:
    return [{**edge, "id": f"{prefix}_{edge['id']}"} for edge in edges]


def test_the_nose_cone_keeps_its_wall_on_a_straight_collar() -> None:
    # The cone's wall is 1.6 mm square to its side, so it is 1.65 mm wide at
    # the open end and juts out over the collar's wall by the difference.
    collar = [sketch("c", [*renamed(rounded(60, 44, 10), "out"), *renamed(rounded(56.8, 40.8, 8.4), "in")]),
              extrude("collar", "c", 12.0, operation="add", direction="reverse")]
    cone = [*NOSE, shell("hollow", ["body.start"], 1.6)]
    answer = checked([*cone, *collar])
    assert found(answer) == {}
    assert answer["overhang"]["angle_deg"] < 45.0


@pytest.mark.parametrize(("wide", "over"), [(0.01, False), (0.4, False), (0.79, False), (0.8, False), (0.81, True),
                                            (1.5, True)])
def test_a_straight_ledge_counts_by_its_width(wide: float, over: bool) -> None:
    # On one side, however long it is.
    one = head(rect("h", 0, 0, 40 + wide, 120), rect("f", 0, 0, 40, 120))
    assert hangs(one) == over
    # On two sides that meet, the corner is no wider than the sides.
    assert hangs(head(rect("h", 0, 0, 40 + wide, 20 + wide), rect("f", 0, 0, 40, 20))) == over


@pytest.mark.parametrize(("wide", "over"), [(0.01, False), (0.39, False), (0.4, False), (0.41, True), (0.7, True)])
def test_a_ledge_all_round_may_be_half_as_wide(wide: float, over: bool) -> None:
    square = head(rect("h", -10 - wide, -10 - wide, 10 + wide, 10 + wide), rect("f", -10, -10, 10, 10))
    assert hangs(square) == over
    for r in (2.0, 12.0, 90.0):
        assert hangs(head([circle("h", 0, 0, 2 * (r + wide))], [circle("f", 0, 0, 2 * r)])) == over
        # Round a hole that gets narrower on its way up.
        inside = turned([(r, 0), (r + 5, 0), (r + 5, 10), (r - wide, 10), (r - wide, 6), (r, 6)])
        assert hangs(inside) == over


@pytest.mark.parametrize(("wide", "over"), [(0.4, False), (0.79, False), (0.8, False), (0.81, True), (1.2, True)])
@pytest.mark.parametrize("r", [3.0, 12.0, 90.0])
def test_a_round_ledge_with_two_ends_counts_as_a_straight_one(r: float, wide: float, over: bool) -> None:
    # The head is a disc whose half juts out; the other half is cut back to
    # the foot's middle.
    features = [*head([circle("h", 0, 0, 2 * (r + wide))], [circle("f", 0, 0, 2 * r)]),
                sketch("c", rect("c", -2 * r, -2 * r, 0, 2 * r), offset_mm=6.0),
                extrude("back", "c", 10.0, operation="cut")]
    assert hangs(features) == over


def test_a_rim_counts_where_it_comes_nearest_to_what_holds_it() -> None:
    # The head sits off centre: 0.1 mm wide on one side, 0.7 on the other.
    assert not hangs(head([circle("h", 0.3, 0, 20.8)], [circle("f", 0, 0, 20)]))
    # As far off, but nowhere nearer than 0.45 mm.
    assert hangs(head([circle("h", 0.1, 0, 21.1)], [circle("f", 0, 0, 20)]))


def off_centre(r: float, near: float, wide: float) -> list[dict[str, Any]]:
    """A round head on a foot of radius `r`: the ledge is `near` mm wide on
    one side and grows to `wide` mm on the other."""
    return head([circle("h", (wide - near) / 2.0, 0, 2.0 * r + near + wide)], [circle("f", 0, 0, 2.0 * r)])


@pytest.mark.parametrize(("r", "near", "wide"), [(128.0, 0.04, 2.84), (128.0, 0.04, 1.0), (90.0, 0.02, 2.0),
                                                 (140.0, 0.01, 1.0)])
def test_a_ledge_far_narrower_than_the_part_is_measured_whole(r: float, near: float, wide: float) -> None:
    # The mesh of so large a part may stray by more than the ledge is wide at
    # its narrow side. Its two rims then cross, and the mesher leaves the face
    # empty but for a triangle.
    assert hangs(off_centre(r, near, wide))


def test_a_ledge_the_mesh_leaves_open_still_counts(monkeypatch: pytest.MonkeyPatch) -> None:
    # Nothing says how wide a face is that has no triangles.
    monkeypatch.setattr(skin, "FINER_TRIES", 1)
    assert hangs(off_centre(128.0, 0.04, 2.84))


def test_a_ledge_held_at_both_ends_is_no_long_bridge() -> None:
    def groove(deep: float) -> list[dict[str, Any]]:
        # A pocket in the front, 30 mm wide: its roof is held at its back and
        # at both ends.
        return block(sketch("g", rect("g", 5, 5, 35, 20), plane="XZ"), extrude("g", "g", deep, operation="cut"))
    assert found(checked(groove(0.8))) == {}
    assert checked(groove(0.8))["bridge"]["longest_mm"] is None
    wider = checked(groove(0.9))
    assert found(wider) == {"bridge": ["g.side[g_back]"]}
    assert wider["bridge"]["longest_mm"] == pytest.approx(30.0)


def test_a_steep_side_counts_by_how_far_it_reaches_out() -> None:
    # A flare of 60 degrees, 0.4 and 0.6 mm high: 0.69 and 1.04 mm wide.
    def flare(high: float) -> list[dict[str, Any]]:
        lean = high * math.tan(math.radians(60.0))
        points = [(0, 0), (20, 0), (20, 5), (20 + lean, 5 + high), (20 + lean, 12), (0, 12)]
        return [sketch("s", outline("e", points), plane="XZ"), extrude("bar", "s", 15.0)]
    assert not hangs(flare(0.4))
    assert checked(flare(0.4))["overhang"]["angle_deg"] == 0.0
    assert found(checked(flare(0.6))) == {"overhang": ["bar.side[e2]"]}


def test_a_wide_roof_near_what_holds_it_at_every_corner_is_no_ledge() -> None:
    # A chimney 2 mm across goes up from the middle of a ceiling of 12 mm: no
    # corner of the ceiling's mesh lies in the middle of it.
    def room(size: float) -> list[dict[str, Any]]:
        half = size / 2
        return [sketch("s", rect("e", -20, -20, 20, 20)), extrude("block", "s", 20.0),
                sketch("r", rect("r", -half, -half, half, half)), extrude("room", "r", 10.0, operation="cut"),
                *[f for k, (x, y) in enumerate([(half, 0), (-half, 0), (0, half), (0, -half)]) for f in (
                    sketch(f"n{k}", [circle("n", x, y, 1.5)]), extrude(f"notch{k}", f"n{k}", 30.0, operation="cut"))]]
    answer = checked(room(12.0))
    # Four notches in its walls leave no way across that is held all along,
    # but every edge that hangs free is near a wall.
    assert "room.end" in {face for faces in found(answer).values() for face in faces}


def test_a_groove_counts_by_its_middle() -> None:
    # Every corner of the top of the groove lies on its walls. Those stand on
    # a ceiling that nothing holds, 0.3 mm lower, so the top is no ledge but
    # goes across from wall to wall.
    points = [(0, 0), (20, 0), (20, 10), (24, 10), (24, 10.3), (25.2, 10.3), (25.2, 10), (30, 10), (30, 14), (0, 14)]
    answer = checked([sketch("s", outline("e", points), plane="XZ"), extrude("bar", "s", 15.0)])
    assert found(answer) == {"overhang": ["bar.side[e2]"], "island": ["bar.side[e6]"]}
    assert answer["bridge"]["longest_mm"] == pytest.approx(1.2)


@pytest.mark.parametrize(("apart", "over"), [(1.8, False), (2.4, True)])
def test_a_ceiling_over_many_posts_counts_by_how_far_it_is_from_the_next(apart: float, over: bool) -> None:
    # 144 posts, 1 mm wide. Between four of them the ceiling is 0.77 or 1.2 mm
    # from the nearest.
    end = 11 * apart + 0.5
    posts = [circle(f"c{i}_{j}", i * apart, j * apart, 1.0) for i in range(12) for j in range(12)]
    features = [sketch("b", rect("b", -1, -1, end + 1, end + 1)), extrude("base", "b", 2.0),
                sketch("p", posts, offset_mm=2.0), extrude("posts", "p", 3.0, operation="add"),
                sketch("t", rect("t", -0.5, -0.5, end, end), offset_mm=5.0),
                extrude("top", "t", 2.0, operation="add")]
    assert hangs(features) == over


@pytest.mark.parametrize(("deep", "hole"), [(0.6, False), (0.8, False), (0.81, True), (3.0, True)])
def test_a_round_badge_cut_into_a_wall_counts_by_its_depth(deep: float, hole: bool) -> None:
    # A round logo, 15 mm across, engraved into the front of a standing block.
    badge = block(sketch("b", [circle("rim", 20, 15, 15)], plane="XZ"),
                  extrude("badge", "b", deep, operation="cut"))
    answer = checked(badge)
    assert found(answer) == ({"horizontal_hole": ["badge.side[rim]"]} if hole else {})
    assert answer["overhang"]["angle_deg"] <= 45.0 + 1e-6
    # The hole in the middle of a shallow seat is still judged by itself.
    seat = checked([*badge, *bore("bore", [circle("h", 20, 15, 8)])])
    assert set(found(seat)["horizontal_hole"]) == {"bore.side[h]", *(["badge.side[rim]"] if hole else [])}


def test_what_starts_in_mid_air_stays_an_island_however_small() -> None:
    drop = block(*bore("tunnel", rect("t", 5, -1, 14, 20)),
                 sketch("b", [circle("c", 10, -10, 0.5)], offset_mm=19.5), extrude("drop", "b", 5.0, "add"))
    assert found(checked(drop)) == {"island": ["drop.start"]}


@pytest.mark.parametrize(("high", "over"), [(0.1, True), (0.25, True), (0.3, False), (1.0, False)])
def test_ledges_like_stairs_count_together_when_they_are_steeper_than_45_degrees(high: float, over: bool) -> None:
    # Six steps, each 0.3 mm out.
    points = [(0.0, 0.0), (20.0, 0.0)]
    for k in range(6):
        points += [(20 + 0.3 * k, 5 + high * k), (20 + 0.3 * (k + 1), 5 + high * k)]
    points += [(20 + 0.3 * 6, 15), (0, 15)]
    straight = [sketch("s", outline("e", points), plane="XZ"), extrude("bar", "s", 15.0)]
    assert hangs(straight) == over
    assert hangs(turned(points)) == over
    if over:
        # The first two, 0.6 mm wide together, still print by themselves.
        assert "bar.side[e2]" not in found(checked(straight))["overhang"]
        assert "bar.side[e4]" not in found(checked(straight))["overhang"]
        assert "bar.side[e12]" in found(checked(straight))["overhang"]


def test_a_narrow_ledge_takes_no_support_and_costs_no_points() -> None:
    narrow, wide = (way(ways(head(rect("h", 0, 0, 40 + w, 20), rect("f", 0, 0, 40, 20))), "+Z") for w in (0.8, 1.5))
    assert (narrow["support_mm3"], narrow["overhang_deg"]) == (0.0, 0.0)
    assert wide["support_mm3"] == pytest.approx(1.5 * 20 * 6, rel=0.05)
    assert wide["overhang_deg"] == pytest.approx(90.0)
