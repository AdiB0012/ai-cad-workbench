"""How a part meets a component it holds, for Verify (F-404, F-209).

The core asks this about a `component` feature; no tool's input names it.
The answer is in the component's own frame, in which the part lies below the
mounting face, and says for each mounting hole:

- `gap_mm`: how far below the mounting face the part starts there. Left out
  where it reaches the face.
- `wall_mm`: how thick the part is there, from where it starts to where it
  ends. Left out where nothing of the part lies under the hole.
- `open_mm`: how deep a pin of the hole's `d_mm` goes in from there. Left
  out where it goes all the way through.
- `near`: the part's round hole nearest to it, with where its axis stands
  (`at_mm`), how far that is off (`off_mm`), how wide the hole is (`d_mm`)
  and how much of the part is left beside it (`left_mm`): from its wall to an
  edge of the part or to another hole, at the thinnest place round it, half
  way down. A hole that breaks out of the part leaves 0. Left out where there
  is none. The round end of a slot counts as one, and a rounded corner does
  not.

`in_the_way_mm3` gives, for the component's body, its ears, its boss and its
shaft, how much of the part is where they are, on both sides of the mounting
face.

`tight_mm` gives how far the part reaches into its body, its ears, its boss or
its housing, across, where that is too little to be in the way: a pocket drawn
narrower than the motor's can. Left out where it does not. A shaft and a rod
are left out, since a press fit on one is meant.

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

from acw_geometry.component import pieces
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
# How far the pin is drawn in, and what the component takes up, so that an
# opening of its own size is no obstacle (mm to a side).
SNUG_MM = 0.02
# What reaches further into the component than this is in the way.
SLACK_MM = 0.2
# The pieces that do not give and that no fit presses into a part, how close
# the reach into them is told, and what is noise of the kernel (mm3).
RIGID = ("body", "ears", "boss", "housing")
TELL_MM = 0.01
NOISE_MM3 = 0.5
# How far off a hole may be and still count as made for this one, and how
# wide, in widths of the pin.
NEAR = 2.0
# How many directions round a hole its wall is measured in.
BESIDE = 48
# Two axes closer than this, in radians, are parallel.
SAME_DIRECTION = 1e-6
# A round face goes round this far at least to be a hole, or the end of a
# slot: half a turn, less the kernel's noise. A rounded corner goes round less.
HALF_TURN = math.pi - 1e-6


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
    bores = [bore for body in moved for bore in _bores(body)]
    holes = [_hole(hole["id"], hole["at_mm"], pins[hole["id"]], rays, bores)
             for hole in solid.get("holes", []) if hole["id"] in pins]
    # What is free of the part as wide as it is, is so when it is thinner.
    met = {name for name, volume in _taken(moved, solid, SNUG_MM).items() if volume > 0}
    blocked = {name: volume for name, volume in _taken(moved, solid, SLACK_MM, met).items() if volume > 0}
    tight = {name: _reach(moved, solid, name) for name in sorted(met.intersection(RIGID) - blocked.keys())}
    return {"holes": holes, "in_the_way_mm3": blocked,
            "tight_mm": {name: reach for name, reach in tight.items() if reach is not None}}


def _taken(bodies: list[TopoDS_Shape], solid: dict[str, Any], slack_mm: float,
           only: set[str] | None = None) -> dict[str, float]:
    """How much of the part's `bodies` is where each piece of the component
    is, `slack_mm` thinner to a side (mm3)."""
    if only is not None and not only:
        return {}
    return {name: sum(_shared(body, shape) for body in bodies)
            for name, shape in pieces(solid, slack_mm).items() if only is None or name in only}


def _reach(bodies: list[TopoDS_Shape], solid: dict[str, Any], name: str) -> float | None:
    """How far the part's `bodies` reach into the piece `name`, which is free
    of them when it is `SLACK_MM` thinner to a side. None for noise."""
    if _taken(bodies, solid, SNUG_MM, {name}).get(name, 0.0) <= NOISE_MM3:
        return None
    low, high = round(SNUG_MM / TELL_MM), round(SLACK_MM / TELL_MM)
    while high - low > 1:
        middle = (low + high) // 2
        if _taken(bodies, solid, middle * TELL_MM, {name}).get(name, 0.0) > 0:
            low = middle
        else:
            high = middle
    return round(high * TELL_MM, 6)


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
    starts = []
    for width in RINGS:
        met = [spans[0] for a in ring
               if (spans := _spans(rays, x + width * d * math.cos(a), y + width * d * math.sin(a)))]
        starts += [s.start for s in met]
        top = min((s.start for s in met), default=0.0)
        level = [s for s in met if s.start - top <= LEVEL_MM]
        if len(level) > len(best):
            best = level
    if len(best) < HELD * AROUND:
        return out
    start, end = min(s.start for s in best), max(s.end for s in best)
    # A nut's pocket or a countersink may lie between the hole and what
    # touches the component.
    if min(starts) > LEVEL_MM:
        out["gap_mm"] = min(starts)
    out["wall_mm"] = end - start
    pin = d / 2 - SNUG_MM
    tried = [(x, y), *((x + pin * math.cos(a), y + pin * math.sin(a)) for a in ring)]
    stop = min((s.start for u, v in tried for s in _spans(rays, u, v)
                if s.start < end - LEVEL_MM), default=None)
    if stop is not None:
        out["open_mm"] = max(stop - start, 0.0)
    near = [(math.hypot(u - x, v - y), 2 * r, [u, v], (max(low, start) + min(high, end)) / 2)
            for u, v, r, low, high in bores
            if low < end - LEVEL_MM and high > start + LEVEL_MM and r <= NEAR * d / 2]
    near = [hole for hole in near if hole[0] <= NEAR * d]
    if near:
        off, _, axis, _ = min(near)
        # A sunk head has a hole of its own round the same axis.
        about = [hole for hole in near if hole[0] - off <= LEVEL_MM]
        out["near"] = {"at_mm": axis, "off_mm": off, "d_mm": min(w for _, w, _, _ in about),
                       "left_mm": min(_left(rays, at, w / 2, deep) for _, w, at, deep in about)}
    return out


def _left(rays: list[IntCurvesFace_ShapeIntersector], at: list[float], r: float, deep: float
          ) -> float:
    """How much of the part is left beside the hole round `at`, `deep` below
    the mounting face, where that is least."""
    least = math.inf
    for i in range(BESIDE):
        a = math.tau * i / BESIDE
        line = gp_Lin(gp_Pnt(at[0], at[1], -deep), gp_Dir(math.cos(a), math.sin(a), 0.0))
        met: list[float] = []
        for ray in rays:
            ray.Perform(line, 0.0, math.inf)
            met += [ray.WParameter(k) for k in range(1, ray.NbPnt() + 1)]
        met.sort()
        away = [w for k, w in enumerate(met) if k == 0 or w - met[k - 1] > 1e-6]
        if not away:
            return 0.0
        # Along a slot the next wall is that of its other end.
        if away[0] - r <= LEVEL_MM and len(away) > 1:
            least = min(least, away[1] - away[0])
    return least if math.isfinite(least) else 0.0


def _bores(body: TopoDS_Shape) -> list[tuple[float, float, float, float, float]]:
    """The round holes of `body` that run square to the mounting face, a
    slot's ends among them: each one's axis, its radius, and the depths it
    runs between."""
    # One hole may have its wall in pieces, side by side round its axis.
    walls: dict[tuple[float, float, float], list[tuple[float, float, float]]] = {}
    for face in faces_of(body):
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() != GeomAbs_Cylinder:
            continue
        cylinder = surface.Cylinder()
        axis = cylinder.Axis()
        if not axis.Direction().IsParallel(gp_Dir(0.0, 0.0, 1.0), SAME_DIRECTION):
            continue
        # A cylinder's own normal points out of it, so a hole's face is
        # reversed.
        if (face.Orientation() == TopAbs_REVERSED) != cylinder.Direct():
            continue
        ends = [surface.Value(surface.FirstUParameter(), v).Z()
                for v in (surface.FirstVParameter(), surface.LastVParameter())]
        centre = axis.Location()
        at = (round(centre.X(), 6), round(centre.Y(), 6), round(cylinder.Radius(), 6))
        walls.setdefault(at, []).append(
            (surface.LastUParameter() - surface.FirstUParameter(), -max(ends), -min(ends)))
    return [(*at, min(low for _, low, _ in pieces), max(high for _, _, high in pieces))
            for at, pieces in walls.items() if sum(turn for turn, _, _ in pieces) >= HALF_TURN]


def _shared(body: TopoDS_Shape, shape: TopoDS_Shape) -> float:
    """How much of `shape` lies in `body` (mm³)."""
    common = BRepAlgoAPI_Common(body, shape)
    common.Build()
    if not common.IsDone():
        return 0.0
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(common.Shape(), props)
    return max(props.Mass(), 0.0)
