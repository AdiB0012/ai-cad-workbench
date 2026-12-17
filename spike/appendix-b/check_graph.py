"""Check a part file against Appendix B: the JSON Schema, then the rules of
section 6 that a schema cannot express.

    uv run --frozen --project spike/appendix-b python spike/appendix-b/check_graph.py \
        docs/appendix-b/chassis.feat.json [--release R1]

Rule 5 (intent ids exist in intent.jsonl) needs the project's intent file
and is not checked here.

R0 spike code (ACW-21). In R1 the core does these checks in Rust.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator

REPO = Path(__file__).resolve().parents[2]
SCHEMA = REPO / "docs" / "appendix-b" / "feature-graph.schema.json"

PROFILE_TYPES = {"extrude", "revolve", "loft", "sweep"}
CROSS_PART_KEYS = {"skeleton", "interface", "component"}
NAME = re.compile(r"^(?P<fid>[a-z][a-z0-9_]*)(?:\[(?P<idx>[0-9]+)\])?(?P<sep>[./])(?P<rest>.+)$")
TABLE_DEPTH_KINDS = {"heat_insert", "tapped", "captive_nut", "bearing_seat"}


@dataclass
class Report:
    errors: list[str] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.errors


def check(graph: dict[str, Any], release: str = "R2") -> Report:
    report = Report()
    validator = Draft202012Validator(json.loads(SCHEMA.read_text(encoding="utf-8")))
    for err in sorted(validator.iter_errors(graph), key=lambda e: list(e.absolute_path)):
        where = "/".join(str(p) for p in err.absolute_path) or "(file)"
        report.errors.append(f"schema: {where}: {err.message}")
    if report.errors:
        return report  # the rules below assume the structure is right
    Rules(graph, release, report).run()
    return report


class Rules:
    """The checks of Appendix B, section 6."""

    def __init__(self, graph: dict[str, Any], release: str, report: Report) -> None:
        self.graph = graph
        self.release = release
        self.report = report
        self.bodies = set(graph["bodies"])
        self.aliases: dict[str, str] = graph.get("aliases", {})
        self.order = {f["id"]: i for i, f in enumerate(graph["features"])}
        self.by_id: dict[str, dict[str, Any]] = {}

    def error(self, feature: str, text: str) -> None:
        self.report.errors.append(f"{feature}: {text}")

    def run(self) -> None:
        for f in self.graph["features"]:
            if f["id"] in self.by_id:
                self.error(f["id"], "duplicate feature id")
                continue
            self.check_feature(f)
            self.by_id[f["id"]] = f
        for alias, name in self.aliases.items():
            problem = self.name_problem(name, len(self.order))
            if problem:
                self.error(f"alias {alias}", problem)

    # ---- one feature ------------------------------------------------------------

    def check_feature(self, f: dict[str, Any]) -> None:
        fid, here = f["id"], self.order[f["id"]]
        if f.get("body", "main") not in self.bodies:
            self.error(fid, f"body {f.get('body')!r} is not in bodies")
        if f["type"] == "sketch":
            ids = [e["id"] for e in f["entities"]]
            if len(ids) != len(set(ids)):
                self.error(fid, "duplicate entity id in the sketch")
        for key in ("profile", "path"):
            if key in f:
                self.need(fid, key, f[key], here, {"sketch"})
        for key in ("profiles",):
            for sid in f.get(key, []):
                self.need(fid, key, sid, here, {"sketch"})
        for seed in f.get("features", []):
            self.need(fid, "features", seed, here, None, not_types={"sketch"})
        if f["type"] == "boolean" and f["tool"] not in self.bodies:
            self.error(fid, f"tool body {f['tool']!r} is not in bodies")
        for path, ref in walk(f):
            self.check_ref(fid, here, path, ref)

    def need(
        self,
        fid: str,
        key: str,
        target: str,
        here: int,
        types: set[str] | None,
        not_types: set[str] | None = None,
    ) -> None:
        other = self.by_id.get(target)
        if other is None:
            where = "a later feature" if target in self.order else "no feature"
            self.error(fid, f"{key}: {target!r} is {where}")
        elif (types and other["type"] not in types) or (not_types and other["type"] in not_types):
            self.error(fid, f"{key}: {target!r} is a {other['type']}")

    def check_ref(self, fid: str, here: int, path: str, ref: dict[str, Any]) -> None:
        if CROSS_PART_KEYS & ref.keys():
            text = f"{path}: cross-part reference {json.dumps(ref, sort_keys=True)}"
            if self.release == "R1":
                self.error(fid, f"{text} is refused in R1")
            else:
                self.report.notes.append(f"{fid}: {text} (R2)")
            return
        names = ref["edge"] if "edge" in ref else [ref["face"]] if "face" in ref else []
        for name in names:
            problem = self.name_problem(name, here)
            if problem:
                self.error(fid, f"{path}: {problem}")
            elif self.suppressed(name):
                self.report.warnings.append(
                    f"{fid}: {path}: {name!r} comes from a suppressed feature "
                    "and will be REF_NOT_FOUND"
                )
        if "sketch_line" in ref:
            sid, eid = ref["sketch_line"].split(".")
            sketch = self.by_id.get(sid)
            if sketch is None or sketch["type"] != "sketch":
                self.error(fid, f"{path}: {sid!r} is no earlier sketch")
            elif not any(e["id"] == eid and "line" in e for e in sketch["entities"]):
                self.error(fid, f"{path}: sketch {sid!r} has no line {eid!r}")

    # ---- names -------------------------------------------------------------------

    def name_problem(self, name: str, before: int) -> str | None:
        """Why ``name`` is not a name made by a feature earlier than ``before``."""
        if "." not in name and "/" not in name:
            if name not in self.aliases:
                return f"{name!r} is no alias"
            return self.name_problem(self.aliases[name], before)
        m = NAME.match(name)
        if m is None:
            return f"{name!r} is not a face name"
        fid, idx, sep, rest = m["fid"], m["idx"], m["sep"], m["rest"]
        f = self.by_id.get(fid) if self.order.get(fid, before) < before else None
        if f is None:
            where = "a later feature" if fid in self.order else "no feature"
            return f"{name!r} names {fid!r}, which is {where}"
        index = None if idx is None else int(idx)
        if sep == "/":
            return self.copy_problem(name, f, index, rest, before)
        return self.role_problem(name, f, index, rest, before)

    def copy_problem(
        self, name: str, f: dict[str, Any], index: int | None, rest: str, before: int
    ) -> str | None:
        if f["type"] not in {"pattern", "mirror"}:
            return f"{name!r}: a {f['type']} makes no copies"
        count = (
            2
            if f["type"] == "mirror"
            else f[next(k for k in ("linear", "polar") if k in f)]["count"]
        )
        if index is None or index < 1 or (isinstance(count, int) and index >= count):
            return f"{name!r}: copy index out of range"
        seed = NAME.match(rest)
        if seed is None or seed["fid"] not in f["features"]:
            return f"{name!r}: {rest!r} is not a name of {f['features']}"
        return self.name_problem(rest, self.order[f["id"]])

    def role_problem(
        self, name: str, f: dict[str, Any], index: int | None, role: str, before: int
    ) -> str | None:
        t = f["type"]
        if t in PROFILE_TYPES:
            if index is not None:
                return f"{name!r}: a {t} has no index"
            sketch = self.by_id.get(f["profiles"][0] if t == "loft" else f["profile"], {})
            if sketch.get("type") != "sketch":
                return f"{name!r}: {f['id']!r} has no sketch profile"
            entities = {e["id"] for e in sketch["entities"]}
            m = re.fullmatch(r"side\[([a-z][a-z0-9_]*)\]", role)
            if m:
                return (
                    None
                    if m[1] in entities
                    else f"{name!r}: no entity {m[1]!r} in {sketch['id']!r}"
                )
            if role in {"start", "end"}:
                return None
        elif t in {"fillet", "chamfer"}:
            m = re.fullmatch(r"face(?:\[([0-9]+)\])?", role)
            if index is None and m and (m[1] is None or int(m[1]) < len(f["edges"])):
                return None
        elif t == "shell":
            m = re.fullmatch(r"inner\[(.+)\]", role)
            if index is None and m:
                return self.name_problem(m[1], self.order[f["id"]])
        elif t == "hole":
            points = f["at"] if isinstance(f["at"], list) else None
            if index is None or (points is not None and index >= len(points)):
                return f"{name!r}: hole index out of range"
            blind = f.get("depth", "through") != "through" or (
                "depth" not in f and f["kind"] in TABLE_DEPTH_KINDS
            )
            allowed = {"wall"} | ({"floor"} if blind else set())
            allowed |= {"nut"} if f["kind"] == "captive_nut" else set()
            allowed |= {"seat"} if f["kind"] == "bearing_seat" else set()
            if role in allowed:
                return None
        return f"{name!r}: a {t} makes no face {role!r}"

    def suppressed(self, name: str) -> bool:
        resolved = self.aliases.get(name, name)
        found = re.findall(r"(?:^|/)([a-z][a-z0-9_]*)", resolved)
        return any(self.by_id.get(fid, {}).get("suppressed") for fid in found)


def walk(node: Any, path: str = "") -> list[tuple[str, dict[str, Any]]]:
    """Every reference object inside a feature, with its path."""
    found: list[tuple[str, dict[str, Any]]] = []
    if isinstance(node, dict):
        if {"face", "edge", "sketch_line"} & node.keys() or CROSS_PART_KEYS & node.keys():
            found.append((path, node))
        for key, value in node.items():
            found.extend(walk(value, f"{path}/{key}" if path else key))
    elif isinstance(node, list):
        for i, value in enumerate(node):
            found.extend(walk(value, f"{path}/{i}"))
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("file", type=Path)
    parser.add_argument("--release", choices=["R1", "R2"], default="R2")
    args = parser.parse_args()
    report = check(json.loads(args.file.read_text(encoding="utf-8")), args.release)
    for kind, lines in (
        ("ERROR", report.errors),
        ("WARN", report.warnings),
        ("NOTE", report.notes),
    ):
        for line in lines:
            print(f"{kind}  {line}")
    print("valid" if report.ok else "invalid")
    return 0 if report.ok else 1


if __name__ == "__main__":
    sys.exit(main())
