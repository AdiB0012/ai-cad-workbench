"""Bought components: motors, servos, batteries and the like (F-407;
Appendix B, 4.3).

The core sends a component's shape in numbers, from the spec the project
pins (AD-04), and this module builds one solid of it. The solid stands in
the spec's own frame: its mounting face on the plane z = 0, x along its
length and z out of the mount. So a motor's body stands on the plane and
its boss and shaft reach below it, into the part it is mounted on.

What does not change a fit or a clearance is left out, as for a standard
part: a thread is a plain hole at its nominal diameter, and a maker's
rounded edges and cables are not drawn.

Each face has a role of its own, which the core lists too
(`acw_core::component::faces`).
"""

from __future__ import annotations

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
    maker = BRepPrimAPI_MakeCylinder(
        gp_Ax2(gp_Pnt(x, y, low), gp_Dir(0.0, 0.0, 1.0)), d / 2, high - low)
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
    outline = BRepBuilderAPI_MakePolygon()
    corners = [gp_Pnt(-x, -y, low), gp_Pnt(x, -y, low), gp_Pnt(x, y, low), gp_Pnt(-x, y, low)]
    for corner in corners:
        outline.Add(corner)
    outline.Close()
    floor = BRepBuilderAPI_MakeFace(outline.Wire(), True).Face()
    maker = BRepPrimAPI_MakePrism(floor, gp_Vec(0.0, 0.0, high - low))
    maker.Build()
    part = Part(maker.Shape())
    part.roles.add(bottom, [maker.FirstShape()])
    part.roles.add(top, [maker.LastShape()])
    for name, edge in zip(SIDES, edges_of(floor), strict=True):
        part.roles.add(side(name), listed(maker.Generated(edge)))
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


def _shaft(shaft: dict[str, Any]) -> Part:
    """The shaft with its flat, whose normal points along x."""
    start, end, d, x = shaft["from_mm"], shaft["to_mm"], shaft["d_mm"], shaft["x_mm"]
    low, high = min(start, end), max(start, end)
    # The end that is out of the component is `face[shaft]`.
    names = ("face[shaft]", ".in") if end < start else (".in", "face[shaft]")
    part = _cylinder(x, 0.0, d, low, high, "side[shaft]", *names)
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
    moved.roles.faces["side[shaft.flat]"] = moved.roles.faces.pop(".west")
    return _cut(part, moved, "side[shaft.flat]")


def _moved(part: Part, x: float) -> Part:
    """`part` moved along x, with its names."""
    trsf = gp_Trsf()
    trsf.SetTranslation(gp_Vec(x, 0.0, 0.0))
    mover = BRepBuilderAPI_Transform(part.shape, trsf, True)
    out = Part(mover.Shape())
    for name, faces in part.roles.faces.items():
        out.roles.add(name, [mover.ModifiedShape(face) for face in faces])
    return out


def build(solid: dict[str, Any]) -> Part:
    """The component a resolved `component` feature's `solid` describes."""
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
    shaft = solid.get("shaft")
    if shaft is not None:
        part = _fused(part, _shaft(shaft))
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
    for name in [n for n in part.roles.faces if n.startswith(".")]:
        del part.roles.faces[name]
    return part


def pieces(solid: dict[str, Any], slack_mm: float) -> dict[str, TopoDS_Shape]:
    """What the component takes up, by what it is: its body, its ears, its
    boss and its shaft, on both sides of the mounting face. Each is
    `slack_mm` thinner to a side, and its bore and its holes are that much
    wider, so what fits snugly is no obstacle."""
    body, flange = solid["body"], solid.get("flange")
    boss, shaft = solid.get("boss"), solid.get("shaft")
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
    if shaft is not None and shaft["d_mm"] > slim:
        low, high = sorted((shaft["from_mm"], shaft["to_mm"]))
        out["shaft"] = _cylinder(shaft["x_mm"], 0.0, shaft["d_mm"] - slim, low, high,
                                 "", ".low", ".high").shape
    bore = solid.get("bore_d_mm")
    openings = [(hole["at_mm"], hole["d_mm"], hole["from_mm"], hole["to_mm"])
                for hole in solid.get("holes", [])]
    if bore is not None:
        reach = boss["height_mm"] if boss else 0.0
        openings.append(([0.0, 0.0], bore, min(body["from_mm"], 0.0) - reach, body["to_mm"]))
    for at, d, low, high in openings:
        tool = _cylinder(*at, d + slim, low - OVERCUT_MM, high + OVERCUT_MM, "", ".low", ".high")
        for name in ("body", "ears", "boss"):
            if name in out:
                out[name] = BRepAlgoAPI_Cut(out[name], tool.shape).Shape()
    return out


def generate(f: dict[str, Any]) -> Part:
    """The solid of the resolved `component` feature `f`."""
    try:
        return build(f["solid"])
    except (KeyError, TypeError, ValueError) as err:
        raise RebuildError("INVALID_INPUT", f["id"],
                           f"the component cannot be built: {err}") from err
