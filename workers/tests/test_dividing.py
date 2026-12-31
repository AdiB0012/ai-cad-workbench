"""`cuts`: what a cut would do to a part that is too big for the plate (F-803)."""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import pytest
from test_closer import lofted
from test_component import SERVO, component
from test_cut_piece import cut, piece
from test_holes_patterns import circle, hole
from test_rebuild import extrude, part, plate, rect, sketch

from acw_geometry.query import QueryError, check, query
from acw_geometry.rebuild import rebuild_part

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
ANYWHERE: list[list[float | None]] = [[None, None], [None, None], [None, None]]


def asked(params: dict[str, Any], places: list[float], across: str = "X",
          between: list[list[float | None]] | None = None, **more: Any) -> dict[str, Any]:
    spec = {"what": "cuts", "across": across, "at_mm": places, "between_mm": between or ANYWHERE,
            "small_mm": 20.0, "clear_mm": 2.0, **more}
    assert check(spec) is None
    return dict(query({**params, "measure": spec})["cuts"])


def frame() -> dict[str, Any]:
    """A square ring of 60 x 40 x 5 mm, 10 mm wide."""
    return part(sketch("s", rect("o", -30.0, -20.0, 30.0, 20.0)), extrude("bar", "s", 5.0),
                sketch("t", rect("i", -20.0, -10.0, 20.0, 10.0)), extrude("gap", "t", 5.0, "cut"))


def test_a_cut_says_how_large_it_is_and_what_lies_on_each_side() -> None:
    found = asked(part(*plate()), [-5.0])
    assert found["box_mm"][0] == pytest.approx([-20.0, -10.0, 0.0])
    [one] = found["cuts"]
    assert one["area_mm2"] == pytest.approx(20.0 * 6.0)
    assert (one["islands"], one["lumps"]) == (1, [1, 1])
    before, after = one["boxes_mm"]
    assert before[1] == pytest.approx([-5.0, 10.0, 6.0])
    assert after[0] == pytest.approx([-5.0, -10.0, 0.0])


def test_a_ring_is_cut_in_two_islands_and_stays_together() -> None:
    [side, middle] = asked(frame(), [-25.0, 0.0])["cuts"]
    assert (side["islands"], side["lumps"]) == (1, [1, 1])
    assert (middle["islands"], middle["lumps"]) == (2, [1, 1])
    assert middle["area_mm2"] == pytest.approx(2 * 10.0 * 5.0)


def test_a_half_ring_falls_apart_at_its_tips() -> None:
    # Of the half ring from x = 0 on, a cut at 10 leaves two loose bars.
    half: list[list[float | None]] = [[0.0, None], [None, None], [None, None]]
    [one] = asked(frame(), [10.0], between=half)["cuts"]
    assert one["lumps"] == [2, 1]
    assert one["boxes_mm"][0][0][0] == pytest.approx(0.0)


def test_two_bodies_beside_each_other_are_no_looser_for_a_cut() -> None:
    # Two bars of 60 mm, as two bodies and as two lumps of one.
    first = [sketch("s", rect("o", -30.0, 0.0, 30.0, 10.0)), extrude("bar", "s", 5.0)]
    second = sketch("t", rect("i", -30.0, 20.0, 30.0, 30.0))
    for other in (extrude("beside", "t", 5.0, body="other"), extrude("beside", "t", 5.0, "add")):
        params = part(*first, second, other)
        [one] = asked(params, [0.0])["cuts"]
        assert (one["islands"], one["lumps"]) == (2, [1, 1])
        assert one["area_mm2"] == pytest.approx(2 * 10.0 * 5.0)
        assert one["boxes_mm"][1] == [pytest.approx([0.0, 0.0, 0.0]), pytest.approx([30.0, 30.0, 5.0])]
        for side in ("before", "after"):
            rebuild_part(piece(params, cut(0.0, side)))
    # A longer bar beside a short one: where the cut meets one of them, the
    # other one lies on its side.
    [one] = asked(part(*first, sketch("t", rect("i", -30.0, 20.0, 90.0, 30.0)),
                       extrude("beside", "t", 5.0, body="other")), [40.0])["cuts"]
    assert (one["islands"], one["lumps"]) == (1, [1, 1])
    assert one["boxes_mm"][0][0] == pytest.approx([-30.0, 0.0, 0.0])


def test_a_body_that_falls_apart_beside_another_one_is_told() -> None:
    bar = [sketch("b", rect("o", -30.0, 40.0, 30.0, 50.0)), extrude("other", "b", 5.0, body="other")]
    half: list[list[float | None]] = [[0.0, None], [None, None], [None, None]]
    ring = frame()
    ring["features"].extend(bar)
    [one] = asked(ring, [10.0], between=half)["cuts"]
    assert (one["islands"], one["lumps"]) == (3, [2, 1])


def test_a_tube_is_cut_in_one_island_round_its_hole() -> None:
    tube = part(sketch("s", [circle("c", 0.0, 0.0, 30.0)]), extrude("rod", "s", 40.0),
                sketch("t", [circle("c", 0.0, 0.0, 20.0)]), extrude("bore", "t", 40.0, "cut"))
    [one] = asked(tube, [15.0], "Z")["cuts"]
    assert (one["islands"], one["lumps"]) == (1, [1, 1])
    assert one["area_mm2"] == pytest.approx(392.7, rel=0.02)


def test_a_cut_names_the_details_it_comes_near() -> None:
    params = part(*plate(), hole("seat", [("a", -10.0, 0.0), ("b", 10.0, 0.0)], 4.0))
    through, beside, clear = asked(params, [10.0, 6.5, 2.0])["cuts"]
    assert through["details"] == ["seat[b]"]
    assert beside["details"] == ["seat[b]"]
    assert clear["details"] == []
    # The plate's own end is a detail too: a cut there leaves a sliver.
    assert asked(params, [19.0])["cuts"][0]["details"] == ["plate"]


def test_a_bought_part_is_a_detail_as_a_whole() -> None:
    params = part(*plate(), component(SERVO))
    [one] = asked(params, [0.0], small_mm=100.0)["cuts"]
    assert "c" in one["details"]


def test_a_cut_through_a_leaning_loft_is_as_large_as_the_loft_there() -> None:
    # The lofts through five circles of 20, 24, 18, 26 and 20 mm, 25 mm apart.
    # The kernel's own mesh has dents of 0.5 mm there (ACW-262).
    d = [20.0, 24.0, 18.0, 26.0, 20.0]
    places = [6.0 * i for i in range(1, 16)]
    for one in asked(part(*lofted("five")), places, "Z")["cuts"]:
        i, share = divmod(one["at_mm"] / 25.0, 1.0)
        across = d[int(i)] + (d[int(i) + 1] - d[int(i)]) * share
        assert one["area_mm2"] == pytest.approx(math.pi * across**2 / 4, rel=0.007)


def test_a_cut_beside_the_part_finds_nothing() -> None:
    [one] = asked(part(*plate()), [100.0])["cuts"]
    assert (one["islands"], one["lumps"], one["boxes_mm"]) == (0, [0, 0], [None, None])
    nowhere: list[list[float | None]] = [[100.0, None], [None, None], [None, None]]
    assert asked(part(*plate()), [100.0], between=nowhere) == {"box_mm": None, "cuts": []}


@pytest.mark.parametrize("name", ["curves/nose", "shells/side_pod", "bracket/upright",
                                  "gears/winch", "shapes/wishbone"])
def test_it_says_the_same_as_the_kernel_does(name: str) -> None:
    group, stem = name.split("/")
    params = json.loads((GOLDEN / group / "requests" / f"{stem}.json").read_text("utf-8"))
    params.pop("checks", None)
    whole = rebuild_part(params)["bodies"]["main"]["bbox_mm"]
    longest = max(range(3), key=lambda i: whole["size"][i])
    across = "XYZ"[longest]
    places = [whole["min"][longest] + share * whole["size"][longest] for share in (0.23, 0.41, 0.7)]
    for one in asked(params, places, across)["cuts"]:
        for side, lumps, box in zip(("before", "after"), one["lumps"], one["boxes_mm"], strict=True):
            sides = piece(params, cut(one["at_mm"], side, across))
            if lumps > 1:
                with pytest.raises(Exception, match="nothing holds together"):
                    rebuild_part(sides)
                continue
            made = rebuild_part(sides)["bodies"]["main"]["bbox_mm"]
            assert box[0] == pytest.approx(made["min"], abs=0.2)
            assert box[1] == pytest.approx(made["max"], abs=0.2)


@pytest.mark.parametrize("wrong", [{"across": "x"}, {"at_mm": [float("nan")]}, {"at_mm": 3},
                                   {"between_mm": [[None, None]]}, {"small_mm": -1}, {"more": 1}])
def test_a_question_that_is_none_is_refused(wrong: dict[str, Any]) -> None:
    spec = {"what": "cuts", "across": "X", "at_mm": [0.0], "between_mm": ANYWHERE,
            "small_mm": 20.0, "clear_mm": 2.0, **wrong}
    assert check(spec)


def test_a_part_that_does_not_rebuild_says_why() -> None:
    with pytest.raises((QueryError, Exception), match="nothing of the part"):
        asked(piece(part(*plate()), cut(500.0, "after")), [0.0])
