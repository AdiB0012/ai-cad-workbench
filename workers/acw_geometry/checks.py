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
  measured. The points lie at most `SAMPLE_SPACING_MM` apart on each wall,
  however few triangles its display mesh takes: the middles of the mesh's
  triangles, each cut into pieces no longer than that, and points along the
  face's edges, set `EDGE_INSET_MM` into the face, since a wall that tapers
  is thinnest at an edge. Each point is put back on the exact surface, and
  its ray meets the exact shape. A part whose walls would take more than
  `MAX_SAMPLES` points spreads them out to stay within that many. A ray
  that leaves through a face turned more than `CORNER_DEG` from facing it
  measures a corner's tip, not a wall, and does not count. The answer
  holds `thinnest_mm`, the thinnest wall measured (null when no ray
  counts), `faces`, the names of the faces a ray thinner than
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
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepLib import BRepLib_ToolTriangulatedShape
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt, gp_Pnt2d
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_IN, TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face

from acw_geometry.mesh import ANGULAR_RAD, deflection
from acw_geometry.naming import faces_of
from acw_geometry.orient import Lost, laid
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
# A ray that leaves the body through a face turned more than this many
# degrees from facing it measures the tip of a corner, not a wall: where
# two faces meet at more than 45 degrees, the part of the corner thinner
# than a limit reaches no further from its tip than the limit itself, and
# a slicer rounds it to its line. A wall that tapers more gently is
# measured, however thin its end.
CORNER_DEG = 45.0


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
    if not state.bodies:
        raise QueryError("INVALID_INPUT", "the part has no body to check")
    try:
        bodies = [body for _, body in sorted(laid(state, params.get("orientation")).items())]
    except Lost as lost:
        raise QueryError(lost.code, lost.detail, lost.reference) from lost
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
    """A level ray from each point of each wall of `bodies`, measured to
    where it leaves its body."""
    level_min = math.cos(math.radians(max_lean_deg))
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

        facing_min = math.cos(math.radians(CORNER_DEG))
        # The surface of each face a ray leaves through, by its index; a
        # face not in the list goes by -1 and is looked up each time.
        exits: dict[int, tuple[BRepAdaptor_Surface, float]] = {}
        meet = IntCurvesFace_ShapeIntersector()
        meet.Load(body.shape, RAY_TOLERANCE_MM)
        for i, wall in enumerate(walls):
            if wall is None:
                continue
            start = (names[i], (b, i))
            for point, direction in wall.points(spacing, level_min):
                meet.Perform(gp_Lin(point, direction), RAY_START_MM, math.inf)
                if not meet.IsDone() or meet.NbPnt() == 0:
                    continue
                k = min(range(1, meet.NbPnt() + 1), key=meet.WParameter)
                hit = meet.Face(k)
                end = end_of(hit)
                exit_face = exits.get(end[1][1])
                if exit_face is None:
                    exit_face = (BRepAdaptor_Surface(hit), -1.0 if hit.Orientation() == TopAbs_REVERSED else 1.0)
                    if end[1][1] >= 0:
                        exits[end[1][1]] = exit_face
                if _facing(*exit_face, meet.UParameter(k), meet.VParameter(k), direction) < facing_min:
                    continue
                rays.append((meet.WParameter(k), [start, end]))
    return rays


def _facing(surface: BRepAdaptor_Surface, sign: float, u: float, v: float, direction: gp_Dir) -> float:
    """How squarely a ray along `direction` leaves the body through the face
    of `surface` at (u, v): the cosine between the ray and the face's
    outward normal, -1 where the normal is not defined."""
    props = BRepLProp_SLProps(surface, u, v, 1, RAY_TOLERANCE_MM)
    if not props.IsNormalDefined():
        return -1.0
    normal = props.Normal()
    return sign * (normal.X() * direction.X() + normal.Y() * direction.Y() + normal.Z() * direction.Z())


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

    def points(self, spacing: float, level_min: float) -> list[tuple[gp_Pnt, gp_Dir]]:
        """The face's points at most `spacing` apart, on the exact surface,
        each with the level direction into the material."""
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
        classifier = BRepClass_FaceClassifier()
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
                classifier.Perform(self.face, gp_Pnt2d(u, v), RAY_TOLERANCE_MM)
                if classifier.State() == TopAbs_IN:
                    found.append((u, v))
        points = []
        for u, v in found:
            ray = _level_inward(self.surface, self.sign, u, v, level_min)
            if ray is not None:
                points.append(ray)
        return points


def _level_inward(surface: BRepAdaptor_Surface, sign: float, u: float, v: float,
                  level_min: float) -> tuple[gp_Pnt, gp_Dir] | None:
    """The point of `surface` at (u, v) with the level direction into the
    material, or None where the face leans too far to be a wall there."""
    props = BRepLProp_SLProps(surface, u, v, 1, RAY_TOLERANCE_MM)
    if not props.IsNormalDefined():
        return None
    normal = props.Normal()
    x, y = sign * normal.X(), sign * normal.Y()
    level = math.hypot(x, y)
    # The outward normal of a wall leans at most `max_lean_deg` from level;
    # the ray runs level, into the material.
    if level < level_min - STRAIGHT_DOWN:
        return None
    return props.Value(), gp_Dir(-x / level, -y / level, 0.0)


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
