"""Holes that print without support (F-505): a roof in place of a round top,
and a sacrificial bridge over a counterbore."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane

from acw_geometry.checks import check
from acw_geometry.rebuild import rebuild_part, replay
from test_holes_patterns import PLATE_MM3, circle, drilled, hole, linear, mirror
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

# The core's limits for PLA on a P1S with its 0.4 mm nozzle.
HANG = {"max_deg": 45.0, "max_ledge_mm": 0.8, "min_gap_mm": 0.08}
CHECKS = {
    "overhang": HANG,
    "horizontal_hole": {**HANG, "max_d_mm": 6.35},
    "bridge": {**HANG, "max_span_mm": 10.0},
    "island": {"min_gap_mm": 0.08},
}
LAYER_MM = 0.2


def roof(d_mm: float, flat: bool = False, toward_deg: float = 90.0) -> list[dict[str, Any]]:
    """The outline the core draws for a hole with a roof (`shape::roofed`)."""
    r, k = d_mm / 2, d_mm / 2 * math.sqrt(0.5)
    ahead = (math.cos(math.radians(toward_deg)), math.sin(math.radians(toward_deg)))

    def at(right: float, up: float) -> list[float]:
        return [ahead[1] * right + ahead[0] * up, -ahead[0] * right + ahead[1] * up]

    half = r * (math.sqrt(2) - 1)
    ends = [at(half, r), at(-half, r)] if flat else [at(0.0, 2 * k)]
    return [{"at_mm": at(-k, k), "via_mm": at(0.0, -r), "role": "wall"},
            *({"at_mm": place, "role": "roof"} for place in [at(k, k), *ends])]


def roofed(feature: dict[str, Any], flat: bool = False, toward_deg: float = 90.0) -> dict[str, Any]:
    return {**feature, "outline": roof(feature["diameter_mm"], flat, toward_deg)}


def block() -> list[dict[str, Any]]:
    """A block of 40 x 20 x 40 mm, whose front `block.end` faces -Y with X
    and Z for its frame."""
    return [sketch("s", rect("e", -20, 0, 20, 40), plane="XZ"), extrude("block", "s", 20.0)]


def findings(*features: dict[str, Any]) -> dict[str, dict[str, Any]]:
    """What each check finds, for those that name a face."""
    answer = check({**part(*features), "checks": CHECKS})
    limits = {"overhang": ("angle_deg", 45.0), "horizontal_hole": ("widest_mm", 6.35),
              "bridge": ("longest_mm", 10.0)}
    return {name: found for name, found in answer.items()
            if name != "part" and found["faces"] and name in limits}


def faces(params: dict[str, Any], name: str) -> list[Any]:
    state, _ = replay(params)
    return list(state.bodies["main"].names.faces.get(name, []))


# ---- Roofs ----------------------------------------------------------------


@pytest.mark.parametrize("flat", [False, True])
def test_a_roof_keeps_the_hole_s_wall_at_its_size(flat: bool) -> None:
    """The fit of a teardrop hole is the one of the round hole: its wall is
    the same cylinder about the same axis, three quarters of the way round."""
    params = part(*block(), roofed(hole("bore", [("a", 3.0, 20.0)], 13.0, on="block.end"), flat))
    (wall,) = faces(params, "bore[a].wall")
    surface = BRepAdaptor_Surface(wall)
    assert surface.GetType() == GeomAbs_Cylinder
    assert surface.Cylinder().Radius() == pytest.approx(6.5, abs=1e-9)
    axis = surface.Cylinder().Axis().Location()
    assert (axis.X(), axis.Z()) == pytest.approx((3.0, 20.0), abs=1e-9)
    turn = surface.LastUParameter() - surface.FirstUParameter()
    assert turn == pytest.approx(1.5 * math.pi, abs=1e-9)
    # Its roof is flat sides alone.
    sides = faces(params, "bore[a].roof")
    assert len(sides) == (3 if flat else 2)
    assert all(BRepAdaptor_Surface(side).GetType() == GeomAbs_Plane for side in sides)
    # Every bit of the round hole is still cut, and the roof on top of it.
    r = 6.5
    area = 0.75 * math.pi * r * r + r * r
    if flat:
        area -= (r * (math.sqrt(2) - 1)) ** 2
    assert main(rebuild_part(params))["volume_mm3"] == pytest.approx(
        40 * 20 * 40 - area * 20, rel=1e-9)


def test_a_wide_hole_on_its_side_prints_with_a_roof_and_not_without() -> None:
    bore = hole("bore", [("a", 0.0, 20.0)], 13.0, on="block.end")
    found = findings(*block(), bore)
    assert list(found) == ["horizontal_hole"]
    assert found["horizontal_hole"]["faces"] == ["bore[a].wall"]
    assert findings(*block(), roofed(bore)) == {}
    # A flat top of 0.83 radii is a bridge of 5.4 mm.
    assert findings(*block(), roofed(bore, flat=True)) == {}
    # One that points to the side leaves the round top where it was.
    assert "horizontal_hole" in findings(*block(), roofed(bore, toward_deg=-90.0))


def test_a_flat_roof_wider_than_a_bridge_is_found_and_a_teardrop_is_not() -> None:
    bore = hole("bore", [("a", 0.0, 18.0)], 26.0, on="block.end")
    assert list(findings(*block(), roofed(bore, flat=True))) == ["bridge"]
    assert findings(*block(), roofed(bore)) == {}


def test_a_blind_hole_with_a_roof_has_a_floor() -> None:
    params = part(*block(),
                  roofed(hole("bore", [("a", 0.0, 20.0)], 8.0, 5.0, on="block.end")))
    names = main(rebuild_part(params))["names"]
    assert {n: c for n, c in names.items() if n.startswith("bore")} == {
        "bore[a].wall": 1, "bore[a].roof": 2, "bore[a].floor": 1}


def test_copies_of_a_hole_have_its_roof() -> None:
    bore = roofed(hole("bore", [("a", -10.0, 20.0)], 8.0, on="block.end"))
    row = main(rebuild_part(part(*block(), bore, linear("row", ["bore"], 2, 20.0))))["names"]
    assert row["row[1]/bore[a].roof"] == 2
    # A mirror across YZ keeps the roof up.
    twin = [*block(), bore, mirror("twin", ["bore"], {"plane": "YZ"})]
    assert main(rebuild_part(part(*twin)))["names"]["twin[1]/bore[a].roof"] == 2
    assert findings(*twin) == {}


def test_holes_of_one_feature_whose_roofs_meet_are_both_there() -> None:
    """Two holes with 1.5 mm between them, one above the other: the lower
    one's roof runs into the upper one."""
    two = hole("bore", [("a", 0.0, 15.0), ("b", 0.0, 24.5)], 8.0, on="block.end")
    round_ = main(rebuild_part(part(*block(), two)))
    assert round_["volume_mm3"] == pytest.approx(32000 - 2 * drilled(4.0, 20.0))
    body = main(rebuild_part(part(*block(), roofed(two))))
    names = {n: c for n, c in body["names"].items() if n.startswith("bore")}
    assert names == {"bore[a].wall": 1, "bore[a].roof": 2, "bore[b].roof": 2, "bore[b].wall": 2}
    assert body["volume_mm3"] < round_["volume_mm3"]
    # Round holes that overlap are both there too.
    near = hole("bore", [("a", 0.0, 15.0), ("b", 0.0, 20.0)], 8.0, on="block.end")
    body = main(rebuild_part(part(*block(), near)))
    assert body["names"]["bore[b].wall"] == 1
    # Two circles of 8 mm whose centres lie 5 mm apart share this much.
    lens = 2 * 16 * math.acos(5 / 8) - 2.5 * math.sqrt(64 - 25)
    assert body["volume_mm3"] == pytest.approx(
        32000 - 2 * drilled(4.0, 20.0) + lens * 20, rel=1e-9)


# ---- Sacrificial bridges --------------------------------------------------


def nut(bridge_mm: float | None = None) -> dict[str, Any]:
    """An M3 nut's pocket in the plate's underside, with its screw hole."""
    out = {**hole("nut", [("a", 0.0, 0.0)], 3.8, on="plate.start"), "kind": "captive_nut",
           "nut_flats_mm": 5.872, "nut_depth_mm": 2.4}
    return out if bridge_mm is None else {**out, "bridge_mm": bridge_mm}


def test_a_bridge_closes_the_screw_hole_over_a_nut() -> None:
    open_ = main(rebuild_part(part(*plate(), nut())))
    closed = main(rebuild_part(part(*plate(), nut(LAYER_MM))))
    assert closed["volume_mm3"] - open_["volume_mm3"] == pytest.approx(drilled(1.9, LAYER_MM))
    assert closed["names"]["nut[a].bridge"] == 1
    # The pocket keeps its six sides and one floor, now without a hole in it.
    assert closed["names"]["nut[a].nut"] == open_["names"]["nut[a].nut"] == 7
    assert closed["names"]["nut[a].wall"] == 1


def test_a_nut_s_pocket_in_the_underside_prints_with_a_bridge_and_not_without() -> None:
    found = findings(*plate(), nut())
    assert found["overhang"]["faces"] == ["nut[a].nut"]
    assert findings(*plate(), nut(LAYER_MM)) == {}


def test_a_bridge_closes_a_seat_s_opening() -> None:
    seat = {**hole("seat", [("a", 0.0, 0.0)], 8.0, 3.0, on="plate.start"),
            "kind": "bearing_seat", "opening_d_mm": 5.0}
    assert findings(*plate(), seat)["overhang"]["faces"] == ["seat[a].seat"]
    closed = [*plate(), {**seat, "bridge_mm": LAYER_MM}]
    body = main(rebuild_part(part(*closed)))
    assert body["names"]["seat[a].bridge"] == 1
    assert body["volume_mm3"] == pytest.approx(
        PLATE_MM3 - drilled(4.0, 3.0) - drilled(2.5, 3.0 - LAYER_MM))
    assert findings(*closed) == {}


def counterbore(**more: Any) -> dict[str, Any]:
    return {**hole("bore", [("a", 0.0, 0.0)], 6.5, 3.0, on="plate.start"), **more}


def test_a_counterbore_closes_the_hole_that_runs_on_over_its_floor() -> None:
    screw = hole("screw", [("a", 0.0, 0.0)], 3.8, on="plate.start")
    assert findings(*plate(), screw, counterbore())["overhang"]["faces"] == ["bore[a].floor"]
    closed = [*plate(), screw, counterbore(bridge_mm=LAYER_MM)]
    body = main(rebuild_part(part(*closed)))
    assert body["volume_mm3"] == pytest.approx(
        PLATE_MM3 - drilled(3.25, 3.0) - drilled(1.9, 3.0 - LAYER_MM))
    # One whole floor, though it was made in two pieces.
    assert body["names"]["bore[a].floor"] == 1
    assert body["names"]["bore[a].bridge"] == 1
    assert findings(*closed) == {}


def test_a_hole_drilled_into_a_counterbore_s_floor_starts_behind_its_bridge() -> None:
    screw = {**hole("screw", [("a", 0.0, 0.0)], 3.8, on="bore[a].floor"), "bridge_mm": LAYER_MM}
    closed = [*plate(), counterbore(), screw]
    body = main(rebuild_part(part(*closed)))
    assert body["names"]["screw[a].bridge"] == 1
    assert body["volume_mm3"] == pytest.approx(
        PLATE_MM3 - drilled(3.25, 3.0) - drilled(1.9, 3.0 - LAYER_MM))
    assert findings(*closed) == {}


def test_a_bridge_that_closes_nothing_is_refused() -> None:
    # The screw's hole comes later, and would cut the layer away.
    stopped = stops(part(*plate(), counterbore(bridge_mm=LAYER_MM),
                         hole("screw", [("a", 0.0, 0.0)], 3.8)))
    assert (stopped.code, stopped.feature) == ("INVALID_INPUT", "bore")
    assert "put this hole after that one" in stopped.detail
    # The part ends within the layer.
    thin = {**nut(LAYER_MM), "nut_depth_mm": 5.9}
    stopped = stops(part(*plate(), thin))
    assert "the part ends within that layer" in stopped.detail


def test_a_counterbore_that_is_open_at_its_side_takes_no_bridge() -> None:
    """The layer would stand out of the plate there."""
    def at(x: float, *more: dict[str, Any], bridge: bool = True) -> dict[str, Any]:
        bore = hole("bore", [("a", x, 0.0)], 6.5, 3.0, on="plate.start")
        return part(*plate(), hole("screw", [("a", x, 0.0)], 3.8, on="plate.start"), *more,
                    {**bore, "bridge_mm": LAYER_MM} if bridge else bore)
    assert main(rebuild_part(at(16.0)))["bbox_mm"]["max"][0] == 20.0
    main(rebuild_part(at(18.0, bridge=False)))
    stopped = stops(at(18.0))
    assert (stopped.code, stopped.feature) == ("INVALID_INPUT", "bore")
    assert "hole bore[a] is open at its side" in stopped.detail
    # So is one that a slot inside the plate runs into.
    slot = [{**sketch("t", rect("t", -20, 2, 20, 3)), "on": {"plane": "XY", "offset_mm": 2.0}},
            extrude("slot", "t", 3.0, "cut")]
    assert "is open at its side" in stops(at(0.0, *slot)).detail
    # And a copy that lands at the edge.
    params = at(0.0)
    params["features"].append(linear("row", ["screw", "bore"], 2, 18.0))
    stopped = stops(params)
    assert stopped.feature == "row" and "hole row[1]/bore[a] is open" in stopped.detail


def test_copies_of_a_counterbore_have_its_bridge() -> None:
    screw = hole("screw", [("a", -10.0, 0.0)], 3.8, on="plate.start")
    bore = {**hole("bore", [("a", -10.0, 0.0)], 6.5, 3.0, on="plate.start"),
            "bridge_mm": LAYER_MM}
    row = [*plate(), screw, bore, linear("row", ["screw", "bore"], 2, 20.0)]
    names = main(rebuild_part(part(*row)))["names"]
    assert names["row[1]/bore[a].bridge"] == 1
    assert findings(*row) == {}
    nuts = [*plate(), {**nut(LAYER_MM), "points": [{"id": "a", "at_mm": [-10.0, 0.0]}]},
            linear("row", ["nut"], 2, 20.0)]
    assert main(rebuild_part(part(*nuts)))["names"]["row[1]/nut[a].bridge"] == 1
    assert findings(*nuts) == {}


def test_a_bore_cut_from_a_sketch_has_a_roof_too() -> None:
    """The core sends a circle with a roof as an arc and lines."""
    corners = roof(13.0)
    sides = {"rim": (0, 1), "rim.right": (1, 2), "rim.left": (2, 0)}
    entities: list[dict[str, Any]] = []
    for name, (a, b) in sides.items():
        ends = {"from_mm": corners[a]["at_mm"], "to_mm": corners[b]["at_mm"]}
        entities.append({"id": name, "arc": {**ends, "through_mm": corners[0]["via_mm"]}}
                        if a == 0 else {"id": name, "line": ends})
    up = [{**e, kind: {key: [p[0], p[1] + 20.0] for key, p in e[kind].items()}}
          for e in entities for kind in ("arc", "line") if kind in e]
    cut = extrude("bore", "ring", 20.0, operation="cut")
    round_ = [*block(), sketch("ring", [circle("rim", 0.0, 20.0, 13.0)], plane="XZ"), cut]
    assert findings(*round_)["horizontal_hole"]["faces"] == ["bore.side[rim]"]
    drop = [*block(), sketch("ring", up, plane="XZ"), cut]
    names = main(rebuild_part(part(*drop)))["names"]
    assert {n for n in names if n.startswith("bore")} == {
        "bore.side[rim]", "bore.side[rim.left]", "bore.side[rim.right]"}
    assert findings(*drop) == {}
