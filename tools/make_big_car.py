#!/usr/bin/env python3
"""Writes a project as large as a whole car, to measure the app with (NF-03, NF-07).

    python3 tools/make_big_car.py FOLDER [--parts 150]

The folder must not exist yet. It holds a project the app opens: 150 parts in
six kinds, about 24 features each and all of different sizes, with 1,000
screws, nuts, heat inserts and bearings in them, and a million triangles in
the view. Every part stands on the skeleton, spread over the wheelbase, so a
change of `wheelbase` moves them all. The parts of the floor take their
length from it too, 20 of the 150: such a change rebuilds these.

The car is a stand-in: its parts have the features of real ones, and it does
not drive. The same arguments always write the same files.
crates/acw-app/tests/assembly_time.rs measures the app with it.
"""

from __future__ import annotations

import argparse
import json
import shutil
from collections.abc import Callable
from pathlib import Path
from typing import Any

AT = "2026-12-27T12:00:00Z"
# A project made for a P1S and PLA: the car takes its printer and material,
# with the version of their data, from it.
PRINTER = Path(__file__).parents[1] / "golden/gears/project"
# The parts stand in rows from the front axle to the rear one, side by side
# and above each other.
ROWS, COLUMNS, LAYERS = 10, 5, 4
# These stand in it twice, one on each side.
TWICE = ("wheel", "bracket")
Feature = dict[str, Any]


class Part:
    """One part: its features in order, and its own parameters."""

    def __init__(self, name: str, number: int) -> None:
        self.name, self.number = name, number
        self.features: list[Feature] = []
        self.intents: dict[str, str] = {}
        self.params: dict[str, str] = {}

    def param(self, name: str, value: str) -> str:
        """A parameter of this part, by its full name."""
        self.params[f"{self.name}_{name}"] = value
        return f"{self.name}_{name}"

    def add(self, type_: str, id_: str, why: str, **fields: Any) -> str:
        self.features.append({"id": id_, "type": type_, "intent": f"{self.name}.{id_}", **fields})
        self.intents[id_] = why
        return id_

    def sketch(self, id_: str, why: str, on: dict[str, str], *entities: Feature) -> str:
        return self.add("sketch", id_, why, on=on, entities=list(entities))

    def extrude(self, id_: str, why: str, profile: str, distance: str, operation: str) -> str:
        return self.add("extrude", id_, why, profile=profile, distance=distance, operation=operation)

    def cut(self, id_: str, why: str, profile: str, depth: str) -> str:
        """Cuts from a sketch on a face into the part, against the face's normal."""
        return self.add("extrude", id_, why, profile=profile, distance=depth, operation="cut", direction="reverse")

    def hole(self, id_: str, why: str, face: str, at: list[tuple[str, str]], diameter: str, depth: str) -> str:
        return self.add("hole", id_, why, on={"face": face}, at=points(at), kind="plain",
                        diameter=diameter, depth=depth)

    def bought(self, id_: str, why: str, face: str, hole: str, kind: str, size: str, **fields: str) -> str:
        return self.add("standard_part", id_, why, on={"face": face}, at={"hole": hole}, kind=kind,
                        size=size, **fields)

    def row(self, id_: str, why: str, features: list[str], count: int, spacing: str, axis: str = "X") -> str:
        return self.add("pattern", id_, why, features=features,
                        linear={"count": count, "direction": {"axis": axis}, "spacing": spacing})

    def mirror(self, id_: str, why: str, features: list[str], plane: str) -> str:
        return self.add("mirror", id_, why, features=features, plane={"plane": plane})

    def round(self, id_: str, why: str, features: list[str], count: int) -> str:
        return self.add("pattern", id_, why, features=features, polar={"axis": {"axis": "Z"}, "count": count})

    def round_corners(self, body: str, outline: str, radius: str) -> str:
        """Rounds the upright edges of a body drawn from the rectangle `outline`."""
        sides = ["south", "east", "north", "west"]
        edges = [{"edge": [f"{body}.side[{outline}.{a}]", f"{body}.side[{outline}.{b}]"], "id": f"{a}_{b}"}
                 for a, b in zip(sides, [*sides[1:], sides[0]], strict=True)]
        return self.add("fillet", "corners", "Round corners print without curling up", edges=edges, radius=radius)


def points(at: list[tuple[str, str]]) -> list[Feature]:
    return [{"id": chr(ord("a") + i), "at": list(point)} for i, point in enumerate(at)]


def rect(id_: str, x: str, y: str, length: str, width: str, **more: str) -> Feature:
    return {"id": id_, "rect": {"centre": [x, y], "length": length, "width": width, **more}}


def circle(id_: str, x: str, y: str, d: str) -> Feature:
    return {"id": id_, "circle": {"centre": [x, y], "d": d}}


def line(id_: str, start: tuple[str, str], end: tuple[str, str]) -> Feature:
    return {"id": id_, "line": {"from": list(start), "to": list(end)}}


def slot(id_: str, x: str, y: str, between: str, width: str) -> Feature:
    return {"id": id_, "slot": {"centre": [x, y], "between_centres": between, "width": width}}


def corners(x: str, y: str) -> list[tuple[str, str]]:
    """The four points at `x` and `y` from the middle."""
    return [(f"-{x}", f"-{y}"), (x, f"-{y}"), (x, y), (f"-{x}", y)]


def loop(names: str, corners: list[tuple[str, str]]) -> list[Feature]:
    """The lines around `corners`, one name each."""
    ends = [*corners[1:], corners[0]]
    return [line(n, a, b) for n, a, b in zip(names.split(), corners, ends, strict=True)]


def deck(part: Part) -> None:
    """A section of the floor: a plate with pockets, vents, ribs and standoffs. Its length follows the wheelbase."""
    n = part.number
    length = part.param("l", f"wheelbase * {0.22 + 0.002 * (n % 20):.3f}")
    width, t = part.param("w", f"{52 + n % 9} mm"), part.param("t", f"{3 + 0.1 * (n % 7):.1f} mm")
    top, bottom = {"face": "plate.end"}, {"face": "plate.start"}
    pitch = f"{length} / 6"
    part.sketch("outline", "The outline of the plate", {"plane": "XY"}, rect("o", "0 mm", "0 mm", length, width))
    part.extrude("plate", "The plate itself", "outline", t, "new")
    part.round_corners("plate", "o", "5 mm")
    part.sketch("pocket_s", "One pocket", top, rect("p", f"-2 * {pitch}", f"{width} / 4", f"{pitch} - 4 mm", "11 mm"))
    part.cut("pocket", "Pockets save weight", "pocket_s", f"{t} / 2")
    part.row("pockets", "A row of pockets", ["pocket"], 5, pitch)
    part.mirror("pockets_m", "The same on the other side", ["pocket", "pockets"], "XZ")
    part.sketch("post_s", "One standoff", top, circle("c", f"-2.5 * {pitch}", "0 mm", "8 mm"))
    part.extrude("post", "Standoffs carry the electronics", "post_s", "9 mm", "add")
    part.hole("post_hole", "Room for the insert", "post.end", [(f"-2.5 * {pitch}", "0 mm")], "4.2 mm", "7 mm")
    part.bought("insert", "Metal threads last longer", "post.end", "post_hole", "heat_insert", "M3")
    part.row("posts", "Standoffs along the plate", ["post", "post_hole"], 3, f"2.5 * {pitch}")
    part.hole("bolt", "The plate is screwed down at its corners", "plate.end",
              corners(f"({length} / 2 - 5 mm)", f"({width} / 2 - 5 mm)"), "3.4 mm", "through")
    part.bought("screw", "Screws hold the plate", "plate.end", "bolt", "screw", "M3", length="10 mm")
    part.bought("nut", "Nuts below the plate", "plate.start", "bolt", "nut", "M3")
    part.sketch("vent_s", "One vent", top, circle("c", f"-2.2 * {pitch}", "5.5 mm", "3 mm"))
    part.cut("vent", "Vents cool the speed controller", "vent_s", t)
    part.row("vents", "A row of vents", ["vent"], 8, f"{pitch} / 2")
    part.mirror("vents_m", "Vents on both sides", ["vent", "vents"], "XZ")
    part.sketch("rib_s", "One rib below", bottom, rect("r", "0 mm", f"{width} / 4", f"{length} * 0.7", "1.6 mm"))
    part.extrude("rib", "Ribs stop the plate from bending", "rib_s", "3 mm", "add")
    part.mirror("rib_m", "A rib on both sides", ["rib"], "XZ")
    part.sketch("slot_s", "One slot", top, slot("s", f"1.25 * {pitch}", "0 mm", "6 mm", "3 mm"))
    part.cut("slot", "A cable goes through", "slot_s", t)
    part.mirror("slot_m", "And back", ["slot"], "YZ")


def wheel(part: Part) -> None:
    """A round part with spokes on two bearings, as wheels, hubs and pulleys are."""
    n = part.number
    r, w = part.param("r", f"{26 + 0.5 * (n % 13):.1f} mm"), part.param("w", f"{16 + n % 6} mm")
    outline = [("0 mm", "0 mm"), (r, "0 mm"), (r, w), (f"{r} - 4 mm", w), (f"{r} - 4 mm", "4 mm"),
               ("12 mm", "4 mm"), ("12 mm", "12 mm"), ("0 mm", "12 mm")]
    part.sketch("section", "The section of the rim and its hub", {"plane": "XZ"},
                *loop("floor tread lip inside web boss top axis", outline))
    part.add("revolve", "rim", "The wheel is round", axis={"sketch_line": "section.axis"}, operation="new",
             profile="section")
    part.hole("seat", "The outer bearing", "rim.side[top]", [("0 mm", "0 mm")], "19.1 mm", "6 mm")
    part.hole("bore", "The axle goes through", "seat[a].floor", [("0 mm", "0 mm")], "12 mm", "through")
    part.bought("bearing", "The wheel runs on a bearing", "seat[a].floor", "seat", "bearing", "626")
    web = {"face": "rim.side[web]"}
    part.sketch("gap_s", "One gap between spokes", web, circle("c", f"({r} + 8 mm) / 2", "0 mm", f"{r} - 18 mm"))
    part.cut("gap", "Spokes save weight", "gap_s", "4 mm")
    part.round("gaps", "Five of them", ["gap"], 5)
    part.sketch("lug_s", "One lug", web, circle("c", f"-({r} + 8 mm) / 2", "0 mm", "6 mm"))
    part.extrude("lug", "Lugs carry the brake disc", "lug_s", "3 mm", "add")
    part.hole("lug_hole", "Its screw", "lug.end", [(f"-({r} + 8 mm) / 2", "0 mm")], "2.4 mm", "5 mm")
    part.bought("lug_screw", "The disc comes off", "lug.end", "lug_hole", "screw", "M2", length="6 mm")
    part.round("lugs", "One on each spoke", ["lug", "lug_hole"], 5)
    part.sketch("groove_s", "A groove for the tyre", {"plane": "XZ"},
                *loop("a b c d", [(f"{r} - 1 mm", f"{w} / 2 - 1 mm"), (f"{r} + 1 mm", f"{w} / 2 - 1 mm"),
                                  (f"{r} + 1 mm", f"{w} / 2 + 1 mm"), (f"{r} - 1 mm", f"{w} / 2 + 1 mm")]))
    part.add("revolve", "groove", "The tyre sits in it", axis={"axis": "Z"}, operation="cut", profile="groove_s")
    part.add("fillet", "edge", "No sharp edge at the tyre", radius="0.8 mm",
             edges=[{"edge": ["rim.side[tread]", "rim.side[lip]"], "id": "outer"}])
    part.sketch("valve_s", "The valve", {"plane": "YZ", "offset": f"{r} - 6 mm"}, circle("c", "0 mm", f"{w} - 4 mm", "2.4 mm"))
    part.extrude("valve", "Air leaves the tyre", "valve_s", "8 mm", "cut")
    part.round("valves", "One on each side", ["valve"], 2)


def bracket(part: Part) -> None:
    """An angle with gussets, as mounts of motors, servos and wings are."""
    n = part.number
    length, depth = part.param("l", f"{44 + n % 17} mm"), part.param("d", f"{30 + n % 7} mm")
    height, t = part.param("h", f"{34 + n % 11} mm"), "5 mm"
    foot, wall = {"face": "foot.end"}, {"plane": "XZ", "offset": f"-{depth} / 2"}
    part.sketch("outline", "The outline of the foot", {"plane": "XY"}, rect("o", "0 mm", "0 mm", length, depth))
    part.extrude("foot", "The foot of the bracket", "outline", t, "new")
    part.sketch("wall_s", "The outline of the wall", foot, rect("w", "0 mm", f"{depth} / 2 - {t} / 2", length, t))
    part.extrude("wall", "The wall carries the load", "wall_s", height, "add")
    part.sketch("gusset_s", "One gusset", {"plane": "YZ", "offset": f"{length} / 2 - 3 mm"},
                *loop("a b c", [(f"{depth} / 2 - {t}", t), (f"{depth} / 2 - {t}", f"{t} + {height} * 0.7"),
                                (f"-{depth} / 2 + 6 mm", t)]))
    part.extrude("gusset", "Gussets keep the angle square", "gusset_s", "3 mm", "add")
    part.mirror("gusset_m", "One at each end", ["gusset"], "YZ")
    part.hole("bolt", "Four screws hold the foot", "foot.end",
              [(f"{side}({length} / 2 - 12 mm)", y) for side in ("-", "") for y in ("-9 mm", "2 mm")], "3.4 mm", "through")
    part.bought("screw", "Screws into the chassis", "foot.end", "bolt", "screw", "M3", length="12 mm")
    part.bought("nut", "Nuts below the foot", "foot.start", "bolt", "nut", "M3")
    part.sketch("bore_s", "The bore for the shaft", wall, circle("c", "0 mm", f"{t} + {height} * 0.55", "13 mm"))
    part.extrude("bore", "The shaft goes through", "bore_s", f"{t} + 1 mm", "cut")
    part.sketch("mount_s", "One mounting hole", wall, circle("c", "11 mm", f"{t} + {height} * 0.55", "3.4 mm"))
    part.extrude("mount", "The motor is screwed to the wall", "mount_s", f"{t} + 1 mm", "cut")
    part.mirror("mount_m", "And on the other side", ["mount"], "YZ")
    part.sketch("post_s", "One post", foot, circle("c", "0 mm", f"-{depth} / 2 + 7 mm", "8 mm"))
    part.extrude("post", "A post for the cover", "post_s", "10 mm", "add")
    part.hole("post_hole", "Room for the insert", "post.end", [("0 mm", f"-{depth} / 2 + 7 mm")], "4.2 mm", "7 mm")
    part.bought("insert", "The cover is screwed on often", "post.end", "post_hole", "heat_insert", "M3")
    part.sketch("slot_s", "One slot", foot, slot("s", "0 mm", "3 mm", "10 mm", "3 mm"))
    part.cut("slot", "Cable ties go through", "slot_s", t)
    part.sketch("window_s", "One window", wall, circle("c", f"{length} / 2 - 9 mm", f"{t} + {height} * 0.8", "6 mm"))
    part.extrude("window", "The wall is lighter where it carries nothing", "window_s", f"{t} + 1 mm", "cut")
    part.mirror("window_m", "On both sides", ["window"], "YZ")
    part.add("chamfer", "edge", "The foot goes down flat, also with a first layer that spreads", distance="0.5 mm",
             edges=[{"edge": ["foot.start", f"foot.side[o.{side}]"], "id": side} for side in ("south", "east", "west")])


def housing(part: Part) -> None:
    """An open box with bosses in its corners and cooling slots, as covers and boxes for electronics are."""
    n = part.number
    length, width = part.param("l", f"{60 + n % 19} mm"), part.param("w", f"{40 + n % 11} mm")
    height = part.param("h", f"{22 + n % 8} mm")
    part.sketch("outline", "The outline of the box", {"plane": "XY"}, rect("o", "0 mm", "0 mm", length, width))
    part.extrude("box", "The box", "outline", height, "new")
    part.round_corners("box", "o", "4 mm")
    part.add("shell", "hollow", "Room for the electronics", open=[{"face": "box.end"}], thickness="2 mm")
    inner = "hollow.inner[box.start]"
    part.sketch("boss_s", "One boss", {"face": inner}, circle("c", f"{length} / 2 - 6.5 mm", f"{width} / 2 - 6.5 mm", "7 mm"))
    part.extrude("boss", "Bosses take the screws of the lid", "boss_s", f"{height} - 5 mm", "add")
    part.hole("boss_hole", "Room for the insert", "boss.end",
              [(f"{length} / 2 - 6.5 mm", f"{width} / 2 - 6.5 mm")], "4.2 mm", "8 mm")
    part.bought("insert", "The lid opens often", "boss.end", "boss_hole", "heat_insert", "M3")
    part.mirror("boss_x", "At the other end", ["boss", "boss_hole"], "YZ")
    part.mirror("boss_y", "And on the other side", ["boss", "boss_hole", "boss_x"], "XZ")
    part.sketch("vent_s", "One cooling slot", {"plane": "XZ", "offset": f"-{width} / 2 - 1 mm"},
                rect("v", f"-{length} / 4", f"{height} / 2", "2 mm", f"{height} * 0.5"))
    part.extrude("vent", "Air comes in", "vent_s", f"{width} + 2 mm", "cut")
    part.row("vents", "A row of slots, through both walls", ["vent"], 7, f"{length} / 12")
    part.hole("bolt", "The box is screwed down", inner,
              corners(f"({length} / 2 - 18 mm)", f"({width} / 2 - 9 mm)"), "3.4 mm", "through")
    part.bought("screw", "Screws into the chassis", inner, "bolt", "screw", "M3", length="8 mm")
    part.bought("nut", "Nuts below the floor", "box.start", "bolt", "nut", "M3")
    part.sketch("rail_s", "One rail", {"face": inner}, rect("r", "0 mm", f"{width} / 6", f"{length} / 2", "1.6 mm"))
    part.extrude("rail", "The board slides between rails", "rail_s", "5 mm", "add")
    part.mirror("rail_m", "The other rail", ["rail"], "XZ")
    part.sketch("plug_s", "The opening for the plug", {"plane": "YZ", "offset": f"{length} / 2 - 4 mm"},
                rect("p", "0 mm", f"{height} / 2", "12 mm", "7 mm", corner_radius="1.5 mm"))
    part.extrude("plug", "The cable comes in", "plug_s", "6 mm", "cut")
    part.sketch("lug_s", "One lug", {"plane": "XY"}, rect("l", f"{length} / 2 + 4 mm", "0 mm", "10 mm", "12 mm"))
    part.extrude("lug", "Lugs for a strap", "lug_s", "3 mm", "add")
    part.hole("lug_hole", "The strap's screw", "lug.end", [(f"{length} / 2 + 5 mm", "0 mm")], "3.4 mm", "through")
    part.mirror("lug_m", "At the other end too", ["lug", "lug_hole"], "YZ")


def arm(part: Part) -> None:
    """A flat arm between two round ends, as wishbones and links are."""
    n = part.number
    reach, t = part.param("l", f"{58 + n % 23} mm"), part.param("t", f"{5 + 0.2 * (n % 6):.1f} mm")
    part.sketch("outline", "The outline of the arm", {"plane": "XY"}, slot("o", "0 mm", "0 mm", reach, "14 mm"))
    part.extrude("arm", "The arm", "outline", t, "new")
    top = {"face": "arm.end"}
    part.sketch("eye_s", "One eye", top, circle("c", f"{reach} / 2", "0 mm", "13 mm"))
    part.extrude("eye", "The eye is wider for the ball", "eye_s", "4 mm", "add")
    part.mirror("eye_m", "One at each end", ["eye"], "YZ")
    part.hole("pin", "Bolts are the hinges", "eye.end", [(f"{reach} / 2", "0 mm")], "4.4 mm", "through")
    part.bought("pin_screw", "A bolt is the hinge", "eye.end", "pin", "screw", "M4", length="16 mm")
    part.mirror("pin_m", "At the other end too", ["pin"], "YZ")
    part.sketch("light_s", "One pocket", top, slot("p", f"{reach} / 5", "0 mm", f"{reach} / 6", "6 mm"))
    part.cut("light", "The arm is lighter in the middle", "light_s", f"{t} * 0.6")
    part.mirror("light_m", "Two pockets", ["light"], "YZ")
    part.sketch("damper_s", "The damper's eye", top, circle("c", "0 mm", "0 mm", "9 mm"))
    part.extrude("damper", "The damper pushes here", "damper_s", "6 mm", "add")
    part.hole("damper_hole", "Its bolt", "damper.end", [("0 mm", "0 mm")], "3.4 mm", "through")
    part.bought("damper_screw", "The bolt of the damper", "damper.end", "damper_hole", "screw", "M3", length="18 mm")
    part.bought("damper_nut", "And its nut", "arm.start", "damper_hole", "nut", "M3")
    part.sketch("under_s", "One pocket below", {"face": "arm.start"}, slot("p", f"{reach} / 4", "0 mm", f"{reach} / 9", "4 mm"))
    part.cut("under", "Lighter from below too", "under_s", "1 mm")
    part.mirror("under_m", "Two of them", ["under"], "YZ")
    part.sketch("stop_s", "One stop", top, rect("s", f"{reach} / 2 - 11 mm", "0 mm", "2 mm", "10 mm"))
    part.extrude("stop", "The arm swings no further", "stop_s", "2 mm", "add")
    part.mirror("stop_m", "One at each end", ["stop"], "YZ")
    part.add("chamfer", "edge", "The arm lies flat on the plate", distance="0.4 mm",
             edges=[{"edge": ["arm.start", "arm.side[o.south]"], "id": "o"}])


def panel(part: Part) -> None:
    """A curved, hollow piece of the body, as the nose and the side pods are."""
    n = part.number
    length, wide = part.param("l", f"{80 + n % 21} mm"), part.param("w", f"{44 + n % 9} mm")
    sizes = [("0 mm", f"{wide} * 0.6", "24 mm"), (f"{length} * 0.4", wide, "30 mm"), (length, f"{wide} * 0.8", "26 mm")]
    for i, (at, across, high) in enumerate(sizes):
        part.sketch(f"s{i}", "One section of the body", {"plane": "XY", "offset": at},
                    rect("r", "0 mm", "0 mm", across, high, corner_radius="8 mm"))
    part.add("loft", "body", "The outside is smooth", profiles=["s0", "s1", "s2"], operation="new")
    part.add("shell", "hollow", "The body is a thin shell", open=[{"face": "body.start"}, {"face": "body.end"}],
             thickness="1.6 mm")
    part.sketch("inlet_s", "The inlet", {"plane": "XZ", "offset": "-30 mm"}, circle("c", "0 mm", f"{length} / 2", "14 mm"))
    part.extrude("inlet", "Air comes in", "inlet_s", "30 mm", "cut")
    part.sketch("louvre_s", "One louvre", {"plane": "YZ", "offset": f"{wide} / 2 - 12 mm"},
                slot("s", "0 mm", f"{length} * 0.3", "10 mm", "2 mm"))
    part.extrude("louvre", "Air goes out", "louvre_s", "14 mm", "cut")
    part.row("louvres", "A row of louvres", ["louvre"], 3, "6 mm", axis="Z")
    part.mirror("louvres_m", "On both sides", ["louvre", "louvres"], "YZ")
    part.sketch("tab_s", "One tab", {"plane": "XY", "offset": "3 mm"},
                rect("t", f"{wide} * 0.3 + 5.5 mm", "0 mm", "9 mm", "10 mm"))
    part.extrude("tab", "Tabs hold the panel", "tab_s", "3 mm", "add")
    part.hole("tab_hole", "Its screw", "tab.end", [(f"{wide} * 0.3 + 6 mm", "0 mm")], "3.4 mm", "through")
    part.bought("tab_screw", "The panel comes off", "tab.end", "tab_hole", "screw", "M3", length="8 mm")
    part.mirror("tab_m", "One on each side", ["tab", "tab_hole"], "YZ")


# How many of 150 parts are of each kind.
KINDS: list[tuple[Callable[[Part], None], int]] = [
    (bracket, 45), (housing, 42), (deck, 20), (arm, 20), (wheel, 13), (panel, 10)]


def kinds(count: int) -> list[Callable[[Part], None]]:
    """The kind of each of `count` parts, mixed as a car's tree is."""
    order: list[Callable[[Part], None]] = []
    owed = [0.0] * len(KINDS)
    for _ in range(count):
        owed = [o + share / 150 for o, (_, share) in zip(owed, KINDS, strict=True)]
        most = max(range(len(owed)), key=lambda i: owed[i])
        owed[most] -= 1
        order.append(KINDS[most][0])
    return order


def record(id_: str, text: str, **about: str) -> str:
    return json.dumps({"at": AT, "author": "user", "id": id_, "schema_version": 1, "text": text, **about},
                      sort_keys=True, separators=(",", ":"))


def write(folder: Path, count: int) -> None:
    folder.mkdir(parents=True)
    (folder / "parts").mkdir()

    def save(name: str, value: Any) -> None:
        (folder / name).write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")

    parts = []
    for number, kind in enumerate(kinds(count)):
        part = Part(f"{kind.__name__}_{number:03}", number)
        kind(part)
        parts.append(part)
    params = {"wheelbase": "510 mm", "ride_height": "20 mm"}
    intents, places = [], {}
    for part in parts:
        params.update(part.params)
        intents += [record(f"{part.name}.{id_}", why, part=part.name, feature=id_) for id_, why in part.intents.items()]
        save(f"parts/{part.name}.feat.json",
             {"aliases": {}, "bodies": ["main"], "features": part.features, "part": part.name, "schema_version": 1})
        row, side = divmod(part.number, COLUMNS * LAYERS)
        layer, column = divmod(side, COLUMNS)
        for again in range(2 if part.name.startswith(TWICE) else 1):
            place = f"{part.name}_{again + 1}" if again else part.name
            y = 90 * (column - COLUMNS // 2) + 45 * COLUMNS * 2 * again
            places[place] = {"part": part.name, "on": {"skeleton": f"row_{row % ROWS}"},
                             "offset": [f"{150 * (row // ROWS)} mm", f"{y} mm", f"{60 * layer} mm"]}
            intents.append(record(f"place.{place}", "Its place in the car", part=part.name))
    elements = {f"row_{i}": {"kind": "point", "at": [f"wheelbase * {i / (ROWS - 1) - 0.5:.4f}", "0 mm", "ride_height"]}
                for i in range(ROWS)}
    intents += [record(f"skeleton.{name}", "A row of the car") for name in elements]
    save("skeleton.json", {"schema_version": 1, "elements": elements})
    save("assembly.json", {"schema_version": 1, "placements": places})
    shutil.copyfile(PRINTER / "targets.lock", folder / "targets.lock")
    (folder / "prints.jsonl").write_text("", encoding="utf-8")
    (folder / "intent.jsonl").write_text("".join(f"{line}\n" for line in intents), encoding="utf-8")
    (folder / "params.toml").write_text(
        "schema_version = 1\n\n[parameters]\n" + "".join(f'{k} = "{v}"\n' for k, v in sorted(params.items())),
        encoding="utf-8")
    (folder / "project.toml").write_text(
        'schema_version = 1\nname = "Big car"\nunits = "mm"\nscale = 1.0\ntarget = "p1s_pla"\n', encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("folder", type=Path)
    parser.add_argument("--parts", type=int, default=150)
    args = parser.parse_args()
    write(args.folder, args.parts)


if __name__ == "__main__":
    main()
