"""ACW-21: the sample part validates, and each rule of Appendix B bites."""

from __future__ import annotations

import copy
import json
from collections.abc import Callable
from typing import Any

import pytest

from check_graph import REPO, check

SAMPLE = json.loads((REPO / "docs" / "appendix-b" / "chassis.feat.json").read_text("utf-8"))


def feature(graph: dict[str, Any], fid: str) -> dict[str, Any]:
    return next(f for f in graph["features"] if f["id"] == fid)


def test_sample_is_valid() -> None:
    report = check(SAMPLE)
    assert report.errors == []
    assert report.warnings == []
    assert len(report.notes) == 1  # the R2 interface reference


def test_r1_refuses_the_cross_part_reference() -> None:
    report = check(SAMPLE, release="R1")
    assert len(report.errors) == 1
    assert "motor_mount_holes" in report.errors[0] and "refused in R1" in report.errors[0]


def _edge_by_index(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0] = {"edge_index": 7}


def _insert_with_diameter(g: dict[str, Any]) -> None:
    feature(g, "servo_inserts")["diameter"] = "4.1 mm"


def _plain_hole_with_size(g: dict[str, Any]) -> None:
    feature(g, "vent")["size"] = "M5"


def _no_intent(g: dict[str, Any]) -> None:
    del feature(g, "floor")["intent"]


def _unknown_type(g: dict[str, Any]) -> None:
    feature(g, "floor")["type"] = "emboss"


def _sketch_constraint(g: dict[str, Any]) -> None:
    feature(g, "outline")["constraints"] = [{"coincident": ["e_rear", "e_right"]}]


SCHEMA_CASES: dict[str, Callable[[dict[str, Any]], None]] = {
    "a face picked by index": _edge_by_index,
    "a diameter on a heat-insert hole": _insert_with_diameter,
    "a size on a plain hole": _plain_hole_with_size,
    "a feature without intent": _no_intent,
    "an unknown feature type": _unknown_type,
    "a sketch constraint in R1": _sketch_constraint,
}


@pytest.mark.parametrize("case", list(SCHEMA_CASES))
def test_schema_refuses(case: str) -> None:
    g = copy.deepcopy(SAMPLE)
    SCHEMA_CASES[case](g)
    report = check(g)
    assert report.errors and all(e.startswith("schema:") for e in report.errors)


def _forward_reference(g: dict[str, Any]) -> None:
    fs = g["features"]
    fs.insert(0, fs.pop(next(i for i, f in enumerate(fs) if f["id"] == "nose_round")))


def _unknown_entity(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0]["edge"][1] = "floor.side[e_tail]"


def _role_not_made(g: dict[str, Any]) -> None:
    feature(g, "servo_inserts")["on"]["face"] = "rail.wall"


def _hole_index_out_of_range(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0]["edge"][0] = "servo_inserts[5].wall"


def _second_mirror_copy(g: dict[str, Any]) -> None:
    feature(g, "rail_round")["edges"][1]["edge"][0] = "rails_mirror[2]/rail.end"


def _duplicate_id(g: dict[str, Any]) -> None:
    feature(g, "vents")["id"] = "vent"


def _profile_not_a_sketch(g: dict[str, Any]) -> None:
    feature(g, "rail")["profile"] = "floor"


def _unknown_alias(g: dict[str, Any]) -> None:
    feature(g, "motor_mount_holes")["on"]["face"] = "deck"


def _floor_of_a_through_hole(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0]["edge"][0] = "vent[0].floor"


RULE_CASES: dict[str, tuple[Callable[[dict[str, Any]], None], str]] = {
    "a reference to a later feature": (_forward_reference, "later feature"),
    "a side named after no sketch entity": (_unknown_entity, "no entity 'e_tail'"),
    "a role the feature type does not make": (_role_not_made, "makes no face 'wall'"),
    "a hole index past the last point": (_hole_index_out_of_range, "index out of range"),
    "a second copy of a mirror": (_second_mirror_copy, "copy index out of range"),
    "a duplicate feature id": (_duplicate_id, "duplicate feature id"),
    "a profile that is not a sketch": (_profile_not_a_sketch, "is a extrude"),
    "an alias that does not exist": (_unknown_alias, "is no alias"),
    "the floor of a through hole": (_floor_of_a_through_hole, "makes no face 'floor'"),
}


@pytest.mark.parametrize("case", list(RULE_CASES))
def test_rules_refuse(case: str) -> None:
    g = copy.deepcopy(SAMPLE)
    mutate, expected = RULE_CASES[case]
    mutate(g)
    report = check(g)
    assert any(expected in e for e in report.errors), report.errors


def test_a_reference_to_a_suppressed_feature_warns() -> None:
    g = copy.deepcopy(SAMPLE)
    g["features"].append(
        {
            "edges": [{"edge": ["logo.end", "logo.side[l_1]"]}],
            "id": "logo_round",
            "intent": "i-0013",
            "radius": "0.2 mm",
            "type": "fillet",
        }
    )
    report = check(g)
    assert report.errors == []
    assert any("suppressed" in w for w in report.warnings)
