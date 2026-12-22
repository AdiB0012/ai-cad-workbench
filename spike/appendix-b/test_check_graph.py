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


def _unknown_hole_point(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0]["edge"][0] = "servo_inserts[middle].wall"


def _second_mirror_copy(g: dict[str, Any]) -> None:
    feature(g, "rail_round")["edges"][1]["edge"][0] = "rails_mirror[2]/rail.end"


def _duplicate_id(g: dict[str, Any]) -> None:
    feature(g, "vents")["id"] = "vent"


def _profile_not_a_sketch(g: dict[str, Any]) -> None:
    feature(g, "rail")["profile"] = "floor"


def _unknown_alias(g: dict[str, Any]) -> None:
    feature(g, "motor_mount_holes")["on"]["face"] = "deck"


def _floor_of_a_through_hole(g: dict[str, Any]) -> None:
    feature(g, "nose_round")["edges"][0]["edge"][0] = "vent[a].floor"


def _floor_of_a_captive_nut(g: dict[str, Any]) -> None:
    feature(g, "servo_inserts")["kind"] = "captive_nut"
    feature(g, "insert_chamfer")["edges"][0]["edge"][0] = "servo_inserts[rear].floor"


def _floor_of_a_bearing_seat(g: dict[str, Any]) -> None:
    feature(g, "servo_inserts")["kind"] = "bearing_seat"
    feature(g, "servo_inserts")["size"] = "608"
    feature(g, "insert_chamfer")["edges"][0]["edge"][0] = "servo_inserts[rear].floor"


RULE_CASES: dict[str, tuple[Callable[[dict[str, Any]], None], str]] = {
    "a reference to a later feature": (_forward_reference, "later feature"),
    "a side named after no sketch entity": (_unknown_entity, "no entity 'e_tail'"),
    "a role the feature type does not make": (_role_not_made, "makes no face 'wall'"),
    "a hole point that does not exist": (_unknown_hole_point, "has no point 'middle'"),
    "a second copy of a mirror": (_second_mirror_copy, "copy index out of range"),
    "a duplicate feature id": (_duplicate_id, "duplicate feature id"),
    "a profile that is not a sketch": (_profile_not_a_sketch, "is a extrude"),
    "an alias that does not exist": (_unknown_alias, "is no alias"),
    "the floor of a through hole": (_floor_of_a_through_hole, "makes no face 'floor'"),
    "the floor of a captive nut, which goes through": (
        _floor_of_a_captive_nut,
        "makes no face 'floor'",
    ),
    "the floor of a bearing seat, which is its seat": (
        _floor_of_a_bearing_seat,
        "makes no face 'floor'",
    ),
}


@pytest.mark.parametrize(
    ("kind", "size", "role"),
    [
        ("captive_nut", "M3", "nut"),
        ("bearing_seat", "608", "seat"),
        ("bearing_seat", "608", "opening"),
        ("tapped", "M3", "floor"),
    ],
)
def test_each_hole_kind_makes_its_own_faces(kind: str, size: str, role: str) -> None:
    g = copy.deepcopy(SAMPLE)
    feature(g, "servo_inserts").update({"kind": kind, "size": size})
    feature(g, "insert_chamfer")["edges"][0]["edge"][1] = f"servo_inserts[front].{role}"
    assert check(g).errors == []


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
            "edges": [{"edge": ["logo.end", "logo.side[l_1]"], "id": "logo"}],
            "id": "logo_round",
            "intent": "i-0013",
            "radius": "0.2 mm",
            "type": "fillet",
        }
    )
    report = check(g)
    assert report.errors == []
    assert any("suppressed" in w for w in report.warnings)


def _delete_point(g: dict[str, Any], fid: str, pid: str) -> None:
    f = feature(g, fid)
    f["at"] = [p for p in f["at"] if p["id"] != pid]


def test_deleting_a_hole_point_leaves_the_other_names_alone() -> None:
    # insert_chamfer refers to servo_inserts[front]; removing the rear point keeps it valid.
    g = copy.deepcopy(SAMPLE)
    _delete_point(g, "servo_inserts", "rear")
    assert check(g).errors == []
    # Removing the front point makes the reference fail instead of moving it.
    g = copy.deepcopy(SAMPLE)
    _delete_point(g, "servo_inserts", "front")
    assert any("has no point 'front'" in e for e in check(g).errors)


def test_deleting_an_edge_reference_leaves_the_other_face_names_alone() -> None:
    g = copy.deepcopy(SAMPLE)
    g["aliases"]["mirrored_round"] = "rail_round.face[rail_mirrored]"
    feature(g, "rail_round")["edges"].pop(0)  # drop "rail"
    assert check(g).errors == []
    g["aliases"]["first_round"] = "rail_round.face[rail]"
    assert any("makes no face 'face[rail]'" in e for e in check(g).errors)


@pytest.mark.parametrize(
    ("sketch", "expected"),
    [
        ("no_such_sketch", "is no feature"),
        ("floor", "is a extrude"),
        ("outline", "has no point entities"),
        ("logo_sketch", "is a later feature"),
    ],
)
def test_a_hole_placed_at_a_sketch_needs_an_earlier_sketch_with_points(
    sketch: str, expected: str
) -> None:
    g = copy.deepcopy(SAMPLE)
    feature(g, "strap_holes")["at"] = {"sketch": sketch}
    assert any(expected in e for e in check(g).errors)


def test_a_hole_at_a_sketch_is_named_after_its_points() -> None:
    g = copy.deepcopy(SAMPLE)
    g["aliases"]["strap"] = "strap_holes[p_left].wall"
    assert check(g).errors == []
    g["aliases"]["strap"] = "strap_holes[p_middle].wall"
    assert any("has no point 'p_middle'" in e for e in check(g).errors)


@pytest.mark.parametrize("aliases", [{"top": "top"}, {"a": "b", "b": "a"}])
def test_an_alias_that_points_at_an_alias_is_refused(aliases: dict[str, str]) -> None:
    g = copy.deepcopy(SAMPLE)
    g["aliases"] = aliases
    report = check(g)  # no RecursionError
    assert report.errors and all(e.startswith("schema:") for e in report.errors)


def test_a_body_is_made_once_and_a_boolean_uses_up_its_tool() -> None:
    g = copy.deepcopy(SAMPLE)
    feature(g, "wire_cutter")["body"] = "main"  # main exists already
    assert any("'main' is already made" in e for e in check(g).errors)
    g = copy.deepcopy(SAMPLE)
    g["features"].remove(feature(g, "wire_cutter"))  # the tool is never made
    assert any("tool 'cutter' is not another live body" in e for e in check(g).errors)


def test_an_r1_part_ends_with_one_body() -> None:
    g = copy.deepcopy(SAMPLE)
    g["features"].remove(feature(g, "motor_mount_holes"))  # the R2 reference
    assert check(g, release="R1").errors == []
    g["features"].remove(feature(g, "wire_channel"))  # the cutter is left over
    assert any("ends with one body" in e for e in check(g, release="R1").errors)


def test_an_edge_can_be_an_axis_and_any_axis_can_be_reversed() -> None:
    g = copy.deepcopy(SAMPLE)
    feature(g, "vents")["linear"]["direction"] = {
        "edge": ["floor.end", "floor.side[e_right]"],
        "reverse": True,
    }
    assert check(g).errors == []
