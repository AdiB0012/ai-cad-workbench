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


@pytest.mark.parametrize("lies", [
    {"face": "floor.start"},
    {"up": "+X", "load": "Y"},
    {"load": "Z"},
    # A face an edit took away: the rebuild says so, no rule refuses it.
    {"face": "gone.end"},
])
def test_a_part_says_how_it_lies_on_the_plate(lies: dict[str, str]) -> None:
    assert check({**copy.deepcopy(SAMPLE), "orientation": lies}).ok


BESIDE_A_ZONE = {
    "check": "build_volume",
    "target": "p1s_pla",
    "found": {"size_mm": [250.0, 250.0, 6.0], "usable_mm": [256.0, 256.0, 250.0],
              "zones": ["filament cutter"]},
    "outline": "3f0c",
}
OVERHANG = {
    "check": "overhang",
    "target": "p1s_pla",
    "reason": "Print it with supports",
    "found": {"angle_deg": 90.0, "limit_deg": 45.0, "faces": ["floor.start"]},
}


@pytest.mark.parametrize("entry", [
    OVERHANG,
    # A face an edit took away: the entry covers nothing then, no rule refuses it.
    {**OVERHANG, "found": {**OVERHANG["found"], "faces": ["gone.end"]}},
    {"check": "min_wall", "target": "p1s_pla",
     "found": {"value_mm": 0.6, "limit_mm": 0.84, "faces": [], "unnamed_count": 2}},
    BESIDE_A_ZONE,
])
def test_a_part_keeps_the_warnings_the_user_accepted(entry: dict[str, Any]) -> None:
    assert check({**copy.deepcopy(SAMPLE), "accepted": [entry]}).ok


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


def _two_ways_to_lie(g: dict[str, Any]) -> None:
    g["orientation"] = {"face": "floor.start", "up": "-Z"}


def _failure_accepted(g: dict[str, Any]) -> None:
    g["accepted"] = [{**OVERHANG, "check": "island"}]


def _box_without_its_part(g: dict[str, Any]) -> None:
    g["accepted"] = [{k: v for k, v in BESIDE_A_ZONE.items() if k != "outline"}]


SCHEMA_CASES: dict[str, Callable[[dict[str, Any]], None]] = {
    "a face picked by index": _edge_by_index,
    "a diameter on a heat-insert hole": _insert_with_diameter,
    "a size on a plain hole": _plain_hole_with_size,
    "a feature without intent": _no_intent,
    "an unknown feature type": _unknown_type,
    "a sketch constraint in R1": _sketch_constraint,
    "a part that lies two ways": _two_ways_to_lie,
    "a failure the user accepted": _failure_accepted,
    "a zone accepted for any part of that box": _box_without_its_part,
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


def _mirrored_text(g: dict[str, Any]) -> None:
    at = g["features"].index(feature(g, "axles"))
    g["features"].insert(at, {"id": "side", "intent": "i-0015", "on": {"face": "rail.end"},
                              **JOINTS["engraved"]})
    feature(g, "axles")["features"].append("side")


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
    "a mirror of a text": (_mirrored_text, "features: 'side' is a text"),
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


SHARED = {"interface": "rim", "item": "hole_points", "side": "base"}  # F-118

JOINTS = {
    "pin": {"type": "pin", "at": [{"id": "a", "at": ["40 mm", "-34 mm"]}], "end": "pin",
            "diameter": "3 mm", "length": "4 mm", "fit": "sliding"},
    "alignment_pin": {"type": "alignment_pin", "at": [{"id": "a", "at": ["40 mm", "-34 mm"]}],
                      "end": "hole", "diameter": "3 mm", "length": "4 mm", "fit": "press"},
    "dovetail": {"type": "dovetail", "from": ["20 mm", "-34 mm"], "to": ["70 mm", "-34 mm"],
                 "end": "tail", "depth": "1 mm", "fit": "sliding"},
    "hook": {"type": "snap_fit", "at": [{"id": "a", "at": ["40 mm", "-34 mm"]}], "end": "hook",
             "toward": "90 deg", "length": "8 mm", "width": "5 mm", "undercut": "0.8 mm",
             "use": "once", "fit": "loose"},
    "catch": {"type": "snap_fit", "at": [{"id": "a", "at": ["40 mm", "-34 mm"]}],
              "end": "catch", "toward": "0 deg", "length": "8 mm", "width": "5 mm",
              "undercut": "0.8 mm", "use": "once", "fit": "loose"},
    "groove": {"type": "split_joint", "at": [{"id": "a", "at": ["40 mm", "-34 mm"],
                                             "toward": "90 deg"}],
               "shape": "tongue", "end": "socket", "length": "20 mm", "width": "2 mm",
               "depth": "2 mm", "fit": "sliding"},
    "lug": {"type": "split_joint", "at": [{"id": "a", "at": ["40 mm", "-34 mm"],
                                          "toward": "90 deg"}],
            "shape": "lug", "end": "plug", "length": "20 mm", "width": "12 mm",
            "depth": "4.5 mm", "wall": "1 mm"},
    "cone": {"type": "split_joint", "at": [{"id": "a", "at": ["40 mm", "-34 mm"],
                                           "toward": "0 deg"}],
             "shape": "cone", "end": "plug", "width": "6 mm", "fit": "sliding"},
    "shared_catch": {"type": "snap_fit", "at": SHARED, "end": "catch", "length": "8 mm",
                     "width": "5 mm", "undercut": "0.8 mm", "use": "once", "fit": "loose"},
    "shared_tail": {"type": "dovetail", "at": SHARED, "end": "tail", "length": "20 mm",
                    "depth": "1 mm", "fit": "sliding"},
    "shared_v": {"type": "split_joint", "at": SHARED, "shape": "v", "end": "plug",
                 "length": "20 mm", "width": "3 mm", "fit": "sliding"},
    "engraved": {"type": "text", "text": "← L", "style": "engraved", "height": "6 mm",
                 "depth": "0.6 mm", "at": ["40 mm", "-34 mm"]},
    "raised": {"type": "text", "text": "7", "style": "raised", "height": "6 mm",
               "depth": "0.6 mm", "at": ["40 mm", "-34 mm"], "align": "left",
               "angle": "90 deg"},
}


@pytest.mark.parametrize(
    ("joint", "role", "made"),
    [
        ("pin", "j[a].outer", True),
        ("pin", "j[a].top", True),
        ("pin", "j[a].wall", False),
        ("pin", "j[a].chamfer", False),
        ("pin", "j[b].top", False),
        ("alignment_pin", "j[a].wall", True),
        ("alignment_pin", "j[a].chamfer", True),
        ("alignment_pin", "j[a].outer", False),
        ("dovetail", "j.side[left]", True),
        ("dovetail", "j.top", True),
        ("dovetail", "j.floor", False),
        ("dovetail", "j.side[up]", False),
        ("hook", "j[a].side[front]", True),
        ("hook", "j[a].chamfer", True),
        ("hook", "j[a].under", True),
        ("hook", "j[a].face[back]", True),
        ("hook", "j[a].floor", False),
        ("hook", "j.top", False),
        ("catch", "j[a].floor", True),
        ("catch", "j[a].side[left]", True),
        ("catch", "j[a].under", False),
        ("groove", "j[a].floor", True),
        ("groove", "j[a].side[back]", True),
        ("groove", "j[a].top", False),
        ("groove", "j[b].floor", False),
        ("lug", "j[a].side[front]", True),
        ("lug", "j[a].bottom", True),
        ("lug", "j[a].side[back]", False),
        ("cone", "j[a].outer", True),
        ("cone", "j[a].wall", False),
        ("cone", "j[a].start", False),
        ("catch", "j[a].chamfer", False),
        ("shared_catch", "j[any].chamfer", True),
        ("shared_catch", "j[any].under", False),
        ("shared_tail", "j[any].top", True),
        ("shared_tail", "j.top", False),
        ("shared_v", "j[any].side[left]", False),
        ("engraved", "j.floor", True),
        ("engraved", "j.top", False),
        ("engraved", "j[a].floor", False),
        ("raised", "j.outer", True),
        ("raised", "j.wall", False),
    ],
)
def test_each_joint_makes_its_own_faces(joint: str, role: str, made: bool) -> None:
    # F-503, F-507: pins, alignment pins, dovetails, snap fits and split
    # joints, and text (section 4.3).
    g = copy.deepcopy(SAMPLE)
    at = g["features"].index(feature(g, "insert_chamfer"))
    g["features"].insert(at, {"id": "j", "intent": "i-0015", "on": {"face": "rail.end"},
                              **JOINTS[joint]})
    feature(g, "insert_chamfer")["edges"][0]["edge"][1] = role
    errors = check(g).errors
    assert (errors == []) == made, errors


@pytest.mark.parametrize(
    ("joint", "fields", "ok"),
    [
        ("dovetail", {"sloped": "end"}, True),
        ("dovetail", {"sloped": "lower"}, False),
        ("lug", {"at": [{"id": "a", "at": ["40 mm", "-34 mm"], "toward": "90 deg",
                         "sloped": "start"}]}, True),
        ("groove", {"at": [{"id": "a", "at": ["40 mm", "-34 mm"], "toward": "90 deg",
                            "sloped": "start"}]}, False),
        ("groove", {"shape": "catch", "width": None, "depth": None, "tip": "1.7 mm"}, True),
        ("groove", {"tip": "1.7 mm"}, False),
        # F-118: an interface gives each place the way it points.
        ("shared_catch", {}, True),
        ("shared_catch", {"toward": "90 deg"}, False),
        ("hook", {"toward": None}, False),
        ("shared_tail", {}, True),
        ("shared_tail", {"length": None}, False),
        ("shared_tail", {"from": ["0 mm", "0 mm"]}, False),
        ("dovetail", {"to": None}, False),
        ("dovetail", {"length": "20 mm"}, False),
        ("shared_v", {}, True),
        ("shared_v", {"shape": "finger", "depth": "2 mm"}, False),
    ],
)
def test_each_joint_takes_its_own_fields(
    joint: str, fields: dict[str, Any], ok: bool
) -> None:
    # F-504: ends that lean at 45 degrees, and tips for a wide nozzle. What an
    # interface gives, the feature does not say (section 5.3).
    g = copy.deepcopy(SAMPLE)
    at = g["features"].index(feature(g, "insert_chamfer"))
    made = {"id": "j", "intent": "i-0015", "on": {"face": "rail.end"}, **JOINTS[joint], **fields}
    g["features"].insert(at, {key: value for key, value in made.items() if value is not None})
    assert (check(g).errors == []) == ok


@pytest.mark.parametrize(
    ("joint", "value", "ok"),
    [
        ("alignment_pin", "press", True),
        ("alignment_pin", "sliding", False),
        ("catch", "loose", True),
        ("hook", "loose", False),
        ("pin", "sliding", False),
        ("groove", "sliding", True),
        ("lug", "sliding", False),
    ],
)
def test_a_fit_correction_stands_where_the_fit_is(joint: str, value: str, ok: bool) -> None:
    # F-904: rule 9.
    correction = {"printer": "bambu-lab-p1s", "material": "pla", "per_side": "0.25 mm"}
    g = copy.deepcopy(SAMPLE)
    at = g["features"].index(feature(g, "insert_chamfer"))
    g["features"].insert(at, {"id": "j", "intent": "i-0015", "on": {"face": "rail.end"},
                              **JOINTS[joint], "fit_correction": {**correction, "value": value}})
    assert (check(g).errors == []) == ok

    g = copy.deepcopy(SAMPLE)
    inserts = feature(g, "servo_inserts")
    inserts["fit_correction"] = {**correction, "value": "hole_shrink"}
    assert check(g).errors == []
    inserts["fit_correction"]["value"] = value
    assert any("its fit is hole_shrink" in e for e in check(g).errors)
    # A number without its unit is no quantity.
    inserts["fit_correction"] = {**correction, "value": "hole_shrink", "per_side": 0.25}
    assert any(e.startswith("schema:") for e in check(g).errors)
    # It may say at which size it was made.
    inserts["fit_correction"] = {**correction, "value": "hole_shrink", "at_size": "4 mm"}
    assert check(g).errors == []
    inserts["fit_correction"]["at_size"] = 4
    assert any(e.startswith("schema:") for e in check(g).errors)


@pytest.mark.parametrize(
    ("joint", "patch", "ok"),
    [
        ("groove", {}, True),
        ("groove", {"wall": "1 mm"}, False),
        ("groove", {"width": None}, False),
        ("groove", {"fit": None}, False),
        ("groove", {"shape": "v", "depth": None}, True),
        ("groove", {"shape": "v"}, False),
        ("groove", {"shape": "catch", "width": None, "depth": None}, True),
        ("lug", {}, True),
        ("lug", {"fit": "sliding"}, False),
        ("lug", {"end": "socket"}, False),
        ("lug", {"shape": "tab", "fit": "sliding"}, True),
        ("lug", {"shape": "tab"}, False),
        ("groove", {"length": None}, False),
        ("cone", {}, True),
        ("cone", {"end": "socket"}, True),
        ("cone", {"length": "20 mm"}, False),
        ("cone", {"depth": "2 mm"}, False),
        ("cone", {"width": None}, False),
        ("engraved", {}, True),
        ("engraved", {"text": ""}, False),
        ("engraved", {"text": "L" * 61}, False),
        ("engraved", {"style": "printed"}, False),
        ("engraved", {"depth": None}, False),
        ("raised", {"align": "middle"}, False),
    ],
)
def test_each_shape_takes_its_own_numbers(joint: str, patch: dict[str, Any], ok: bool) -> None:
    # F-507 and text: section 4.3, "Joints of a split part" and "Text". None
    # takes a field away.
    g = copy.deepcopy(SAMPLE)
    at = g["features"].index(feature(g, "insert_chamfer"))
    made = {"id": "j", "intent": "i-0015", "on": {"face": "rail.end"}, **JOINTS[joint], **patch}
    g["features"].insert(at, {key: value for key, value in made.items() if value is not None})
    assert (check(g).errors == []) == ok, check(g).errors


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


def screws(**patch: Any) -> dict[str, Any]:
    """M3 screws in the sample's heat inserts, changed by ``patch``."""
    base = {
        "at": {"hole": "servo_inserts"},
        "id": "screws",
        "intent": "i-0014",
        "kind": "screw",
        "length": "8 mm",
        "on": {"face": "rail.end"},
        "size": "M3",
        "type": "standard_part",
    }
    return {k: v for k, v in {**base, **patch}.items() if v is not None}


def with_screws(**patch: Any) -> dict[str, Any]:
    g = copy.deepcopy(SAMPLE)
    g["features"].append(screws(**patch))
    return g


def test_a_standard_part_stands_at_a_holes_points() -> None:
    g = with_screws()
    g["aliases"]["screw_head"] = "screws[front].head"
    assert check(g).errors == []
    for name, expected in [
        ("screws[middle].head", "has no point 'middle'"),
        ("screws[front].bore", "makes no face 'bore'"),
        ("screws.head", "has no point None"),
    ]:
        g["aliases"]["screw_head"] = name
        assert any(expected in e for e in check(g).errors), name


@pytest.mark.parametrize(
    "patch",
    [
        {"body": "main"},
        {"length": None},
        {"style": "thin"},
        {"kind": "bearing", "size": "608"},
        {"kind": "nut", "length": None, "style": "countersunk"},
        {"at": {"hole": "servo_inserts", "sketch": "outline"}},
        {"size": 3},
    ],
)
def test_the_schema_refuses_a_standard_part_that_breaks_its_kinds_rules(
    patch: dict[str, Any],
) -> None:
    errors = check(with_screws(**patch)).errors
    assert errors and all(e.startswith("schema:") for e in errors)


@pytest.mark.parametrize(
    ("at", "expected"),
    [
        ({"hole": "floor"}, "is a extrude"),
        ({"hole": "no_such_hole"}, "is no feature"),
        ({"sketch": "outline"}, "has no point entities"),
    ],
)
def test_a_standard_part_needs_an_earlier_hole_or_points(at: dict[str, str], expected: str) -> None:
    assert any(expected in e for e in check(with_screws(at=at)).errors)


def test_a_standard_parts_face_gives_a_plane_and_nothing_else() -> None:
    g = with_screws()
    row = {"direction": {"axis": "X"}, "count": 2, "spacing": "5 mm"}
    g["features"] += [
        {"features": ["screws"], "id": "row", "intent": "i-0015", "linear": row, "type": "pattern"},
        screws(id="nuts", kind="nut", length=None, on={"face": "row[1]/screws[front].top"}),
    ]
    assert check(g).errors == []
    hole = {
        "at": [{"at": ["0 mm", "0 mm"], "id": "a"}],
        "diameter": "1 mm",
        "id": "drilled",
        "intent": "i-0016",
        "kind": "plain",
        "on": {"face": "row[1]/screws[front].top"},
        "type": "hole",
    }
    g["features"].append(hole)
    assert any("is the face of a reference" in e for e in check(g).errors)


def with_motor(**patch: Any) -> dict[str, Any]:
    """The sample with a bought motor on its rail and the holes for it."""
    motor = {
        "at": ["0 mm", "0 mm"],
        "component": "example-3650",
        "id": "motor",
        "intent": "i-0017",
        "on": {"face": "rail.end"},
        "turn": "30 deg",
        "type": "component",
    }
    holes = {
        "at": {"component": "motor", "item": "mount.holes"},
        "id": "motor_holes",
        "intent": "i-0018",
        "kind": "clearance",
        "on": {"face": "rail.end"},
        "size": "M3",
        "type": "hole",
    }
    g = copy.deepcopy(SAMPLE)
    g["features"] += [{**motor, **patch}, holes]
    return g


def test_holes_go_at_a_components_points() -> None:
    g = with_motor()
    g["aliases"]["can"] = "motor.outer"
    g["aliases"]["screw_way"] = "motor_holes[m2].wall"
    assert check(g).errors == []
    for name in ("motor[m1].wall", "motor[m1].floor", "motor.side[shaft.flat]", "motor.seat"):
        g["aliases"]["can"] = name
        assert check(g).errors == [], name
    for name in ("motor[a].wall", "motor[m1].seat", "motor.side[left]"):
        g["aliases"]["can"] = name
        assert any("makes no face" in e for e in check(g).errors), name


@pytest.mark.parametrize(
    "patch",
    [
        {"body": "main"},
        {"component": "Example 3650"},
        {"on": None},
        {"diameter": "36 mm"},
        {"at": [{"id": "a", "at": ["0 mm", "0 mm"]}]},
    ],
)
def test_the_schema_refuses_a_component_with_a_size_or_a_body(patch: dict[str, Any]) -> None:
    errors = check(with_motor(**patch)).errors
    assert errors and all(e.startswith("schema:") for e in errors)


def test_only_holes_go_at_a_component_that_is_there() -> None:
    assert any("is suppressed" in e for e in check(with_motor(suppressed=True)).errors)
    g = with_motor()
    g["features"][-1]["at"]["component"] = "rail"
    assert any("is a extrude" in e for e in check(g).errors)
    g = with_motor()
    g["features"][-1] = {
        "at": {"component": "motor", "item": "mount.holes"},
        "diameter": "3 mm",
        "end": "pin",
        "fit": "press",
        "id": "pins",
        "intent": "i-0018",
        "length": "5 mm",
        "on": {"face": "rail.end"},
        "type": "pin",
    }
    assert any("a pin goes to points" in e for e in check(g).errors)
    g = with_motor()
    row = {"direction": {"axis": "X"}, "count": 2, "spacing": "50 mm"}
    g["features"].append(
        {"features": ["motor"], "id": "row", "intent": "i-0019", "linear": row, "type": "pattern"}
    )
    assert any("is a component" in e for e in check(g).errors)


def with_import(**patch: Any) -> dict[str, Any]:
    """The sample with a maker's model of a motor on its rail."""
    motor = {
        "at": ["0 mm", "0 mm"],
        "file": "ab" * 32 + ".step",
        "id": "motor",
        "intent": "i-0017",
        "on": {"face": "rail.end"},
        "origin": "base",
        "type": "import",
        "up": "+Y",
    }
    g = copy.deepcopy(SAMPLE)
    g["features"].append({**motor, **patch})
    return g


def test_an_imports_faces_are_named_by_their_places_in_the_file() -> None:
    g = with_import()
    g["aliases"]["can"] = "motor.face[12]"
    assert check(g).errors == []
    g["features"].append(
        {
            "entities": [{"circle": {"centre": ["0 mm", "0 mm"], "d": "3 mm"}, "id": "c"}],
            "id": "shaft_side",
            "intent": "i-0018",
            "on": {"face": "motor.face[3]"},
            "type": "sketch",
        }
    )
    assert check(g).errors == []
    for name in ("motor.face[0]", "motor.face[012]", "motor.face[a]", "motor.end", "motor[1].face"):
        g["aliases"]["can"] = name
        assert any("makes no face" in e for e in check(g).errors), name


@pytest.mark.parametrize(
    "patch",
    [
        {"body": "main"},
        {"file": "motor.step"},
        {"file": "../" + "ab" * 32 + ".step"},
        {"file": "ab" * 32 + ".png"},
        {"unit": "inch"},
        {"on": None},
        {"up": "Z"},
        {"scale": 0.5},
    ],
)
def test_the_schema_refuses_an_import_that_is_no_file_of_the_project(patch: dict[str, Any]) -> None:
    errors = check(with_import(**patch)).errors
    assert errors and all(e.startswith("schema:") for e in errors)


def test_an_stl_says_its_unit_and_no_import_is_copied() -> None:
    g = with_import(file="ab" * 32 + ".stl", unit="inch", full_size=True)
    assert check(g).errors == []
    row = {"direction": {"axis": "X"}, "count": 2, "spacing": "50 mm"}
    g["features"].append(
        {"features": ["motor"], "id": "row", "intent": "i-0019", "linear": row, "type": "pattern"}
    )
    assert any("is an import" in e for e in check(g).errors)


def with_gear(**patch: Any) -> dict[str, Any]:
    """The sample with a 48 pitch spur gear printed on its rail."""
    gear = {
        "bore": {"diameter": "5 mm", "fit": "sliding", "across_flat": "4.5 mm"},
        "diametral_pitch": 48,
        "id": "spur",
        "intent": "i-0017",
        "on": {"face": "rail.end"},
        "operation": "add",
        "teeth": 80,
        "type": "gear",
        "width": "6 mm",
        **patch,
    }
    g = copy.deepcopy(SAMPLE)
    g["features"].append({key: value for key, value in gear.items() if value is not None})
    return g


BOUGHT = {"bought": True, "operation": None, "bore": {"diameter": "3.17 mm"}, "teeth": 20}


@pytest.mark.parametrize(
    ("patch", "role", "made"),
    [
        ({}, "teeth", True),
        ({}, "start", True),
        ({}, "flat", True),
        ({"bore": {"diameter": "5 mm"}}, "bore", True),
        ({"bore": {"diameter": "5 mm"}}, "flat", False),
        ({"bore": None}, "bore", False),
        ({}, "side[a]", False),
        (BOUGHT, "teeth", True),
        (BOUGHT, "flat", False),
    ],
)
def test_a_gear_names_its_faces(patch: dict[str, Any], role: str, made: bool) -> None:
    # F-410
    g = with_gear(**patch)
    assert check(g).errors == []
    g["aliases"]["seen"] = f"spur.{role}"
    assert (check(g).errors == []) == made


@pytest.mark.parametrize(
    "patch",
    [
        {"operation": None},
        {"operation": "cut"},
        {"module": "0.5 mm"},
        {"diametral_pitch": None},
        {"teeth": None},
        {**BOUGHT, "operation": "add"},
        {**BOUGHT, "body": "main"},
        {**BOUGHT, "bore": {"diameter": "3.17 mm", "fit": "sliding"}},
    ],
)
def test_the_schema_refuses_a_gear_that_breaks_its_rules(patch: dict[str, Any]) -> None:
    errors = check(with_gear(**patch)).errors
    assert errors and all(e.startswith("schema:") for e in errors)


def test_a_bought_gear_is_a_reference_and_no_gear_is_copied() -> None:
    row = {"direction": {"axis": "X"}, "count": 2, "spacing": "50 mm"}
    copied = {"features": ["spur"], "id": "row", "intent": "i-0019", "linear": row,
              "type": "pattern"}
    edges = [{"edge": ["spur.end", "spur.bore"], "id": "mouth"}]
    broken = {"distance": "0.3 mm", "edges": edges, "id": "eased", "intent": "i-0019",
              "type": "chamfer"}
    for patch in ({}, BOUGHT):
        g = with_gear(**patch)
        g["features"].append(copied)
        assert any("is a gear" in e for e in check(g).errors)
        # Only a printed one is part of a body, which a feature can work on.
        g = with_gear(**patch)
        g["features"].append(broken)
        assert (check(g).errors == []) == (patch == {})
    correction = {"printer": "bambu-lab-p1s", "material": "pla", "per_side": "0.2 mm"}
    for value in ("hole_shrink", "sliding"):
        g = with_gear(fit_correction={**correction, "value": value})
        assert (check(g).errors == []) == (value == "hole_shrink")
    g = with_gear(bore=None, fit_correction={**correction, "value": "hole_shrink"})
    assert any("without a bore" in e for e in check(g).errors)


@pytest.mark.parametrize(("plane", "tilt", "said"), [
    ("XY", {"about": "Y", "angle": "30 deg"}, None),
    ("YZ", {"about": "Y", "angle": "bend / 2", "hinge": "40 mm"}, None),
    # Rule 22: it turns about a line that lies in it.
    ("XZ", {"about": "Y", "angle": "30 deg"}, "Y does not lie in the plane"),
    ("XY", {"about": "Y"}, "schema: "),
    ("XY", {"about": "Y", "angle": 30}, "schema: "),
    ("XY", {"axis": "Y", "angle": "30 deg"}, "schema: "),
])
def test_a_sketch_lies_on_a_tilted_plane(plane: str, tilt: dict[str, Any], said: str | None) -> None:
    g = copy.deepcopy(SAMPLE)
    flat = next(f for f in g["features"] if f["type"] == "sketch" and "plane" in f["on"])
    flat["on"] = {"plane": plane, "offset": "4 mm", "tilt": tilt}
    errors = check(g).errors
    assert any(said in e for e in errors) if said else errors == [], errors


def test_nothing_but_a_sketch_on_a_plane_is_tilted() -> None:
    tilt = {"about": "Y", "angle": "30 deg"}
    g = copy.deepcopy(SAMPLE)
    on_face = next(f for f in g["features"] if f["type"] == "sketch" and "face" in f["on"])
    on_face["on"]["tilt"] = tilt
    assert any(e.startswith("schema: ") for e in check(g).errors)
    g = copy.deepcopy(SAMPLE)
    g["features"].append({"id": "copy", "type": "mirror", "intent": g["features"][0]["intent"],
                          "features": [g["features"][1]["id"]], "plane": {"plane": "YZ"}})
    assert check(g).errors == []
    g["features"][-1]["plane"]["tilt"] = tilt
    assert any(e.startswith("schema: ") for e in check(g).errors)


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


# The rail's outline as one shape instead of four lines (section 4.2).
RAIL_SHAPES: dict[str, dict[str, Any]] = {
    "rect": {"centre": ["45 mm", "-34 mm"], "length": "50 mm", "width": "8 mm"},
    "slot": {"centre": ["45 mm", "-34 mm"], "between_centres": "42 mm", "width": "8 mm"},
    "slot_between": {"from": ["24 mm", "-34 mm"], "to": ["66 mm", "-34 mm"], "width": "8 mm"},
    "polygon": {"centre": ["45 mm", "-34 mm"], "sides": 6, "across_flats": "8 mm"},
    "wing": {"naca": "6412", "leading_edge": ["20 mm", "-34 mm"], "chord": "50 mm"},
    "spline": {"points": [["20 mm", "-34 mm"], ["45 mm", "-38 mm"], ["70 mm", "-34 mm"]], "closed": True},
    "drawing": {
        "centre": ["45 mm", "-34 mm"],
        "width": "50 mm",
        "size": [25, 4],
        "loops": ["M -12.5 -2 L 10.5 -2 A 12.5 0 10.5 2 L -12.5 2 L -12.5 -2", "O 0 0 2"],
    },
}


def shaped_rail(shape: str, side: str, **patch: Any) -> dict[str, Any]:
    """The sample with a rail drawn as one shape, its top edge rounded along
    ``side``."""
    g = copy.deepcopy(SAMPLE)
    drawn = {k: v for k, v in (RAIL_SHAPES[shape] | patch).items() if v is not None}
    kind = shape.removesuffix("_between")
    feature(g, "rail_sketch")["entities"] = [{"id": "r", kind: drawn}]
    face = f"rail.side[{side}]"
    feature(g, "rail_round")["edges"] = [{"id": "rail", "edge": ["rail.end", face]}]
    return g


@pytest.mark.parametrize(
    ("shape", "patch", "side", "ok"),
    [
        ("rect", {}, "r.south", True),
        ("rect", {"corner_radius": "2 mm", "angle": "5 deg"}, "r.north_west", True),
        ("rect", {}, "r.north_west", False),
        ("rect", {}, "r", False),
        ("slot", {}, "r.east", True),
        ("slot", {}, "r.south_east", False),
        # From point to point, the sides have the same names (F-106).
        ("slot_between", {}, "r.east", True),
        ("slot_between", {}, "r.south_east", False),
        ("polygon", {}, "r.s6", True),
        ("polygon", {}, "r.s7", False),
        ("polygon", {"sides": "bolts"}, "r.s7", True),
        ("polygon", {"across_flats": None, "across_corners": "9 mm"}, "r.s1", True),
        ("wing", {}, "r.upper", True),
        ("wing", {"angle": "-8 deg", "flipped": True, "trailing_edge": "1 mm"}, "r.trailing", True),
        ("wing", {}, "r.south", False),
        ("wing", {}, "r", False),
        # A curve through points is one side, named as a line is.
        ("spline", {}, "r", True),
        ("spline", {"closed": False, "smooth": "start", "end_angle": "0 deg"}, "r", True),
        ("spline", {}, "r.upper", False),
        # Every line, arc and circle of a drawing, over all its outlines.
        ("drawing", {}, "r.c2", True),
        ("drawing", {"angle": "15 deg"}, "r.c5", True),
        ("drawing", {}, "r.c6", False),
        ("drawing", {}, "r", False),
    ],
)
def test_a_shape_names_its_sides(shape: str, patch: dict[str, Any], side: str, ok: bool) -> None:
    errors = check(shaped_rail(shape, side, **patch)).errors
    assert any(f"no entity {side!r}" in e for e in errors) != ok, errors
    assert (errors == []) == ok, errors


@pytest.mark.parametrize(
    ("shape", "patch"),
    [
        ("rect", {"width": None}),
        ("slot", {"length": "9 mm"}),
        ("slot", {"centre": None}),
        # One way or the other, never both (section 4.2).
        ("slot", {"to": ["9 mm", "0 mm"]}),
        ("slot_between", {"to": None}),
        ("slot_between", {"angle": "5 deg"}),
        ("slot_between", {"centre": ["45 mm", "-34 mm"], "between_centres": "42 mm"}),
        ("polygon", {"across_corners": "9 mm"}),
        ("polygon", {"across_flats": None}),
        ("polygon", {"sides": 2}),
        ("wing", {"chord": None}),
        ("wing", {"naca": "23012"}),
        ("wing", {"naca": 6412}),
        ("spline", {"points": None}),
        ("spline", {"points": [["20 mm", "-34 mm"], ["70 mm", "-34 mm"]]}),
        # A closed curve has no ends.
        ("spline", {"smooth": "end"}),
        ("spline", {"start_angle": "0 deg"}),
        ("spline", {"closed": False, "smooth": "middle"}),
        ("drawing", {"width": None}),
        ("drawing", {"loops": []}),
        ("drawing", {"loops": ["M 0 0 Q 1 1 2 2"]}),
        ("drawing", {"loops": ["O 0 0"]}),
    ],
)
def test_the_schema_refuses_a_shape_without_its_sizes(shape: str, patch: dict[str, Any]) -> None:
    errors = check(shaped_rail(shape, "r.south", **patch)).errors
    assert any(e.startswith("schema: ") for e in errors), errors


@pytest.mark.parametrize(
    ("shape", "side", "ok"),
    [
        ("rect", "east", True),
        ("slot", "north", True),
        ("slot", "east", False),
        ("polygon", "s1", True),
        ("wing", "trailing", True),
        ("wing", "upper", False),
        ("drawing", "c1", True),
        ("drawing", "c2", False),
    ],
)
def test_a_straight_side_can_be_an_axis(shape: str, side: str, ok: bool) -> None:
    first = {"polygon": "r.s1", "wing": "r.upper", "drawing": "r.c1"}
    g = shaped_rail(shape, first.get(shape, "r.south"))
    feature(g, "vents")["linear"]["direction"] = {"sketch_line": f"rail_sketch.r.{side}"}
    assert (check(g).errors == []) == ok, check(g).errors


@pytest.mark.parametrize(
    ("patch", "face", "ok"),
    [
        ({"operation": "cut"}, "slot.side[s.south]", True),
        ({"operation": "cut"}, "slot.start", True),
        ({"operation": "cut"}, "slot.end", False),
        ({"operation": "cut", "direction": "symmetric"}, "slot.start", False),
        # Only a cut runs through the body.
        ({"operation": "add"}, "slot.side[s.south]", False),
    ],
)
def test_a_cut_through_the_body_has_no_floor(patch: dict[str, str], face: str, ok: bool) -> None:
    g = copy.deepcopy(SAMPLE)
    intent = feature(g, "rail_sketch")["intent"]
    rect = {"centre": ["0 mm", "0 mm"], "length": "9 mm", "width": "4 mm"}
    g["features"] += [
        {"id": "slot_sketch", "type": "sketch", "intent": intent, "on": {"plane": "XY"},
         "entities": [{"id": "s", "rect": rect}]},
        {"id": "slot", "type": "extrude", "intent": intent, "profile": "slot_sketch",
         "distance": "through", **patch},
    ]
    g["aliases"]["checked"] = face
    assert (check(g).errors == []) == ok, check(g).errors


FOLLOWS = {"schema_version": 1, "part": "side_pod_right", "bodies": [], "features": [],
           "mirrored": {"of": "side_pod_left", "plane": "XZ", "intent": "part-side-pod-right",
                        "texts": {"side_mark": "R"}}}


@pytest.mark.parametrize(("patch", "ok"), [
    ({}, True),
    ({"name": "Right side pod", "orientation": {"up": "-Z"}, "target": "p1s_pla"}, True),
    ({"mirrored": {"of": "side_pod_left", "plane": "XZ"}}, False),
    ({"mirrored": {"of": "side_pod_left", "plane": "-Y", "intent": "why"}}, False),
    # What it is made of is its original's.
    ({"bodies": ["main"]}, False),
    ({"aliases": {"top": "floor.end"}}, False),
    ({"features": SAMPLE["features"][:1]}, False),
])
def test_a_part_that_follows_another_one_has_nothing_of_its_own(
    patch: dict[str, Any], ok: bool
) -> None:
    assert check({**copy.deepcopy(FOLLOWS), **patch}).ok == ok


def test_only_a_part_that_follows_another_one_has_no_body() -> None:
    assert not check({**copy.deepcopy(SAMPLE), "bodies": []}).ok


def test_nothing_uses_a_sketch_from_before_the_part_was_mirrored() -> None:
    g = copy.deepcopy(SAMPLE)
    intent = g["features"][0]["intent"]
    image = {"id": "mirror_image", "type": "mirror_image", "intent": intent, "plane": "XZ"}
    g["features"].append(image)
    assert check(g).errors == []
    sketch = next(f["id"] for f in g["features"] if f["type"] == "sketch")
    g["features"].append({"id": "late", "type": "extrude", "intent": intent, "profile": sketch,
                          "distance": "2 mm", "operation": "add"})
    assert check(g).errors == [f"late: profile: {sketch!r} is from before the part was mirrored or cut"]
    image["body"] = "main"
    assert any(e.startswith("schema: ") for e in check(g).errors)


SPLIT = {"cuts": [{"id": "c1", "across": "X", "at": "half + 3 mm"},
                  {"id": "c2", "across": "Y", "at": "0 mm", "within": {"c1": "after"}}],
         "joints": [{"id": "chassis_joint_1_2", "cut": "c1", "between": ["chassis_1", "chassis_2"],
                     "kind": "pins", "loose": "chassis_joint_1_2_pin"}]}
PIECE = {"schema_version": 1, "part": "chassis_2", "bodies": [], "features": [],
         "piece": {"of": "chassis", "number": 2, "sides": {"c1": "after", "c2": "before"},
                   "intent": "part-chassis-split"}}


@pytest.mark.parametrize(("patch", "said"), [
    ({}, None),
    ({"cuts": [SPLIT["cuts"][0], SPLIT["cuts"][0]]}, "cut 'c1' is there twice"),
    ({"cuts": SPLIT["cuts"][::-1]}, "'c2' names 'c1', which is no earlier cut"),
    ({"cuts": SPLIT["cuts"][1:], "joints": SPLIT["joints"]}, "is at 'c1', which is no cut"),
    ({"cuts": []}, "schema: "),
    ({"cuts": [{"id": "c1", "across": "+X", "at": "3 mm"}]}, "schema: "),
])
def test_a_part_says_where_it_is_cut(patch: dict[str, Any], said: str | None) -> None:
    errors = check({**copy.deepcopy(SAMPLE), "split": {**SPLIT, **patch}}).errors
    assert errors == [] if said is None else any(said in e for e in errors), errors


@pytest.mark.parametrize(("patch", "ok"), [
    ({}, True),
    ({"orientation": {"up": "-Z"}, "features": SAMPLE["features"][:1]}, True),
    ({"piece": {**PIECE["piece"], "number": 0}}, False),
    ({"piece": {**PIECE["piece"], "sides": {"c1": "left"}}}, False),
    # A piece is not cut itself.
    ({"split": SPLIT}, False),
])
def test_a_piece_says_which_one_it_is(patch: dict[str, Any], ok: bool) -> None:
    assert check({**copy.deepcopy(PIECE), **patch}).ok == ok


def test_a_joint_sits_on_the_face_of_a_cut() -> None:
    g = copy.deepcopy(SAMPLE)
    intent = g["features"][0]["intent"]
    g["features"] += [
        {"id": "cut_piece", "type": "cut_piece", "intent": intent,
         "sides": [{"cut": "c1", "across": "X", "at": "3 mm", "side": "after"}]},
        {"id": "bore", "type": "hole", "intent": intent, "on": {"face": "cut_piece[c1].face"},
         "at": [{"id": "p1", "at": ["0 mm", "0 mm"]}], "kind": "plain", "diameter": "4 mm",
         "depth": "6 mm"},
    ]
    assert check(g).errors == []
    g["features"][-1]["on"] = {"face": "cut_piece[c2].face"}
    assert check(g).errors == [
        "bore: on: 'cut_piece[c2].face': a cut_piece makes no face 'face'"]
