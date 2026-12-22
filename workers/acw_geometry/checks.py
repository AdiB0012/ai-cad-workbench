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
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face

from acw_geometry.mesh import ANGULAR_RAD, deflection
from acw_geometry.naming import faces_of
from acw_geometry.query import QueryError
from acw_geometry.rebuild import Body, replay
from acw_geometry.sketch import outward_normal

OVERHANG = "overhang"
# The checks this worker build runs, and the limits each takes.
CHECKS: dict[str, tuple[str, ...]] = {OVERHANG: ("max_deg",)}

# A face counts as steeper than the limit only past this many degrees, so a
# 45 degree chamfer passes a 45 degree limit whatever the last bit of the
# kernel's arithmetic says.
ANGLE_SLACK_DEG = 1e-6
# A flat face this close to the part's lowest point, in mm, lies on the plate.
ON_PLATE_MM = 1e-6
# A normal within this of straight down, as its Z part, faces straight down.
STRAIGHT_DOWN = 1e-9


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
