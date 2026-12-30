"""ACW-20: the tool definitions pass, and each check refuses a broken one."""

from __future__ import annotations

import copy
from collections.abc import Callable
from typing import Any

import pytest

from check_tools import APPENDIX, FULL_COUNT, REPO, check, load, to_feature, validate_edit, validator

DOC = load()


def tool(doc: dict[str, Any], name: str) -> dict[str, Any]:
    return next(t for t in doc["tools"] if t["name"] == name)


def test_the_catalogue_is_valid() -> None:
    assert check(DOC) == []


def test_a_hole_tool_input_becomes_an_appendix_b_entry() -> None:
    entry = to_feature(tool(DOC, "add_hole"), tool(DOC, "add_hole")["example"]["input"])
    assert entry == {
        "at": [
            {"at": ["30 mm", "-34 mm"], "id": "rear"},
            {"at": ["60 mm", "-34 mm"], "id": "front"},
        ],
        "id": "servo_inserts",
        "intent": "i-0001",
        "kind": "heat_insert",
        "on": {"face": "rail.end"},
        "size": "M3",
        "type": "hole",
    }


def test_an_expression_stays_an_expression() -> None:
    entry = to_feature(tool(DOC, "add_extrude"), tool(DOC, "add_extrude")["example"]["input"])
    assert entry["distance"] == "rail_h"


def _length_without_unit(d: dict[str, Any]) -> None:
    props = tool(d, "add_extrude")["input"]["properties"]
    props["distance"] = props.pop("distance_mm")


def _number_without_unit(d: dict[str, Any]) -> None:
    tool(d, "measure")["measure"]["properties"]["width"] = {"type": "number"}


def _raw_diameter_allowed(d: dict[str, Any]) -> None:
    del tool(d, "add_hole")["input"]["allOf"]


def _no_ref_errors(d: dict[str, Any]) -> None:
    t = tool(d, "add_fillet")
    t["errors"] = [e for e in t["errors"] if e != "REF_AMBIGUOUS"]


def _no_kernel_error(d: dict[str, Any]) -> None:
    t = tool(d, "add_extrude")
    t["errors"] = [e for e in t["errors"] if e != "KERNEL_FAILED"]


def _unknown_error(d: dict[str, Any]) -> None:
    tool(d, "measure")["errors"].append("OOPS")


def _example_off_schema(d: dict[str, Any]) -> None:
    tool(d, "add_fillet")["example"]["input"]["radius_mm"] = "1.5 mm"


def _edge_without_id(d: dict[str, Any]) -> None:
    del tool(d, "add_fillet")["example"]["input"]["edges"][0]["id"]


def _unknown_requirement(d: dict[str, Any]) -> None:
    tool(d, "measure")["requirements"].append("F-999")


def _duplicate_name(d: dict[str, Any]) -> None:
    d["tools"][0]["name"] = "add_hole"


def _missing_feature_tool(d: dict[str, Any]) -> None:
    d["tools"] = [t for t in d["tools"] if t["name"] != "add_boolean"]


def _confirming_read(d: dict[str, Any]) -> None:
    tool(d, "measure")["risk"] = "confirm"


def _one_too_many(d: dict[str, Any]) -> None:
    d["tools"].append(dict(tool(d, "measure"), name="measure_again"))


CASES: dict[str, tuple[Callable[[dict[str, Any]], None], str]] = {
    "a length whose name has no unit": (
        _length_without_unit,
        "distance is a number without a unit",
    ),
    "a number whose name has no unit": (_number_without_unit, "without a unit in its name"),
    "a hole tool that takes a raw diameter": (_raw_diameter_allowed, "takes a raw"),
    "references without REF errors": (_no_ref_errors, "cannot fail with REF_NOT_FOUND"),
    "a worker tool without KERNEL_FAILED": (_no_kernel_error, "cannot fail with KERNEL_FAILED"),
    "an error code outside the fixed list": (_unknown_error, "unknown error codes"),
    "an example that does not fit its schema": (_example_off_schema, "example input radius_mm"),
    "a fillet edge without an id": (_edge_without_id, "as a feature-graph entry"),
    "a requirement that does not exist": (_unknown_requirement, "F-999 is in neither"),
    "a name defined twice": (_duplicate_name, "defined twice"),
    "a feature type without a tool": (_missing_feature_tool, "no add_boolean"),
    "a read tool that asks for confirmation": (_confirming_read, "needs no confirmation"),
    "one full definition too many": (_one_too_many, f"{FULL_COUNT + 1} full definitions"),
}


@pytest.mark.parametrize("case", list(CASES))
def test_the_check_refuses(case: str) -> None:
    doc = copy.deepcopy(DOC)
    mutate, expected = CASES[case]
    mutate(doc)
    problems = check(doc)
    assert any(expected in p for p in problems), problems


def test_the_appendix_table_cannot_drift_from_the_json() -> None:
    text = APPENDIX.read_text(encoding="utf-8")
    assert check(DOC, text) == []
    changed = text.replace(
        "| `measure@1` | yes | read | safe |", "| `measure@1` | yes | read | confirm |"
    )
    assert any("table: measure" in p for p in check(DOC, changed))
    dropped = "\n".join(line for line in text.splitlines() if "`export@1`" not in line)
    assert any("table: export" in p for p in check(DOC, dropped))


# ---- Findings of the PR #9 review ---------------------------------------------


def test_the_appendix_has_the_path_the_rules_name() -> None:
    assert APPENDIX.name == "appendix-a-tools.md"
    for rule in ("CLAUDE.md", ".claude/rules/tools.md"):
        assert "docs/appendix-a-tools.md" in (REPO / rule).read_text(encoding="utf-8")
    # The rule for the documents covers them all, so a renamed appendix keeps it.
    assert '"docs/**"' in (REPO / ".claude/rules/specification.md").read_text(encoding="utf-8")


def test_the_table_check_compares_what_a_tool_does_and_cites() -> None:
    text = APPENDIX.read_text(encoding="utf-8")
    summary = tool(DOC, "find_faces")["summary"]
    assert any("table: find_faces" in p for p in check(DOC, text.replace(summary, "Finds faces.")))
    cites = "| F-106, F-110 |"
    assert any("table: " in p for p in check(DOC, text.replace(cites, "| F-106 |", 1)))


def test_find_faces_can_search_by_role() -> None:
    v = validator(tool(DOC, "find_faces")["input"], DOC["$defs"])
    assert v.is_valid({"part": "chassis", "feature": "servo_inserts", "role": "wall"})


@pytest.mark.parametrize(
    ("name", "field", "value"),
    [
        ("add_fillet", "radius_mm", -5),
        ("add_shell", "thickness_mm", 0),
        ("add_extrude", "distance_mm", -5),
        ("add_chamfer", "distance_mm", -5),
        ("add_revolve", "angle_deg", 400),
    ],
)
def test_sizes_and_angles_are_bounded(name: str, field: str, value: float) -> None:
    t = tool(DOC, name)
    probe = dict(t["example"]["input"], **{field: value})
    assert not validator(t["input"], DOC["$defs"]).is_valid(probe)


def test_an_unbounded_size_is_refused_by_the_check() -> None:
    d = copy.deepcopy(DOC)
    tool(d, "add_fillet")["input"]["properties"]["radius_mm"] = {"$ref": "#/$defs/length_mm"}
    assert any("radius_mm is a size" in p for p in check(d))


def test_a_pattern_spacing_of_zero_is_refused() -> None:
    t = tool(DOC, "add_pattern")
    probe = copy.deepcopy(t["example"]["input"])
    probe["linear"]["spacing_mm"] = 0
    assert not validator(t["input"], DOC["$defs"]).is_valid(probe)


def test_set_feature_edits_keep_the_add_tools_rules() -> None:
    hole = tool(DOC, "add_hole")["example"]["input"]
    assert validate_edit(DOC, "hole", hole, {"diameter_mm": 9}) != []
    assert validate_edit(DOC, "hole", hole, {"depth_mm": 20}) != []
    extrude = tool(DOC, "add_extrude")["example"]["input"]
    assert validate_edit(DOC, "extrude", extrude, {"distance": "3"}) != []
    assert validate_edit(DOC, "extrude", extrude, {"distance_mm": 3.5}) == []


def test_a_fit_critical_hole_refuses_a_raw_depth() -> None:
    t = tool(DOC, "add_hole")
    v = validator(t["input"], DOC["$defs"])
    assert not v.is_valid(dict(t["example"]["input"], depth_mm=20))
    plain = {k: v for k, v in t["example"]["input"].items() if k != "size"}
    assert v.is_valid(dict(plain, kind="plain", diameter_mm=5, depth_mm=20))


@pytest.mark.parametrize("name", ["add_mirror", "add_sketch", "add_revolve"])
def test_references_behind_a_ref_need_the_ref_errors(name: str) -> None:
    d = copy.deepcopy(DOC)
    t = tool(d, name)
    t["errors"] = [e for e in t["errors"] if not e.startswith("REF_")]
    assert any(f"{name}: takes face references" in p for p in check(d))


def test_a_fit_critical_tool_without_a_kind_is_refused() -> None:
    d = copy.deepcopy(DOC)
    t = tool(d, "add_hole")
    del t["input"]["properties"]["kind"]
    assert any("has no kind" in p for p in check(d))


@pytest.mark.parametrize(
    "name", ["add_pin", "add_dovetail", "add_alignment_pin", "add_snap_fit"]
)
def test_a_joint_takes_a_fit_class_and_no_clearance(name: str) -> None:
    # F-503: a joint's layout is the model's, its female end's size the
    # fit table's.
    assert not [p for p in check() if p.startswith(f"{name}:")]
    d = copy.deepcopy(DOC)
    tool(d, name)["input"]["properties"]["hole_d_mm"] = {"$ref": "#/$defs/positive_length_mm"}
    assert any(f"{name}: takes a raw hole_d_mm" in p for p in check(d))
    d = copy.deepcopy(DOC)
    tool(d, name)["input"]["properties"]["clearance_mm"] = {"type": "number"}
    assert any(f"{name}: takes a raw clearance_mm" in p for p in check(d))
    d = copy.deepcopy(DOC)
    tool(d, name)["input"]["required"].remove("fit")
    assert any(f"{name}: a joint needs fit" in p for p in check(d))


def test_a_whole_joint_takes_no_size() -> None:
    # F-507: the rules engine sizes both ends for the cut they meet on.
    d = copy.deepcopy(DOC)
    tool(d, "add_joint")["input"]["properties"]["a"]["properties"]["depth_mm"] = {"type": "number"}
    assert any("add_joint: takes a raw a/depth_mm" in p for p in check(d))
    d = copy.deepcopy(DOC)
    tool(d, "add_joint")["input"]["properties"]["fit"] = {"enum": ["tight"]}
    assert any("add_joint: a joint's fit is one of" in p for p in check(d))


def test_a_cut_says_where_it_lies_and_no_size_of_a_joint() -> None:
    d = copy.deepcopy(DOC)
    cut = tool(d, "split_part")["input"]["properties"]["cuts"]["items"]["properties"]
    cut["pin_d_mm"] = {"type": "number"}
    assert any("split_part: takes a raw cuts/[]/pin_d_mm" in p for p in check(d))


def test_a_snap_fit_takes_no_thickness() -> None:
    # F-503: the material's strain limit sizes a snap fit's arm.
    d = copy.deepcopy(DOC)
    tool(d, "add_snap_fit")["input"]["properties"]["thickness_mm"] = {
        "$ref": "#/$defs/positive_length_mm"
    }
    assert any("add_snap_fit: takes a raw thickness_mm" in p for p in check(d))


def test_an_interface_names_its_pin_and_no_hole() -> None:
    # F-118: the joint's kind and size say the holes of both sides.
    for name, group in (("set_interface", "joint"), ("apply_interface", None)):
        d = copy.deepcopy(DOC)
        fields = tool(d, name)["input"]["properties"]
        fields = fields[group]["properties"] if group else fields
        fields["hole_d_mm"] = {"$ref": "#/$defs/positive_length_mm"}
        assert any(f"{name}: takes a raw" in p and "hole_d_mm" in p for p in check(d))


def test_a_gear_names_its_shaft_and_no_hole() -> None:
    # F-410: the rules engine makes the bore from the shaft's own diameter.
    d = copy.deepcopy(DOC)
    bore = tool(d, "add_gear")["input"]["properties"]["bore"]
    bore["properties"]["hole_d_mm"] = {"type": "number"}
    assert any("add_gear: takes a raw bore/hole_d_mm" in p for p in check(d))
    d = copy.deepcopy(DOC)
    tool(d, "gear_mesh")["input"]["properties"]["tip_d_mm"] = {"type": "number"}
    assert any("gear_mesh: takes a raw tip_d_mm" in p for p in check(d))


def test_a_fit_correction_takes_no_number() -> None:
    # F-904: the rules engine works a correction out from the user's report.
    assert not [p for p in check() if p.startswith("propose_fit_correction:")]
    d = copy.deepcopy(DOC)
    tool(d, "propose_fit_correction")["input"]["properties"]["per_side_mm"] = {"type": "number"}
    assert any("propose_fit_correction: fit-critical, but has no kind" in p for p in check(d))


def test_a_raw_diameter_inside_a_list_item_is_refused() -> None:
    d = copy.deepcopy(DOC)
    item = tool(d, "add_hole")["input"]["properties"]["at"]["oneOf"][0]["items"]
    item["properties"]["hole_d_mm"] = {"$ref": "#/$defs/positive_length_mm"}
    assert any("takes a raw at/[]/hole_d_mm" in p for p in check(d))


def test_a_fit_critical_tool_is_checked_in_any_group() -> None:
    d = copy.deepcopy(DOC)
    t = tool(d, "add_hole")
    t["group"] = "modeling"
    del t["input"]["allOf"]
    assert any("add_hole: takes a raw" in p for p in check(d))


def test_a_manufacturing_tool_must_say_whether_it_is_fit_critical() -> None:
    d = copy.deepcopy(DOC)
    del tool(d, "add_hole")["fit_critical"]
    assert any("must be marked fit_critical" in p for p in check(d))


@pytest.mark.parametrize(
    "schema",
    [
        {"type": "integer"},
        {"type": ["number", "null"]},
        {"type": "array", "items": {"type": "number"}},
        {"anyOf": [{"type": "number"}, {"type": "string"}]},
        {"$ref": "#/$defs/length_mm"},
    ],
    ids=["integer", "type list", "array of numbers", "anyOf", "ref"],
)
def test_every_numeric_form_needs_a_unit_in_its_name(schema: dict[str, Any]) -> None:
    d = copy.deepcopy(DOC)
    tool(d, "measure")["measure"]["properties"]["wall"] = schema
    assert any("measure: measure: wall" in p for p in check(d))
