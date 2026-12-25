"""Bearing seats whose shoulder is built in steps, so that it prints without
support when it faces down (F-505): two seats in one hub, one from each end."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Plane
from OCP.GProp import GProp_GProps
from test_holes_patterns import circle, hole, linear, mirror
from test_printable_holes import CHECKS, LAYER_MM, faces, findings
from test_rebuild import extrude, main, part, sketch, stops
from test_standard import standard

from acw_geometry.checks import check
from acw_geometry.query import query
from acw_geometry.rebuild import PAST_WALL_MM, rebuild_part

# What the core sends for a seat on the default fits of the P1S: the seat, its
# opening and its depth.
SEATS = {"623": (10.208, 8.8, 4.0), "694": (11.196, 10.35, 4.0), "625": (16.135, 13.697, 5.0),
         "698": (19.09, 17.05, 6.0)}
SEAT_MM, OPENING_MM, WIDE_MM = SEATS["625"]
# How far a step's sides reach into the opening, each side.
OVERLAP_MM = 0.02
M5 = {"bore_d_mm": 5.0, "outer_d_mm": 16.0, "width_mm": 5.0, "chamfer_mm": 0.3}


def seat(fid: str, on: str, size: str = "625", *, at: tuple[float, float] = (0.0, 0.0),
         steps: list[int] | None = None) -> dict[str, Any]:
    """A bearing's seat, with a shoulder in `steps` or a plain one."""
    seat_mm, opening_mm, wide_mm = SEATS[size]
    out = {**hole(fid, [("a", *at)], seat_mm, wide_mm, on=on), "kind": "bearing_seat",
           "opening_d_mm": opening_mm}
    if steps is None:
        return out
    return {**out, "bridge_mm": LAYER_MM,
            "bridge_steps": {"across_mm": opening_mm - 2 * OVERLAP_MM, "sides": steps}}


def hub(size: str = "625", high_mm: float | None = None) -> list[dict[str, Any]]:
    """A round hub standing on the plate, with 6 mm between its two seats."""
    seat_mm, _, wide_mm = SEATS[size]
    return [sketch("round", [circle("c", 0.0, 0.0, seat_mm + 8.0)]),
            extrude("hub", "round", high_mm or 2 * wide_mm + 6.0)]


def area(face: Any) -> float:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    return props.Mass()


def heights(params: dict[str, Any], name: str) -> list[float]:
    """How high the level faces named `name` lie, each height once."""
    found = set()
    for face in faces(params, name):
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() == GeomAbs_Plane:
            plane = surface.Plane()
            if abs(plane.Axis().Direction().Z()) > 0.5:
                found.add(round(plane.Location().Z(), 6))
    return sorted(found)


def cap(r: float, half: float) -> float:
    """What a line `half` from the middle cuts off a circle."""
    return r * r * math.acos(half / r) - half * math.sqrt(r * r - half * half)


# ---- Two seats in one hub --------------------------------------------------


def test_the_lower_of_two_plain_seats_hangs_over() -> None:
    found = findings(*hub(), seat("top", "hub.end"), seat("low", "hub.start"))
    assert found["overhang"]["faces"] == ["low[a].seat"]


@pytest.mark.parametrize("size", list(SEATS))
@pytest.mark.parametrize("low_first", [False, True])
def test_a_hub_with_a_seat_in_each_end_prints_without_support(size: str, low_first: bool) -> None:
    """In either order: the steps are cut out, so it does not matter that the
    other seat's opening ran through before."""
    both = [seat("top", "hub.end", size), seat("low", "hub.start", size, steps=[4, 8])]
    both = both[::-1] if low_first else both
    body = main(rebuild_part(part(*hub(size), *both)))
    names = body["names"]
    assert (names["low[a].wall"], names["low[a].seat"], names["top[a].seat"]) == (1, 4, 1)
    assert findings(*hub(size), *both) == {}


def test_both_seats_can_have_steps_and_a_mirror_copies_them() -> None:
    both = [seat("top", "hub.end", steps=[4, 8]), seat("low", "hub.start", steps=[4, 8])]
    copied = [both[0], mirror("m", ["top"], {"plane": "XY", "offset_mm": 8.0})]
    two = main(rebuild_part(part(*hub(), *both)))
    one = main(rebuild_part(part(*hub(), *copied)))
    assert one["volume_mm3"] == pytest.approx(two["volume_mm3"], rel=1e-9)
    assert one["names"]["m[1]/top[a].seat"] == 4
    assert findings(*hub(), *both) == findings(*hub(), *copied) == {}


def test_a_pattern_copies_the_steps() -> None:
    block = [sketch("s", [{"id": "e", "circle": {"centre_mm": [15.0, 0.0], "d_mm": 80.0}}]),
             extrude("hub", "s", 16.0)]
    body = main(rebuild_part(part(*block, seat("low", "hub.start", steps=[4, 8]),
                                  linear("p", ["low"], 2, 30.0))))
    assert body["names"]["p[1]/low[a].seat"] == body["names"]["low[a].seat"] == 4
    assert body["names"]["p[1]/low[a].bridge"] == body["names"]["low[a].bridge"]


# ---- The steps -------------------------------------------------------------


def test_the_shoulder_gets_narrower_layer_by_layer() -> None:
    """Over the seat a square is open, over that an octagon, then the round
    opening. The seat keeps its place and its size."""
    params = part(*hub(), seat("low", "hub.start", steps=[4, 8]))
    assert heights(params, "low[a].seat") == [WIDE_MM]
    # At the seat's height only where the square's corners go past its wall.
    assert heights(params, "low[a].bridge") == [WIDE_MM + n * LAYER_MM for n in range(3)]
    seat_r, r, half = SEAT_MM / 2, OPENING_MM / 2, OPENING_MM / 2 - OVERLAP_MM
    # Four pieces of a circle, between the square's sides and the seat's wall,
    # less what the opening takes from the middle of each.
    pieces = 4 * cap(seat_r, half)
    assert sum(map(area, faces(params, "low[a].seat"))) == pytest.approx(
        pieces - 4 * cap(r, half), rel=1e-9)
    # What the steps take from a plain shoulder is what lies outside the
    # round opening in the corners of the square and of the octagon.
    reach = seat_r + PAST_WALL_MM
    corners = math.pi * reach**2 - 4 * cap(reach, half) - (math.pi * r * r - 4 * cap(r, half))
    corners += 8 * half * half * math.tan(math.pi / 8) - (math.pi * r * r - 8 * cap(r, half))
    plain = main(rebuild_part(part(*hub(), seat("low", "hub.start"))))["volume_mm3"]
    assert main(rebuild_part(params))["volume_mm3"] == pytest.approx(
        plain - LAYER_MM * corners, abs=1e-6)


def test_a_fine_nozzle_takes_a_third_step() -> None:
    """What is left hanging over the last step of a 698's seat is 0.65 mm wide
    after an octagon and 0.16 mm after a polygon of sixteen sides. A nozzle of
    0.2 mm prints 0.4 mm of it."""
    fine = {"overhang": {**CHECKS["overhang"], "max_ledge_mm": 0.4, "max_rim_mm": 0.2}}

    def hangs(sides: list[int]) -> list[str]:
        low = seat("low", "hub.start", "698", steps=sides)
        return check({**part(*hub("698"), low), "checks": fine})["overhang"]["faces"]

    assert hangs([4, 8]) == ["low[a].bridge"]
    assert hangs([4, 8, 16]) == []


# ---- Names -----------------------------------------------------------------


@pytest.mark.parametrize("steps", [None, [4, 8]])
def test_a_bearing_stands_on_the_seat_as_one_face(steps: list[int] | None) -> None:
    """The seat is made in four pieces and stays one face for a reference, so
    what stands on it stays when the shoulder gets its steps."""
    bearing = standard("b", "bearing", M5, {"hole": "low"},
                       {"face": "low[a].seat", "expect": "one"})
    result = rebuild_part(part(*hub(), seat("low", "hub.start", steps=steps), bearing))
    box = result["standard_parts"]["b"]["bbox_mm"]
    assert (box["min"][2], box["max"][2]) == pytest.approx((0.0, 5.0), abs=1e-6)


def test_the_reference_report_counts_the_seat_as_one_face() -> None:
    """The core compares the report with that of the last rebuild, and would
    say that the bearing's seat moved when only the steps are new (F-106)."""
    bearing = standard("b", "bearing", M5, {"hole": "low"},
                       {"face": "low[a].seat", "expect": "all"})

    def report(steps: list[int] | None, *later: dict[str, Any]) -> list[dict[str, Any]]:
        params = part(*hub(), seat("low", "hub.start", steps=steps), *later, bearing)
        return [r for r in rebuild_part(params)["references"] if r["reference"] == "low[a].seat"]

    plain = report(None)
    assert plain == [{"feature": "b", "reference": "low[a].seat", "faces": 1, "kind": "plane",
                      "facing": [0.0, 0.0, -1.0]}]
    assert report([4, 8]) == plain
    # So does the list of faces, which the model takes its references from.
    listed = query({**part(*hub(), seat("low", "hub.start", steps=[4, 8])),
                    "measure": {"what": "faces"}})
    assert [f["faces"] for f in listed["faces"] if f["name"] == "low[a].seat"] == [1]
    # Split further by a later cut, it is more than the one face it was.
    split = report([4, 8], sketch("s", [circle("e", 7.5, 0.0, 1.6)]),
                   extrude("slot", "s", 16.0, "cut"))
    assert split == [{**plain[0], "faces": 5}]


def test_a_seat_that_a_later_cut_splits_further_is_ambiguous() -> None:
    slot = [sketch("s", [{"id": "e", "circle": {"centre_mm": [7.5, 0.0], "d_mm": 0.6}}]),
            {**extrude("slot", "s", 16.0, "cut")}]
    params = part(*hub(), seat("low", "hub.start", steps=[4, 8]), *slot,
                  sketch("on", [circle("c", 7.4, 1.5, 0.2)], face="low[a].seat"))
    assert main(rebuild_part(params))["names"]["low[a].seat"] == 4
    wide = [sketch("s", [{"id": "e", "circle": {"centre_mm": [7.5, 0.0], "d_mm": 1.6}}]), slot[1]]
    params["features"][3:5] = wide
    refused = stops(params)
    assert (refused.code, refused.reference) == ("REF_AMBIGUOUS", "low[a].seat")


def test_the_seat_keeps_its_diameter_and_its_depth() -> None:
    params = part(*hub(), seat("low", "hub.start", steps=[4, 8]))
    answer = query({**params, "measure": {"what": "diameter",
                                          "refs": [{"face": "low[a].wall"}]}})
    assert answer == {"diameter_mm": SEAT_MM, "depth_mm": WIDE_MM}


# ---- What is refused -------------------------------------------------------


def test_a_shoulder_thinner_than_its_steps_is_refused() -> None:
    """Two seats back to back leave 0.3 mm between them, and the steps take
    0.4 mm."""
    refused = stops(part(*hub(high_mm=2 * WIDE_MM + 0.3), seat("top", "hub.end"),
                         seat("low", "hub.start", steps=[4, 8])))
    assert refused.code == "INVALID_INPUT"
    assert "hole low[a] has no room for its steps, which are 0.40 mm high" in refused.detail


def test_two_seats_with_steps_need_room_for_both() -> None:
    """Each takes 0.4 mm, and 0.6 mm are left between them."""
    refused = stops(part(*hub(high_mm=2 * WIDE_MM + 0.6), seat("top", "hub.end", steps=[4, 8]),
                         seat("low", "hub.start", steps=[4, 8])))
    assert "hole low[a] has no room for its steps, which are 0.40 mm high, or twice that where " \
        "a seat on its other side has steps too" in refused.detail


def test_a_copy_of_a_seat_needs_room_for_its_steps() -> None:
    """The plate is 16 mm thick where the seat is made and leaves 0.2 mm over
    the seat where the pattern puts its copy. The same for a mirror."""
    block = [sketch("s", [{"id": "e", "circle": {"centre_mm": [15.0, 0.0], "d_mm": 80.0}}]),
             extrude("hub", "s", 16.0),
             sketch("p", [circle("c", 30.0, 0.0, 24.0)], face="hub.end"),
             extrude("pocket", "p", 16.0 - WIDE_MM - 0.2, "cut", "reverse")]
    low = seat("low", "hub.start", steps=[4, 8])
    refused = stops(part(*block, low, linear("again", ["low"], 2, 30.0)))
    assert (refused.code, refused.feature) == ("INVALID_INPUT", "again")
    assert "hole again[1]/low[a] has no room for its steps" in refused.detail

    thin = hub(high_mm=2 * WIDE_MM + 0.5)
    middle = {"plane": "XY", "offset_mm": WIDE_MM + 0.25}
    refused = stops(part(*thin, low, mirror("m", ["low"], middle)))
    assert (refused.code, refused.feature) == ("INVALID_INPUT", "m")
    assert "hole m[1]/low[a] has no room for its steps" in refused.detail


@pytest.mark.parametrize(("steps", "says"), [
    (None, "bridge_steps gives each step's sides"),
    ({"across_mm": 13.0, "sides": []}, "bridge_steps gives each step's sides"),
    ({"across_mm": 13.0, "sides": [6]}, "bridge_steps gives each step's sides"),
    ({"sides": [4]}, "across_mm must be a length above zero"),
    ({"across_mm": 13.0, "sides": [8]}, "the first step must be a square"),
    ({"across_mm": 11.0, "sides": [4]}, "the first step must be a square"),
    ({"across_mm": OPENING_MM, "sides": [4]}, "a step must be narrower than the opening"),
])
def test_steps_that_would_not_print_are_refused(steps: Any, says: str) -> None:
    low = {**seat("low", "hub.start"), "bridge_mm": LAYER_MM}
    if steps is not None:
        low["bridge_steps"] = steps
    refused = stops(part(*hub(), low))
    assert refused.code == "INVALID_INPUT"
    assert says in refused.detail
