"""Check Appendix A's tool definitions against the tool contract and Appendix B.

    uv run --frozen --project spike/appendix-a python spike/appendix-a/check_tools.py

What it checks, per definition in docs/appendix-a/tools-v1.json:

- the contract fields of docs/architecture.md, "Tool layer contract": name,
  version, group, effect, risk, executor, input, result measurements, errors;
- that input and measure are valid JSON Schemas, and the example fits them;
- .claude/rules/tools.md: every numeric field, in any form and behind any
  $ref, carries its unit in its name; sizes use the bounded definitions;
  and a fit-critical tool refuses every diameter or depth field, wherever
  it sits in the input, for the kinds whose numbers come from targets.lock,
  or, for a joint, takes a fit class and no clearance or female-end size;
- error lists: a tool whose input can reach a face or edge reference, through
  any $ref, can fail with REF_NOT_FOUND and REF_AMBIGUOUS, and a tool the
  worker runs can fail with KERNEL_FAILED;
- set_feature: an edit is merged into the feature's inputs and validated
  against the add tool's schema (validate_edit);
- every requirement id it cites exists in the Pflichtenheft or the
  architecture;
- Appendix B: every feature type has an add tool, and the example of each
  feature tool, turned into a feature-graph entry, validates against the
  Appendix B schema;
- that the catalogue table in the appendix's text matches the JSON, so the
  two cannot drift apart.

R0 spike code (ACW-20). In R1 the definitions live in Rust and these checks
become its tests (NF-24).
"""

from __future__ import annotations

import copy
import json
import re
import sys
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator

REPO = Path(__file__).resolve().parents[2]
TOOLS = REPO / "docs" / "appendix-a" / "tools-v1.json"
APPENDIX = REPO / "docs" / "appendix-a-tools.md"
FEATURE_SCHEMA = REPO / "docs" / "appendix-b" / "feature-graph.schema.json"
DOCS = [REPO / "docs" / "pflichtenheft.md", REPO / "docs" / "architecture.md"]

GROUPS = {"modeling", "query", "component", "manufacturing", "analysis", "export", "project"}
EFFECTS = {"read", "propose", "io"}
RISKS = {"safe", "confirm", "never_ai"}
EXECUTORS = {"core", "rules", "worker", "analysis", "program"}
ERRORS = {
    "INVALID_INPUT",
    "REF_NOT_FOUND",
    "REF_AMBIGUOUS",
    "KERNEL_FAILED",
    "CHECK_FAILED",
    "LIMIT_EXCEEDED",
    "WORKER_CRASHED",
    "DENIED",
}
# Every feature type that a tool of its own adds. A split joint has none:
# add_joint writes both of its ends (section 2.23, F-507).
FEATURE_TYPES = [
    "sketch",
    "extrude",
    "revolve",
    "loft",
    "sweep",
    "fillet",
    "chamfer",
    "shell",
    "boolean",
    "pattern",
    "mirror",
    "hole",
    "standard_part",
    "component",
    "import",
    "pin",
    "alignment_pin",
    "dovetail",
    "snap_fit",
    "text",
    "gear",
]
# A score runs from 0 to 100, 100 the best (Appendix A, 2.2). `one_to` is a
# scale, such as 7 for 1:7 (F-103), and `_px` a place on an image (F-704).
UNIT_SUFFIX = re.compile(r"_(mm|mm2|mm3|px|deg|g|g_mm2|g_per_cm3|kj_per_m2|mpa|c|pct|unit)$|(^|_)score$|^one_to$")
# Integers are counts. Their names must say so. `version`, `record` and
# `replaces` number rather than count: a tool's version, a print record's id
# in prints.jsonl, and a decision's place in the list (F-212). `strength`
# ranks the joints from 1 to 3 (F-507). `sides` is how many sides a polygon
# has (F-101), and `diametral_pitch` how many teeth a gear has for each inch
# (F-410). `plate` and `copy` are the numbers of a build plate and of a piece
# of a part on it (F-511), and `number` the one engraved on a piece of a part
# that is printed in several (F-803).
COUNT_NAMES = re.compile(
    r"^(count|copies|bytes|triangles|closed_loops|open_chains|sides|version|record|answers|replaces|strength"
    r"|diametral_pitch|plate|copy|number)$|_count$|(^|_)teeth$"
)
# Numbers that have no unit in their name. `value_resolved` stands beside its
# unit, and `times` is how often a term counts in a number (F-208). The two
# ratios of a gear pair have none (F-410). `was_one_to` is a scale, and `was`
# and `now` are values of a parameter, in the unit that stands beside them
# (F-103). `position` is in degrees or millimetres, by the kind of its joint
# (F-113).
BARE_NUMBERS = {
    "value_resolved", "times", "ratio", "contact_ratio", "was", "now", "was_one_to", "position",
}
# Money: the unit is the project's currency, which stands beside it (F-409).
MONEY = re.compile(r"(^|_)(price|cost)$")
# Fields that would carry a fit-critical size, wherever they sit in the input.
FIT_FIELD = re.compile(r"(^|_)(d|diameter|depth|bore_d|hole_d)_mm$")
# Fields that would carry a joint's clearance, or the size of its female end
# (F-503): the rules engine takes both from the fit class. A snap fit's arm
# thickness comes from the material's strain limit, never from the call.
JOINT_FIELD = re.compile(
    r"(^|_)(hole_d|slot|socket|clearance|gap|fit|thickness)(_[a-z]+)?_mm$"
)
FIT_CLASSES = ["press", "sliding", "loose"]
# The tools that build a whole joint, both ends in one call (F-507).
WHOLE_JOINTS = {"add_joint"}
# The tool that cuts a part into pieces and joins them (F-803). The one length
# it takes is where a cut lies; the rules engine sizes the joints.
CUTTING = {"split_part": {("cuts", "[]", "at_mm")}}
# The tools of gears (F-410), with the diameters each may take: a gear's bore
# names the shaft's own diameter, and the rules engine adds the fit to it.
GEARS: dict[str, set[tuple[str, ...]]] = {
    "add_gear": {("bore", "diameter_mm")},
    "gear_mesh": set(),
}
# The tools of interfaces (F-118), with the diameters and depths each may take:
# a pin's and a tail's own, whose hole and slot the rules engine sizes, and
# the diameter of a round outline.
INTERFACES: dict[str, set[tuple[str, ...]]] = {
    "set_interface": {("joint", "diameter_mm"), ("joint", "depth_mm"), ("outline", "d_mm")},
    "apply_interface": set(),
}
# The tool that builds a whole part from the app's own data. Its fields are
# named there and not in the schema. The calls it makes run through the
# registry, so a diameter for a hole whose size a fit decides is refused.
WHOLE_PARTS = {"add_ready_part"}
# Sizes that must be greater than zero.
SIZE_FIELD = re.compile(
    r"^(radius|thickness|distance|distance2|spacing|diameter|depth|d|length|corner_radius"
    r"|between_centres|across_flats|across_corners|height)_mm$"
)
REFERENCE_DEFS = {"face_ref", "face_name", "edge_pair", "named_edge_ref"}
# Tools whose names resolve later, not when they are called: a plan names
# faces its steps will make, and Verify resolves them after the build
# (section 2.8, F-204). A correction of a check is a check of the plan too:
# the message says which name the build lacks.
LATER_REFERENCES = {"submit_plan", "correct_checks"}
# Manufacturing tools that change the model but no fit: how a part lies on the
# plate (F-506), the fixes that make it print well (F-505), a warning the user
# accepts and that they print a part with supports (F-900).
NO_SIZES = {"set_orientation", "optimize_part", "accept_warning", "print_with_supports"}
TABLE_KINDS = ["heat_insert", "tapped", "captive_nut", "bearing_seat"]
REQ_ID = re.compile(r"^(F|NF|D|UC|AC)-\d+$|^AD-\d+$")
FULL_COUNT = 105


def load() -> dict[str, Any]:
    return json.loads(TOOLS.read_text(encoding="utf-8"))


def validator(schema: dict[str, Any], defs: dict[str, Any]) -> Draft202012Validator:
    return Draft202012Validator({**schema, "$defs": defs})


def check(doc: dict[str, Any] | None = None, text: str | None = None) -> list[str]:
    doc = load() if doc is None else doc
    text = APPENDIX.read_text(encoding="utf-8") if text is None else text
    defs = doc["$defs"]
    problems: list[str] = []
    known = "\n".join(p.read_text(encoding="utf-8") for p in DOCS)

    names = [t["name"] for t in doc["tools"]] + [t["name"] for t in doc["catalogue_only"]]
    for name in {n for n in names if names.count(n) > 1}:
        problems.append(f"{name}: defined twice")
    if len(doc["tools"]) != FULL_COUNT:
        problems.append(f"catalogue: {len(doc['tools'])} full definitions, not {FULL_COUNT}")
    for t in FEATURE_TYPES:
        if f"add_{t}" not in names:
            problems.append(f"catalogue: no add_{t} for the Appendix B feature type {t!r}")

    for t in [*doc["tools"], *doc["catalogue_only"]]:
        problems += contract(t, known)
    for t in doc["tools"]:
        problems += full(t, defs)
    problems += table_problems(doc, text)
    return problems


ROW = re.compile(
    r"^\| `([a-z][a-z0-9_]*)@(\d+)` \| (yes)? ?\| (\w+) \| (\w+) \| (.*) \| (.*) \|$", re.MULTILINE
)


def table_problems(doc: dict[str, Any], text: str) -> list[str]:
    """The appendix's catalogue table says what the JSON says."""
    in_json = {
        t["name"]: (
            t["version"],
            full,
            t["effect"],
            t["risk"],
            t["summary"],
            ", ".join(t["requirements"]),
        )
        for full, key in ((True, "tools"), (False, "catalogue_only"))
        for t in doc[key]
    }
    in_text = {m[1]: (int(m[2]), m[3] == "yes", m[4], m[5], m[6], m[7]) for m in ROW.finditer(text)}
    problems = []
    for name in sorted(in_json.keys() | in_text.keys()):
        if in_json.get(name) != in_text.get(name):
            problems.append(
                f"table: {name} reads {in_text.get(name)}, the JSON says {in_json.get(name)}"
            )
    return problems


def contract(t: dict[str, Any], known: str) -> list[str]:
    p, n = [], t["name"]
    if not re.fullmatch(r"[a-z][a-z0-9_]*", n) or not isinstance(t.get("version"), int):
        p.append(f"{n}: name or version is malformed")
    for key, allowed in (("group", GROUPS), ("effect", EFFECTS), ("risk", RISKS)):
        if t.get(key) not in allowed:
            p.append(f"{n}: {key} {t.get(key)!r} is not one of {sorted(allowed)}")
    if not t.get("executor") or not set(t["executor"]) <= EXECUTORS:
        p.append(f"{n}: executor {t.get('executor')} is not a subset of {sorted(EXECUTORS)}")
    if not t.get("requirements"):
        p.append(f"{n}: cites no requirement")
    for req in t.get("requirements", []):
        if REQ_ID.match(req) and not re.search(rf"\b{re.escape(req)}\b", known):
            p.append(f"{n}: requirement {req} is in neither document")
    if t.get("effect") == "read" and t.get("risk") == "confirm":
        p.append(f"{n}: a read tool needs no confirmation")
    return p


def full(t: dict[str, Any], defs: dict[str, Any]) -> list[str]:
    p, n = [], t["name"]
    for key in ("input", "measure"):
        try:
            Draft202012Validator.check_schema(t[key])
        except Exception as err:  # noqa: BLE001 - report every kind of schema error
            p.append(f"{n}: {key} is not a valid schema: {err}")
            continue
        p += [f"{n}: {key}: {m}" for m in unit_names(t[key], defs)]
    p += [f"{n}: input: {m}" for m in size_bounds(t["input"], defs)]
    errors = set(t.get("errors", []))
    if not errors <= ERRORS:
        p.append(f"{n}: unknown error codes {sorted(errors - ERRORS)}")
    if (
        reachable(t["input"], defs) & REFERENCE_DEFS
        and n not in LATER_REFERENCES
        and not {"REF_NOT_FOUND", "REF_AMBIGUOUS"} <= errors
    ):
        p.append(f"{n}: takes face references but cannot fail with REF_NOT_FOUND/REF_AMBIGUOUS")
    if t["effect"] == "propose" and "worker" in t["executor"] and "KERNEL_FAILED" not in errors:
        p.append(f"{n}: the worker runs it, but it cannot fail with KERNEL_FAILED")
    if (
        t["group"] == "manufacturing"
        and t["effect"] == "propose"
        and n not in NO_SIZES
        and not t.get("fit_critical")
    ):
        p.append(f"{n}: a manufacturing tool that proposes changes must be marked fit_critical")
    if t.get("fit_critical"):
        p += raw_sizes(t, defs)
    example = t.get("example", {})
    for key in ("input", "measure"):
        for err in validator(t[key], defs).iter_errors(example.get(key, {})):
            where = "/".join(str(x) for x in err.absolute_path)
            p.append(f"{n}: example {key} {where}: {err.message}")
    if t.get("feature_type"):
        p += feature_entry_problems(t)
    return p


def reachable(schema: Any, defs: dict[str, Any], seen: set[str] | None = None) -> set[str]:
    """Every $defs name a schema can reach, following $ref transitively."""
    seen = set() if seen is None else seen
    if isinstance(schema, dict):
        ref = schema.get("$ref", "")
        if ref.startswith("#/$defs/"):
            name = ref.rsplit("/", 1)[1]
            if name not in seen:
                seen.add(name)
                reachable(defs.get(name, {}), defs, seen)
        for value in schema.values():
            reachable(value, defs, seen)
    elif isinstance(schema, list):
        for value in schema:
            reachable(value, defs, seen)
    return seen


def resolve(schema: Any, defs: dict[str, Any]) -> Any:
    """A schema with a top-level $ref replaced by its definition."""
    while isinstance(schema, dict) and schema.get("$ref", "").startswith("#/$defs/"):
        schema = defs.get(schema["$ref"].rsplit("/", 1)[1], {})
    return schema


def kinds(schema: Any, defs: dict[str, Any]) -> set[str]:
    """The JSON types a schema can take, through $ref, type lists, oneOf and anyOf."""
    schema = resolve(schema, defs)
    if not isinstance(schema, dict):
        return set()
    found: set[str] = set()
    t = schema.get("type")
    found |= set(t) if isinstance(t, list) else {t} if t else set()
    for key in ("oneOf", "anyOf"):
        for sub in schema.get(key, []):
            found |= kinds(sub, defs)
    if "array" in found and "items" in schema:
        found |= {f"array of {k}" for k in kinds(schema["items"], defs)}
    return found


def children(schema: dict[str, Any]) -> list[Any]:
    """The subschemas that apply to the same instance as ``schema``."""
    subs: list[Any] = []
    for key in ("oneOf", "anyOf", "allOf"):
        subs += schema.get(key, [])
    for key in ("then", "else"):
        if key in schema:
            subs.append(schema[key])
    return subs


def unit_names(
    schema: Any, defs: dict[str, Any], path: str = "", seen: frozenset[str] = frozenset()
) -> list[str]:
    """Measured fields carry their unit in their name, in any form: a number,
    a type list with a number, a oneOf or anyOf with a number branch, an array
    of numbers, or any of these behind a $ref. Integers are counts and must be
    named as counts. A field named with a unit or as a count is not looked
    into: its parts share it."""
    if not isinstance(schema, dict):
        return []
    ref = schema.get("$ref", "")
    if ref.startswith("#/$defs/"):
        name = ref.rsplit("/", 1)[1]
        if name in seen:
            return []
        return unit_names(defs.get(name, {}), defs, path, seen | {name})
    found: list[str] = []
    for name, sub in schema.get("properties", {}).items():
        here = f"{path}/{name}" if path else name
        k = kinds(sub, defs)
        has_unit = bool(UNIT_SUFFIX.search(name) or MONEY.search(name))
        if {"number", "array of number"} & k and not has_unit and name not in BARE_NUMBERS:
            found.append(f"{here} is a number without a unit in its name")
        elif {"integer", "array of integer"} & k and not has_unit and not COUNT_NAMES.search(name):
            found.append(f"{here} is an integer, so a count, but its name does not say so")
        if not has_unit and not COUNT_NAMES.search(name):
            found += unit_names(sub, defs, here, seen)
    if "items" in schema:
        found += unit_names(schema["items"], defs, path, seen)
    for sub in children(schema):
        found += unit_names(sub, defs, path, seen)
    return found


def size_bounds(
    schema: Any, defs: dict[str, Any], path: str = "", seen: frozenset[str] = frozenset()
) -> list[str]:
    """Radii, distances, thicknesses, spacings, diameters and depths must be
    above zero, so they use the bounded definition."""
    if not isinstance(schema, dict):
        return []
    ref = schema.get("$ref", "")
    if ref.startswith("#/$defs/"):
        name = ref.rsplit("/", 1)[1]
        if name in seen:
            return []
        return size_bounds(defs.get(name, {}), defs, path, seen | {name})
    found: list[str] = []
    for name, sub in schema.get("properties", {}).items():
        here = f"{path}/{name}" if path else name
        if sub is False:  # a field that one way to give a shape rules out
            continue
        if SIZE_FIELD.match(name) and "positive_length_mm" not in reachable(sub, defs):
            found.append(f"{here} is a size; it must use positive_length_mm")
        found += size_bounds(sub, defs, here, seen)
    if "items" in schema:
        found += size_bounds(schema["items"], defs, path, seen)
    for sub in children(schema):
        found += size_bounds(sub, defs, path, seen)
    return found


def field_paths(
    schema: Any,
    defs: dict[str, Any],
    path: tuple[str, ...] = (),
    seen: frozenset[str] = frozenset(),
) -> list[tuple[str, ...]]:
    """Paths to every property an input schema allows. A list item is "[]"."""
    if not isinstance(schema, dict):
        return []
    ref = schema.get("$ref", "")
    if ref.startswith("#/$defs/"):
        name = ref.rsplit("/", 1)[1]
        if name in seen:
            return []
        return field_paths(defs.get(name, {}), defs, path, seen | {name})
    found: list[tuple[str, ...]] = []
    for name, sub in schema.get("properties", {}).items():
        found.append((*path, name))
        found += field_paths(sub, defs, (*path, name), seen)
    if "items" in schema:
        found += field_paths(schema["items"], defs, (*path, "[]"), seen)
    for sub in children(schema):
        found += field_paths(sub, defs, path, seen)
    return found


def place(instance: Any, path: tuple[str, ...], value: Any) -> bool:
    """Set ``value`` at ``path`` in an example instance. False when the
    example has no place there: no list item, or a scalar in the way."""
    node = instance
    for step in path[:-1]:
        if step == "[]":
            if not isinstance(node, list) or not node:
                return False
            node = node[0]
        elif isinstance(node, dict):
            node = node.setdefault(step, {})
        else:
            return False
    if not isinstance(node, dict):
        return False
    node[path[-1]] = value
    return True


def raw_sizes(t: dict[str, Any], defs: dict[str, Any]) -> list[str]:
    """A fit-critical tool refuses every diameter or depth field, wherever it
    sits in the input, for each kind whose numbers come from targets.lock.
    Each probe is the tool's own example with one field set, so no unknown
    key can make it fail for the wrong reason."""
    n = t["name"]
    properties = t["input"].get("properties", {})
    if n in WHOLE_JOINTS:
        return whole_joint(t, defs)
    if n in CUTTING:
        lengths = {p for p in field_paths(t["input"], defs) if UNIT_SUFFIX.search(p[-1])}
        return [f"{n}: takes a raw {'/'.join(path)}" for path in sorted(lengths - CUTTING[n])]
    allowed = (GEARS | INTERFACES).get(n)
    if allowed is not None:
        fields = {path for path in field_paths(t["input"], defs) if FIT_FIELD.search(path[-1])}
        return [f"{n}: takes a raw {'/'.join(path)}" for path in sorted(fields - allowed)]
    if n in WHOLE_PARTS:
        return []
    if "kind" not in properties and "fit" in properties:
        return joint_sizes(t, defs)
    if properties and not takes_numbers(t["input"], defs):
        # propose_fit_correction: with no number in the call, no size can
        # come from it (F-904).
        return []
    if "kind" not in properties:
        return [f"{n}: fit-critical, but has no kind to say where its sizes come from"]
    v = validator(t["input"], defs)
    problems = []
    for path in sorted(set(field_paths(t["input"], defs))):
        if not FIT_FIELD.search(path[-1]):
            continue
        for kind in TABLE_KINDS:
            probe = copy.deepcopy(t["example"]["input"])
            probe.update({"kind": kind, "size": "M3"})
            probe.pop("diameter_mm", None)
            probe.pop("depth_mm", None)
            if not place(probe, path, 4.0):
                problems.append(f"{n}: cannot probe {'/'.join(path)}; the example has no place")
                break
            if v.is_valid(probe):
                problems.append(f"{n}: takes a raw {'/'.join(path)} for the kind {kind}")
                break
    return problems


def takes_numbers(schema: dict[str, Any], defs: dict[str, Any]) -> bool:
    """Whether an input can hold a number or an expression anywhere."""
    reached = [schema, *(defs[name] for name in reachable(schema, defs))]
    text = json.dumps(reached)
    return any(word in text for word in ('"number"', '"integer"', '"expr"'))


def whole_joint(t: dict[str, Any], defs: dict[str, Any]) -> list[str]:
    """A tool for a whole joint (F-507) names faces and a kind. The rules
    engine sizes the joint for the cut, so no field gives a length. Both ends
    take the one fit class of the call, so it may be left out."""
    n = t["name"]
    problems = [
        f"{n}: takes a raw {'/'.join(path)}; the rules engine sizes the joint for the cut"
        for path in sorted(set(field_paths(t["input"], defs)))
        if UNIT_SUFFIX.search(path[-1])
    ]
    if resolve(t["input"]["properties"]["fit"], defs).get("enum") != FIT_CLASSES:
        problems.append(f"{n}: a joint's fit is one of {', '.join(FIT_CLASSES)}")
    return problems


def joint_sizes(t: dict[str, Any], defs: dict[str, Any]) -> list[str]:
    """A joint (F-503): both ends take the layout, such as a pin's nominal
    diameter, and a required fit class, and the rules engine sizes the
    female end from the fit table. So the fit is one of the table's
    classes, and no field gives a clearance or the female end's size."""
    n = t["name"]
    problems = []
    fit = resolve(t["input"]["properties"]["fit"], defs)
    if "fit" not in t["input"].get("required", []) or fit.get("enum") != FIT_CLASSES:
        problems.append(f"{n}: a joint needs fit, one of {', '.join(FIT_CLASSES)}")
    for path in sorted(set(field_paths(t["input"], defs))):
        if JOINT_FIELD.search(path[-1]):
            problems.append(f"{n}: takes a raw {'/'.join(path)}; the fit class sizes it")
    return problems


def validate_edit(
    doc: dict[str, Any], feature_type: str, current: dict[str, Any], edit: dict[str, Any]
) -> list[str]:
    """What set_feature does with an edit: merge it into the feature's current
    inputs, then validate against the add tool's input schema, so every rule
    of the add tool holds for edits too."""
    add = next(t for t in doc["tools"] if t.get("feature_type") == feature_type)
    merged = {**current, **edit}
    return [e.message for e in validator(add["input"], doc["$defs"]).iter_errors(merged)]


# ---- Appendix B ---------------------------------------------------------------


def quantity(value: Any, unit: str) -> Any:
    if isinstance(value, dict) and "expr" in value:
        return value["expr"]
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return f"{value:g} {unit}"
    return value


def to_feature(t: dict[str, Any], tool_input: dict[str, Any]) -> dict[str, Any]:
    """What the core writes to the feature graph for a feature tool's input:
    unit-suffixed fields become quantities with units (Appendix B, section 3),
    the intent text becomes an intent id, and the part is the file."""

    def convert(node: Any, key: str = "") -> Any:
        if isinstance(node, dict):
            out = {}
            for k, v in node.items():
                if k.endswith("_mm") and isinstance(v, list):  # a point
                    out[k[: -len("_mm")]] = [quantity(x, "mm") for x in v]
                elif k.endswith("_mm"):
                    out[k[: -len("_mm")]] = quantity(v, "mm")
                elif k.endswith("_deg"):
                    out[k[: -len("_deg")]] = quantity(v, "deg")
                else:
                    out[k] = convert(v, k)
            return out
        if isinstance(node, list):
            return [convert(v, key) for v in node]
        return node

    entry = convert({k: v for k, v in tool_input.items() if k not in {"part", "intent"}})
    entry["type"] = t["feature_type"]
    entry["intent"] = "i-0001"
    return entry


def feature_entry_problems(t: dict[str, Any]) -> list[str]:
    schema = json.loads(FEATURE_SCHEMA.read_text(encoding="utf-8"))
    v = Draft202012Validator({"$defs": schema["$defs"], "$ref": "#/$defs/feature"})
    entry = to_feature(t, t["example"]["input"])
    return [
        f"{t['name']}: example as a feature-graph entry: {e.message}" for e in v.iter_errors(entry)
    ]


def main() -> int:
    problems = check()
    for line in problems:
        print(f"ERROR  {line}")
    doc = load()
    print(f"{len(doc['tools'])} full definitions, {len(doc['catalogue_only'])} catalogue entries")
    print("valid" if not problems else "invalid")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
