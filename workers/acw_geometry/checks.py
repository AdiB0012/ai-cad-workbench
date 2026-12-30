"""The `check` method: printability checks on a part's bodies (F-504).

The worker keeps no model between calls, so a check carries the part's
feature list as `rebuild_part` does, replays it, and measures the kernel's
shapes. It takes finished numbers only: each check's limit comes from the
core, which takes it from the part's target and the rules engine (AD-04).
The worker measures and lists what lies past the limit; the core decides
whether that passes, warns or fails.

A part prints along +Z and stands on the plate at its lowest point: as it was
modeled, or turned as the request's `orientation` says (F-506, `orient.py`).
A part that cannot lie that way is not checked: the check stops with the
reason.

- `overhang`, `horizontal_hole`, `bridge` and `trapped_volume` look at the
  surface that hangs over too steeply to print by itself. `roofs.py` cuts it
  into pieces and says which is a hole's top, which is held on both sides as
  a bridge and which starts in mid-air as an island; whatever is left is an
  overhang, unless it is a ledge too narrow to need support. So a finding
  belongs to one of these checks alone. They share four limits: `max_deg`,
  the steepest overhang that prints by itself, measured from the vertical,
  `max_ledge_mm`, how wide a ledge does, `max_rim_mm`, how wide one does
  that nothing holds all round, and `min_gap_mm`, the smallest gap that a
  layer leaves open.
  - `overhang` answers with `angle_deg`, the steepest overhang of the
    surface it judges (0 when nothing faces down), and the faces past the
    limit. A face overhangs where its outward normal points down: a wall is
    0 degrees, a ceiling 90. A flat face that faces straight down at the
    part's lowest point lies on the plate and does not overhang. A curved
    face is measured at the points of its mesh, with the display mesh's
    tolerances.
  - `horizontal_hole` takes `max_d_mm` and answers with `widest_mm`, the
    diameter of the widest round hole whose top hangs over (null without
    one), and the faces of the holes wider than the limit.
  - `bridge` takes `max_span_mm` and answers with `longest_mm`, the longest
    span (null without a bridge), and the faces of the bridges longer than
    the limit.
  - `trapped_volume` takes `max_d_mm` and `max_span_mm` too. It answers with
    `count`, how many closed hollows of the part hold a roof that needs
    support, which nothing can take out again, and the faces of those roofs.
- `island` takes `min_gap_mm` and answers with `count`, how many places of
  the part start in mid-air, and the faces around them.
- `sharp_corner` takes `load`, the axis of the model the part is mainly
  loaded along, and `max_turn_deg`. It answers with `count`, how many pairs
  of faces meet at a sharp inside corner across the load, and their names
  (`corners.py`).
- `min_wall` and `smallest_feature` take `min_mm`, the thinnest wall that
  passes, and `max_lean_deg`, how far a face may lean from the vertical and
  still be a wall. Each layer lays a wall's perimeters side by side, so a
  wall is measured level: from a point of the face, straight into the
  material along its normal turned level, to where the ray leaves the body
  again. A face that leans further is a floor or a roof and is not
  measured. The points lie at most `SAMPLE_SPACING_MM` apart on each wall,
  however few triangles its display mesh takes: the middles of the mesh's
  triangles, each cut into pieces no longer than that, and points along the
  face's edges, set `EDGE_INSET_MM` into the face, since a wall that tapers
  is thinnest at an edge. Each point is put back on the exact surface, and
  its ray meets the exact shape. A part whose walls would take more than
  `MAX_SAMPLES` points spreads them out to stay within that many. A ray
  that leaves through a face turned more than `CORNER_DEG` from facing it, or
  from facing the face it started on, measures a corner's tip, not a wall,
  and does not count. It does count where two leaning faces narrow to a neck
  and the part goes on behind it. A ray across a stroke of a text or between
  two of its letters does not count either: the core checks the size of a
  text by the letters it drew, and of a gear's teeth. The answer holds
  `thinnest_mm`, the thinnest wall measured (null when no ray counts), and
  the faces a ray thinner than `min_mm` started from or ended on. Both
  checks measure the same rays; only their limits differ.

Every answer lists its faces by name in `faces`, and counts in `unnamed`
those that no feature named.

A face with several names is listed by the one the fewest faces carry, the
first in name order among equals, as the window names a face the user
clicks (F-110). Every list is sorted, so the same part gives the same answer
(NF-09).
"""

from __future__ import annotations

import math
from collections.abc import Callable, Iterable, Iterator
from typing import Any, NamedTuple

import numpy as np
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.ElCLib import ElCLib
from OCP.ElSLib import ElSLib
from OCP.GeomAbs import GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt, gp_Pnt2d, gp_Vec
from OCP.IntCurvesFace import IntCurvesFace_Intersector
from OCP.IntTools import IntTools_FClass2d
from OCP.TopAbs import TopAbs_IN, TopAbs_OUT, TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face

from acw_geometry.bounds import box_of
from acw_geometry.corners import FITTED, LOADS, rounded_off, sharp_corners
from acw_geometry.cutout import cut_out
from acw_geometry.mesh import ANGULAR_RAD, deflection
from acw_geometry.naming import edges_of, faces_of, name_of
from acw_geometry.orient import Lost, laid
from acw_geometry.query import QueryError
from acw_geometry.rebuild import Body, replay
from acw_geometry.roofs import Hang, Roof, Roofs, islands_of, needing_support, roofs_of
from acw_geometry.skin import Skin, skin_of

OVERHANG = "overhang"
HORIZONTAL_HOLE = "horizontal_hole"
BRIDGE = "bridge"
ISLAND = "island"
TRAPPED_VOLUME = "trapped_volume"
SHARP_CORNER = "sharp_corner"
MIN_WALL = "min_wall"
SMALLEST_FEATURE = "smallest_feature"
WALL_CHECKS = (MIN_WALL, SMALLEST_FEATURE)
HANGING = {OVERHANG, HORIZONTAL_HOLE, BRIDGE, ISLAND, TRAPPED_VOLUME}
# The limits that say what hangs over, and what holds it.
HANG = ("max_deg", "max_ledge_mm", "max_rim_mm", "min_gap_mm")
# The checks this worker build runs, and the limits each takes.
CHECKS: dict[str, tuple[str, ...]] = {
    OVERHANG: HANG,
    HORIZONTAL_HOLE: (*HANG, "max_d_mm"),
    BRIDGE: (*HANG, "max_span_mm"),
    ISLAND: ("min_gap_mm",),
    TRAPPED_VOLUME: (*HANG, "max_d_mm", "max_span_mm"),
    SHARP_CORNER: ("load", "max_turn_deg"),
    MIN_WALL: ("min_mm", "max_lean_deg"),
    SMALLEST_FEATURE: ("min_mm", "max_lean_deg"),
}

# A normal counts as leaning too far for a wall only past this, as its length
# seen from above.
LEAN_SLACK = 1e-9
# A length counts as past its limit only by more than this, in mm, so a
# wall or a bridge drawn at the limit passes.
LENGTH_SLACK_MM = 1e-6
# A ray's meeting with the body counts from this far from where it starts,
# in mm, past the face it starts on; far below any wall that prints.
RAY_START_MM = 1e-4
# The tolerance the ray meets the shape with, in mm: the kernel's own.
RAY_TOLERANCE_MM = 1e-7
# The wall checks measure points at most this far apart, in mm, on each
# wall: close enough that a taper or a short thin stretch between two
# faces is found to a fraction of a 0.4 mm line (F-504).
SAMPLE_SPACING_MM = 0.5
# A part whose walls would take more points than this spreads them out, so
# a check stays near half a second at about 25 microseconds a ray.
MAX_SAMPLES = 20_000
# A point along an edge sits this far into its face, in mm, so its ray
# runs beside the next face, not along it.
EDGE_INSET_MM = 0.01

# How much larger than its face a box is that a ray is held against first.
BOX_ROOM_MM = 0.001

# How many rays are held against the boxes at a time.
AT_ONCE = 256

# With more edges than this, a flat face is held against a point another way
# (`_Flat`).
MANY_EDGES = 100

# How level with a plane a ray may run, as the sine of the angle between them,
# and still meet it.
LEVEL_WITH = 1e-9
# A ray measures the tip of a corner, not a wall, when it leaves the body
# through a face turned more than this many degrees from facing the ray, or
# from facing the face it started on: a level ray from a face that leans, as
# under a ridge, leaves more squarely than the two faces stand to each other.
# Where two faces meet at more than 45 degrees, the part of the corner
# thinner than a limit reaches no further from its tip than 1.4 times the
# limit, and a slicer rounds it to its line. A wall that tapers more gently
# is measured, however thin its end.
CORNER_DEG = 45.0
# Two faces stand at more than that to each other only past this, as a
# cosine, so a ridge drawn at 45 degrees is measured on every computer.
CORNER_SLACK = 1e-9


def check_request(spec: Any) -> str | None:
    """Why `spec`, the request's `checks`, is not one, or None. The core
    builds it from the target and the rules engine, so this only guards the
    pipe."""
    if not isinstance(spec, dict) or not spec:
        return "checks maps at least one check to its limits"
    for name, limits in spec.items():
        wanted = CHECKS.get(name)
        if wanted is None:
            return f"this worker build checks {', '.join(sorted(CHECKS))}, not {name!r}"
        if not isinstance(limits, dict) or set(limits) != set(wanted):
            return f"{name} takes {', '.join(wanted)}"
        for key in wanted:
            value = limits[key]
            if key == "load":
                if not isinstance(value, str) or value not in LOADS:
                    return f"{name}.load is one of {', '.join(LOADS)}"
                continue
            if isinstance(value, bool) or not isinstance(value, (int, float)) \
                    or not math.isfinite(value) or value < 0:
                return f"{name}.{key} is a finite number of at least 0"
    return None


def check(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the part of `params` and run the checks its `checks` names, on
    the block its `cut` asks for when there is one (F-513)."""
    spec = params["checks"]
    state, _ = replay(params)
    if not state.bodies:
        raise QueryError("INVALID_INPUT", "the part has no body to check")
    try:
        lying = cut_out(state, params) if "cut" in params else laid(state, params.get("orientation"))
        bodies = [body for _, body in sorted(lying.items())]
    except Lost as lost:
        raise QueryError(lost.code, lost.detail, lost.reference) from lost
    answer: dict[str, Any] = {"part": params["part"]}
    if HANGING & set(spec):
        answer.update(hanging(bodies, {name: spec[name] for name in HANGING & set(spec)}))
    if SHARP_CORNER in spec:
        # The load runs along an axis of the model, however the part lies.
        modeled = [body for _, body in sorted(state.bodies.items())]
        fitted = {f["id"] for f in params["features"] if f["type"] in FITTED}
        answer[SHARP_CORNER] = corners(modeled, fitted, spec[SHARP_CORNER]["load"],
                                       float(spec[SHARP_CORNER]["max_turn_deg"]))
    # The rays of each lean are cast once, for both wall checks.
    rays: dict[float, list[Ray]] = {}
    for name in WALL_CHECKS:
        if name in spec:
            lean = float(spec[name]["max_lean_deg"])
            if lean not in rays:
                rays[lean] = wall_rays(bodies, lean)
            answer[name] = thinner_than(rays[lean], float(spec[name]["min_mm"]))
    return answer


class _Named:
    """The faces of a skin by the name a finding gives them."""

    def __init__(self, bodies: list[Body], skin: Skin) -> None:
        self._bodies = bodies
        self._skin = skin
        self._counts = [body.names.counts() for body in bodies]

    def listed(self, faces: Iterable[int]) -> dict[str, Any]:
        """The names of `faces`, and how many have none."""
        named: set[str] = set()
        unnamed = 0
        for number in sorted(set(faces)):
            held = self._skin.faces[number]
            name = name_of(self._bodies[held.body].names, held.face, self._counts[held.body])
            if name is None:
                unnamed += 1
            else:
                named.add(name)
        return {"faces": sorted(named), "unnamed": unnamed}


def hanging(bodies: list[Body], spec: dict[str, dict[str, Any]]) -> dict[str, Any]:
    """The answers of the checks in `spec` that look at what hangs over."""
    skin = skin_of(bodies)
    lowest = min(_lowest(body) for body in bodies)
    named = _Named(bodies, skin)
    # Checks with the same shared limits, as the core sends them, read the
    # same roofs.
    cut: dict[Hang, Roofs] = {}
    answer: dict[str, Any] = {}
    for name in sorted(spec):
        limits = spec[name]
        if name == ISLAND:
            islands = islands_of(skin, lowest, float(limits["min_gap_mm"]))
            answer[name] = {"count": len(islands), **named.listed(f for around in islands for f in around)}
            continue
        hang = Hang(*(float(limits[key]) for key in HANG))
        if hang not in cut:
            cut[hang] = roofs_of(skin, lowest, hang)
        found = cut[hang]
        if name == OVERHANG:
            past = [roof for roof in found.roofs if roof.kind == "overhang"]
            answer[name] = {"angle_deg": found.steepest_deg}
        elif name == HORIZONTAL_HOLE:
            holes = [roof for roof in found.roofs if roof.kind == "hole"]
            past = [roof for roof in holes if _past(roof, float(limits["max_d_mm"]))]
            answer[name] = {"widest_mm": max((roof.size_mm for roof in holes), default=None)}
        elif name == BRIDGE:
            bridges = [roof for roof in found.roofs if roof.kind == "bridge"]
            past = [roof for roof in bridges if _past(roof, float(limits["max_span_mm"]))]
            answer[name] = {"longest_mm": max((roof.size_mm for roof in bridges), default=None)}
        else:
            past = [roof for roof in needing_support(found, float(limits["max_d_mm"]),
                                                     float(limits["max_span_mm"]))
                    if skin.faces[roof.faces[0]].hollow >= 0]
            answer[name] = {"count": len({skin.faces[roof.faces[0]].hollow for roof in past})}
        answer[name].update(named.listed(f for roof in past for f in roof.faces))
    return answer


def _past(roof: Roof, limit: float) -> bool:
    return roof.size_mm > limit + LENGTH_SLACK_MM


def corners(bodies: list[Body], fitted: set[str], load: str, max_turn_deg: float) -> dict[str, Any]:
    """The sharp inside corners of `bodies` across the axis `load`. The
    faces that the features `fitted` made keep theirs, and so do letters."""
    skin = skin_of(bodies)
    pairs = sharp_corners(skin, LOADS[load], max_turn_deg, rounded_off(bodies, skin, fitted))
    return {"count": len(pairs), **_Named(bodies, skin).listed(f for pair in pairs for f in pair)}


# One measured ray: the wall's thickness there, and the faces it started
# from and ended on, by name (None for a face no feature named) and by the
# face's place in its body.
Ray = tuple[float, list[tuple[str | None, tuple[int, int]]]]


def wall_rays(bodies: list[Body], max_lean_deg: float) -> list[Ray]:
    """A level ray from each point of each wall of `bodies`, measured to
    where it leaves its body. A ray across a stroke of a text, or between two
    of its letters, measures no wall. None starts on a gear's tooth: what lies
    between the teeth and a bore or a hole is measured from there."""
    level_min = math.cos(math.radians(max_lean_deg))
    facing_min = math.cos(math.radians(CORNER_DEG))
    meshed = []
    for b, body in enumerate(bodies):
        shape = body.shape
        # A triangulation the shape carries would make the points depend
        # on what was meshed before (NF-09).
        BRepTools.Clean_s(shape)
        BRepMesh_IncrementalMesh(shape, deflection(shape), False, ANGULAR_RAD, False)
        faces = faces_of(shape)
        meshed.append((b, body, faces, [_WallMesh.of(face, level_min) for face in faces]))
    spacing = _spacing([wall for _, _, _, walls in meshed for wall in walls if wall is not None])
    rays: list[Ray] = []
    for b, body, faces, walls in meshed:
        counts = body.names.counts()
        names = [name_of(body.names, face, counts) for face in faces]
        # The surface of each face a ray leaves through, by its index.
        exits: dict[int, tuple[BRepAdaptor_Surface, float]] = {}
        meet = _Meet(faces)
        for i, wall in enumerate(walls):
            if wall is None or names[i] in body.teeth:
                continue
            start = (names[i], (b, i))
            asked = wall.points(spacing, level_min)
            # The rays under two faces that lean toward each other.
            narrowing: list[tuple[Ray, _Tip]] = []
            for (at, direction, outward), met in zip(asked, meet.first([(at, way) for at, way, _ in asked]),
                                                     strict=True):
                if met is None:
                    continue
                far, i_hit, u, v = met
                end = (names[i_hit], (b, i_hit))
                if start[0] == end[0] and start[0] in body.letter_sides:
                    continue
                exit_face = exits.get(i_hit)
                if exit_face is None:
                    hit = faces[i_hit]
                    exit_face = (BRepAdaptor_Surface(hit), -1.0 if hit.Orientation() == TopAbs_REVERSED else 1.0)
                    exits[i_hit] = exit_face
                surface, sign = exit_face
                leaving = _outward(BRepLProp_SLProps(surface, u, v, 1, RAY_TOLERANCE_MM), sign)
                if leaving is None or leaving.Dot(direction) < facing_min:
                    continue
                ray = (far, [start, end])
                if -leaving.Dot(outward) < facing_min - CORNER_SLACK:
                    narrowing.append((ray, _tip(at, direction, far, outward, leaving)))
                else:
                    rays.append(ray)
            ends = meet.first([(tip.start, tip.way) for _, tip in narrowing])
            rays.extend(ray for (ray, tip), met in zip(narrowing, ends, strict=True)
                        if met is not None and met[0] > tip.reach)
    return rays


class _Tip(NamedTuple):
    """Where two faces that lean toward each other would meet: `reach` along
    `way` from `start`, a point between them. The body ends before that at
    the tip of a corner, and goes on past it behind a neck."""

    start: gp_Pnt
    way: gp_Dir
    reach: float


def _tip(at: gp_Pnt, direction: gp_Dir, far: float, outward: gp_Dir, leaving: gp_Dir) -> _Tip:
    """The tip ahead of the ray from `at` along `direction` that is `far` long
    and leaves through the face turned to `leaving`; it started on the one
    turned to `outward`. The two stand at more than `CORNER_DEG` to each
    other, so they do meet."""
    # From the ray's middle, the shortest way to where both planes meet.
    one = -far / 2.0 * direction.Dot(outward)
    other = far / 2.0 * direction.Dot(leaving)
    across = outward.Dot(leaving)
    square = 1.0 - across * across
    way = (gp_Vec(outward) * ((one - across * other) / square)
           + gp_Vec(leaving) * ((other - across * one) / square))
    # Beside the middle, so that the way does not end on the corner's edge,
    # where the kernel may see neither face.
    start = at.Translated(gp_Vec(direction) * (far / 4.0))
    return _Tip(start, gp_Dir(way), way.Magnitude())


class _Meet:
    """Where a ray meets the faces of a body first. Only the faces whose box
    the ray crosses are asked, so a gear with hundreds of faces takes a ray
    about as fast as a block does."""

    def __init__(self, faces: list[TopoDS_Face]) -> None:
        self.asks = [_Flat(face) if _many_sided(face) else _Any(face) for face in faces]
        low, high = [], []
        for face in faces:
            box = Bnd_Box()
            BRepBndLib.Add_s(face, box)
            box.Enlarge(BOX_ROOM_MM)
            low.append(box.CornerMin())
            high.append(box.CornerMax())
        self.low = np.array([(p.X(), p.Y(), p.Z()) for p in low]).T
        self.high = np.array([(p.X(), p.Y(), p.Z()) for p in high]).T

    def first(self, rays: list[tuple[gp_Pnt, gp_Dir]]) -> Iterator[tuple[float, int, float, float] | None]:
        """For each ray how far along it leaves the body, through which face,
        and where on it."""
        for start in range(0, len(rays), AT_ONCE):
            some = rays[start:start + AT_ONCE]
            crossed = self._crossed(some)
            for (point, direction), faces in zip(some, crossed, strict=True):
                found: tuple[float, int, float, float] | None = None
                line = gp_Lin(point, direction)
                for i in np.flatnonzero(faces).tolist():
                    for along, u, v in self.asks[i].met_by(line):
                        if found is None or along < found[0]:
                            found = (along, i, u, v)
                yield found

    def _crossed(self, rays: list[tuple[gp_Pnt, gp_Dir]]) -> np.ndarray:
        """Which boxes each ray crosses: a row for each ray."""
        near = np.full((len(rays), self.low.shape[1]), RAY_START_MM)
        far = np.full_like(near, math.inf)
        points = np.array([(p.X(), p.Y(), p.Z()) for p, _ in rays])
        ways = np.array([(d.X(), d.Y(), d.Z()) for _, d in rays])
        for low, high, at, along in zip(self.low, self.high, points.T[:, :, None], ways.T[:, :, None],
                                        strict=True):
            # A ray level with two sides of a box runs between them or misses.
            level = along == 0.0
            steep = np.where(level, 1.0, along)
            one, other = (low - at) / steep, (high - at) / steep
            between = (low <= at) & (at <= high)
            np.maximum(near, np.where(level, -math.inf, np.minimum(one, other)), out=near)
            np.minimum(far, np.where(level, np.where(between, math.inf, -math.inf),
                                     np.maximum(one, other)), out=far)
        return near <= far


# Where a ray meets one face: how far along the ray, and where on the face.
Hit = tuple[float, float, float]


class _Any:
    """A face a ray is held against as the kernel does it."""

    def __init__(self, face: TopoDS_Face) -> None:
        self.ask = IntCurvesFace_Intersector(face, RAY_TOLERANCE_MM)

    def met_by(self, line: gp_Lin) -> list[Hit]:
        ask = self.ask
        ask.Perform(line, RAY_START_MM, math.inf)
        if not ask.IsDone():
            return []
        return [(ask.WParameter(k), ask.UParameter(k), ask.VParameter(k))
                for k in range(1, ask.NbPnt() + 1)]


class _Flat:
    """A flat face with many edges, such as the side of a gear. The kernel
    holds a point against every edge anew, a millisecond each time; its
    classifier for one face looks at them once."""

    def __init__(self, face: TopoDS_Face) -> None:
        self.plane = BRepAdaptor_Surface(face).Plane()
        self.inside = IntTools_FClass2d(face, RAY_TOLERANCE_MM)

    def met_by(self, line: gp_Lin) -> list[Hit]:
        normal, way = self.plane.Axis().Direction(), line.Direction()
        slant = way.Dot(normal)
        if abs(slant) < LEVEL_WITH:
            return []
        along = gp_Vec(line.Location(), self.plane.Location()).Dot(gp_Vec(normal)) / slant
        if along <= RAY_START_MM:
            return []
        u, v = ElSLib.Parameters_s(self.plane, ElCLib.Value_s(along, line))
        if self.inside.Perform(gp_Pnt2d(u, v)) == TopAbs_OUT:
            return []
        return [(along, u, v)]


def _many_sided(face: TopoDS_Face) -> bool:
    """Whether `face` is flat and has more edges than [`MANY_EDGES`]."""
    return (BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane
            and len(edges_of(face)) > MANY_EDGES)


def _outward(props: BRepLProp_SLProps, sign: float) -> gp_Dir | None:
    """The outward normal of a face where `props` looks at its surface, or
    None where it is not defined. `sign` is -1 for a face that is turned
    round against its surface."""
    if not props.IsNormalDefined():
        return None
    normal = props.Normal()
    return normal if sign > 0.0 else normal.Reversed()


def thinner_than(rays: list[Ray], min_mm: float) -> dict[str, Any]:
    """The thinnest of `rays`, and the faces of those thinner than
    `min_mm`."""
    named: set[str] = set()
    unnamed: set[tuple[int, int]] = set()
    for thickness, ends in rays:
        if thickness >= min_mm - LENGTH_SLACK_MM:
            continue
        for name, place in ends:
            if name is None:
                unnamed.add(place)
            else:
                named.add(name)
    thinnest = min((t for t, _ in rays), default=None)
    return {"thinnest_mm": thinnest, "faces": sorted(named), "unnamed": len(unnamed)}


UV = tuple[float, float]
XYZ = tuple[float, float, float]


class _WallMesh:
    """The mesh triangles of a face that lie on a wall, with the edges
    where the face's mesh ends."""

    def __init__(self, face: TopoDS_Face, surface: BRepAdaptor_Surface, sign: float,
                 triangles: list[tuple[list[UV], list[XYZ]]],
                 edges: list[tuple[UV, UV, UV, XYZ, XYZ, XYZ]]) -> None:
        self.face = face
        self.surface = surface
        self.sign = sign
        self.triangles = triangles
        # Each edge runs from its first corner to its second; the third is
        # the triangle's corner across from it, which lies inside the face.
        self.edges = edges

    @staticmethod
    def of(face: TopoDS_Face, level_min: float) -> _WallMesh | None:
        """The wall part of `face`'s mesh; None when no part is a wall."""
        location = TopLoc_Location()
        triangulation = BRep_Tool.Triangulation_s(face, location)
        if triangulation is None or not triangulation.HasUVNodes():
            return None
        surface = BRepAdaptor_Surface(face)
        sign = -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0
        plane = surface.GetType() == GeomAbs_Plane

        def on_wall(u: float, v: float) -> bool:
            return _level_inward(surface, sign, u, v, level_min) is not None

        if plane:
            first = triangulation.UVNode(1)
            if not on_wall(first.X(), first.Y()):
                return None
        # A location moves the nodes as one, so lengths need none of it.
        uv = [(0.0, 0.0)] + [(p.X(), p.Y()) for p in
                             (triangulation.UVNode(n) for n in range(1, triangulation.NbNodes() + 1))]
        xyz = [(0.0, 0.0, 0.0)] + [(p.X(), p.Y(), p.Z()) for p in
                                   (triangulation.Node(n) for n in range(1, triangulation.NbNodes() + 1))]
        corners = [triangulation.Triangle(t).Get() for t in range(1, triangulation.NbTriangles() + 1)]
        uses: dict[tuple[int, int], int] = {}
        for nodes in corners:
            for k in range(3):
                side = (nodes[k], nodes[(k + 1) % 3])
                key = (min(side), max(side))
                uses[key] = uses.get(key, 0) + 1
        triangles = []
        edges = []
        for nodes in corners:
            # A curved face may be a wall in part: a triangle counts when its
            # middle or a corner is on one; each point is checked again.
            if not plane:
                mid_u = sum(uv[n][0] for n in nodes) / 3.0
                mid_v = sum(uv[n][1] for n in nodes) / 3.0
                if not (on_wall(mid_u, mid_v) or any(on_wall(*uv[n]) for n in nodes)):
                    continue
            triangles.append(([uv[n] for n in nodes], [xyz[n] for n in nodes]))
            for k in range(3):
                p, q, r = nodes[k], nodes[(k + 1) % 3], nodes[(k + 2) % 3]
                if uses[(min(p, q), max(p, q))] == 1:
                    edges.append((uv[p], uv[q], uv[r], xyz[p], xyz[q], xyz[r]))
        if not triangles:
            return None
        return _WallMesh(face, surface, sign, triangles, edges)

    def longest(self) -> float:
        """The longest side of the mesh's triangles, in mm."""
        return max(max(_distance(c[k], c[(k + 1) % 3]) for k in range(3)) for _, c in self.triangles)

    def count(self, spacing: float) -> int:
        """How many points the face takes at `spacing`."""
        inside = sum(_cuts(c, spacing) ** 2 for _, c in self.triangles)
        along = sum(math.ceil(_distance(p, q) / spacing) for _, _, _, p, q, _ in self.edges)
        return inside + along

    def points(self, spacing: float, level_min: float) -> list[tuple[gp_Pnt, gp_Dir, gp_Dir]]:
        """The face's points at most `spacing` apart, on the exact surface,
        each with the level direction into the material and the face's
        outward normal."""
        found = []
        for (a, b, c), xyz in self.triangles:
            # The triangle cut into n × n pieces; each piece's middle.
            n = _cuts(xyz, spacing)
            for i in range(n):
                for j in range(n - i):
                    weights = [((3 * i + 1) / (3 * n), (3 * j + 1) / (3 * n))]
                    if i + j <= n - 2:
                        weights.append(((3 * i + 2) / (3 * n), (3 * j + 2) / (3 * n)))
                    for wa, wb in weights:
                        wc = 1.0 - wa - wb
                        found.append((wa * a[0] + wb * b[0] + wc * c[0],
                                      wa * a[1] + wb * b[1] + wc * c[1]))
        inside = _inside(self.face)
        for p_uv, q_uv, r_uv, p, q, r in self.edges:
            m = math.ceil(_distance(p, q) / spacing)
            for k in range(m):
                f = k / m
                e_uv = (p_uv[0] + f * (q_uv[0] - p_uv[0]), p_uv[1] + f * (q_uv[1] - p_uv[1]))
                # Toward the corner across, so the point lies EDGE_INSET_MM
                # off the edge: a fraction of that corner's height.
                height = 2.0 * _area(p, q, r) / _distance(p, q)
                w = min(EDGE_INSET_MM / height, 1.0 / 3.0) if height > 0.0 else 0.0
                u = e_uv[0] + w * (r_uv[0] - e_uv[0])
                v = e_uv[1] + w * (r_uv[1] - e_uv[1])
                # A point between two mesh corners of a curved edge may lie
                # off the face, as in a hole; the face's own edges decide.
                if inside(gp_Pnt2d(u, v)):
                    found.append((u, v))
        points = []
        for u, v in found:
            ray = _level_inward(self.surface, self.sign, u, v, level_min)
            if ray is not None:
                points.append(ray)
        return points


def _inside(face: TopoDS_Face) -> Callable[[gp_Pnt2d], bool]:
    """Whether a point lies inside `face`, and not on its edges."""
    if _many_sided(face):
        quick = IntTools_FClass2d(face, RAY_TOLERANCE_MM)
        return lambda at: quick.Perform(at) == TopAbs_IN
    classifier = BRepClass_FaceClassifier()

    def ask(at: gp_Pnt2d) -> bool:
        classifier.Perform(face, at, RAY_TOLERANCE_MM)
        return classifier.State() == TopAbs_IN

    return ask


def _level_inward(surface: BRepAdaptor_Surface, sign: float, u: float, v: float,
                  level_min: float) -> tuple[gp_Pnt, gp_Dir, gp_Dir] | None:
    """The point of `surface` at (u, v) with the level direction into the
    material and the outward normal, or None where the face leans too far to
    be a wall there."""
    props = BRepLProp_SLProps(surface, u, v, 1, RAY_TOLERANCE_MM)
    outward = _outward(props, sign)
    if outward is None:
        return None
    level = math.hypot(outward.X(), outward.Y())
    # The outward normal of a wall leans at most `max_lean_deg` from level;
    # the ray runs level, into the material.
    if level < level_min - LEAN_SLACK:
        return None
    return props.Value(), gp_Dir(-outward.X() / level, -outward.Y() / level, 0.0), outward


def _spacing(walls: list[_WallMesh]) -> float:
    """How far apart the points lie: `SAMPLE_SPACING_MM`, or more where
    the walls would take more than `MAX_SAMPLES` points. Past the longest
    side of any triangle, each triangle and each edge takes one point."""
    if not walls:
        return SAMPLE_SPACING_MM
    longest = max(wall.longest() for wall in walls)
    spacing = SAMPLE_SPACING_MM
    while spacing < longest:
        count = sum(wall.count(spacing) for wall in walls)
        if count <= MAX_SAMPLES:
            break
        spacing *= max(1.1, math.sqrt(count / MAX_SAMPLES))
    return spacing


def _cuts(corners: list[XYZ], spacing: float) -> int:
    """Into how many pieces along each side a triangle is cut, so no piece
    is longer than `spacing`."""
    return max(1, math.ceil(max(_distance(corners[k], corners[(k + 1) % 3]) for k in range(3)) / spacing))


def _distance(a: XYZ, b: XYZ) -> float:
    return math.dist(a, b)


def _area(a: XYZ, b: XYZ, c: XYZ) -> float:
    ab = [b[k] - a[k] for k in range(3)]
    ac = [c[k] - a[k] for k in range(3)]
    cross = (ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0])
    return math.hypot(*cross) / 2.0


def _lowest(body: Body) -> float:
    return box_of([body.shape]).CornerMin().Z()
