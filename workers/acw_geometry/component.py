"""Bought components: motors, servos, batteries and the like (F-407;
Appendix B, 4.3).

The core sends a component's shape in numbers, from the spec the project
pins (AD-04), and this module builds the solid of it. The solid stands in
the spec's own frame: its mounting face on the plane z = 0, x along its
length and z out of the mount. So a motor's body stands on the plane and
its boss and shaft reach below it, into the part it is mounted on. A
component with two ends, such as a shock, comes as `pieces` instead of a body:
one solid each, of round bars that lie along x or stand along z.

What does not change a fit or a clearance is left out, as for a standard
part: a thread is a plain hole at its nominal diameter, and a maker's
rounded edges and cables are not drawn.

Each face has a role of its own, which the core lists too
(`acw_core::component::faces`).
"""

from __future__ import annotations

import math
from collections.abc import Callable
from typing import Any

from OCP.BRepAlgoAPI import BRepAlgoAPI_BooleanOperation, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakePolygon,
    BRepBuilderAPI_Transform,
)
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopoDS import TopoDS_Shape

from acw_geometry.errors import RebuildError
from acw_geometry.naming import BuilderHistory, edges_of, listed
from acw_geometry.standard import Part

# How far a tool that cuts a hole reaches out of the face it starts in (mm).
OVERCUT_MM = 1.0

# The sides of a rectangle in the order its corners are drawn: from the
# corner in the south-west, counter-clockwise seen from above.
SIDES = ("south", "east", "north", "west")


def _cylinder(x: float, y: float, d: float, low: float, high: float,
              side: str, bottom: str, top: str) -> Part:
    """An upright cylinder from `low` to `high`."""
    return _round(gp_Ax2(gp_Pnt(x, y, low), gp_Dir(0.0, 0.0, 1.0)), d, high - low,
                  side, bottom, top)


def _round(axes: gp_Ax2, d: float, length: float, side: str, bottom: str, top: str) -> Part:
    """A cylinder on `axes`, `length` long."""
    maker = BRepPrimAPI_MakeCylinder(axes, d / 2, length)
    maker.Build()
    part = Part(maker.Shape())
    made = maker.Cylinder()
    part.roles.add(side, [made.LateralFace()])
    part.roles.add(bottom, [made.BottomFace()])
    part.roles.add(top, [made.TopFace()])
    part.roles.bind(part.shape)
    return part


def _box(size: list[float], low: float, high: float,
         side: Callable[[str], str], bottom: str, top: str) -> Part:
    """An upright box round the z axis from `low` to `high`."""
    x, y = size[0] / 2, size[1] / 2
    return _prism([(-x, -y), (x, -y), (x, y), (-x, y)], low, high,
                  [side(name) for name in SIDES], bottom, top)


def _prism(corners: list[tuple[float, float]], low: float, high: float,
           sides: list[str], bottom: str, top: str) -> Part:
    """An upright prism over `corners`, whose `sides` begin at the first
    one."""
    outline = BRepBuilderAPI_MakePolygon()
    for x, y in corners:
        outline.Add(gp_Pnt(x, y, low))
    outline.Close()
    floor = BRepBuilderAPI_MakeFace(outline.Wire(), True).Face()
    maker = BRepPrimAPI_MakePrism(floor, gp_Vec(0.0, 0.0, high - low))
    maker.Build()
    part = Part(maker.Shape())
    part.roles.add(bottom, [maker.FirstShape()])
    part.roles.add(top, [maker.LastShape()])
    for name, edge in zip(sides, edges_of(floor), strict=True):
        part.roles.add(name, listed(maker.Generated(edge)))
    part.roles.bind(part.shape)
    return part


def _joined(op: BRepAlgoAPI_BooleanOperation, a: Part, b: Part) -> Part:
    """The result of `op`, a boolean of `a` and `b`, with the names of both."""
    op.Build()
    if not op.IsDone():
        raise ValueError("the kernel could not build the component")
    result = op.Shape()
    for part in (a, b):
        part.roles.carry(BuilderHistory(op), result, "component")
    a.roles.absorb(b.roles)
    return Part(result, a.roles)


def _fused(a: Part, b: Part) -> Part:
    return _joined(BRepAlgoAPI_Fuse(a.shape, b.shape), a, b)


def _cut(a: Part, tool: Part, *keep: str) -> Part:
    """`a` with `tool` taken out; of the tool's names only `keep` stay."""
    for name in [n for n in tool.roles.faces if n not in keep]:
        del tool.roles.faces[name]
    return _joined(BRepAlgoAPI_Cut(a.shape, tool.shape), a, tool)


def _shaft(shaft: dict[str, Any], name: str) -> Part:
    """The shaft `name` with its flat, whose normal points along x."""
    start, end, d, x = shaft["from_mm"], shaft["to_mm"], shaft["d_mm"], shaft["x_mm"]
    low, high = min(start, end), max(start, end)
    # The end that is out of the component is `face[shaft]`.
    out = f"face[{name}]"
    part = _cylinder(x, 0.0, d, low, high, f"side[{name}]",
                     *((out, ".in") if end < start else (".in", out)))
    flat = shaft.get("flat")
    if flat is None:
        return part
    # A block over the piece of the shaft that the flat takes away. It ends
    # past the shaft's free end, and at the flat's own end inside it.
    face_x = x - d / 2 + flat["across_mm"]
    near, far = flat["from_mm"], end + (OVERCUT_MM if end > start else -OVERCUT_MM)
    if near == start:
        near += -OVERCUT_MM if end > start else OVERCUT_MM
    block = _box([d, 2 * d], min(near, far), max(near, far),
                 lambda name: f".{name}", ".low", ".high")
    moved = _moved(block, face_x + d / 2)
    moved.roles.faces[f"side[{name}.flat]"] = moved.roles.faces.pop(".west")
    return _cut(part, moved, f"side[{name}.flat]")


def _moved(part: Part, x: float) -> Part:
    """`part` moved along x, with its names."""
    trsf = gp_Trsf()
    trsf.SetTranslation(gp_Vec(x, 0.0, 0.0))
    mover = BRepBuilderAPI_Transform(part.shape, trsf, True)
    out = Part(mover.Shape())
    for name, faces in part.roles.faces.items():
        out.roles.add(name, [mover.ModifiedShape(face) for face in faces])
    return out


def _bar(bar: dict[str, Any], *, wider: float = 0.0, longer: float = 0.0) -> Part:
    """One bar of a piece, `wider` across and `longer` at both ends than it
    is. Its names go without the dot between a feature and its role."""
    low, long = bar["from_mm"] - longer, bar["to_mm"] - bar["from_mm"] + 2 * longer
    if bar["along"] == "x":
        axes = gp_Ax2(gp_Pnt(low, 0.0, bar["at_mm"]), gp_Dir(1.0, 0.0, 0.0))
    else:
        axes = gp_Ax2(gp_Pnt(bar["at_mm"], 0.0, low), gp_Dir(0.0, 0.0, 1.0))
    names = [bar.get(face, f"..{face}").removeprefix(".") for face in ("side", "low", "high")]
    return _round(axes, bar["d_mm"] + wider, long, *names)


def solids(solid: dict[str, Any]) -> list[Part]:
    """The solids of the component a resolved `component` feature's `solid`
    describes."""
    if "pieces" not in solid:
        return [build(solid)]
    made = []
    for piece in solid["pieces"]:
        bars, bores = piece["bars"], piece.get("bores", [])
        part = _bar(bars[0])
        for bar in bars[1:]:
            part = _fused(part, _bar(bar))
        for bore in bores:
            # One that ends inside has a floor there, which is named.
            deep = {**bore, "from_mm": bore["from_mm"] - (0.0 if "low" in bore else OVERCUT_MM),
                    "to_mm": bore["to_mm"] + (0.0 if "high" in bore else OVERCUT_MM)}
            part = _cut(part, _bar(deep),
                        *(bore[face].removeprefix(".") for face in ("side", "low", "high")
                          if face in bore))
        made.append(_named(part))
    return made


def _named(part: Part) -> Part:
    """`part` without the names of what no name is for."""
    for name in [n for n in part.roles.faces if n.startswith(".")]:
        del part.roles.faces[name]
    return part


def build(solid: dict[str, Any]) -> Part:
    """The solid of a component that is a body on its mounting face."""
    body, flange = solid["body"], solid.get("flange")
    low, high = body["from_mm"], body["to_mm"]
    sinks = low < 0
    bottom = "bottom" if sinks else ".hidden" if flange else "seat"
    if "d_mm" in body:
        part = _cylinder(0.0, 0.0, body["d_mm"], low, high, "outer", bottom, "top")
    else:
        part = _box(body["size_mm"], low, high, lambda name: f"side[{name}]", bottom, "top")
    if flange is not None:
        part = _fused(part, _box(flange["size_mm"], 0.0, flange["to_mm"],
                                 lambda name: f"side[flange.{name}]", "seat", "face[flange]"))
    boss = solid.get("boss")
    if boss is not None:
        part = _fused(part, _cylinder(boss["x_mm"], 0.0, boss["d_mm"], -boss["height_mm"], 0.0,
                                      "side[boss]", "face[boss]", ".in"))
    for name in ("shaft", "shaft_far"):
        if name in solid:
            part = _fused(part, _shaft(solid[name], name))
    rim, hexagon = solid.get("rim_d_mm"), solid.get("hex")
    if rim is not None:
        # The hub at its end is the mounting face.
        part = _cut(part, _cylinder(0.0, 0.0, rim, low - OVERCUT_MM, 0.0,
                                    "side[rim]", ".low", "seat"), "side[rim]", "seat")
    if hexagon is not None:
        part = _cut(part, _hexagon(hexagon["across_mm"], _hub(solid), hexagon["to_mm"]),
                    "side[hex]", "face[hex]")
    bore = solid.get("bore_d_mm")
    if bore is not None:
        reach = OVERCUT_MM + (boss["height_mm"] if boss else 0.0)
        part = _cut(part, _cylinder(0.0, 0.0, bore, min(low, 0.0) - reach, high + OVERCUT_MM,
                                    "bore", ".low", ".high"), "bore")
    for hole in solid.get("holes", []):
        wall, floor = f"[{hole['id']}].wall", f"[{hole['id']}].floor"
        blind = hole["floor"]
        # A hole that runs through ends in the face it comes out of, so it
        # takes nothing of a body that stands beside an ear.
        tool = _cylinder(*hole["at_mm"], hole["d_mm"], hole["from_mm"] - OVERCUT_MM,
                         hole["to_mm"], wall, ".low", floor)
        part = _cut(part, tool, wall, *([floor] if blind else []))
    return _named(part)


def _hub(solid: dict[str, Any]) -> float:
    """Where a tool for the hub starts: under the mounting face, or under the
    whole wheel where nobody knows the room inside its rim."""
    low = 0.0 if solid.get("rim_d_mm") is not None else solid["body"]["from_mm"]
    return min(low, 0.0) - OVERCUT_MM


def _hexagon(across: float, low: float, high: float) -> Part:
    """A six-sided prism with two of its flats along x."""
    corners = [(across / math.sqrt(3) * math.cos(math.radians(60 * i)),
                across / math.sqrt(3) * math.sin(math.radians(60 * i))) for i in range(6)]
    return _prism(corners, low, high, ["side[hex]"] * 6, ".low", "face[hex]")


def pieces(solid: dict[str, Any], slack_mm: float) -> dict[str, TopoDS_Shape]:
    """What the component takes up, by what it is: its body, its ears, its
    boss and its shaft, on both sides of the mounting face, or each solid of
    one with two ends. Each is `slack_mm` thinner to a side, and its bore and
    its holes are that much wider, so what fits snugly is no obstacle."""
    if "pieces" in solid:
        return {piece["name"]: slim for piece in solid["pieces"]
                if (slim := _slim(piece, 2 * slack_mm)) is not None}
    body, flange = solid["body"], solid.get("flange")
    boss = solid.get("boss")
    slim = 2 * slack_mm

    def block(size: list[float], low: float, high: float) -> Part:
        return _box(size, low, high, str, ".low", ".high")

    def trunk(less: float) -> Part:
        low, high = body["from_mm"], body["to_mm"]
        if "d_mm" in body:
            return _cylinder(0.0, 0.0, body["d_mm"] - less, low, high, "", ".low", ".high")
        return block([size - less for size in body["size_mm"]], low, high)

    out: dict[str, TopoDS_Shape] = {}
    if min(body.get("size_mm", [body.get("d_mm", 0.0)])) > slim:
        out["body"] = trunk(slim).shape
    if flange is not None and min(flange["size_mm"]) > slim:
        ears = block([size - slim for size in flange["size_mm"]], 0.0, flange["to_mm"])
        # What the body fills is the body's.
        out["ears"] = _cut(ears, trunk(0.0)).shape
    if boss is not None and boss["d_mm"] > slim:
        out["boss"] = _cylinder(boss["x_mm"], 0.0, boss["d_mm"] - slim, -boss["height_mm"], 0.0,
                                "", ".low", ".high").shape
    for name in ("shaft", "shaft_far"):
        shaft = solid.get(name)
        if shaft is not None and shaft["d_mm"] > slim:
            low, high = sorted((shaft["from_mm"], shaft["to_mm"]))
            out[name] = _cylinder(shaft["x_mm"], 0.0, shaft["d_mm"] - slim, low, high,
                                  "", ".low", ".high").shape
    if "body" in out and solid.get("hex") is not None:
        pocket = _hexagon(solid["hex"]["across_mm"] + slim, _hub(solid), solid["hex"]["to_mm"])
        out["body"] = BRepAlgoAPI_Cut(out["body"], pocket.shape).Shape()
    bore = solid.get("bore_d_mm")
    openings = [(hole["at_mm"], hole["d_mm"], hole["from_mm"], hole["to_mm"])
                for hole in solid.get("holes", [])]
    if solid.get("rim_d_mm") is not None:
        openings.append(([0.0, 0.0], solid["rim_d_mm"], body["from_mm"], -OVERCUT_MM))
    if bore is not None:
        reach = boss["height_mm"] if boss else 0.0
        openings.append(([0.0, 0.0], bore, min(body["from_mm"], 0.0) - reach, body["to_mm"]))
    for at, d, low, high in openings:
        tool = _cylinder(*at, d + slim, low - OVERCUT_MM, high + OVERCUT_MM, "", ".low", ".high")
        for name in ("body", "ears", "boss"):
            if name in out:
                out[name] = BRepAlgoAPI_Cut(out[name], tool.shape).Shape()
    return out


def _slim(piece: dict[str, Any], less: float) -> TopoDS_Shape | None:
    """What a piece takes up, `less` thinner across. Nothing for one that is
    thinner than that."""
    shape = None
    for bar in piece["bars"]:
        if bar["d_mm"] > less:
            part = _bar(bar, wider=-less).shape
            shape = part if shape is None else BRepAlgoAPI_Fuse(shape, part).Shape()
    if shape is None:
        return None
    for bore in piece.get("bores", []):
        shape = BRepAlgoAPI_Cut(shape, _bar(bore, wider=less, longer=OVERCUT_MM).shape).Shape()
    return shape


def generate(f: dict[str, Any]) -> list[Part]:
    """The solids of the resolved `component` feature `f`."""
    try:
        return solids(f["solid"])
    except (KeyError, TypeError, ValueError) as err:
        raise RebuildError("INVALID_INPUT", f["id"],
                           f"the component cannot be built: {err}") from err
