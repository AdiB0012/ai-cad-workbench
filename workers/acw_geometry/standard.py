"""Standard parts: screws, nuts, heat inserts, ball bearings and shafts
(F-401; Appendix B, 4.3).

A generator builds the envelope a part needs in a model, from the nominal
numbers the core sends (AD-04). What does not change a fit or a clearance
is left out:

- A thread is a plain cylinder at its nominal diameter.
- A nut has no chamfered corners.
- A bearing is one ring. It has no balls and no gap between its rings.
- A heat insert is a plain cylinder at its largest diameter.
- A screw's socket has a flat floor.

A button head's dome is a part of a sphere. The standard gives the head's
diameter and height only, so the flat on top of the dome is a choice
(`BUTTON_FLAT`).

Each part is built where it seats on the plane z = 0, with z pointing out of
the surface it is placed on:

- A screw with a socket or button head rests its head on the plane, and its
  shank goes into the surface. A countersunk screw is flush with the plane.
- A nut and a bearing stand on the plane.
- A heat insert and a shaft go into the surface, flush with it.

A hexagon has two corners on the x axis, so the pocket cut for a nut can be
turned to match.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakeVertex,
    BRepBuilderAPI_MakeWire,
)
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism, BRepPrimAPI_MakeRevol
from OCP.GC import GC_MakeArcOfCircle
from OCP.gp import gp_Ax1, gp_Ax2, gp_Circ, gp_Dir, gp_Pln, gp_Pnt, gp_Vec
from OCP.TopoDS import TopoDS_Edge, TopoDS_Shape, TopoDS_Wire

from acw_geometry.errors import RebuildError
from acw_geometry.naming import BuilderHistory, FaceIndex, Names, bound, edges_of, faces_of, listed

# The radius of the flat on top of a button head, as a share of the hexagon's
# width across flats. The flat holds the whole hexagon, whose corners lie
# 0.577 widths from its middle.
BUTTON_FLAT = 0.75

# How far the tool that cuts a socket reaches out of the head (mm).
SOCKET_OVERCUT_MM = 1.0

Z_AXIS = gp_Ax1(gp_Pnt(0.0, 0.0, 0.0), gp_Dir(0.0, 0.0, 1.0))


@dataclass
class Part:
    """A standard part as built, with its faces under their roles."""

    shape: TopoDS_Shape
    roles: Names = field(default_factory=Names)


@dataclass(frozen=True)
class Side:
    """One curve of a turned part's half-section, up to the point
    (`r`, `z`), and the role of the face it sweeps. A curve along the axis
    sweeps none. `via` makes it an arc through that point."""

    r: float
    z: float
    role: str | None = None
    via: tuple[float, float] | None = None


def _turned(start: tuple[float, float], sides: list[Side]) -> Part:
    """The solid a closed half-section makes in one turn round the z axis."""
    at = [start, *((side.r, side.z) for side in sides[:-1])]
    if (sides[-1].r, sides[-1].z) != start:
        raise ValueError("a half-section ends where it starts")
    corners = [BRepBuilderAPI_MakeVertex(gp_Pnt(r, 0.0, z)).Vertex() for r, z in at]
    wire = BRepBuilderAPI_MakeWire()
    edges: list[tuple[TopoDS_Edge, str | None]] = []
    for i, side in enumerate(sides):
        a, b = corners[i], corners[(i + 1) % len(corners)]
        if side.via is None:
            edge = BRepBuilderAPI_MakeEdge(a, b).Edge()
        else:
            (r0, z0), (r1, z1) = at[i], (side.r, side.z)
            arc = GC_MakeArcOfCircle(gp_Pnt(r0, 0.0, z0), gp_Pnt(side.via[0], 0.0, side.via[1]),
                                     gp_Pnt(r1, 0.0, z1)).Value()
            edge = BRepBuilderAPI_MakeEdge(arc, a, b).Edge()
        wire.Add(edge)
        edges.append((edge, side.role))
    section = BRepBuilderAPI_MakeFace(wire.Wire(), True).Face()
    builder = BRepPrimAPI_MakeRevol(section, Z_AXIS)
    builder.Build()
    part = Part(builder.Shape())
    present = FaceIndex(part.shape)
    sweep = builder.Revol()
    for own in edges_of(section):
        role = next((role for edge, role in edges if edge.IsSame(own)), None)
        if role is None:
            continue
        made = sweep.Shape(own)
        if not made.IsNull():
            part.roles.add(role, bound(faces_of(made), present))
    return part


def _hexagon(flats_mm: float, z: float) -> TopoDS_Wire:
    """A hexagon in the plane at `z`, with two corners on the x axis."""
    radius = flats_mm / math.sqrt(3)
    corners = [
        BRepBuilderAPI_MakeVertex(gp_Pnt(radius * math.cos(math.radians(60 * i)),
                                         radius * math.sin(math.radians(60 * i)), z)).Vertex()
        for i in range(6)
    ]
    wire = BRepBuilderAPI_MakeWire()
    for i in range(6):
        wire.Add(BRepBuilderAPI_MakeEdge(corners[i], corners[(i + 1) % 6]).Edge())
    return wire.Wire()


def _with_socket(part: Part, top: float, hex_mm: float, depth_mm: float) -> Part:
    """`part` with a hexagon socket cut into its flat top at `top`."""
    floor = BRepBuilderAPI_MakeFace(_hexagon(hex_mm, top - depth_mm), True).Face()
    tool = BRepPrimAPI_MakePrism(floor, gp_Vec(0.0, 0.0, depth_mm + SOCKET_OVERCUT_MM))
    tool.Build()
    socket = Names()
    socket.add("socket", [tool.FirstShape()])
    for edge in edges_of(floor):
        socket.add("socket", listed(tool.Generated(edge)))
    cut = BRepAlgoAPI_Cut(part.shape, tool.Shape())
    cut.Build()
    if not cut.IsDone():
        raise ValueError("the kernel cut no socket")
    result = cut.Shape()
    part.roles.carry(BuilderHistory(cut), result, "socket")
    socket.carry(BuilderHistory(cut), result, "socket")
    part.roles.absorb(socket)
    return Part(result, part.roles)


def screw(style: str, n: dict[str, float]) -> Part:
    """A screw with a hexagon socket, plain to its end."""
    shank, head = n["d_mm"] / 2, n["head_d_mm"] / 2
    length, height, flats = n["length_mm"], n["head_h_mm"], n["hex_mm"]
    if style == "countersunk":
        # The 90° cone runs from the nominal head diameter to the shank. A
        # real head's rim is cut back, which leaves it up to 10 % narrower.
        cone = head - shank
        part = _turned((0.0, -length), [
            Side(shank, -length, "bottom"),
            Side(shank, -cone, "shank"),
            Side(head, 0.0, "head"),
            Side(0.0, 0.0, "top"),
            Side(0.0, -length),
        ])
        return _with_socket(part, 0.0, flats, n["hex_depth_mm"])
    under = [Side(shank, -length, "bottom"), Side(shank, 0.0, "shank"), Side(head, 0.0, "under")]
    if style == "socket_head":
        top = [Side(head, height, "head"), Side(0.0, height, "top")]
    elif style == "button_head":
        flat = BUTTON_FLAT * flats
        # The sphere through the head's rim and the rim of the flat.
        centre = (flat**2 + height**2 - head**2) / (2 * height)
        radius = math.hypot(head, centre)
        middle = (math.atan2(-centre, head) + math.atan2(height - centre, flat)) / 2
        via = (radius * math.cos(middle), centre + radius * math.sin(middle))
        top = [Side(flat, height, "head", via), Side(0.0, height, "top")]
    else:
        raise ValueError(f"no screw has a {style!r} head")
    part = _turned((0.0, -length), [*under, *top, Side(0.0, -length)])
    return _with_socket(part, height, flats, n["hex_depth_mm"])


def nut(n: dict[str, float]) -> Part:
    """A hexagon nut; its thread is a plain bore at the nominal diameter."""
    outer = _hexagon(n["flats_mm"], 0.0)
    circle = gp_Circ(gp_Ax2(gp_Pnt(0.0, 0.0, 0.0), gp_Dir(0.0, 0.0, 1.0)), n["d_mm"] / 2)
    bore = BRepBuilderAPI_MakeEdge(circle).Edge()
    hole = BRepBuilderAPI_MakeWire(bore).Wire()
    hole.Reverse()
    face = BRepBuilderAPI_MakeFace(gp_Pln(circle.Position().Location(), gp_Dir(0.0, 0.0, 1.0)),
                                   outer, True)
    face.Add(hole)
    section = face.Face()
    builder = BRepPrimAPI_MakePrism(section, gp_Vec(0.0, 0.0, n["height_mm"]))
    builder.Build()
    part = Part(builder.Shape())
    part.roles.add("bottom", [builder.FirstShape()])
    part.roles.add("top", [builder.LastShape()])
    for edge in edges_of(section):
        part.roles.add("bore" if edge.IsSame(bore) else "flats", listed(builder.Generated(edge)))
    part.roles.bind(part.shape)
    return part


def heat_insert(n: dict[str, float]) -> Part:
    """A heat insert as its envelope, with a plain bore at the thread's
    nominal diameter."""
    bore, outer, length = n["d_mm"] / 2, n["outer_d_mm"] / 2, n["length_mm"]
    return _turned((bore, -length), [
        Side(outer, -length, "bottom"),
        Side(outer, 0.0, "outer"),
        Side(bore, 0.0, "top"),
        Side(bore, -length, "bore"),
    ])


def bearing(n: dict[str, float]) -> Part:
    """A ball bearing as one ring. The chamfers stand for its corner radii."""
    bore, outer = n["bore_d_mm"] / 2, n["outer_d_mm"] / 2
    width, c = n["width_mm"], n["chamfer_mm"]
    return _turned((bore + c, 0.0), [
        Side(outer - c, 0.0, "bottom"),
        Side(outer, c, "chamfer"),
        Side(outer, width - c, "outer"),
        Side(outer - c, width, "chamfer"),
        Side(bore + c, width, "top"),
        Side(bore, width - c, "chamfer"),
        Side(bore, c, "bore"),
        Side(bore + c, 0.0, "chamfer"),
    ])


def shaft(n: dict[str, float]) -> Part:
    """A plain round shaft."""
    radius, length = n["d_mm"] / 2, n["length_mm"]
    return _turned((0.0, -length), [
        Side(radius, -length, "bottom"),
        Side(radius, 0.0, "outer"),
        Side(0.0, 0.0, "top"),
        Side(0.0, -length),
    ])


GENERATORS: dict[str, Callable[[dict[str, float]], Part]] = {
    "nut": nut, "heat_insert": heat_insert, "bearing": bearing, "shaft": shaft,
}


def generate(f: dict[str, Any]) -> Part:
    """The standard part a resolved `standard_part` feature asks for."""
    fid, kind, nominal = f["id"], f["kind"], f["nominal"]
    for name, value in nominal.items():
        if not isinstance(value, (int, float)) or not value > 0:
            raise RebuildError("INVALID_INPUT", fid, f"{name} must be above zero, not {value!r}")
    if kind != "screw" and kind not in GENERATORS:
        raise RebuildError("INVALID_INPUT", fid, f"unknown standard part {kind!r}")
    try:
        part = screw(f["style"], nominal) if kind == "screw" else GENERATORS[kind](nominal)
    except ValueError as err:
        raise RebuildError("INVALID_INPUT", fid, str(err)) from err
    return part
