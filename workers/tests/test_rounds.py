"""Holes, pins, round edges and the gap between two parts, measured as one
checks them with a caliper (F-109): `length`, `diameter`, `axis_distance`, a
`distance` to another part, and each part at its place."""

from __future__ import annotations

import math
from typing import Any

import pytest

from acw_geometry.query import QueryError, check, query
from test_blends import chamfer, fillet
from test_holes_patterns import circle, hole
from test_profiles import revolve
from test_query import drilled, face, measured, refused
from test_rebuild import extrude, part, plate, rect, sketch

UPRIGHT = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
# A quarter turn about X: what pointed up points along -Y.
ON_ITS_SIDE = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]

Features = list[dict[str, Any]]


def edge(one: str, other: str) -> dict[str, Any]:
    return {"edge": [one, other]}


def pose(x: float, y: float, z: float, rotation: list[list[float]] = UPRIGHT) -> dict[str, Any]:
    return {"rotation": rotation, "move_mm": [x, y, z]}


def between(what: str, features: Features, to: dict[str, Any], *refs: dict[str, Any],
            at: dict[str, Any] | None = None) -> dict[str, Any]:
    """`what` between a part and the one `to` holds, or itself at another place."""
    spec: dict[str, Any] = {"what": what, "to": to}
    if refs:
        spec["refs"] = list(refs)
    if at:
        spec["at"] = at
    assert check(spec) is None
    return query({**part(*features), "measure": spec})


def another(*features: dict[str, Any]) -> dict[str, Any]:
    return {**part(*features), "part": "another"}


def boss(d_mm: float, height_mm: float) -> Features:
    """A round boss in the middle of the plate's top."""
    return [*plate(), sketch("boss_sketch", [circle("c", 0, 0, d_mm)], face="plate.end"),
            extrude("boss", "boss_sketch", height_mm, "add")]


# ---- Edges ---------------------------------------------------------------


def test_the_length_of_a_straight_and_of_a_round_edge() -> None:
    assert measured("length", edge("plate.end", "plate.side[e_front]"))["length_mm"] == 40
    assert measured("length", edge("plate.side[e_front]", "plate.side[e_left]"))["length_mm"] == 6
    rim = measured("length", edge("plate.end", "h[a].wall"), features=drilled())
    assert rim["length_mm"] == pytest.approx(4 * math.pi)
    assert refused("length", face("plate.end")).code == "INVALID_INPUT"


# ---- Across and along ----------------------------------------------------


def test_a_hole_has_a_diameter_and_a_depth_from_its_wall_and_from_its_rim() -> None:
    through = {"diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(6)}
    assert measured("diameter", face("h[a].wall"), features=drilled()) == through
    for side in ("plate.end", "plate.start"):
        assert measured("diameter", edge(side, "h[a].wall"), features=drilled()) == through
    blind = [*plate(), hole("h", [("a", 3.0, 2.0)], 3.2, depth_mm=4.5)]
    assert measured("diameter", face("h[a].wall"), features=blind) == {
        "diameter_mm": pytest.approx(3.2), "depth_mm": pytest.approx(4.5)}


def test_a_pin_has_a_diameter_and_a_length() -> None:
    pin = {"diameter_mm": pytest.approx(5), "length_mm": pytest.approx(8)}
    assert measured("diameter", face("boss.side[c]"), features=boss(5, 8)) == pin
    assert measured("diameter", edge("boss.end", "boss.side[c]"), features=boss(5, 8)) == pin
    # What is at its foot and at its tip belongs to it, rounded or chamfered.
    for at_foot, at_tip in ((fillet, chamfer), (chamfer, fillet)):
        dressed = [*boss(5, 8),
                   at_foot("foot", [{"id": "f", **edge("plate.end", "boss.side[c]")}], 1.0),
                   at_tip("tip", [{"id": "t", **edge("boss.end", "boss.side[c]")}], 0.5)]
        assert measured("diameter", face("boss.side[c]"), features=dressed) == pin


@pytest.mark.parametrize("kind", ["fillet", "chamfer"])
def test_what_leads_into_a_hole_counts_for_its_depth(kind: str) -> None:
    rim = [{"id": "m", **edge("plate.end", "h[a].wall")}]
    mouth = fillet("mouth", rim, 0.8) if kind == "fillet" else chamfer("mouth", rim, 0.8)
    features = [*drilled(), mouth]
    assert measured("diameter", face("h[a].wall"), features=features) == {
        "diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(6)}
    # The mouth itself is as wide as it opens, and no wall ends there.
    assert measured("diameter", edge("plate.end", "mouth.face[m]"), features=features) == {
        "diameter_mm": pytest.approx(5.6)}


@pytest.mark.parametrize("between", [("mouth.face[m]", "h[a].wall"),
                                     ("plate.end", "mouth.face[m]")])
def test_a_rounding_beside_a_chamfer_counts_for_the_depth_too(between: tuple[str, str]) -> None:
    features = [*drilled(), chamfer("mouth", [{"id": "m", **edge("plate.end", "h[a].wall")}], 0.8),
                fillet("soft", [{"id": "s", **edge(*between)}], 0.5)]
    assert measured("diameter", face("h[a].wall"), features=features) == {
        "diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(6)}


@pytest.mark.parametrize("kind", ["fillet", "chamfer", "both"])
def test_the_edge_of_a_blind_holes_floor_counts_for_its_depth(kind: str) -> None:
    floor = [{"id": "f", **edge("h[a].floor", "h[a].wall")}]
    blind = [*plate(), hole("h", [("a", 3.0, 2.0)], 4.0, depth_mm=4.5),
             fillet("low", floor, 0.8) if kind == "fillet" else chamfer("low", floor, 0.8)]
    if kind == "both":
        blind.append(fillet("soft", [{"id": "s", **edge("h[a].floor", "low.face[f]")}], 0.3))
    assert measured("diameter", face("h[a].wall"), features=blind) == {
        "diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(4.5)}


def test_the_point_a_drill_leaves_does_not_count() -> None:
    # A bore 4 mm wide and 5 mm deep in a round block, with a cone below it.
    def line(name: str, start: list[float], end: list[float]) -> dict[str, Any]:
        return {"id": name, "line": {"from_mm": start, "to_mm": end}}

    corners = [[0, 0], [10, 0], [10, 12], [2, 12], [2, 7], [0, 6]]
    names = ["bottom", "outside", "top", "bore", "point", "axis"]
    turned = [sketch("half", [line(name, corners[i], corners[(i + 1) % 6])
                              for i, name in enumerate(names)], plane="XZ"),
              revolve("block", "half", {"axis": "Z", "reverse": False})]
    assert measured("diameter", face("block.side[bore]"), features=turned) == {
        "diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(5)}
    # The block around it is a pin 20 mm wide.
    assert measured("diameter", face("block.side[outside]"), features=turned) == {
        "diameter_mm": pytest.approx(20), "length_mm": pytest.approx(12)}


def test_a_cone_down_to_a_narrower_hole_does_not_count() -> None:
    # 4 mm wide for 5 mm, then a cone to a hole 2 mm wide that runs on.
    corners = [[1, 0], [10, 0], [10, 12], [2, 12], [2, 7], [1, 6]]
    names = ["bottom", "outside", "top", "bore", "step", "narrow"]
    turned = [sketch("half", [{"id": name, "line": {"from_mm": corners[i],
                                                    "to_mm": corners[(i + 1) % 6]}}
                              for i, name in enumerate(names)], plane="XZ"),
              revolve("block", "half", {"axis": "Z", "reverse": False})]
    assert measured("diameter", face("block.side[bore]"), features=turned) == {
        "diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(5)}
    # For the narrower hole the same cone is its mouth.
    assert measured("diameter", face("block.side[narrow]"), features=turned) == {
        "diameter_mm": pytest.approx(2), "depth_mm": pytest.approx(7)}


def test_what_goes_round_by_half_or_less_has_a_radius_only() -> None:
    rounded = [*plate(), fillet("corner", [
        {"id": "c", **edge("plate.side[e_front]", "plate.side[e_left]")}], 3.0)]
    stopped = refused("diameter", face("corner.face[c]"), features=rounded)
    assert stopped.code == "INVALID_INPUT" and "radius" in str(stopped)
    assert measured("radius", face("corner.face[c]"), features=rounded)["radius_mm"] \
        == pytest.approx(3)
    arc = edge("plate.end", "corner.face[c]")
    assert refused("diameter", arc, features=rounded).code == "INVALID_INPUT"
    assert measured("radius", arc, features=rounded)["radius_mm"] == pytest.approx(3)
    assert measured("length", arc, features=rounded)["length_mm"] == pytest.approx(1.5 * math.pi)
    for flat in (face("plate.end"), edge("plate.end", "plate.side[e_front]")):
        assert refused("diameter", flat).code == "INVALID_INPUT"


def test_a_fillet_in_pieces_is_still_no_hole() -> None:
    # Two notches cut the corner's rounding into three pieces, one above the other.
    corner = {**face("corner.face[c]"), "expect": "all"}
    notches = [feature for z in (1.0, 4.0) for feature in (
        sketch(f"at_{z:.0f}", rect("n", -21, -11, -14, -4), offset_mm=z),
        extrude(f"notch_{z:.0f}", f"at_{z:.0f}", 1.0, "cut"))]
    rounded = [*plate(), fillet("corner", [
        {"id": "c", **edge("plate.side[e_front]", "plate.side[e_left]")}], 3.0), *notches]
    assert measured("area", corner, features=rounded)["area_mm2"] == pytest.approx(6 * math.pi)
    stopped = refused("diameter", corner, features=rounded)
    assert stopped.code == "INVALID_INPUT" and "radius" in str(stopped)
    assert measured("radius", corner, features=rounded)["radius_mm"] == pytest.approx(3)


def test_a_hole_that_a_gap_cuts_in_two_is_measured_as_one() -> None:
    # A hinge: the hole runs through both cheeks, and the gap is part of its depth.
    hinge = [*plate(), sketch("gap_sketch", rect("g", -5, -10, 5, 10), face="plate.end"),
             extrude("gap", "gap_sketch", 4.0, "cut", "reverse"),
             hole("pivot", [("p", 0.0, -4.0)], 2.0, on="plate.side[e_left]")]
    assert refused("diameter", face("pivot[p].wall"), features=hinge).code == "REF_AMBIGUOUS"
    assert measured("diameter", face("pivot[p].wall", "all"), features=hinge) == {
        "diameter_mm": pytest.approx(2), "depth_mm": pytest.approx(40)}


# ---- Between axes --------------------------------------------------------


def test_the_distance_between_two_holes_and_along_each_axis() -> None:
    two = [*plate(), hole("h", [("a", -10.0, 3.0), ("b", 6.0, -9.0 + 3.0)], 3.4)]
    apart = {"distance_mm": pytest.approx(math.hypot(16, 9)),
             "along_mm": pytest.approx([16, 9, 0])}
    walls = face("h[a].wall"), face("h[b].wall")
    rims = edge("plate.end", "h[a].wall"), edge("plate.start", "h[b].wall")
    # Whichever comes first, and a rim stands for its hole, at either end.
    for refs in (walls, walls[::-1], rims, (rims[0], walls[1])):
        assert measured("axis_distance", *refs, features=two) == apart
    assert measured("distance", *walls, features=two)["distance_mm"] \
        == pytest.approx(math.hypot(16, 9) - 3.4)


def test_a_hole_is_measured_from_its_middle_to_a_side() -> None:
    from_left = {"distance_mm": pytest.approx(10), "along_mm": pytest.approx([10, 0, 0])}
    wall = face("h[a].wall")
    assert measured("axis_distance", wall, face("plate.side[e_left]"), features=drilled()) \
        == from_left
    side_edge = edge("plate.side[e_left]", "plate.side[e_front]")
    assert measured("axis_distance", side_edge, wall, features=drilled())["along_mm"] \
        == pytest.approx([10, 10, 0])


def test_axes_that_do_not_run_side_by_side_have_no_distance() -> None:
    crossed = [*drilled(), hole("across", [("b", 6.0, -3.0)], 2.0, on="plate.side[e_left]")]
    wall = face("h[a].wall")
    for refs, why in [((wall, face("across[b].wall")), "not parallel"),
                      ((wall, face("plate.end")), "does not run along"),
                      ((face("plate.start"), face("plate.end")), "neither has an axis")]:
        stopped = refused("axis_distance", *refs, features=crossed)
        assert stopped.code == "INVALID_INPUT" and why in str(stopped)


# ---- Two parts, and parts at their places ---------------------------------


def test_the_gap_between_two_parts_at_their_places() -> None:
    lid = another(*plate())
    # The lid stands 0.3 mm above the plate.
    above = between("distance", plate(), {"part": lid, "at": pose(5, 0, 6.3)})
    assert above == {"distance_mm": pytest.approx(0.3)}
    # Moving both parts alike changes nothing.
    assert between("distance", plate(), {"part": lid, "at": pose(105, 0, 16.3)},
                   at=pose(100, 0, 10))["distance_mm"] == pytest.approx(0.3)
    for touching in (6, 3):
        assert between("distance", plate(), {"part": lid, "at": pose(0, 0, touching)}) \
            == {"distance_mm": 0}
    # Without places both are where they were modeled.
    assert between("distance", plate(), {"part": lid}) == {"distance_mm": 0}


def test_a_part_inside_another_has_no_gap() -> None:
    # Its faces are 2 mm from the block's, but it is inside.
    block = [sketch("s", rect("e", -10, -10, 10, 10)), extrude("block", "s", 20.0)]
    seed = another(sketch("s", rect("e", -8, -8, 8, 8), offset_mm=2), extrude("seed", "s", 16.0))
    assert between("distance", block, {"part": seed}) == {"distance_mm": 0}


def test_faces_and_holes_of_two_parts_are_measured_where_they_stand() -> None:
    lid = another(*drilled())
    away = {"part": lid, "at": pose(12, 5, 8)}
    assert between("distance", drilled(), away, face("plate.end"), face("plate.start")) \
        == {"distance_mm": pytest.approx(2)}
    assert between("angle", drilled(), away, face("plate.end"), face("plate.start")) \
        == {"angle_deg": pytest.approx(180)}
    assert between("axis_distance", drilled(), away, face("h[a].wall"),
                   edge("plate.end", "h[a].wall")) \
        == {"distance_mm": pytest.approx(13), "along_mm": pytest.approx([12, 5, 0])}


def test_one_part_at_two_places_is_measured_between_them() -> None:
    # Two wheels on their sides: 430 mm between their axles.
    front, rear = (pose(x, 0, 30, ON_ITS_SIDE) for x in (215, -215))
    assert between("axis_distance", drilled(), {"at": rear}, face("h[a].wall"),
                   face("h[a].wall"), at=front) \
        == {"distance_mm": pytest.approx(430), "along_mm": pytest.approx([430, 0, 0])}


def test_a_part_at_its_place_is_measured_along_the_project_s_axes() -> None:
    def box(spec: dict[str, Any]) -> dict[str, Any]:
        assert check(spec) is None
        return query({**part(*drilled()), "measure": spec})["bbox_mm"]

    # The plate stands on edge, so its 20 mm go up and its 6 mm along Y.
    standing = pose(0, 0, 50, ON_ITS_SIDE)
    whole = box({"what": "bbox", "at": standing})
    assert whole["size"] == pytest.approx([40, 6, 20])
    assert whole["min"] == pytest.approx([-20, -6, 40])
    two = [*plate(), hole("h", [("a", -10.0, 3.0), ("b", 6.0, -6.0)], 3.4)]
    spec = {"what": "axis_distance", "at": standing,
            "refs": [face("h[a].wall"), face("h[b].wall")]}
    assert query({**part(*two), "measure": spec})["along_mm"] == pytest.approx([16, 0, 9])


def test_an_error_of_the_other_part_names_it() -> None:
    def stopped(to: dict[str, Any], *refs: dict[str, Any]) -> dict[str, Any]:
        with pytest.raises(QueryError) as caught:
            between("distance", plate(), to, *refs)
        return caught.value.data()

    top = face("plate.end")
    gone = stopped({"part": another(*plate())}, top, face("plate.nowhere"))
    assert (gone["code"], gone["part"], gone["reference"], gone["feature"]) \
        == ("REF_NOT_FOUND", "another", "plate.nowhere", None)
    broken = stopped({"part": another(*plate(), hole("h", [("a", 0, 0)], 2, on="lid.end"))})
    assert (broken["code"], broken["part"], broken["feature"]) == ("REF_NOT_FOUND", "another", "h")
    empty = stopped({"part": another(sketch("s", rect("e", 0, 0, 1, 1)))})
    assert (empty["code"], empty["part"]) == ("INVALID_INPUT", "another")
    # An error of the part the call is about names none, as for one part.
    assert "part" not in stopped({"part": another(*plate())}, face("plate.nowhere"), top)


@pytest.mark.parametrize(("spec", "why"), [
    ({"what": "length"}, "takes 1 references"),
    ({"what": "axis_distance", "refs": [{"face": "a"}]}, "takes 2 references"),
    ({"what": "distance"}, "takes 2 references"),
    ({"what": "distance", "to": {}, "refs": [{"face": "a"}]}, "takes 2 references"),
    ({"what": "angle", "to": {}}, "takes 2 references"),
    ({"what": "area", "to": {}}, "takes no to"),
    ({"what": "distance", "to": {"part": "plate"}}, "to.part is"),
    ({"what": "distance", "to": {"place": "a"}}, "to takes"),
    ({"what": "bbox", "at": {"move_mm": [0, 0, 0]}}, "at is a pose"),
    ({"what": "bbox", "at": pose(0, 0, math.nan)}, "at is a pose"),
    # Neither stretched nor mirrored.
    ({"what": "bbox", "at": pose(0, 0, 0, [[2, 0, 0], [0, 1, 0], [0, 0, 1]])}, "at is a pose"),
    ({"what": "bbox", "at": pose(0, 0, 0, [[-1, 0, 0], [0, 1, 0], [0, 0, 1]])}, "at is a pose"),
])
def test_a_measurement_the_core_would_never_send_is_refused(spec: Any, why: str) -> None:
    said = check(spec)
    assert said is not None and why in said
