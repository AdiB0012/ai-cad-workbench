"""`rebuild_part` and `check` with spur gears (F-410).

The rules engine draws the teeth, so these tests take the outlines of the
golden project `gears`: the 48 pitch spur gear with 80 teeth and the pinion
with 20. What a tooth looks like is tested where it is drawn, in
`crates/acw-rules/src/gear/tests.rs`.
"""

from __future__ import annotations

import copy
import json
import math
from pathlib import Path
from typing import Any

import pytest
from test_checks import walls
from test_collide import at, pair
from test_rebuild import extrude, part, plate, rect, sketch, stops

from acw_geometry.checks import check
from acw_geometry.rebuild import rebuild_part

GEARS = Path(__file__).resolve().parents[2] / "golden" / "gears" / "requests"


def golden(name: str, feature: str) -> dict[str, Any]:
    request = json.loads((GEARS / f"{name}.json").read_text(encoding="utf-8"))
    return next(f for f in request["features"] if f["id"] == feature)


def gear(name: str = "spur", feature: str = "gear", **changed: Any) -> dict[str, Any]:
    """A golden gear, printed on XY without a bore, with some of it changed."""
    f = copy.deepcopy(golden(name, feature))
    for key in ("bore", "bought", "hash"):
        f.pop(key, None)
    f.update({"id": "g", "on": {"plane": "XY"}, "body": "main", "operation": "new",
              "turn_deg": 0.0, "offset_mm": 0.0, **changed})
    return f


def area(outline: dict[str, Any]) -> float:
    """What an outline of arcs encloses: the polygon through each arc's
    middle and end, and two thirds of the sagitta's strip on each half."""
    at = outline["from_mm"]
    total = 0.0
    for mx, my, x, y in outline["curves"]:
        chord = math.hypot(x - at[0], y - at[1])
        # Counter-clockwise, an arc that bulges to the right adds area.
        sagitta = ((mx - at[0]) * (y - at[1]) - (my - at[1]) * (x - at[0])) / chord
        total += (at[0] * y - at[1] * x) / 2 + sagitta * chord * 2 / 3
        at = [x, y]
    return total


def built(*features: dict[str, Any]) -> dict[str, Any]:
    return rebuild_part(part(*features))


def test_a_gear_is_its_outline_times_its_width() -> None:
    f = gear()
    body = built(f)["bodies"]["main"]
    assert body["solids"] == 1
    assert body["volume_mm3"] == pytest.approx(area(f["outline"]) * 6.0, rel=1e-4)
    assert body["bbox_mm"]["size"] == pytest.approx([f["tip_d_mm"]] * 2 + [6.0], abs=1e-3)
    assert body["names"] == {"g.start": 1, "g.end": 1, "g.teeth": len(f["outline"]["curves"])}


def test_a_gear_stands_where_it_is_put() -> None:
    f = gear("motor_mount", "pinion", at_mm=[30.0, 5.0], offset_mm=2.0, turn_deg=9.0, width_mm=8.0)
    box = built(f)["bodies"]["main"]["bbox_mm"]
    middle = [(low + high) / 2 for low, high in zip(box["min"], box["max"], strict=True)]
    assert middle == pytest.approx([30.0, 5.0, 6.0], abs=1e-3)
    # Turned by half a tooth, no tooth stands on the first axis any more.
    assert box["size"][0] < f["tip_d_mm"] - 0.05
    inward = built({**f, "reverse": True})["bodies"]["main"]["bbox_mm"]
    assert (inward["min"][2], inward["max"][2]) == pytest.approx((-6.0, 2.0))


def test_a_bore_is_round_and_a_flat_cuts_it_off() -> None:
    f = gear()
    solid = built(f)["bodies"]["main"]["volume_mm3"]
    round_ = built({**f, "bore": {"diameter_mm": 5.2}})["bodies"]["main"]
    assert solid - round_["volume_mm3"] == pytest.approx(math.pi * 2.6**2 * 6.0, rel=1e-4)
    assert round_["names"]["g.bore"] == 1
    assert "g.flat" not in round_["names"]
    flat = built({**f, "bore": {"diameter_mm": 5.2, "across_flat_mm": 4.7}})["bodies"]["main"]
    # The segment of the circle beyond the flat stays.
    half = math.acos((4.7 - 2.6) / 2.6)
    segment = 2.6**2 * (half - math.sin(half) * math.cos(half))
    assert flat["volume_mm3"] - round_["volume_mm3"] == pytest.approx(segment * 6.0, rel=1e-4)
    assert (flat["names"]["g.bore"], flat["names"]["g.flat"]) == (1, 1)


def test_a_flat_outside_the_bore_is_refused() -> None:
    err = stops(part(gear(bore={"diameter_mm": 5.0, "across_flat_mm": 5.0})))
    assert (err.code, err.feature) == ("INVALID_INPUT", "g")


def test_a_gear_joins_the_body_it_is_added_to() -> None:
    f = gear("motor_mount", "pinion", id="p", on={"face": "plate.end", "expect": "one"},
             operation="add", width_mm=8.0)
    alone = built({**f, "on": {"plane": "XY"}, "operation": "new"})["bodies"]["main"]["volume_mm3"]
    body = built(*plate(), f)["bodies"]["main"]
    base = built(*plate())["bodies"]["main"]["volume_mm3"]
    assert body["solids"] == 1
    assert body["volume_mm3"] == pytest.approx(base + alone, rel=1e-6)
    assert body["names"]["p.end"] == 1
    # Its first face lies on the plate and is gone.
    assert "p.start" not in body["names"]


def test_a_bought_gear_stands_beside_the_body() -> None:
    f = gear("motor_mount", "pinion", id="p", on={"face": "plate.end", "expect": "one"},
             bought=True, bore={"diameter_mm": 3.17})
    del f["body"], f["operation"]
    result = built(*plate(), f)
    assert result["bodies"]["main"]["volume_mm3"] == \
        pytest.approx(built(*plate())["bodies"]["main"]["volume_mm3"])
    names = result["standard_parts"]["p"]["names"]
    assert sorted(names) == ["p.bore", "p.end", "p.start", "p.teeth"]


def test_a_tooth_is_no_wall_and_the_rim_under_it_is() -> None:
    """A tooth is 0.4 mm wide at its tip, less than any wall may be: the core
    checks its size. The ring between the bore and the teeth is a wall."""
    f = gear()
    root = 2 * math.hypot(*f["outline"]["from_mm"])
    sound = walls([{**f, "bore": {"diameter_mm": 5.2}}])
    assert sound["min_wall"]["faces"] == []
    thin = walls([{**f, "bore": {"diameter_mm": root - 1.0}}])
    assert thin["min_wall"]["thinnest_mm"] == pytest.approx(0.5, abs=0.02)
    assert thin["min_wall"]["faces"] == ["g.bore", "g.teeth"]
    # A gear without a bore has no wall at all.
    assert walls([f])["min_wall"]["thinnest_mm"] is None


def test_a_wall_beside_a_gear_is_still_measured() -> None:
    fin = [sketch("s", rect("e", 60, 0, 10, 0.6)), extrude("fin", "s", 6.0, body="fin")]
    params = part(gear(), *fin)
    params["checks"] = {"min_wall": {"min_mm": 0.84, "max_lean_deg": 45.0}}
    assert check(params)["min_wall"]["thinnest_mm"] == pytest.approx(0.6)


def test_a_pair_at_its_distance_runs_free_with_the_backlash_between_the_teeth() -> None:
    """The gears of the ticket, 48 pitch with 20 and 80 teeth, at the centre
    distance of the formula: 26.4583 mm and what the backlash of 0.2 mm adds,
    `backlash / (2 tan 20 deg)`. A tooth of the pinion looks at a gap of the
    gear once the pinion is turned by half a tooth."""
    pinion = [gear("motor_mount", "pinion", id="p", turn_deg=9.0)]
    spur = [gear(id="s")]
    nominal = 25.4 / 48 * (20 + 80) / 2
    assert nominal == pytest.approx(26.4583, abs=1e-4)
    apart = nominal + 0.2 / (2 * math.tan(math.radians(20.0)))
    (free,) = pair(spur, pinion, at(apart), clearance_mm=0.5)["found"]
    assert free["kind"] == "gap"
    # The play is shared by both sides of a tooth, square to the flank.
    assert free["gap_mm"] == pytest.approx(0.1 * math.cos(math.radians(20.0)), abs=0.01)
    # The core knows a pair in mesh by the teeth on both sides, whichever of
    # the two is wider, and whether they are printed or bought.
    assert (free["a_faces"], free["b_faces"]) == (["s.teeth"], ["p.teeth"])
    metal = [gear("motor_mount", "pinion", id="p", turn_deg=9.0, width_mm=9.0, offset_mm=-1.0,
                  bought=True, bore={"diameter_mm": 3.17})]
    del metal[0]["body"], metal[0]["operation"]
    (free,) = pair(spur, metal, at(apart), clearance_mm=0.5)["found"]
    assert (free["a_faces"], free["b_faces"]) == (["s.teeth"], ["p.teeth"])
    # Pushed together by the play and a little more, they run into each other.
    (tight,) = pair(spur, pinion, at(nominal - 0.1), clearance_mm=0.5)["found"]
    assert tight["kind"] == "overlap"


def test_two_gears_on_one_shaft_look_at_each_other_with_their_ends() -> None:
    spur, pinion = [gear(id="s")], [gear("motor_mount", "pinion", id="p", offset_mm=6.3)]
    (over,) = pair(spur, pinion, at(0.0), clearance_mm=0.5)["found"]
    assert over["gap_mm"] == pytest.approx(0.3)
    assert (over["a_faces"], over["b_faces"]) == (["s.end"], ["p.start"])


def test_a_guard_round_a_bought_gear_is_too_near_and_does_not_hold_it() -> None:
    """A gear's bore is no nut's: walls all round its teeth are no hole that
    it sits in."""
    f = gear("motor_mount", "pinion", id="p", bought=True, bore={"diameter_mm": 3.17})
    del f["body"], f["operation"]
    inside = f["tip_d_mm"] + 0.6
    guard = [sketch("s", [{"id": n, "circle": {"centre_mm": [0, 0], "d_mm": d}}
                          for n, d in (("wall", inside + 4.0), ("room", inside))]),
             extrude("guard", "s", 8.0)]
    (near,) = pair(guard, [f], at(0.0), clearance_mm=0.5)["found"]
    assert near["gap_mm"] == pytest.approx(0.3, abs=0.01)
    assert "held" not in near
