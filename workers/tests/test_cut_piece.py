"""`cut_piece`: one piece of a part that is printed in pieces (F-803).

The core sends a piece as the features of the whole part and this one after
them. So what these tests ask is that the pieces together are the whole part,
that a face keeps its name where a cut goes through it, and that a cut which
makes no sound piece says so.
"""

from __future__ import annotations

import copy
import json
from pathlib import Path
from typing import Any

import pytest
from test_component import SERVO, component
from test_export import mesh_volume, no_app_cache, objects, project
from test_holes_patterns import circle, hole
from test_kept import folder
from test_rebuild import extrude, part, plate, rect, sketch, stops

from acw_geometry.export import export_part
from acw_geometry.rebuild import rebuild_part, replay

__all__ = ["folder", "no_app_cache"]

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
REQUESTS = [path for path in sorted(GOLDEN.glob("*/requests/*.json"))
            if all(f["type"] != "import" for f in json.loads(path.read_text("utf-8"))["features"])]


def cut(at: float, side: str, across: str = "X", name: str = "c1") -> dict[str, Any]:
    return {"cut": name, "across": across, "at_mm": at, "side": side}


def piece(params: dict[str, Any], *sides: dict[str, Any]) -> dict[str, Any]:
    other = copy.deepcopy(params)
    other["features"].append({"id": "cut_piece", "type": "cut_piece", "sides": list(sides)})
    return other


def volume(params: dict[str, Any]) -> float:
    return float(rebuild_part(params)["bodies"]["main"]["volume_mm3"])


@pytest.mark.parametrize("path", REQUESTS, ids=[f"{p.parent.parent.name}/{p.stem}" for p in REQUESTS])
def test_two_pieces_of_a_golden_part_are_the_whole_part(path: Path) -> None:
    params = json.loads(path.read_text(encoding="utf-8"))
    params.pop("checks", None)
    made = rebuild_part(params)["bodies"]
    if len(made) > 1:
        pytest.skip("several bodies that lie apart")
    [whole] = made.values()
    size, low = whole["bbox_mm"]["size"], whole["bbox_mm"]["min"]
    longest = max(range(3), key=lambda i: size[i])
    # Not in the middle, where most parts have a hole or a symmetry plane.
    at = low[longest] + 0.41 * size[longest]
    pieces = []
    for side in ("before", "after"):
        try:
            pieces.append(rebuild_part(piece(params, cut(at, side, "XYZ"[longest]))))
        except Exception as err:
            assert "nothing holds together" in str(err)  # noqa: PT017 - several parts may
            return
    one, other = (made["bodies"]["main"] for made in pieces)
    assert one["volume_mm3"] + other["volume_mm3"] == pytest.approx(whole["volume_mm3"], rel=5e-6)
    assert one["bbox_mm"]["max"][longest] == pytest.approx(at, abs=1e-6)
    assert other["bbox_mm"]["min"][longest] == pytest.approx(at, abs=1e-6)
    for made in pieces:
        assert made["features"][-1] == {"id": "cut_piece", "faces_made": ["cut_piece[c1].face"]}
    # Each face of the whole part is on one of the two, under its name.
    assert set(whole["names"]) <= set(one["names"]) | set(other["names"])


def test_a_piece_between_two_cuts_has_a_face_at_each() -> None:
    middle = piece(part(*plate()), cut(-5.0, "after", name="a"), cut(8.0, "before", name="b"))
    made = rebuild_part(middle)["bodies"]["main"]
    assert made["bbox_mm"]["size"][0] == pytest.approx(13.0)
    assert made["frames"]["cut_piece[a].face"] != made["frames"]["cut_piece[b].face"]
    assert {"cut_piece[a].face", "cut_piece[b].face"} <= set(made["names"])


def test_a_cut_can_reach_the_pieces_on_one_side_of_another_cut() -> None:
    params = part(*plate())
    corner = piece(params, cut(0.0, "after"), cut(0.0, "before", "Y", "c2"))
    state, _ = replay(corner)
    assert set(state.bodies["main"].names.faces) >= {"cut_piece[c1].face", "cut_piece[c2].face"}
    assert volume(corner) == pytest.approx(volume(params) / 4)


def test_a_piece_without_anything_in_it_says_so() -> None:
    err = stops(piece(part(*plate()), cut(500.0, "after")))
    assert err.code == "INVALID_INPUT"
    assert "nothing of the part lies between the cuts" in err.detail


def test_a_cut_may_pass_a_piece_by() -> None:
    # The part became shorter than the cut: the piece before it is all of it.
    params = part(*plate())
    made = rebuild_part(piece(params, cut(500.0, "before")))
    assert made["features"][-1]["faces_made"] == []
    assert made["bodies"]["main"]["volume_mm3"] == pytest.approx(volume(params), rel=1e-9)


def test_a_piece_that_falls_apart_is_refused() -> None:
    # A frame: a cut close to one side leaves the other three together, and a
    # cut through a leg of the U leaves two loose tips.
    frame = part(sketch("s", rect("o", -30.0, -20.0, 30.0, 20.0)), extrude("bar", "s", 5.0),
                 sketch("t", rect("i", -20.0, -10.0, 20.0, 20.0)), extrude("gap", "t", 5.0, "cut"))
    err = stops(piece(frame, cut(0.0, "after", "Y")))
    assert "2 parts that nothing holds together" in err.detail
    assert volume(piece(frame, cut(0.0, "before", "Y"))) > 0


def test_a_face_keeps_its_name_on_every_piece_it_is_on() -> None:
    params = part(*plate(), hole("seat", [("a", 0.0, 0.0)], 6.0))
    for side in ("before", "after"):
        names = rebuild_part(piece(params, cut(0.0, side)))["bodies"]["main"]["names"]
        assert names["seat[a].wall"] == 1
        assert names["plate.end"] == 1
    # And a face that is not on this piece is gone, so a joint on it says so.
    gone = piece(params, cut(10.0, "after"))
    assert "seat[a].wall" not in rebuild_part(gone)["bodies"]["main"]["names"]


def test_a_bought_part_goes_with_the_piece_its_middle_lies_in() -> None:
    servo = part(*plate(), component(SERVO))
    [stands] = rebuild_part(servo)["standard_parts"].values()
    middle = stands["centre_mm"][0]
    kept = [rebuild_part(piece(servo, cut(middle - 1.0, side))) for side in ("before", "after")]
    assert ["standard_parts" in made for made in kept] == [False, True]


def test_a_piece_is_exported_closed_with_its_cut_face(tmp_path: Path) -> None:
    params = piece(part(*plate(), hole("seat", [("a", 0.0, 0.0)], 6.0)), cut(0.0, "after"))
    folder = project(tmp_path)
    answer = export_part({**params, "format": "3mf", "out_dir": str(folder)})
    [printed] = objects((folder / answer["file"]).read_bytes())
    assert mesh_volume(printed) == pytest.approx(volume(params), rel=1e-3)


def test_circle_is_cut_through_its_middle() -> None:
    round_part = part(sketch("s", [circle("c", 0.0, 0.0, 30.0)]), extrude("disc", "s", 8.0))
    assert volume(piece(round_part, cut(0.0, "before"))) == pytest.approx(
        volume(round_part) / 2, rel=1e-9)
