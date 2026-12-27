"""A side of an interface (F-118): the core gives the points and the outline
in the interface's own space, with where that lies in the part, and the
worker puts them on the face."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_holes_patterns import circle, hole, where
from test_joints import pin
from test_rebuild import extrude, main, part, plate, sketch, stops

from acw_geometry.rebuild import rebuild_part

COS, SIN = math.cos(math.radians(30)), math.sin(math.radians(30))
# The interface's middle is 2 mm over the plate's top at (5, 3), and it is
# turned by 30 degrees.
UP: dict[str, Any] = {"origin_mm": [5.0, 3.0, 8.0], "x": [COS, SIN, 0.0], "normal": [0.0, 0.0, 1.0]}
# The same place seen from the part that comes from above.
DOWN: dict[str, Any] = {**UP, "normal": [0.0, 0.0, -1.0]}
AT = [("a", 4.0, 0.0), ("b", 0.0, 4.0)]


def seated(feature: dict[str, Any], seat: dict[str, Any] | None = None) -> dict[str, Any]:
    return {**feature, "seat": seat or UP}


@pytest.mark.parametrize(("seat", "side"), [(UP, 1.0), (DOWN, -1.0)])
@pytest.mark.parametrize(("feature", "face"), [
    (hole("f", AT, 3.4), "wall"),
    (hole("f", AT, 3.4, on="plate.start"), "wall"),
    (pin("f", "hole", AT, 3.0, 4.0), "wall"),
    (pin("f", "pin", AT, 3.0, 4.0), "outer"),
])
def test_the_points_lie_where_the_interface_does(
        seat: dict[str, Any], side: float, feature: dict[str, Any], face: str) -> None:
    """On either face of the plate, however far that is from the interface,
    and whichever way it faces."""
    made = part(*plate(), seated(feature, seat))
    a, b = (where(made, f"f[{pid}].{face}") for pid in "ab")
    assert a[:2] == pytest.approx((5 + 4 * COS, 3 + 4 * SIN), abs=1e-6)
    assert b[:2] == pytest.approx((5 - side * 4 * SIN, 3 + side * 4 * COS), abs=1e-6)


def test_a_face_that_looks_another_way_is_refused() -> None:
    for feature in (hole("f", AT, 3.4, on="plate.side[e_front]"),
                    pin("f", "pin", AT, 3.0, 4.0, on="plate.side[e_front]"),
                    sketch("f", [circle("o", 0.0, 0.0, 4.0)], face="plate.side[e_front]")):
        err = stops(part(*plate(), seated(feature)))
        assert (err.code, err.feature) == ("INVALID_INPUT", "f")
        assert "does not lie flat on this face" in str(err)


# The interface at the plate's own faces: the plate is 6 mm thick.
TOP: dict[str, Any] = {**UP, "origin_mm": [5.0, 3.0, 6.0]}
BOTTOM: dict[str, Any] = {**UP, "origin_mm": [5.0, 3.0, 0.0]}


@pytest.mark.parametrize("feature", [
    pin("f", "pin", AT, 3.0, 4.0),
    pin("f", "hole", AT, 3.0, 4.0),
    hole("f", AT, 3.4, depth_mm=4.0),
])
def test_what_would_not_reach_the_other_part_is_refused(feature: dict[str, Any]) -> None:
    """The other part is under the plate, so its top looks away: also with a
    washer's thickness between the two."""
    for seat in (BOTTOM, {**DOWN, "origin_mm": [5.0, 3.0, -2.0]}):
        err = stops(part(*plate(), seated(feature, seat)))
        assert (err.code, err.feature, err.reference) == ("INVALID_INPUT", "f", "plate.end")
        assert "looks away from the other part" in str(err)
    # From the face at the interface it does, and so does one that runs through.
    near = {**feature, "on": {**feature["on"], "face": "plate.start"}}
    rebuild_part(part(*plate(), seated(near, BOTTOM)))
    rebuild_part(part(*plate(), seated(feature, TOP)))
    rebuild_part(part(*plate(), seated(hole("f", AT, 3.4), BOTTOM)))


def test_a_tongue_goes_past_the_interface() -> None:
    """Its end lies 1 mm beyond the interface and still meets the other part."""
    tongue = [sketch("s", [circle("o", 5.0, 3.0, 16.0)], face="plate.end"),
              extrude("tongue", "s", 1.0, "add")]
    pins = {**pin("f", "pin", AT, 3.0, 4.0), "on": {"face": "tongue.end", "expect": "one"}}
    made = part(*plate(), *tongue, seated(pins, TOP))
    assert where(made, "f[a].top")[2] == pytest.approx(11.0, abs=1e-6)


def test_a_point_off_the_face_is_refused_there() -> None:
    far = {**UP, "origin_mm": [19.0, 3.0, 8.0]}
    err = stops(part(*plate(), seated(hole("f", AT, 3.4), far)))
    assert "point 'a'" in str(err)
    assert "lies off the face" in str(err)


# A 6 x 4 mm outline with one round corner.
OUTLINE: list[dict[str, Any]] = [
    {"id": "o.south", "line": {"from_mm": [-3.0, -2.0], "to_mm": [3.0, -2.0]}},
    {"id": "o.east", "line": {"from_mm": [3.0, -2.0], "to_mm": [3.0, 1.0]}},
    {"id": "o.north_east", "arc": {
        "from_mm": [3.0, 1.0], "through_mm": [2 + math.sqrt(0.5), 1 + math.sqrt(0.5)],
        "to_mm": [2.0, 2.0]}},
    {"id": "o.north", "line": {"from_mm": [2.0, 2.0], "to_mm": [-3.0, 2.0]}},
    {"id": "o.west", "line": {"from_mm": [-3.0, 2.0], "to_mm": [-3.0, -2.0]}},
]


@pytest.mark.parametrize(("seat", "side"), [(UP, 1.0), (DOWN, -1.0)])
@pytest.mark.parametrize("on", [{"face": "plate.end"}, {"plane": "XY", "offset_mm": 6.0}])
def test_a_sketch_draws_the_outline_where_the_interface_lies(
        seat: dict[str, Any], side: float, on: dict[str, Any]) -> None:
    drawn = {**sketch("s", OUTLINE), "on": on}
    made = part(*plate(), seated(drawn, seat), extrude("pad", "s", 2.0, "add"))
    volume = main(rebuild_part(made))["volume_mm3"]
    pad = 6 * 4 - (1 - math.pi / 4)
    assert volume == pytest.approx(40 * 20 * 6 + 2 * pad, rel=1e-9)
    # Its sides keep the outline's names, and stand where it lies.
    u, v = 3.0, side * -0.5
    east = where(made, "pad.side[o.east]")
    assert east == pytest.approx((5 + u * COS - v * SIN, 3 + u * SIN + v * COS, 7.0), abs=1e-6)


def test_a_round_outline_is_a_circle() -> None:
    made = part(*plate(), seated(sketch("s", [circle("o", 0.0, 0.0, 5.0)], face="plate.end")),
                extrude("pad", "s", 2.0, "add"))
    assert main(rebuild_part(made))["volume_mm3"] == pytest.approx(
        40 * 20 * 6 + 2 * math.pi * 2.5**2, rel=1e-9)
    assert where(made, "pad.side[o]") == pytest.approx((5.0, 3.0, 7.0), abs=1e-6)


def test_a_moved_interface_is_no_kept_result() -> None:
    """The points are the same: only the seat says that the holes moved."""
    first = part(*plate(), seated(hole("f", AT, 3.4)))
    moved = part(*plate(), seated(hole("f", AT, 3.4), {**UP, "origin_mm": [0.0, 3.0, 8.0]}))
    assert where(first, "f[a].wall")[0] - where(moved, "f[a].wall")[0] == pytest.approx(5.0)
