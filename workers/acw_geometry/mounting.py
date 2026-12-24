"""How a part meets a component it holds, for Verify (F-404, F-209).

The core asks this about a `component` feature; no tool's input names it.
The answer is in the component's own frame, in which the part lies below the
mounting face, and says for each mounting hole:

- `wall_mm`: how thick the part is there, from where it starts to where it
  ends. Left out where nothing of the part lies under the hole.
- `open_mm`: how deep a pin of the hole's `d_mm` goes in from there. Left
  out where it goes all the way through.
- `near`: the part's round hole nearest to it, with where its axis stands
  (`at_mm`), how far that is off (`off_mm`) and how wide the hole is
  (`d_mm`). Left out where there is none.

`in_the_way_mm3` gives, for the boss, the shaft and a body that reaches
below the mounting face, how much of the part is where they are.

These are measurements. What they mean for the check is the core's to say.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.gp import gp_Ax3, gp_Dir, gp_Lin, gp_Pnt, gp_Trsf
from OCP.GProp import GProp_GProps
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape

from acw_geometry.component import below
from acw_geometry.naming import faces_of

# How many directions round a hole are looked at, and how far from its
# middle, in widths of the pin: past the hole, and past a nut's pocket.
AROUND = 12
RINGS = (1.0, 1.5)
# The share of those directions that must meet the part, or the hole lies
# beside it: a hole at an edge, or a slot that is open to one side, counts.
HELD = 0.5
# Two faces of the part within this of each other are one level (mm).
LEVEL_MM = 0.05
# How far the pin and what reaches below the face are drawn in, so a snug
# hole is no obstacle (mm to a side).
SNUG_MM = 0.02
SLACK_MM = 0.2
# How far off a hole may be and still count as made for this one, and how
# wide, in widths of the pin.
NEAR = 2.0
# Two axes closer than this, in radians, are parallel.
SAME_DIRECTION = 1e-6


@dataclass(frozen=True)
class Span:
    """A stretch of a ray that lies in the part, as depths below the
    mounting face."""

    start: float
    end: float


def measure(bodies: list[TopoDS_Shape], stands: gp_Ax3, solid: dict[str, Any],
            pins: dict[str, float]) -> dict[str, Any]:
    """What the part's `bodies` leave open for the component that stands at
    `stands`. `pins` gives the width to try at each mounting hole."""
    # The bodies moved into the component's frame, so depth is -z.
    trsf = gp_Trsf()
    trsf.SetTransformation(stands)
    moved = [BRepBuilderAPI_Transform(body, trsf, True).Shape() for body in bodies]
    rays = []
    for body in moved:
        ray = IntCurvesFace_ShapeIntersector()
        ray.Load(body, 1e-7)
        rays.append(ray)
    bores = [bore for body in moved for face in faces_of(body) if (bore := _bore(face))]
    holes = [_hole(hole["id"], hole["at_mm"], pins[hole["id"]], rays, bores)
             for hole in solid.get("holes", []) if hole["id"] in pins]
    blocked = {}
    for name, shape in below(solid, SLACK_MM).items():
        volume = sum(_shared(body, shape) for body in moved)
        if volume > 0:
            blocked[name] = volume
    return {"holes": holes, "in_the_way_mm3": blocked}


def _spans(rays: list[IntCurvesFace_ShapeIntersector], x: float, y: float) -> list[Span]:
    """The stretches of the part under the point, the nearest first."""
    spans = []
    for ray in rays:
        ray.Perform(gp_Lin(gp_Pnt(x, y, 0.0), gp_Dir(0.0, 0.0, -1.0)), -math.inf, math.inf)
        depths = sorted(ray.WParameter(i) for i in range(1, ray.NbPnt() + 1))
        # An edge between two faces is met twice.
        met = [d for i, d in enumerate(depths) if i == 0 or d - depths[i - 1] > 1e-6]
        spans += [Span(a, b) for a, b in zip(met[::2], met[1::2], strict=False)]
    # The part starts at the mounting face or below it; what stands above is
    # beside the component.
    return sorted((Span(max(s.start, 0.0), s.end) for s in spans if s.end > LEVEL_MM),
                  key=lambda s: (s.start, s.end))


def _hole(hid: str, at: list[float], d: float, rays: list[IntCurvesFace_ShapeIntersector],
          bores: list[tuple[float, float, float, float, float]]) -> dict[str, Any]:
    x, y = at
    out: dict[str, Any] = {"id": hid}
    ring = [math.tau * i / AROUND for i in range(AROUND)]
    # The first level of the part round the hole, on the ring that meets
    # most of it.
    best: list[Span] = []
    for width in RINGS:
        met = [spans[0] for a in ring
               if (spans := _spans(rays, x + width * d * math.cos(a), y + width * d * math.sin(a)))]
        top = min((s.start for s in met), default=0.0)
        level = [s for s in met if s.start - top <= LEVEL_MM]
        if len(level) > len(best):
            best = level
    if len(best) < HELD * AROUND:
        return out
    start, end = min(s.start for s in best), max(s.end for s in best)
    out["wall_mm"] = end - start
    pin = d / 2 - SNUG_MM
    tried = [(x, y), *((x + pin * math.cos(a), y + pin * math.sin(a)) for a in ring)]
    stop = min((s.start for u, v in tried for s in _spans(rays, u, v)
                if s.start < end - LEVEL_MM), default=None)
    if stop is not None:
        out["open_mm"] = max(stop - start, 0.0)
    near = [(math.hypot(u - x, v - y), 2 * r, [u, v]) for u, v, r, low, high in bores
            if low < end - LEVEL_MM and high > start + LEVEL_MM and r <= NEAR * d / 2]
    near = [hole for hole in near if hole[0] <= NEAR * d]
    if near:
        off, _, axis = min(near)
        wide = min(w for o, w, _ in near if o - off <= LEVEL_MM)
        out["near"] = {"at_mm": axis, "off_mm": off, "d_mm": wide}
    return out


def _bore(face: TopoDS_Face) -> tuple[float, float, float, float, float] | None:
    """A round hole of the part that runs square to the mounting face: its
    axis, its radius, and the depths it runs between."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Cylinder:
        return None
    cylinder = surface.Cylinder()
    axis = cylinder.Axis()
    if not axis.Direction().IsParallel(gp_Dir(0.0, 0.0, 1.0), SAME_DIRECTION):
        return None
    # A cylinder's own normal points out of it, so a hole's face is reversed.
    if (face.Orientation() == TopAbs_REVERSED) != cylinder.Direct():
        return None
    ends = [surface.Value(surface.FirstUParameter(), v).Z()
            for v in (surface.FirstVParameter(), surface.LastVParameter())]
    centre = axis.Location()
    return centre.X(), centre.Y(), cylinder.Radius(), -max(ends), -min(ends)


def _shared(body: TopoDS_Shape, shape: TopoDS_Shape) -> float:
    """How much of `shape` lies in `body` (mm³)."""
    common = BRepAlgoAPI_Common(body, shape)
    common.Build()
    if not common.IsDone():
        return 0.0
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(common.Shape(), props)
    return max(props.Mass(), 0.0)
