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
CROSS_PART_KEYS = {"skeleton", "interface"}
NAME = re.compile(
    r"^(?P<fid>[a-z][a-z0-9_]*)(?:\[(?P<key>[a-z0-9_]+)\])?(?P<sep>[./])(?P<rest>.+)$"
)
# The faces of each kind of standard part (section 4.3).
STANDARD_ROLES = {
    "screw": {"top", "socket", "head", "under", "shank", "bottom"},
    "nut": {"top", "bottom", "flats", "bore"},
    "heat_insert": {"top", "bottom", "outer", "bore"},
    "bearing": {"top", "bottom", "outer", "bore", "chamfer"},
    "shaft": {"top", "bottom", "outer"},
}
# The sides of a rectangle and a slot, and a rectangle's round corners
# (section 4.2).
SIDES = {"south", "east", "north", "west"}
CORNERS = {"south_east", "north_east", "north_west", "south_west"}
WING_SIDES = {"upper", "lower", "trailing"}
# The features that place a reference beside the part's bodies: a standard part,
# a bought component, a file the user brought in or a bought gear (section 4.3).
REFERENCE_TYPES = {"standard_part", "component", "import", "bought gear"}
# The features that take the whole part as it is so far (section 4.3).
WHOLE = {"mirror_image", "cut_piece"}
# The features no pattern and no mirror copies (section 4.3).
ONE_EACH = {
    "component": "a component",
    "import": "an import",
    "gear": "a gear",
    "bought gear": "a gear",
}
# The faces a component may have (section 4.3). Which of them it has is in its
# spec, which the checker does not see.
COMPONENT_ROLE = re.compile(
    r"seat|top|bottom|outer|bore|face\[(flange|boss|shaft)\]"
    r"|side\[((flange\.)?(east|north|west|south)|boss|shaft|shaft\.flat)\]"
)
# Where a reference's face gives a plane: its only uses inside a part
# (section 6, rule 8).
PLANE_FIELDS = {
    ("sketch", "on"),
    ("mirror", "plane"),
    ("standard_part", "on"),
    ("component", "on"),
    ("import", "on"),
    ("gear", "on"),
    ("bought gear", "on"),
}
# The faces of each shape of a split joint, a plug's and a socket's
# (section 4.3).
RUN = {"start", "end"}
SPLIT_ROLES: dict[str, tuple[set[str], set[str]]] = {
    **{
        shape: (RUN | {"side[front]", "side[back]", "top"}, RUN | {"side[front]", "side[back]", "floor"})
        for shape in ("tongue", "catch")
    },
    **{
        shape: (
            RUN | {"side[front]", "side[back]", "top", "outer"},
            RUN | {"side[front]", "side[back]", "floor"},
        )
        for shape in ("v", "finger")
    },
    "puzzle": (
        RUN | {"side[front]", "side[back]", "top", "outer"},
        RUN | {"side[front]", "side[back]", "floor", "chamfer"},
    ),
    **{
        shape: (RUN | {"side[back]", "top", "outer"}, RUN | {"side[back]", "floor"})
        for shape in ("lap", "scarf")
    },
    "tab": (RUN | {"side[front]", "side[back]", "top", "bottom"}, set()),
    "lug": (RUN | {"side[front]", "top", "bottom"}, set()),
    "cone": ({"outer", "top"}, {"wall", "floor"}),
}
TABLE_DEPTH_KINDS = {"heat_insert", "tapped", "captive_nut", "bearing_seat"}


def curves(entity: dict[str, Any]) -> set[str]:
    """The names an entity gives the faces made from it (section 5.1): its
    id, or for a shape ``<id>.<side>``."""
    eid = entity["id"]
    if "rect" in entity:
        sides = SIDES | (CORNERS if "corner_radius" in entity["rect"] else set())
    elif "slot" in entity:
        sides = SIDES
    elif "polygon" in entity:
        count = entity["polygon"]["sides"]
        sides = {f"s{i}" for i in range(1, (count if isinstance(count, int) else 100) + 1)}
    elif "wing" in entity:
        sides = WING_SIDES
    elif "drawing" in entity:
        sides = {side for side, _ in drawn(entity)}
    else:
        return set() if "point" in entity else {eid}
    return {f"{eid}.{side}" for side in sides}


def drawn(entity: dict[str, Any]) -> list[tuple[str, str]]:
    """The curves of a drawing in their order, each with what it is: L for a
    line, A for an arc, O for a circle (section 4.2)."""
    letters = [word for text in entity["drawing"]["loops"] for word in text.split(" ") if word in "LAO"]
    return [(f"c{place}", letter) for place, letter in enumerate(letters, 1)]


def lines(entity: dict[str, Any]) -> set[str]:
    """The straight curves among them, which can be an axis (section 5.2)."""
    if "rect" in entity:
        return {f"{entity['id']}.{side}" for side in SIDES}
    if "slot" in entity:
        return {f"{entity['id']}.south", f"{entity['id']}.north"}
    if "wing" in entity:
        return {f"{entity['id']}.trailing"}
    if "drawing" in entity:
        return {f"{entity['id']}.{side}" for side, letter in drawn(entity) if letter == "L"}
    return curves(entity) if entity.keys() & {"line", "polygon"} else set()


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
    check_split(graph, report)
    if "piece" in graph:
        # Its features stand on those of the whole part, which are not here.
        report.notes.append(f"the rest of this part is {graph['piece']['of']!r}'s")
        return report
    Rules(graph, release, report).run()
    return report


def check_split(graph: dict[str, Any], report: Report) -> None:
    """Rule 20, as far as one file shows it: where the part is cut."""
    split = graph.get("split", {"cuts": []})
    earlier: set[str] = set()
    for cut in split["cuts"]:
        if cut["id"] in earlier:
            report.errors.append(f"split: cut {cut['id']!r} is there twice")
        for other in cut.get("within", {}).keys() - earlier:
            report.errors.append(f"split: {cut['id']!r} names {other!r}, which is no earlier cut")
        earlier.add(cut["id"])
    for joint in split.get("joints", []):
        if joint["cut"] not in earlier:
            report.errors.append(f"split: {joint['id']!r} is at {joint['cut']!r}, which is no cut")


class Rules:
    """The checks of Appendix B, section 6."""

    def __init__(self, graph: dict[str, Any], release: str, report: Report) -> None:
        self.graph = graph
        self.release = release
        self.report = report
        self.bodies = set(graph["bodies"])
        self.aliases: dict[str, str] = graph.get("aliases", {})
        self.order = {f["id"]: i for i, f in enumerate(graph["features"])}
        self.kinds = {f["id"]: kind(f) for f in graph["features"]}
        self.by_id: dict[str, dict[str, Any]] = {}

    def error(self, feature: str, text: str) -> None:
        self.report.errors.append(f"{feature}: {text}")

    def run(self) -> None:
        self.made: set[str] = set()  # bodies made so far
        self.used_up: set[str] = set()  # bodies a boolean used as its tool
        for f in self.graph["features"]:
            if f["id"] in self.by_id:
                self.error(f["id"], "duplicate feature id")
                continue
            self.check_feature(f)
            if not f.get("suppressed"):
                self.check_bodies(f)
            self.by_id[f["id"]] = f
        for alias, name in self.aliases.items():
            problem = self.name_problem(name, len(self.order), allow_alias=False)
            if problem:
                self.error(f"alias {alias}", problem)
        live = sorted(self.made - self.used_up)
        if self.release == "R1" and len(live) != 1:
            self.report.errors.append(f"part: an R1 part ends with one body, this one with {live}")

    def check_bodies(self, f: dict[str, Any]) -> None:
        """Section 6, rule 4: make a body once, use only live bodies."""
        fid, body = f["id"], f.get("body", "main")
        if kind(f) in {"sketch", *WHOLE, *REFERENCE_TYPES}:
            return
        if f["type"] in {"gear", *PROFILE_TYPES} and f["operation"] == "new":
            if body in self.made:
                self.error(fid, f"body {body!r} is already made")
            self.made.add(body)
            return
        if body not in self.made or body in self.used_up:
            self.error(fid, f"body {body!r} is not a live body here")
        if f["type"] == "boolean":
            tool = f["tool"]
            if tool == body or tool not in self.made or tool in self.used_up:
                self.error(fid, f"tool {tool!r} is not another live body")
            self.used_up.add(tool)

    # ---- one feature ------------------------------------------------------------

    def check_feature(self, f: dict[str, Any]) -> None:
        fid, here = f["id"], self.order[f["id"]]
        whole = {*WHOLE, *REFERENCE_TYPES}  # they work on no single body
        if kind(f) not in whole and f.get("body", "main") not in self.bodies:
            self.error(fid, f"body {f.get('body')!r} is not in bodies")
        if f["type"] == "sketch":
            ids = [e["id"] for e in f["entities"]]
            if len(ids) != len(set(ids)):
                self.error(fid, "duplicate entity id in the sketch")
            if tilt := f["on"].get("tilt"):  # rule 22
                if tilt["about"] not in f["on"]["plane"]:
                    self.error(fid, f"on.tilt.about: {tilt['about']} does not lie in the plane")
                if "traced" in f:
                    self.error(fid, "on.tilt: a traced line lies flat on its blueprint")
        for key in ("profile", "path"):
            if key in f:
                self.need(fid, key, f[key], here, {"sketch"})
        for key in ("profiles",):
            for sid in f.get(key, []):
                self.need(fid, key, sid, here, {"sketch"})
        # Rule 13: a mirror image of a text cannot be read.
        never = {"sketch", "text"} if f["type"] == "mirror" else {"sketch"}
        for seed in f.get("features", []):
            self.need(fid, "features", seed, here, None, not_types=never)
        if f["type"] == "boolean" and f["tool"] not in self.bodies:
            self.error(fid, f"tool body {f['tool']!r} is not in bodies")
        entries = f.get("edges", []) + (f["at"] if isinstance(f.get("at"), list) else [])
        ids = [e["id"] for e in entries if isinstance(e, dict) and "id" in e]
        if len(ids) != len(set(ids)):
            self.error(fid, "duplicate id among its points or edge references")
        at = f["at"] if isinstance(f.get("at"), dict) else {}
        if "sketch" in at:
            self.need(fid, "at.sketch", at["sketch"], here, {"sketch"})
            if not self.point_keys(f):
                self.error(fid, f"at.sketch: {at['sketch']!r} has no point entities")
        if "hole" in at:
            self.need(fid, "at.hole", at["hole"], here, {"hole"})
            if self.by_id.get(at["hole"], {}).get("suppressed"):
                self.error(fid, f"at.hole: {at['hole']!r} is suppressed")
        if "component" in at:
            self.need(fid, "at.component", at["component"], here, {"component"})
            if f["type"] != "hole":
                self.error(fid, f"at.component: a {f['type']} goes to points or a sketch's")
            if self.by_id.get(at["component"], {}).get("suppressed"):
                self.error(fid, f"at.component: {at['component']!r} is suppressed")
        if f["type"] in {"pattern", "mirror"}:
            for seed in f["features"]:
                if one := ONE_EACH.get(self.kinds.get(seed, "")):
                    self.error(fid, f"features: {seed!r} is {one}, and each has its own")
        self.check_correction(f)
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
        elif other["type"] in {"sketch", "import"} and any(
            f["type"] in WHOLE and not f.get("suppressed")
            for f in self.graph["features"][self.order[target] + 1 : here]
        ):
            # Rules 19 and 20: it lies where the whole part was.
            self.error(fid, f"{key}: {target!r} is from before the part was mirrored or cut")
        elif (types and other["type"] not in types) or (not_types and other["type"] in not_types):
            self.error(fid, f"{key}: {target!r} is a {other['type']}")

    def check_correction(self, f: dict[str, Any]) -> None:
        """Rule 9: a fit correction (F-904) replaces the one value the
        feature's fit rests on, and stands on the end that takes the fit."""
        correction = f.get("fit_correction")
        if correction is None:
            return
        if f["type"] == "hole":
            rests_on = "loose" if f["kind"] == "clearance" else "hole_shrink"
        elif f["type"] == "gear":
            rests_on = "hole_shrink"
            if "bore" not in f:
                self.error(f["id"], "a gear without a bore takes no fit_correction")
        elif f["end"] in {"hole", "slot", "catch", "socket"}:
            rests_on = f["fit"]
        else:
            self.error(f["id"], f"a {f['end']} is built as given and takes no fit_correction")
            return
        if correction["value"] != rests_on:
            self.error(
                f["id"], f"fit_correction.value is {correction['value']}, and its fit is {rests_on}"
            )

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
            elif self.reference(name) and (self.kinds[fid], path) not in PLANE_FIELDS:
                self.error(fid, f"{path}: {name!r} is the face of a reference, not of a body")
            elif self.suppressed(name):
                self.report.warnings.append(
                    f"{fid}: {path}: {name!r} comes from a suppressed feature "
                    "and will be REF_NOT_FOUND"
                )
        if "sketch_line" in ref:
            sid, eid = ref["sketch_line"].split(".", 1)
            sketch = self.by_id.get(sid)
            if sketch is None or sketch["type"] != "sketch":
                self.error(fid, f"{path}: {sid!r} is no earlier sketch")
            elif eid not in {name for e in sketch["entities"] for name in lines(e)}:
                self.error(fid, f"{path}: sketch {sid!r} has no line {eid!r}")

    # ---- names -------------------------------------------------------------------

    def name_problem(self, name: str, before: int, allow_alias: bool = True) -> str | None:
        """Why ``name`` is not a name made by a feature earlier than ``before``.
        An alias is followed once: it points at a face name, never at an alias."""
        if "." not in name and "/" not in name:
            if not allow_alias:
                return f"{name!r} is an alias, not a face name"
            if name not in self.aliases:
                return f"{name!r} is no alias"
            return self.name_problem(self.aliases[name], before, allow_alias=False)
        m = NAME.match(name)
        if m is None:
            return f"{name!r} is not a face name"
        fid, key, sep, rest = m["fid"], m["key"], m["sep"], m["rest"]
        f = self.by_id.get(fid) if self.order.get(fid, before) < before else None
        if f is None:
            where = "a later feature" if fid in self.order else "no feature"
            return f"{name!r} names {fid!r}, which is {where}"
        if sep == "/":
            return self.copy_problem(name, f, key, rest, before)
        return self.role_problem(name, f, key, rest, before)

    def copy_problem(
        self, name: str, f: dict[str, Any], key: str | None, rest: str, before: int
    ) -> str | None:
        if f["type"] not in {"pattern", "mirror"}:
            return f"{name!r}: a {f['type']} makes no copies"
        count = (
            2
            if f["type"] == "mirror"
            else f[next(k for k in ("linear", "polar") if k in f)]["count"]
        )
        index = int(key) if key is not None and key.isdigit() else None
        if index is None or index < 1 or (isinstance(count, int) and index >= count):
            return f"{name!r}: copy index out of range"
        seed = NAME.match(rest)
        if seed is None or seed["fid"] not in f["features"]:
            return f"{name!r}: {rest!r} is not a name of {f['features']}"
        return self.name_problem(rest, self.order[f["id"]])

    def role_problem(
        self, name: str, f: dict[str, Any], key: str | None, role: str, before: int
    ) -> str | None:
        t = f["type"]
        if t in PROFILE_TYPES:
            if key is not None:
                return f"{name!r}: a {t} has no key"
            sketch = self.by_id.get(f["profiles"][0] if t == "loft" else f["profile"], {})
            if sketch.get("type") != "sketch":
                return f"{name!r}: {f['id']!r} has no sketch profile"
            entities = {name for e in sketch["entities"] for name in curves(e)}
            m = re.fullmatch(r"side\[([a-z][a-z0-9_.]*)\]", role)
            if m:
                return (
                    None
                    if m[1] in entities
                    else f"{name!r}: no entity {m[1]!r} in {sketch['id']!r}"
                )
            # A cut through the whole body has no floor (section 4.3).
            through = f.get("distance") == "through"
            if through and (role == "end" or f.get("direction") == "symmetric"):
                return f"{name!r}: a cut through the body makes no {role!r}"
            if role in {"start", "end"}:
                return None
        elif t == "cut_piece":
            if role == "face" and key in {side["cut"] for side in f["sides"]}:
                return None
        elif t in {"fillet", "chamfer"}:
            m = re.fullmatch(r"face(?:\[([a-z][a-z0-9_]*)\])?", role)
            if key is None and m and (m[1] is None or m[1] in {e["id"] for e in f["edges"]}):
                return None
        elif t == "shell":
            m = re.fullmatch(r"inner\[(.+)\]", role)
            if key is None and m:
                if self.reference(m[1]):
                    return f"{name!r}: a shell hollows no reference"
                return self.name_problem(m[1], self.order[f["id"]])
        elif t == "hole":
            if self.no_point(f, key):
                return f"{name!r}: {f['id']!r} has no point {key!r}"
            # A captive nut's hole goes through; a bearing seat's floor is
            # its .seat (F-503).
            blind = f.get("depth", "through") != "through" or (
                "depth" not in f and f["kind"] in TABLE_DEPTH_KINDS - {"captive_nut"}
            )
            allowed = {"wall"}
            allowed |= {"floor"} if blind and f["kind"] != "bearing_seat" else set()
            allowed |= {"nut"} if f["kind"] == "captive_nut" else set()
            allowed |= {"seat", "opening"} if f["kind"] == "bearing_seat" else set()
            if role in allowed:
                return None
        elif t in {"pin", "alignment_pin"}:
            if self.no_point(f, key):
                return f"{name!r}: {f['id']!r} has no point {key!r}"
            # F-503: a pin's side and tip, or its hole's wall and floor; an
            # alignment pin's chamfer at the tip or the mouth.
            allowed = {"outer", "top"} if f["end"] == "pin" else {"wall", "floor"}
            allowed |= {"chamfer"} if t == "alignment_pin" else set()
            if role in allowed:
                return None
        elif t == "dovetail":
            # F-503: the flanks on each hand, the tail's top or the slot's
            # floor, and the ends; at an interface once for each place.
            allowed = {"side[left]", "side[right]", "start", "end"}
            allowed |= {"top"} if f["end"] == "tail" else {"floor"}
            if (key is None) == ("at" not in f) and role in allowed:
                return None
        elif t == "snap_fit":
            if self.no_point(f, key):
                return f"{name!r}: {f['id']!r} has no point {key!r}"
            # F-503: an arm's sides, a hook's top, lead and underside and the
            # root's fillets, or a catch's sides and floor, and at an
            # interface the edge above it.
            allowed = {f"side[{s}]" for s in ("front", "back", "left", "right")}
            if f["end"] == "hook":
                allowed |= {"top", "chamfer", "under", "face[front]", "face[back]"}
            else:
                allowed |= {"floor"} | ({"chamfer"} if "interface" in f["at"] else set())
            if role in allowed:
                return None
        elif t == "split_joint":
            if self.no_point(f, key):
                return f"{name!r}: {f['id']!r} has no point {key!r}"
            # F-507: the roles of the shape's plug or socket.
            plug, socket = SPLIT_ROLES[f["shape"]]
            if role in (plug if f["end"] == "plug" else socket):
                return None
        elif t == "component":
            # A mounting hole's wall, and its floor where it ends inside; the
            # other faces have no key.
            hole = key is not None and re.fullmatch(r"m[1-9][0-9]*", key)
            if (hole and role in {"wall", "floor"}) or (
                key is None and COMPONENT_ROLE.fullmatch(role)
            ):
                return None
        elif t == "import":
            # The faces of the file, by their places in it. How many it has the
            # checker cannot see.
            if key is None and re.fullmatch(r"face\[[1-9][0-9]*\]", role):
                return None
        elif t == "text":
            # All letters share their names: a floor cut in, a top raised.
            allowed = {"wall", "floor"} if f["style"] == "engraved" else {"outer", "top"}
            if key is None and role in allowed:
                return None
        elif t == "gear":
            # F-410: its two faces, the sides of all its teeth, its bore and
            # the flat in it.
            bore = f.get("bore", {})
            allowed = {"start", "end", "teeth"} | ({"bore"} if bore else set())
            allowed |= {"flat"} if "across_flat" in bore else set()
            if key is None and role in allowed:
                return None
        elif t == "standard_part":
            if self.no_point(f, key):
                return f"{name!r}: {f['id']!r} has no point {key!r}"
            flush = f.get("style") == "countersunk"
            if role in STANDARD_ROLES[f["kind"]] - ({"under"} if flush else set()):
                return None
        return f"{name!r}: a {t} makes no face {role!r}"

    def no_point(self, f: dict[str, Any], key: str | None) -> bool:
        keys = self.point_keys(f)
        return key is None or (keys is not None and key not in keys)

    def point_keys(self, f: dict[str, Any]) -> set[str] | None:
        """The ids the names of a hole, a pin or a standard part may use, or None
        when they come from an interface or a component's spec, which the checker
        cannot see."""
        at = f["at"]
        if isinstance(at, list):
            return {p["id"] for p in at}
        if "sketch" in at:
            sketch = self.by_id.get(at["sketch"], {})
            return {e["id"] for e in sketch.get("entities", []) if "point" in e}
        if "hole" in at:
            hole = self.by_id.get(at["hole"], {})
            return self.point_keys(hole) if hole.get("type") == "hole" else set()
        return None

    def reference(self, name: str) -> bool:
        """Whether a name is a face of a standard part, of a copy of one, of a
        component, of an imported file, or of a bought gear."""
        name = self.aliases.get(name, name)
        # A copy `f[i]/<name>` is a reference's when `<name>` is.
        while (m := NAME.match(name)) and m["sep"] == "/":
            name = m["rest"]
        return m is not None and self.kinds.get(m["fid"]) in REFERENCE_TYPES

    def suppressed(self, name: str) -> bool:
        resolved = self.aliases.get(name, name)
        found = re.findall(r"(?:^|/)([a-z][a-z0-9_]*)", resolved)
        return any(self.by_id.get(fid, {}).get("suppressed") for fid in found)


def kind(f: dict[str, Any]) -> str:
    """A feature's type. A bought gear is another thing than a printed one: it
    is a reference (section 4.3)."""
    return "bought gear" if f["type"] == "gear" and f.get("bought") else f["type"]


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
