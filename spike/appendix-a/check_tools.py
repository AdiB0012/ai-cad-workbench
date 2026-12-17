"""Check Appendix A's tool definitions against the tool contract and Appendix B.

    uv run --frozen --project spike/appendix-a python spike/appendix-a/check_tools.py

What it checks, per definition in docs/appendix-a/tools-v1.json:

- the contract fields of docs/architecture.md, "Tool layer contract": name,
  version, group, effect, risk, executor, input, result measurements, errors;
- that input and measure are valid JSON Schemas, and the example fits them;
- .claude/rules/tools.md: every length or angle field carries its unit in
  its name, and a fit-critical tool takes no raw diameter from the model;
- error lists: a tool that takes face references can fail with REF_NOT_FOUND
  and REF_AMBIGUOUS, and a tool the worker runs can fail with KERNEL_FAILED;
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
APPENDIX = REPO / "docs" / "appendix-a-tool-catalogue.md"
FEATURE_SCHEMA = REPO / "docs" / "appendix-b" / "feature-graph.schema.json"
DOCS = [REPO / "docs" / "pflichtenheft.md", REPO / "docs" / "architecture.md"]

GROUPS = {"modeling", "query", "component", "manufacturing", "analysis", "export", "project"}
EFFECTS = {"read", "propose", "io"}
RISKS = {"safe", "confirm", "never_ai"}
EXECUTORS = {"core", "rules", "worker", "analysis", "outside"}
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
]
UNIT_SUFFIX = re.compile(r"_(mm|mm2|mm3|deg|g|g_mm2|pct)$")
REQ_ID = re.compile(r"^(F|NF|D|UC|AC)-\d+$|^AD-\d+$")
FULL_COUNT = 20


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


ROW = re.compile(r"^\| `([a-z][a-z0-9_]*)@(\d+)` \| (yes)? ?\| (\w+) \| (\w+) \|", re.MULTILINE)


def table_problems(doc: dict[str, Any], text: str) -> list[str]:
    """The appendix's catalogue table says what the JSON says."""
    in_json = {
        t["name"]: (t["version"], full, t["effect"], t["risk"])
        for full, key in ((True, "tools"), (False, "catalogue_only"))
        for t in doc[key]
    }
    in_text = {m[1]: (int(m[2]), m[3] == "yes", m[4], m[5]) for m in ROW.finditer(text)}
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
    if t.get("effect") == "read" and t.get("risk") != "safe":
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
        p += [f"{n}: {key}: {m}" for m in unit_names(t[key])]
    errors = set(t.get("errors", []))
    if not errors <= ERRORS:
        p.append(f"{n}: unknown error codes {sorted(errors - ERRORS)}")
    uses_refs = any(
        r in json.dumps(t["input"]) for r in ("face_ref", "edge_pair", "named_edge_ref")
    )
    if uses_refs and not {"REF_NOT_FOUND", "REF_AMBIGUOUS"} <= errors:
        p.append(f"{n}: takes face references but cannot fail with REF_NOT_FOUND/REF_AMBIGUOUS")
    if t["effect"] == "propose" and "worker" in t["executor"] and "KERNEL_FAILED" not in errors:
        p.append(f"{n}: the worker runs it, but it cannot fail with KERNEL_FAILED")
    if t["group"] == "manufacturing" and t["effect"] == "propose":
        p += raw_diameter(t, defs)
    example = t.get("example", {})
    for key in ("input", "measure"):
        for err in validator(t[key], defs).iter_errors(example.get(key, {})):
            where = "/".join(str(x) for x in err.absolute_path)
            p.append(f"{n}: example {key} {where}: {err.message}")
    if t.get("feature_type"):
        p += feature_entry_problems(t)
    return p


def unit_names(schema: Any, path: str = "") -> list[str]:
    """Length, angle and other measured fields carry their unit in the name."""
    found: list[str] = []
    if isinstance(schema, dict):
        for name, sub in schema.get("properties", {}).items():
            here = f"{path}/{name}" if path else name
            ref = sub.get("$ref", "") if isinstance(sub, dict) else ""
            if ref.endswith("/length_mm") and not name.endswith("_mm"):
                found.append(f"{here} is a length; its name must end in _mm")
            if ref.endswith("/angle_deg") and not name.endswith("_deg"):
                found.append(f"{here} is an angle; its name must end in _deg")
            if (
                isinstance(sub, dict)
                and sub.get("type") == "number"
                and not UNIT_SUFFIX.search(name)
            ):
                if name != "value_resolved":  # its unit travels in the field "unit"
                    found.append(f"{here} is a number without a unit in its name")
            found += unit_names(sub, here)
        for key in ("items", "oneOf", "anyOf", "allOf"):
            subs = schema.get(key)
            for sub in subs if isinstance(subs, list) else [subs] if subs else []:
                found += unit_names(sub, path)
    return found


def raw_diameter(t: dict[str, Any], defs: dict[str, Any]) -> list[str]:
    """A fit-critical tool must refuse a raw diameter unless its kind is plain."""
    props = t["input"].get("properties", {})
    raw = [k for k in props if re.search(r"(^|_)(d|diameter)_mm$", k)]
    if not raw:
        return []
    v = validator(t["input"], defs)
    probe = copy.deepcopy(t["example"]["input"])
    probe.update({"kind": "heat_insert", "size": "M3", raw[0]: 4.0})
    if v.is_valid(probe):
        return [f"{t['name']}: takes a raw {raw[0]} for a fit-critical kind"]
    return []


# ---- Appendix B ---------------------------------------------------------------

POINT_KEYS = {"from", "to", "through", "centre", "at"}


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
                if k.endswith("_mm"):
                    out[k[: -len("_mm")]] = quantity(v, "mm")
                elif k.endswith("_deg"):
                    out[k[: -len("_deg")]] = quantity(v, "deg")
                else:
                    out[k] = convert(v, k)
            return out
        if isinstance(node, list):
            if key in POINT_KEYS and len(node) == 2 and not isinstance(node[0], dict):
                return [quantity(v, "mm") for v in node]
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
