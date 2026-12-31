"""Snap fits, dovetails and joints for split parts at an interface (F-118,
F-503, F-507): the core gives both sides the same places and the way each one
points, and the two parts have to go together there."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_apart import X, Y, Z, stops
from test_collide import at, found
from test_cutout import cut, size
from test_holes_patterns import linear, where
from test_rebuild import extrude, main, part, rect, sketch
from test_rebuild import stops as refused
from test_snap_fits import FILLET, LEAD, LENGTH, THICK, UNDERCUT, WIDTH

from acw_geometry.rebuild import rebuild_part

Features = list[dict[str, Any]]
Place = tuple[str, float, float, float]

# The interface's plane is the top of the lower part, 20 mm over its bottom,
# and the bottom of the upper one, which stands there.
LOWER: dict[str, Any] = {"origin_mm": [0.0, 0.0, 20.0], "x": X, "normal": Z}
UPPER: dict[str, Any] = {**LOWER, "origin_mm": [0.0, 0.0, 0.0]}
ON_TOP = at(z=20.0)

# A box of 40 x 30 x 20 mm with walls of 2 mm, and its lid.
BOX = [sketch("outside", rect("e", -20, -15, 20, 15)), extrude("box", "outside", 20.0),
       sketch("inside", rect("i", -18, -13, 18, 13), face="box.end"),
       extrude("room", "inside", 18.0, "cut", direction="reverse")]
LID = [sketch("outside", rect("e", -20, -15, 20, 15)), extrude("lid", "outside", 2.0)]
BLOCK = BOX[:2]
# A hook on each side: two against walls square to each other, one the other
# way round.
HOOKS: list[Place] = [("a", 18.0, 0.0, 0.0), ("b", 0.0, 13.0, 90.0), ("c", -18.0, 2.0, 180.0)]
BELOW, POCKET, FOOT = 14.6, 2.878, 1.35


def points(places: list[Place], behind: float = 0.0) -> list[dict[str, Any]]:
    return [{"id": pid, "toward_deg": toward, "at_mm": [
        u - behind * math.cos(math.radians(toward)), v - behind * math.sin(math.radians(toward))]}
            for pid, u, v, toward in places]


def hook(places: list[Place], **changed: Any) -> dict[str, Any]:
    return {"id": "snap", "type": "snap_fit", "body": "main", "end": "hook", "seat": UPPER,
            "on": {"face": "lid.start", "expect": "one"}, "length_mm": LENGTH, "width_mm": WIDTH,
            "undercut_mm": UNDERCUT, "thickness_mm": THICK, "root_fillet_mm": FILLET,
            "lead_mm": LEAD, "points": points(places, THICK / 2), **changed}


def catch(places: list[Place], **changed: Any) -> dict[str, Any]:
    return {"id": "snap", "type": "snap_fit", "body": "main", "end": "catch", "seat": LOWER,
            "on": {"face": "box.end", "expect": "one"}, "width_mm": WIDTH + 0.8,
            "length_mm": POCKET, "depth_mm": 1.6, "below_mm": BELOW, "foot_mm": FOOT,
            "points": points(places), **changed}


def volume(features: Features) -> float:
    return float(main(rebuild_part(part(*features)))["volume_mm3"])


def overlaps(lower: Features, upper: Features) -> list[dict[str, Any]]:
    """What the two parts have in each other. That their faces touch is where
    they meet."""
    return [one for one in found(lower, upper, ON_TOP, clearance_mm=0.0) if one["kind"] != "gap"]


def names(features: Features) -> set[str]:
    return set(main(rebuild_part(part(*features)))["names"])


def test_a_lid_s_hooks_spring_into_the_walls_of_its_box() -> None:
    box, lid = [*BOX, catch(HOOKS)], [*LID, hook(HOOKS)]
    assert overlaps(box, lid) == []
    # Without its catches, every hook stands in a wall.
    assert overlaps(BOX, lid)
    # Three pockets, and the edge cut back over each of them.
    taken = 3 * (WIDTH + 0.8) * (POCKET * 1.6 + FOOT * FOOT / 2)
    assert volume(BOX) - volume(box) == pytest.approx(taken, rel=1e-6)
    # The hooks bend, so the lid comes off upward, and only that way.
    assert stops(box, lid, ON_TOP, Z) == (True, False)


def test_the_faces_of_a_catch_are_those_of_one_in_the_wall_itself() -> None:
    made = part(*BOX, catch(HOOKS))
    top = 20.0 - BELOW
    assert where(made, "snap[a].side[back]") == pytest.approx((18.8, 0.0, top), abs=1e-6)
    assert where(made, "snap[a].side[front]") == pytest.approx((18.8, 0.0, top - POCKET), abs=1e-6)
    assert where(made, "snap[a].floor") == pytest.approx((19.6, 0.0, top - POCKET / 2), abs=1e-6)
    assert where(made, "snap[b].floor") == pytest.approx((0.0, 14.6, top - POCKET / 2), abs=1e-6)
    # Looking down along the wall with its normal up, left is this way.
    assert where(made, "snap[a].side[left]")[1] == pytest.approx(-(WIDTH + 0.8) / 2, abs=1e-6)
    edge = where(made, "snap[a].chamfer")
    assert edge == pytest.approx((18 + FOOT / 2, 0.0, 20 - FOOT / 2), abs=1e-6)


def test_a_wall_thinner_than_the_hook_gets_a_window() -> None:
    assert "snap[a].floor" in names([*BOX, catch(HOOKS[:1])])
    assert "snap[a].floor" not in names([*BOX, catch(HOOKS[:1], depth_mm=2.5)])


@pytest.mark.parametrize("place", [
    ("a", 17.0, 0.0, 0.0),  # beside its wall
    ("a", 18.0, 0.0, 180.0),  # turned away from it
    ("a", 18.0, 11.0, 0.0),  # in the corner, where the next wall begins
])
def test_a_catch_needs_a_flat_wall(place: Place) -> None:
    err = refused(part(*BOX, catch([place])))
    assert (err.code, err.feature, err.reference) == ("INVALID_INPUT", "snap", "box.end")
    assert "no flat wall stands at place 'a'" in str(err)


def test_a_wall_has_to_go_down_as_far_as_the_hook() -> None:
    err = refused(part(*BOX, catch(HOOKS[:1], below_mm=17.0)))
    assert "19.878 mm down" in str(err)


# ---- Sliding joints ----------------------------------------------------------

RUN = 16.0
GAP = 0.2
SLOPE = {"extend_mm": 1.0, "planes": [{"past_mm": 0.0, "falls": [0.0, 1.0]}]}
SLOT_SLOPE = {"extend_mm": 1.283, "planes": [{"past_mm": 0.283, "falls": [0.0, 1.0]}]}


def dovetail(end: str, places: list[Place], **changed: Any) -> dict[str, Any]:
    """A tail 6 mm wide at its face and 3 mm deep, or its slot with 0.2 mm of
    clearance."""
    tail = end == "tail"
    lean, sin = 1 / math.tan(math.radians(60)), math.sin(math.radians(60))
    neck = 6.0 if tail else 6.0 + 2 * GAP / sin
    depth = 3.0 if tail else 3.0 + GAP
    return {"id": "rail", "type": "dovetail", "body": "main", "end": end, "neck_mm": neck,
            "wide_mm": neck + 2 * depth * lean, "depth_mm": depth, "length_mm": RUN,
            "extend_mm": 0.0 if tail else GAP, "points": points(places),
            "seat": UPPER if tail else LOWER,
            "on": {"face": "lid.start" if tail else "box.end", "expect": "one"},
            **({} if tail else {"open": True}), **changed}


@pytest.mark.parametrize(("toward", "way", "across"), [(0.0, X, Y), (90.0, Y, X)])
def test_a_tail_slides_in_the_way_its_place_points(
        toward: float, way: list[float], across: list[float]) -> None:
    places = [("a", 0.0, 0.0, toward)]
    lower, upper = [*BLOCK, dovetail("slot", places)], [*LID, dovetail("tail", places)]
    assert overlaps(lower, upper) == []
    # The slot stops the tail that way, and lets it out again.
    assert stops(lower, upper, ON_TOP, way) == (False, True)
    assert stops(lower, upper, ON_TOP, across) == (True, True)
    assert stops(lower, upper, ON_TOP, Z) == (True, True)


def test_two_rails_have_their_faces_by_the_ids_of_their_places() -> None:
    places = [("a", 0.0, 8.0, 0.0), ("b", 0.0, -8.0, 180.0)]
    lower = [*BLOCK, dovetail("slot", places)]
    slots = part(*lower)
    # Each ends its clearance past the tail's end, and is open where it starts.
    assert where(slots, "rail[a].end")[0] == pytest.approx(RUN / 2 + GAP, abs=1e-6)
    assert where(slots, "rail[b].end")[0] == pytest.approx(-RUN / 2 - GAP, abs=1e-6)
    made = names(lower)
    assert {f"rail[{pid}].{role}" for pid in "ab"
            for role in ("floor", "side[left]", "side[right]", "end")} <= made
    assert not {"rail[a].start", "rail[b].start"} & made


def ridge(end: str, places: list[Place]) -> dict[str, Any]:
    """The ridge of a sliding joint's catch, 0.7 mm high, or its groove."""
    plug = end == "plug"
    deep, half = (0.7, 1.15) if plug else (0.9, 1.433)
    outline = [{"at_mm": [-half, 0.0]}, {"at_mm": [half, 0.0], "role": "side[front]"},
               {"at_mm": [half - deep, deep], "role": "top" if plug else "floor"},
               {"at_mm": [deep - half, deep], "role": "side[back]"}]
    return {"id": "rail_catch", "type": "split_joint", "body": "main", "end": end,
            "on": {"face": "lid.start" if plug else "box.end", "expect": "one"},
            "seat": UPPER if plug else LOWER, "outline": outline, "length_mm": 8.0,
            "extend_mm": 0.0 if plug else GAP, "points": points(places),
            **({"springs": True} if plug else {})}


def test_a_ridge_clicks_in_and_stops_nothing() -> None:
    rail, beside = [("a", 0.0, 6.0, 0.0)], [("a", -4.0, -6.0, 0.0)]
    lower = [*BLOCK, dovetail("slot", rail, sloped="end", slope=SLOT_SLOPE), ridge("socket", beside)]
    upper = [*LID, dovetail("tail", rail, sloped="end", slope=SLOPE), ridge("plug", beside)]
    assert overlaps(lower, upper) == []
    assert stops(lower, upper, ON_TOP, X) == (False, True)
    # One that does not spring, as at a cut that is glued, holds the parts.
    stiff = [*upper[:-1], {k: v for k, v in upper[-1].items() if k != "springs"}]
    assert stops(lower, stiff, ON_TOP, X) == (True, True)


def test_the_two_sides_of_a_place_point_the_same_way() -> None:
    """Though their faces look at each other: a ridge beside its rail on the
    left of one would be on the right of the other."""
    beside = [("a", -4.0, -6.0, 30.0)]
    lower = part(*BLOCK, ridge("socket", beside))
    upper = part(*LID, ridge("plug", beside))
    a, b = where(lower, "rail_catch[a].side[front]"), where(upper, "rail_catch[a].side[front]")
    towards = [(p[0] + 4.0, p[1] + 6.0) for p in (a, b)]
    for x, y in towards:
        assert math.degrees(math.atan2(y, x)) == pytest.approx(30.0, abs=1e-3)


@pytest.mark.parametrize("feature", [
    hook(HOOKS), dovetail("tail", [("a", 0.0, 0.0, 0.0)]), ridge("plug", [("a", 0.0, 0.0, 0.0)]),
])
def test_the_face_has_to_lie_in_the_interface_s_plane(feature: dict[str, Any]) -> None:
    lifted = {**feature, "seat": {**UPPER, "origin_mm": [0.0, 0.0, -0.5]}}
    err = refused(part(*LID, lifted))
    assert (err.code, err.reference) == ("INVALID_INPUT", "lid.start")
    assert "this face lies 0.5 mm from the interface" in str(err)
    rebuild_part(part(*LID, feature))


def test_a_pattern_copies_what_an_interface_places() -> None:
    row = linear("row", ["snap"], 2, 12.0)
    box = [*BOX, catch([("a", -6.0, 13.0, 90.0)]), row]
    lid = [*LID, hook([("a", -6.0, 13.0, 90.0)]), row]
    assert overlaps(box, lid) == []


def test_the_two_sides_can_be_tried_in_blocks_of_their_own() -> None:
    """The arm and its catch keep all of their length, and a rail is cut round
    its middle, though its slot runs on out of the part (F-506)."""
    rail = [("a", 0.0, 0.0, 0.0)]
    arm = size(cut(part(*LID, hook(HOOKS)), "snap", point="b"))
    wall = size(cut(part(*BOX, catch(HOOKS)), "snap", point="b"))
    assert arm[2] >= LENGTH and wall[2] >= BELOW + POCKET
    slot = size(cut(part(*BLOCK, dovetail("slot", rail)), "rail", point="a"))
    assert 6.0 < slot[1] < 30.0
