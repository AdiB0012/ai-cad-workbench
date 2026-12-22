"""The `check` method: printability checks on a part's bodies (F-504).

The worker keeps no model between calls, so a check carries the part's
feature list as `rebuild_part` does, replays it, and measures the kernel's
shapes. It takes finished numbers only: each check's limit comes from the
core, which takes it from the part's target and the rules engine (AD-04).
The worker measures and lists what lies past the limit; the core decides
whether that passes, warns or fails.

A part is checked as modeled: it prints along its +Z and stands on the plate
at its lowest point. Nothing stores another orientation until orientations
are scored (F-506).

- `overhang` takes `max_deg`, the steepest overhang that prints without
  support, measured from the vertical. A face overhangs where its outward
  normal points down: a wall is 0 degrees, a ceiling 90. A flat face that
  faces straight down at the part's lowest point lies on the plate and
  does not overhang. The answer holds `angle_deg`, the steepest overhang
  of the part (0 when nothing faces down), `faces`, the names of the faces
  steeper than the limit, and `unnamed`, how many such faces no feature
  named. A curved face is measured at the points of its mesh, with the
  display mesh's tolerances.
- `min_wall` and `smallest_feature` take `min_mm`, the thinnest wall that
  passes, and `max_lean_deg`, how far a face may lean from the vertical and
  still be a wall. Each layer lays a wall's perimeters side by side, so a
  wall is measured level: from a point of the face, straight into the
  material along its normal turned level, to where the ray leaves the body
  again. A face that leans further is a floor or a roof and is not
  measured. The points are the middles of the display mesh's triangles,
  put back on the exact surface, and the ray meets the exact shape. The
  answer holds `thinnest_mm`, the thinnest wall measured (null when the
  part has no wall), `faces`, the names of the faces a ray thinner than
  `min_mm` started from or ended on, and `unnamed`, how many such faces no
  feature named. Both checks measure the same rays; only their limits
  differ.

A face with several names is listed by the one the fewest faces carry, the
first in name order among equals, as the window names a face the user
clicks (F-110). Every list is sorted, so the same part gives the same answer
(NF-09).
"""

from __future__ import annotations

import math
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepLib import BRepLib_ToolTriangulatedShape
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Lin
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face

from acw_geometry.mesh import ANGULAR_RAD, deflection
from acw_geometry.naming import faces_of
from acw_geometry.query import QueryError
from acw_geometry.rebuild import Body, replay
from acw_geometry.sketch import outward_normal

OVERHANG = "overhang"
MIN_WALL = "min_wall"
SMALLEST_FEATURE = "smallest_feature"
WALL_CHECKS = (MIN_WALL, SMALLEST_FEATURE)
# The checks this worker build runs, and the limits each takes.
CHECKS: dict[str, tuple[str, ...]] = {
    OVERHANG: ("max_deg",),
    MIN_WALL: ("min_mm", "max_lean_deg"),
    SMALLEST_FEATURE: ("min_mm", "max_lean_deg"),
}

# A face counts as steeper than the limit only past this many degrees, so a
# 45 degree chamfer passes a 45 degree limit whatever the last bit of the
# kernel's arithmetic says.
ANGLE_SLACK_DEG = 1e-6
# A flat face this close to the part's lowest point, in mm, lies on the plate.
ON_PLATE_MM = 1e-6
# A normal within this of straight down, as its Z part, faces straight down.
STRAIGHT_DOWN = 1e-9
# A wall counts as thinner than its limit only by more than this, in mm, so
# a wall drawn at the limit passes.
LENGTH_SLACK_MM = 1e-6
# A ray's meeting with the body counts from this far from where it starts,
# in mm, past the face it starts on; far below any wall that prints.
RAY_START_MM = 1e-4
# The tolerance the ray meets the shape with, in mm: the kernel's own.
RAY_TOLERANCE_MM = 1e-7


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
            if isinstance(value, bool) or not isinstance(value, (int, float)) \
                    or not math.isfinite(value) or value < 0:
                return f"{name}.{key} is a finite number of at least 0"
    return None


def check(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the part of `params` and run the checks its `checks` names."""
    spec = params["checks"]
    state, _ = replay(params)
    bodies = [body for _, body in sorted(state.bodies.items())]
    if not bodies:
        raise QueryError("INVALID_INPUT", "the part has no body to check")
    answer: dict[str, Any] = {"part": params["part"]}
    if OVERHANG in spec:
        answer[OVERHANG] = overhang(bodies, float(spec[OVERHANG]["max_deg"]))
    # The rays of each lean are cast once, for both wall checks.
    rays: dict[float, list[Ray]] = {}
    for name in WALL_CHECKS:
        if name in spec:
            lean = float(spec[name]["max_lean_deg"])
            if lean not in rays:
                rays[lean] = wall_rays(bodies, lean)
            answer[name] = thinner_than(rays[lean], float(spec[name]["min_mm"]))
    return answer


def overhang(bodies: list[Body], max_deg: float) -> dict[str, Any]:
    """The steepest overhang of `bodies` and the faces past `max_deg`."""
    lowest = min(_lowest(body) for body in bodies)
    steepest = 0.0
    named: set[str] = set()
    unnamed = 0
    for body in bodies:
        shape = body.shape
        # A triangulation the shape carries would make the points depend
        # on what was meshed before (NF-09).
        BRepTools.Clean_s(shape)
        BRepMesh_IncrementalMesh(shape, deflection(shape), False, ANGULAR_RAD, False)
        counts = body.names.counts()
        for face in faces_of(shape):
            angle = _steepest(face, lowest)
            steepest = max(steepest, angle)
            if angle <= max_deg + ANGLE_SLACK_DEG:
                continue
            name = name_of(body, face, counts)
            if name is None:
                unnamed += 1
            else:
                named.add(name)
    return {"angle_deg": steepest, "faces": sorted(named), "unnamed": unnamed}


# One measured ray: the wall's thickness there, and the faces it started
# from and ended on, by name (None for a face no feature named) and by the
# face's place in its body.
Ray = tuple[float, list[tuple[str | None, tuple[int, int]]]]


def wall_rays(bodies: list[Body], max_lean_deg: float) -> list[Ray]:
    """A level ray from the middle of each mesh triangle of each wall of
    `bodies`, measured to where it leaves its body."""
    level_min = math.cos(math.radians(max_lean_deg))
    rays: list[Ray] = []
    for b, body in enumerate(bodies):
        shape = body.shape
        # A triangulation the shape carries would make the points depend
        # on what was meshed before (NF-09).
        BRepTools.Clean_s(shape)
        BRepMesh_IncrementalMesh(shape, deflection(shape), False, ANGULAR_RAD, False)
        counts = body.names.counts()
        faces = faces_of(shape)
        names = [name_of(body, face, counts) for face in faces]
        # A face the ray meets, found the way IsSame tells faces apart.
        buckets: dict[int, list[int]] = {}
        for i, face in enumerate(faces):
            buckets.setdefault(hash(face), []).append(i)

        def end_of(hit: TopoDS_Face) -> tuple[str | None, tuple[int, int]]:
            for i in buckets.get(hash(hit), ()):
                if faces[i].IsSame(hit):
                    return names[i], (b, i)
            return None, (b, -1)

        meet = IntCurvesFace_ShapeIntersector()
        meet.Load(shape, RAY_TOLERANCE_MM)
        for i, face in enumerate(faces):
            start = (names[i], (b, i))
            for point, direction in _wall_points(face, level_min):
                meet.Perform(gp_Lin(point, direction), RAY_START_MM, math.inf)
                if not meet.IsDone() or meet.NbPnt() == 0:
                    continue
                k = min(range(1, meet.NbPnt() + 1), key=meet.WParameter)
                rays.append((meet.WParameter(k), [start, end_of(meet.Face(k))]))
    return rays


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


def _wall_points(face: TopoDS_Face, level_min: float) -> list[tuple[Any, gp_Dir]]:
    """The middles of the mesh triangles of `face` that lie on a wall, on
    the exact surface, each with the level direction into the material."""
    location = TopLoc_Location()
    triangulation = BRep_Tool.Triangulation_s(face, location)
    if triangulation is None or not triangulation.HasUVNodes():
        return []
    surface = BRepAdaptor_Surface(face)
    sign = -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0
    points = []
    for t in range(1, triangulation.NbTriangles() + 1):
        corners = [triangulation.UVNode(n) for n in triangulation.Triangle(t).Get()]
        u = sum(c.X() for c in corners) / 3.0
        v = sum(c.Y() for c in corners) / 3.0
        props = BRepLProp_SLProps(surface, u, v, 1, RAY_TOLERANCE_MM)
        if not props.IsNormalDefined():
            continue
        normal = props.Normal()
        x, y = sign * normal.X(), sign * normal.Y()
        level = math.hypot(x, y)
        # The outward normal of a wall leans at most `max_lean_deg` from
        # level; the ray runs level, into the material.
        if level < level_min - STRAIGHT_DOWN:
            continue
        points.append((props.Value(), gp_Dir(-x / level, -y / level, 0.0)))
    return points


def name_of(body: Body, face: TopoDS_Face, counts: dict[str, int]) -> str | None:
    """The name a finding lists `face` by: the one the fewest faces carry,
    the first in name order among equals; None when it has none."""
    names = body.names.names_of(face)
    if not names:
        return None
    return min(names, key=lambda n: (counts.get(n, 0), n))


def _lowest(body: Body) -> float:
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(body.shape, box, False, False)
    return box.CornerMin().Z()


def _overhang_deg(z: float) -> float:
    """The overhang of a surface whose outward normal has `z` as its Z part:
    0 for a wall or a face that looks up, 90 for one that looks straight
    down."""
    return math.degrees(math.asin(min(1.0, max(0.0, -z))))


def _steepest(face: TopoDS_Face, lowest: float) -> float:
    """The steepest overhang of `face`, in degrees; 0 for a face on the
    plate."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() == GeomAbs_Plane:
        plane = surface.Plane()
        z = outward_normal(face, plane)[2]
        if z <= -1.0 + STRAIGHT_DOWN and abs(plane.Location().Z() - lowest) <= ON_PLATE_MM:
            return 0.0
        return _overhang_deg(z)
    location = TopLoc_Location()
    triangulation = BRep_Tool.Triangulation_s(face, location)
    if triangulation is None:
        return 0.0
    # The surface's own normals, turned round where the face is reversed in
    # its solid, point out of the material, as the display mesh's do.
    BRepLib_ToolTriangulatedShape.ComputeNormals_s(face, triangulation)
    transform = location.Transformation()
    sign = -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0
    lowest_z = min(sign * triangulation.Normal(i).Transformed(transform).Z()
                   for i in range(1, triangulation.NbNodes() + 1))
    return _overhang_deg(lowest_z)
