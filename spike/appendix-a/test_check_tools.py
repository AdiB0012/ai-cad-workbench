"""ACW-20: the tool definitions pass, and each check refuses a broken one."""

from __future__ import annotations

import copy
from collections.abc import Callable
from typing import Any

import pytest

from check_tools import APPENDIX, check, load, to_feature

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
    d["catalogue_only"][0]["name"] = "add_hole"


def _missing_feature_tool(d: dict[str, Any]) -> None:
    d["catalogue_only"] = [t for t in d["catalogue_only"] if t["name"] != "add_boolean"]


def _confirming_read(d: dict[str, Any]) -> None:
    tool(d, "measure")["risk"] = "confirm"


def _twenty_one(d: dict[str, Any]) -> None:
    d["tools"].append(dict(tool(d, "measure"), name="measure_again"))


CASES: dict[str, tuple[Callable[[dict[str, Any]], None], str]] = {
    "a length whose name has no unit": (_length_without_unit, "must end in _mm"),
    "a number whose name has no unit": (_number_without_unit, "without a unit in its name"),
    "a hole tool that takes a raw diameter": (_raw_diameter_allowed, "takes a raw diameter_mm"),
    "references without REF errors": (_no_ref_errors, "cannot fail with REF_NOT_FOUND"),
    "a worker tool without KERNEL_FAILED": (_no_kernel_error, "cannot fail with KERNEL_FAILED"),
    "an error code outside the fixed list": (_unknown_error, "unknown error codes"),
    "an example that does not fit its schema": (_example_off_schema, "example input radius_mm"),
    "a fillet edge without an id": (_edge_without_id, "as a feature-graph entry"),
    "a requirement that does not exist": (_unknown_requirement, "F-999 is in neither"),
    "a name defined twice": (_duplicate_name, "defined twice"),
    "a feature type without a tool": (_missing_feature_tool, "no add_boolean"),
    "a read tool that asks for confirmation": (_confirming_read, "needs no confirmation"),
    "more than 20 full definitions": (_twenty_one, "21 full definitions"),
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
