"""The `query` method: exact measurements of a part's named faces and edges.

`measure@1` runs here (Appendix A, 3.1). The worker keeps no model between
calls, so a query carries the part's feature list as `rebuild_part` does,
replays it, and measures on the kernel's shapes, never on the mesh (F-109).

Each measurement is a number in mm, mm² or degrees:

- `bbox`: the box around one reference, or around the whole part. With
  `bought`, one box for each body and each standard part and component in the
  part instead, as a rebuild has them (F-411).
- `area`: the area of one reference, or of the whole part's faces.
- `distance`: the shortest distance between two references.
- `angle`: between two planar faces, the angle between their outward
  normals, 0 to 180 degrees; between two straight edges, or a straight edge
  and a planar face, the smaller angle between their lines or planes, 0 to
  90 degrees.
- `length`: of one edge, along it.
- `radius`: of a cylindrical or spherical face, or of a circular edge.
- `diameter`: of a round face or edge that goes round by more than half, with
  the depth of the hole or the length of the pin it is the wall of; see
  `rounds.py`.
- `axis_distance`: how far apart the axes of two references are, square to
  them, and that way along X, Y and Z. A straight edge counts by its line, a
  flat face by its plane.
- `thickness`: from a planar face straight into its body, the distance to
  the body's other side. With no reference, the smallest such distance over
  the part's planar faces.

A reference is `{"face": name}` or `{"edge": [face, face]}`, as Appendix B,
5 names them: one face or one edge, unless a face reference says
`"expect": "all"`. Then its faces are measured together, and a measurement
that needs one direction or one radius needs them to share it. An edge
reference takes no `expect`, as the tool's input type says: two faces that
share more than one edge are `REF_AMBIGUOUS`; name a face of each edge
instead.

For `measure_cut@1` a face reference may have a `cut`: a point `at_mm` on a
plane, and `normal_unit`, the way square to it. It then stands for the line
that the plane leaves on the face, the one nearest to the point, and is
measured as an edge; see `cuts.py`. The plane is given where the part stands,
after `at`.

A measurement is made on the part as it was modeled. With `at`, a pose the
core worked out, the part stands there first, so that a box and what lies
along X, Y and Z follow the project's axes. With `to`, the second reference
is of another part, whose request it carries as `part`, or without one of the
same part again; it has an `at` of its own. A distance `to` another part
that takes no references is the gap between the two: the shortest distance
between their bodies, and 0 when they touch or overlap (F-109).

A reference that does not resolve is reported with the reference and no
feature: the query is no feature of the part (F-214).

`faces` lists the part's face names for `find_faces@1` (F-106): each name
once, with how many faces carry it, their kind and, for planar faces that
all face one way, that way, as the reference report gives them; their area;
and with `near_mm`, how far the faces lie from that point. The core filters
the list and adds the aliases. A face no feature named is not listed: no
reference can name it.

`orientations` measures the ways to lay the part on the plate for
`score_orientations@1` (F-506); see `orient.py`.

Two more look at a planar face for a joint between two pieces (F-507), in
the face's own frame (Appendix B, 4.2). `outline` gives the face's borders
as closed lines of points, the frame, and the body it lies in with its box.
`inside` takes `points_mm`, each two lengths along the frame and one out of
the face, and says for each whether it lies in the body's material; a point
on the surface does not. It may take `onward_mm` too, and `onward` then says
for each of those points whether the body has material anywhere on the line
from it straight away from the face, into the piece.

`beside` says how each hole one `feature` made, and each copy of it, meets
the rest of the part: what shares an edge with it (`faces`), and how many
closed borders it has with the rest (`borders`). After a hole got a roof, a
face it did not touch before, or another number of borders, says that the roof
comes out of the part there; a hole that is gone ran into another (F-505). A
hole counts whole, with its wall, its roof and its floor, and so does a circle
of a profile with its roof. Any other face stands for itself.

`foot` and `corners` find the edges that take a bevel or a rounding when a
part is optimized for printing (F-505); see `finish.py`.

The core asks for these five itself; no tool's input names them.

`mounting` looks at how the part meets a component it holds, for Verify
(F-404); see `mounting.py`. No tool's input names it either. A component that
stands beside the part comes with its shape and its place there instead.

Standard parts and components are references beside the part's bodies (F-401,
F-407). A reference
may name their faces, so a clearance to a screw or a bearing is a distance,
and `faces` lists them with `"standard_part": true`. A measurement of the
whole part leaves them out.
"""

from __future__ import annotations

import math
import re
from copy import deepcopy
from hashlib import sha256
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepTools import BRepTools_WireExplorer
from OCP.GCPnts import GCPnts_AbscissaPoint, GCPnts_TangentialDeflection
from OCP.GeomAbs import GeomAbs_Circle, GeomAbs_Cylinder, GeomAbs_Line, GeomAbs_Sphere
from OCP.gp import gp_Ax3, gp_Dir, gp_Lin, gp_Pnt, gp_Trsf, gp_Vec
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_IN, TopAbs_REVERSED, TopAbs_SOLID, TopAbs_VERTEX, TopAbs_WIRE
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry import cuts, dividing, finish, mounting, near
from acw_geometry.errors import RebuildError
from acw_geometry.flat import plane_of
from acw_geometry.freeform import area_of
from acw_geometry.imported import Import, Unreadable, edge_through
from acw_geometry.imported import moved as points_moved
from acw_geometry.naming import ShapeSet, edges_of, faces_of, subshapes, unique
from acw_geometry.orient import Lost, Unsupported, orientations, orientations_request
from acw_geometry.rebuild import Replay, planar_frame, replay, shared_edges
from acw_geometry.rebuild import _resolved as _report
from acw_geometry.rounds import NotRound, across, across_edge, between_axes
from acw_geometry.sections import Asked, NoSection, smooth_sections
from acw_geometry.sketch import Frame, outward_normal

# What `measure@1` can measure (Appendix A, `tools-v1.json`).
QUANTITIES = ("bbox", "distance", "angle", "radius", "area", "thickness", "length", "diameter",
              "axis_distance")
# What lies between two references, which may be of two parts.
BETWEEN = ("distance", "angle", "axis_distance")
# The face list of `find_faces@1`.
FACES = "faces"
# The ways to lay the part down, for `score_orientations@1` (F-506).
ORIENTATIONS = "orientations"

# How the part meets a component it holds (F-404).
MOUNTING = "mounting"

# What a joint between two pieces needs to know of a face.
OUTLINE, INSIDE = "outline", "inside"
# The most points one `inside` takes, of each kind.
MAX_POINTS = 100_000
# How the holes of a feature meet the rest of the part.
BESIDE = "beside"
# Smooth sections of an imported file, for a body over it (F-704).
SECTIONS = "sections"
# What cuts at some places would do to a part too big for the plate (F-803).
CUTS = "cuts"
# The sections found last, by the model's triangles and what was asked: the
# call that adds a body asks again for what its preview was drawn from, and a
# large model takes seconds.
_found: dict[tuple[bytes, Asked], dict[str, Any]] = {}
# How far a face's border may lie from the lines `outline` gives for it, in
# mm, and how far each line may turn, in radians.
OUTLINE_MM = 0.02
OUTLINE_TURN = 0.2

AXES = ("x", "y", "z")

# How many references each measurement takes.
REFS = {"distance": (2,), "angle": (2,), "radius": (1,), "bbox": (0, 1), "area": (0, 1),
        "thickness": (0, 1), "length": (1,), "diameter": (1,), "axis_distance": (2,)}

# Two directions closer than this, in radians, count as the same.
SAME_DIRECTION = 1e-9
# A ray's hit nearer than this to where it starts, in mm, is the face it starts on.
SELF_HIT_MM = 1e-6


class QueryError(Exception):
    """The measurement cannot be made: `code` is a tool error code."""

    def __init__(self, code: str, detail: str, reference: str | None = None,
                 feature: str | None = None, part: str | None = None) -> None:
        super().__init__(detail)
        self.code = code
        self.reference = reference
        self.detail = detail
        self.feature = feature
        self.part = part

    def data(self) -> dict[str, Any]:
        """The JSON-RPC error's `data`. It names the part only when that is
        the other one of two."""
        out: dict[str, Any] = {"code": self.code, "feature": self.feature, "message": self.detail}
        if self.reference is not None:
            out["reference"] = self.reference
        if self.part is not None:
            out["part"] = self.part
        return out


class Ref:
    """One resolved reference: its shapes, all faces or all edges, and for
    each face the body it lies in. An edge comes with the faces `beside` it,
    and `bodies` are theirs. A straight line of a cut has the plane that
    stands `upright` on it."""

    def __init__(self, label: str, faces: list[TopoDS_Face], edges: list[TopoDS_Edge],
                 bodies: list[TopoDS_Shape], beside: list[TopoDS_Face] | None = None,
                 triangles: NDArray[np.float64] | None = None,
                 upright: TopoDS_Face | None = None) -> None:
        self.label = label
        self.faces = faces
        self.edges = edges
        self.bodies = bodies
        self.beside = beside or []
        # The triangles of a face of an STL file, which say where it ends
        # (F-704). Its shape in `faces` only says what they fit.
        self.triangles = triangles
        self.upright = upright

    def standing(self, at: TopLoc_Location) -> Ref:
        """The same faces and edges with their part standing at `at`."""
        def moved(faces: list[TopoDS_Face]) -> list[TopoDS_Face]:
            return [TopoDS.Face(face.Moved(at)) for face in faces]

        return Ref(self.label, moved(self.faces),
                   [TopoDS.Edge(edge.Moved(at)) for edge in self.edges],
                   [body.Moved(at) for body in self.bodies], moved(self.beside),
                   None if self.triangles is None
                   else points_moved(self.triangles, at.Transformation()))

    @property
    def axes(self) -> tuple[list[TopoDS_Face], list[TopoDS_Edge]]:
        """What the axis, the line or the plane of it is read from."""
        return ([self.upright], []) if self.upright is not None else (self.faces, self.edges)

    @property
    def shapes(self) -> list[TopoDS_Shape]:
        return [*self.faces, *self.edges]


def check(spec: Any) -> str | None:
    """Why `spec`, the query's `measure`, is not one, or None. The core
    checks the same against the tool's schema first."""
    if isinstance(spec, dict) and spec.get("what") == FACES:
        return _check_faces(spec)
    if isinstance(spec, dict) and spec.get("what") == ORIENTATIONS:
        return orientations_request(spec)
    if isinstance(spec, dict) and spec.get("what") in (OUTLINE, INSIDE):
        return _check_face(spec)
    if isinstance(spec, dict) and spec.get("what") == MOUNTING:
        return _check_mounting(spec)
    if isinstance(spec, dict) and spec.get("what") in finish.TAKES:
        return finish.request(spec)
    if isinstance(spec, dict) and spec.get("what") == BESIDE:
        if set(spec) != {"what", "feature"} or not isinstance(spec["feature"], str):
            return "beside takes the id of one feature"
        return None
    if isinstance(spec, dict) and spec.get("what") == SECTIONS:
        return _check_sections(spec)
    if isinstance(spec, dict) and spec.get("what") == CUTS:
        return dividing.refused(spec)
    if not isinstance(spec, dict) or spec.get("what") not in QUANTITIES:
        return f"measure takes {{\"what\": one of {', '.join((*QUANTITIES, FACES, ORIENTATIONS))}}}"
    if refused := _check_places(spec):
        return refused
    refs = spec.get("refs") or []
    if "bought" in spec and (spec["what"] != "bbox" or refs or spec["bought"] is not True):
        return "bought is true, for the bbox of a whole part"
    whole_parts = spec["what"] == "distance" and "to" in spec
    if not isinstance(refs, list) or (
            len(refs) not in REFS[spec["what"]] and not (whole_parts and not refs)):
        counts = " or ".join(str(n) for n in REFS[spec["what"]])
        return f"{spec['what']} takes {counts} references"
    for ref in refs:
        face, edge = (ref.get("face"), ref.get("edge")) if isinstance(ref, dict) else (None, None)
        if not (isinstance(face, str) and edge is None) and not (
                face is None and isinstance(edge, list) and len(edge) == 2
                and all(isinstance(name, str) for name in edge)):
            return "a reference is {\"face\": name} or {\"edge\": [face, face]}"
        if "cut" in ref:
            if face is None:
                return "a cut leaves a line on a face, not on an edge"
            if why := cuts.refused(ref["cut"]):
                return why
    return None


def _check_places(spec: dict[str, Any]) -> str | None:
    """Why the `at` or the `to` of a measurement is not one, or None."""
    to = spec.get("to", {})
    if "to" in spec and spec["what"] not in BETWEEN:
        return f"{spec['what']} is of one part and takes no to"
    if not isinstance(to, dict) or set(to) - {"part", "at"}:
        return "to takes the other part's request as part, and at"
    part = to.get("part")
    if part is not None and not (isinstance(part, dict) and isinstance(part.get("part"), str)
                                 and isinstance(part.get("features"), list)):
        return "to.part is a part id and a feature list"
    if not all(at is None or _is_pose(at) for at in (spec.get("at"), to.get("at"))):
        return "at is a pose: three rows of a rotation, and move_mm"
    return None


def _is_pose(at: Any) -> bool:
    """Whether `at` turns and moves a part without stretching or mirroring it."""
    if not isinstance(at, dict) or not isinstance(at.get("rotation"), list):
        return False
    rows = [*at["rotation"], at.get("move_mm")]
    if len(rows) != 4 or not all(
            isinstance(row, list) and len(row) == 3
            and all(isinstance(c, (int, float)) and not isinstance(c, bool) and math.isfinite(c)
                    for c in row) for row in rows):
        return False
    x, y, z = (gp_Vec(*row) for row in rows[:3])
    return (all(abs(a.Dot(b) - (a is b)) <= 1e-9 for a in (x, y, z) for b in (x, y, z))
            and x.Crossed(y).Dot(z) > 0)


def _check_faces(spec: dict[str, Any]) -> str | None:
    """Why a `faces` query is not one, or None."""
    if set(spec) - {"what", "near_mm"}:
        return "faces takes only near_mm"
    point = spec.get("near_mm")
    if point is not None and not (
            isinstance(point, list) and len(point) == 3
            and all(isinstance(c, (int, float)) and not isinstance(c, bool) and math.isfinite(c)
                    for c in point)):
        return "near_mm is a point: three finite numbers in mm"
    return None


def _check_face(spec: dict[str, Any]) -> str | None:
    """Why an `outline` or an `inside` query is not one, or None."""
    inside = spec["what"] == INSIDE
    points = ("points_mm", "onward_mm") if inside else ()
    if set(spec) - {"what", "refs", *points}:
        return f"{spec['what']} takes {', '.join(('refs', *points))} only"
    refs = spec.get("refs")
    if not (isinstance(refs, list) and len(refs) == 1 and isinstance(refs[0], dict)
            and isinstance(refs[0].get("face"), str)):
        return f"{spec['what']} takes one face"
    for field in points:
        given = spec.get(field, [] if field == "onward_mm" else None)
        if not isinstance(given, list) or len(given) > MAX_POINTS:
            return f"{field} is a list of at most {MAX_POINTS} points"
        for point in given:
            if not (isinstance(point, list) and len(point) == 3
                    and all(isinstance(c, (int, float)) and not isinstance(c, bool)
                            and math.isfinite(c) for c in point)):
                return "a point is three finite numbers in mm"
    return None


def _check_mounting(spec: dict[str, Any]) -> str | None:
    """Why a `mounting` query is not one, or None."""
    beside = {"what", "solid", "at", "pins_mm"}
    if set(spec) not in ({"what", "component", "pins_mm"}, beside):
        return "mounting takes component or solid and at, and pins_mm"
    pins = spec["pins_mm"]
    if set(spec) == beside and not (isinstance(spec["solid"], dict) and _is_pose(spec["at"])):
        return "a component beside the part has a solid and a place"
    if not isinstance(spec.get("component", ""), str) or not isinstance(pins, dict) or not all(
            isinstance(d, (int, float)) and not isinstance(d, bool) and math.isfinite(d) and d > 0
            for d in pins.values()):
        return "mounting takes a component feature, and a width above zero for each hole"
    return None


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def _check_sections(spec: dict[str, Any]) -> str | None:
    """Why a `sections` query is not one, or None."""
    lengths = {"from_mm", "to_mm", "every_mm", "detail_mm"}
    yes_no = {"undercuts", "mirrored"}
    more = {"above_mm", "wall_mm"}
    if set(spec) - more != {"what", "feature", "axis", "loose", *lengths, *yes_no}:
        return ("sections takes feature, axis, from_mm, to_mm, loose, every_mm, detail_mm, "
                "undercuts, mirrored and maybe above_mm and wall_mm")
    if not isinstance(spec["feature"], str) or spec["axis"] not in AXES:
        return "sections takes the id of one import and an axis: x, y or z"
    if not all(_is_number(spec[name]) for name in {*lengths, *(spec.keys() & more)}):
        return "a length of sections is a finite number in mm"
    loose = spec["loose"]
    if not all(isinstance(flag, bool) for flag in (spec["undercuts"], spec["mirrored"])) or not (
            isinstance(loose, list) and len(loose) == 2
            and all(isinstance(flag, bool) for flag in loose)):
        return "undercuts and mirrored are true or false, and loose is two of them"
    above_zero = (spec["every_mm"], spec["detail_mm"], spec.get("wall_mm", 1))
    if spec["from_mm"] >= spec["to_mm"] or min(above_zero) <= 0:
        return "sections run from a lower to a higher place, and their other lengths are above zero"
    return None


def _sections(state: Replay, spec: dict[str, Any]) -> dict[str, Any]:
    """The smooth sections of an imported file, or why there are none: `none`
    is `nothing`, `hangs` or `tight` (`acw_geometry.sections`)."""
    stands = state.imported.get(spec["feature"])
    if stands is None:
        raise QueryError("INVALID_INPUT", f"{spec['feature']!r} is no imported file of the part")
    try:
        triangles = stands.body().whole()
    except Unreadable as err:
        raise QueryError("INVALID_INPUT", str(err)) from err
    asked = Asked(AXES.index(spec["axis"]), spec["from_mm"], spec["to_mm"], tuple(spec["loose"]),
                  spec["every_mm"], spec["detail_mm"], spec.get("above_mm"), spec["undercuts"],
                  spec["mirrored"], spec.get("wall_mm"))
    key = (sha256(triangles.tobytes()).digest(), asked)
    if key not in _found:
        try:
            answer = smooth_sections(triangles, asked)
        except NoSection as none:
            answer = {"none": none.why, "at_mm": round(none.at_mm, 2)}
        _found.clear()
        _found[key] = answer
    return deepcopy(_found[key])


def _mounting(state: Replay, spec: dict[str, Any]) -> dict[str, Any]:
    """How the part's bodies meet the component `spec` names or brings."""
    bodies = [body.shape for _, body in sorted(state.bodies.items())]
    if "solid" in spec:
        stands = gp_Ax3().Transformed(_location(spec["at"]).Transformation())
        return mounting.measure(bodies, stands, spec["solid"], spec["pins_mm"])
    if spec["component"] not in state.components:
        raise QueryError("INVALID_INPUT", f"no component {spec['component']!r} in this part")
    placed = state.components[spec["component"]]
    return mounting.measure(bodies, placed.axes, placed.solid, spec["pins_mm"])


def query(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the part of `params` and measure what its `measure` asks."""
    spec = params["measure"]
    state, _ = replay(params)
    what = spec["what"]
    if what == FACES:
        return {"faces": _faces(state, spec.get("near_mm"))}
    if what == MOUNTING:
        return {"mounting": _mounting(state, spec)}
    if what == BESIDE:
        return {"beside": _beside(state, spec["feature"])}
    if what == SECTIONS:
        return {"sections": _sections(state, spec)}
    if what == CUTS:
        return {"cuts": dividing.cuts(state, spec)}
    if what in (ORIENTATIONS, *finish.TAKES):
        if not state.bodies:
            raise QueryError("INVALID_INPUT", "the part has no body to lay down")
        try:
            if what in finish.TAKES:
                look = finish.foot if what == finish.FOOT else finish.corners
                return {what: look(state, params)}
            return orientations(state, Unsupported.of(spec), spec.get("face"))
        except Lost as lost:
            raise QueryError(lost.code, lost.detail, lost.reference) from lost
    if "to" in spec:
        return _to_another(state, spec)
    refs = [_resolve(state, ref) for ref in spec.get("refs") or []]
    if what in (OUTLINE, INSIDE):
        frame = _face_frame(refs[0])
        if what == OUTLINE:
            return {"outline": {"body": _body_id(state, refs[0]), **_outline(refs[0], frame)}}
        answer = {"inside": _in_material(refs[0], frame, spec["points_mm"])}
        if "onward_mm" in spec:
            answer["onward"] = _onward(refs[0], frame, spec["onward_mm"])
        return answer
    if spec.get("bought"):
        return _boxes(state, _location(spec.get("at")))
    whole = _bodies(state)
    if not whole and not refs:
        raise QueryError("INVALID_INPUT", "the part has no body to measure")
    if "at" in spec:
        at = _location(spec["at"])
        refs = [ref.standing(at) for ref in refs]
        whole = [body.Moved(at) for body in whole]
    refs = [_on_cut(ref, asked) for ref, asked in zip(refs, spec.get("refs") or [], strict=True)]
    if what == "bbox":
        if refs and refs[0].triangles is not None:
            return {"bbox_mm": _box_of(refs[0].triangles)}
        return {"bbox_mm": _bbox(refs[0].shapes if refs else whole)}
    if what == "area":
        if refs and refs[0].triangles is not None:
            return {"area_mm2": near.area(refs[0].triangles)}
        return {"area_mm2": _area(refs[0].faces if refs else [f for s in whole for f in faces_of(s)],
                                  refs[0] if refs else None)}
    if what in BETWEEN:
        return _between(what, refs[0], refs[1])
    if what == "radius":
        return {"radius_mm": _radius(refs[0])}
    if what == "length":
        return {"length_mm": _length(refs[0])}
    if what == "diameter":
        return _diameter(refs[0])
    return {"thickness_mm": _thickness(refs[0] if refs else None, whole)}


def _bodies(state: Replay) -> list[TopoDS_Shape]:
    return [body.shape for _, body in sorted(state.bodies.items())]


def _boxes(state: Replay, at: TopLoc_Location) -> dict[str, Any]:
    """The box of each solid of the part once it stands at `at`."""
    return {group: {name: {"bbox_mm": _bbox([held.shape.Moved(at)])}
                    for name, held in sorted(solids.items())}
            for group, solids in (("bodies", state.bodies), ("standard_parts", state.standard))}


def _location(at: dict[str, Any] | None) -> TopLoc_Location:
    """The pose `at` of the core's as the kernel takes it; none leaves the
    part as it was modeled."""
    if at is None:
        return TopLoc_Location()
    pose = gp_Trsf()
    pose.SetValues(*(float(c) for row, move in zip(at["rotation"], at["move_mm"], strict=True)
                     for c in (*row, move)))
    return TopLoc_Location(pose)


def _between(what: str, a: Ref, b: Ref) -> dict[str, Any]:
    if what == "distance":
        return {"distance_mm": _distance(a, b)}
    if what == "angle":
        return {"angle_deg": _angle(a, b)}
    try:
        distance, along = between_axes(a.axes, b.axes)
    except NotRound as err:
        raise QueryError("INVALID_INPUT", str(err), a.label) from err
    return {"distance_mm": distance, "along_mm": list(along)}


def _to_another(state: Replay, spec: dict[str, Any]) -> dict[str, Any]:
    """What lies between a reference of the part `state` holds and one of the
    part of `to`, each part where its `at` puts it; without references, the
    gap between the two parts."""
    to, refs = spec["to"], spec.get("refs") or []
    here, there = _location(spec.get("at")), _location(to.get("at"))
    a = _on_cut(_resolve(state, refs[0]).standing(here), refs[0]) if refs else None
    other = to.get("part")
    try:
        second = state if other is None else replay(other)[0]
        b = _on_cut(_resolve(second, refs[1]).standing(there), refs[1]) if refs else None
        if b is None and not second.bodies:
            raise QueryError("INVALID_INPUT", "the part has no body to measure")
    except (RebuildError, QueryError) as err:
        if other is None:
            raise
        # The call is about two parts, so the error says which one it is.
        raise QueryError(err.code, err.detail, err.reference, err.feature, other["part"]) from err
    if a is not None and b is not None:
        return _between(spec["what"], a, b)
    if not state.bodies:
        raise QueryError("INVALID_INPUT", "the part has no body to measure")
    return {"distance_mm": _gap([body.Moved(here) for body in _bodies(state)],
                                [body.Moved(there) for body in _bodies(second)])}


def _gap(ones: list[TopoDS_Shape], others: list[TopoDS_Shape]) -> float:
    """The shortest distance between two parts' bodies, 0 when they touch or
    overlap. Solid by solid: only then does the kernel see that one lies
    inside the other."""
    gap = math.inf
    for one in (solid for body in ones for solid in subshapes(body, TopAbs_SOLID)):
        for other in (solid for body in others for solid in subshapes(body, TopAbs_SOLID)):
            dist = BRepExtrema_DistShapeShape(one, other)
            if not dist.IsDone():
                raise QueryError("KERNEL_FAILED", "the gap between the parts could not be found")
            gap = min(gap, dist.Value())
            if gap <= 0.0:
                return 0.0
    return gap


def _faces(state: Replay, at: list[float] | None) -> list[dict[str, Any]]:
    """Every face name of the part's bodies, standard parts and imported
    files, sorted by name, with what its faces are together, and with `at`
    how far they lie from it."""
    point = None if at is None else BRepBuilderAPI_MakeVertex(gp_Pnt(*at)).Vertex()
    named: dict[str, list[TopoDS_Face]] = {}
    pieces: dict[str, int] = {}
    for body in state.solids():
        pieces.update(body.names.pieces)
        for name, faces in body.names.faces.items():
            named.setdefault(name, []).extend(faces)
    standard = {name for held in state.standard.values() for name in held.names.faces}
    listed = []
    for name, faces in sorted(named.items()):
        if not faces:
            continue
        entry: dict[str, Any] = {"name": name, **_report(faces, pieces.get(name, 1)),
                                 "area_mm2": _area(faces, None)}
        if name in standard:
            entry["standard_part"] = True
        if point is not None:
            entry["distance_mm"] = min(_point_distance(point, face, name) for face in faces)
        listed.append(entry)
    for held in state.imports():
        listed += _imported_faces(held, at, point)
    return sorted(listed, key=lambda entry: entry["name"])


def _imported_faces(held: Import, at: list[float] | None,
                    point: TopoDS_Shape | None) -> list[dict[str, Any]]:
    """The faces of an imported file, as `_faces` lists those of a body
    (F-700)."""
    listed = [{"name": name, **_report(faces, 1), "imported": True}
              for name, faces in held.names.faces.items()]
    faces = [faces[0] for faces in held.names.faces.values()]
    meshed = held.loaded.meshed
    if meshed is None:
        for entry, face in zip(listed, faces, strict=True):
            entry["area_mm2"] = _area([face], None)
            if point is not None:
                entry["distance_mm"] = _point_distance(point, face, entry["name"])
        return listed
    triangles = held.triangles(list(range(meshed.faces)))
    assert triangles is not None  # noqa: S101 - a mesh has triangles
    starts = meshed.starts[:-1]
    areas = np.add.reduceat(near.areas(triangles), starts)
    away = None if at is None else np.minimum.reduceat(near.from_point(at, triangles), starts)
    for i, entry in enumerate(listed):
        entry["area_mm2"] = float(areas[i])
        if away is not None:
            entry["distance_mm"] = float(away[i])
    return listed


def _beside(state: Replay, feature: str) -> dict[str, dict[str, Any]]:
    """How each piece `feature` made, and each copy of one, meets the rest of
    the part: the other pieces that share an edge with it, sorted, and how
    many closed borders it has with the rest."""
    answer: dict[str, dict[str, Any]] = {}
    for body in state.bodies.values():
        pieces: dict[str, ShapeSet] = {}
        for name, faces in body.names.faces.items():
            piece = pieces.setdefault(_piece(name), ShapeSet())
            for face in faces:
                piece.add(face)
        edges = {piece: ShapeSet(e for face in faces.items for e in edges_of(face))
                 for piece, faces in pieces.items()}
        whole = faces_of(body.shape)
        for piece, faces in pieces.items():
            made_by = re.match(r"(?:\w+\[\w+\]/)*(\w+)", piece)
            if made_by is None or made_by[1] != feature:
                continue
            others = ShapeSet(e for face in whole if faces.find(face) is None
                              for e in edges_of(face))
            border = [e for e in edges[piece].items if others.find(e) is not None]
            answer[piece] = {
                "faces": sorted(name for name, theirs in edges.items() if name != piece
                                and any(theirs.find(e) is not None for e in border)),
                "borders": _loops(border),
            }
    return dict(sorted(answer.items()))


def _piece(name: str) -> str:
    """What a face name's face belongs to: a hole at a point with all its
    faces, `bore[a]`; the line of a profile it follows, `slab.side[rim]`, with
    the roof's flat sides, `slab.side[rim.left]`; or the face itself. A copy's
    keeps the copy in front."""
    if hole := re.match(r"((?:\w+\[\w+\]/)*\w+\[\w+\])\.", name):
        return hole[1]
    if side := re.fullmatch(r"(.*\.side\[\w+)\.(?:left|right|flat)\]", name):
        return f"{side[1]}]"
    return name


def _loops(edges: list[TopoDS_Edge]) -> int:
    """How many groups the edges form that hang together by their corners."""
    groups: list[ShapeSet] = []
    for edge in edges:
        corners = subshapes(edge, TopAbs_VERTEX)
        met = [g for g in groups if any(g.find(corner) is not None for corner in corners)]
        joined = ShapeSet([*corners, *(corner for group in met for corner in group.items)])
        groups = [g for g in groups if g not in met]
        groups.append(joined)
    return len(groups)


def _face_frame(ref: Ref) -> Frame:
    """The frame of the planar face, or the faces on one plane, of `ref`."""
    try:
        return planar_frame(ref.faces, "measure", ref.label)
    except RebuildError as err:
        raise QueryError(err.code, "a joint needs a flat face", err.reference) from err


def _body_id(state: Replay, ref: Ref) -> str:
    """The id of the body that the faces of `ref` lie in: a name lives in
    one body at a time."""
    for name, body in state.bodies.items():
        if body.shape.IsSame(ref.bodies[0]):
            return name
    raise QueryError("INVALID_INPUT", "a joint goes on a body, not on a standard part", ref.label)


def _outline(ref: Ref, frame: Frame) -> dict[str, Any]:
    """The borders of a planar face in its frame, each a closed line of
    points without its first one repeated, and the box of its body."""
    loops = []
    for face in ref.faces:
        for wire in subshapes(face, TopAbs_WIRE):
            loop: list[list[float]] = []
            explorer = BRepTools_WireExplorer(TopoDS.Wire(wire), face)
            while explorer.More():
                curve = BRepAdaptor_Curve(explorer.Current())
                line = GCPnts_TangentialDeflection(curve, OUTLINE_TURN, OUTLINE_MM)
                places = [_in_frame(frame, line.Value(i + 1)) for i in range(line.NbPoints())]
                if explorer.Current().Orientation() == TopAbs_REVERSED:
                    places.reverse()
                loop.extend(places[:-1])
                explorer.Next()
            loops.append(loop)
    return {
        "origin_mm": list(frame.origin), "x": list(frame.x), "y": list(frame.y),
        "normal": list(frame.normal), "loops_mm": loops, "area_mm2": _area(ref.faces, None),
        "bbox_mm": _bbox(ref.bodies),
    }


def _in_frame(frame: Frame, point: gp_Pnt) -> list[float]:
    """Where `point` lies along the frame's axes."""
    away = (point.X() - frame.origin[0], point.Y() - frame.origin[1],
            point.Z() - frame.origin[2])
    return [sum(a * b for a, b in zip(away, axis, strict=True)) for axis in (frame.x, frame.y)]


def _at(frame: Frame, point: list[float]) -> gp_Pnt:
    """The place of a point given along the frame's axes and out of it."""
    u, v, out = point
    flat, n = frame.point([u, v]), frame.normal
    return gp_Pnt(flat.X() + out * n[0], flat.Y() + out * n[1], flat.Z() + out * n[2])


def _in_material(ref: Ref, frame: Frame, points: list[list[float]]) -> list[bool]:
    """Whether each point lies inside the body `ref` is a face of."""
    classifier = BRepClass3d_SolidClassifier(ref.bodies[0])
    inside = []
    for point in points:
        classifier.Perform(_at(frame, point), SELF_HIT_MM)
        inside.append(classifier.State() == TopAbs_IN)
    return inside


def _onward(ref: Ref, frame: Frame, points: list[list[float]]) -> list[bool]:
    """Whether the body `ref` is a face of has material on the line from
    each point against the face's normal, however far."""
    hits = _intersector(ref.bodies[0])
    inward = gp_Dir(*(-c for c in frame.normal))
    onward = []
    for point in points:
        hits.Perform(gp_Lin(_at(frame, point), inward), 0.0, math.inf)
        onward.append(hits.NbPnt() > 0)
    return onward


def _point_distance(point: TopoDS_Shape, face: TopoDS_Face, name: str) -> float:
    dist = BRepExtrema_DistShapeShape(point, face)
    if not dist.IsDone():
        raise QueryError("KERNEL_FAILED", f"the distance from near_mm to {name} could not be found")
    return dist.Value()


def _resolve(state: Replay, ref: dict[str, Any]) -> Ref:
    """The faces or edges a reference names, in whichever body or standard
    part carries them."""
    try:
        return _resolved(state, ref)
    except RebuildError as err:
        # The query is no feature of the part: name only the reference.
        raise QueryError(err.code, err.detail, err.reference) from err
    except Unreadable as err:
        raise QueryError("INVALID_INPUT", str(err)) from err


def _resolved(state: Replay, ref: dict[str, Any]) -> Ref:
    names = [ref["face"]] if "face" in ref else ref["edge"]
    held = state.import_of(names[0])
    if held is not None and held.loaded.meshed is not None:
        return _of_mesh(state, held, names)
    if "face" in ref:
        name = ref["face"]
        faces = state.faces(name, ref.get("expect", "one"), "measure")
        return Ref(name, faces, [], [_body_of(state, face) for face in faces])
    edges, _, label = shared_edges(lambda n: state.faces(n, "all", "measure"), ref["edge"],
                                   "one", "measure")
    beside = [TopoDS.Face(face) for face in unique(
        face for name in ref["edge"] for face in state.faces(name, "all", "measure")
        if any(edge.IsSame(edges[0]) for edge in edges_of(face)))]
    return Ref(label, [], edges, [_body_of(state, face) for face in beside], beside)


def _of_mesh(state: Replay, held: Import, names: list[str]) -> Ref:
    """A face of an STL file, or the edge between two of them (F-704). Its
    faces are no neighbours to the kernel, so the file's own lines say which
    ones meet."""
    faces = [state.faces(name, "one", "measure")[0] for name in names]
    if len(names) == 1:
        return Ref(names[0], faces, [], [held.shape], None,
                   held.triangles([held.number(names[0]) or 0]))
    label = f"edge({names[0]}, {names[1]})"
    lines = held.edges(names[0], names[1])
    if len(lines) != 1:
        raise RebuildError("REF_AMBIGUOUS" if lines else "REF_NOT_FOUND", "measure",
                           f"expected one edge, found {len(lines)}" if lines
                           else "the two faces share no edge", reference=label)
    return Ref(label, [], lines, [held.shape], faces)


def _on_cut(ref: Ref, asked: dict[str, Any]) -> Ref:
    """`ref` as it is, or for a reference with a `cut` the line that the
    plane leaves on its faces, as the edges it is made of beside the face
    they lie on."""
    if "cut" not in asked:
        return ref
    at, normal = asked["cut"]["at_mm"], asked["cut"]["normal_unit"]
    past = QueryError("INVALID_INPUT", f"the plane does not cut {ref.label}", ref.label)
    if ref.triangles is not None:
        row = cuts.row_on(ref.triangles, at, normal)
        if row is None:
            raise past
        line = [edge_through(cuts.rounded(row, ref.faces[0]))]
        return Ref(ref.label, [], line, ref.bodies, ref.faces, None, cuts.upright(line, normal))
    found = cuts.line_on(ref.faces, at, normal)
    if found is None:
        raise past
    line, face = found
    body = next(body for mine, body in zip(ref.faces, ref.bodies, strict=True) if mine is face)
    return Ref(ref.label, [], line, [body], [face], None, cuts.upright(line, normal))


def _body_of(state: Replay, face: TopoDS_Face) -> TopoDS_Shape:
    """The body `face` lies in, or the standard parts or the imported file it
    is one of."""
    for body in [*state.solids(), *state.imports()]:
        if any(face.IsSame(mine) for mine in faces_of(body.shape)):
            return body.shape
    raise QueryError("KERNEL_FAILED", "a named face lies in no body")


def _compound(shapes: list[TopoDS_Shape]) -> TopoDS_Shape:
    if len(shapes) == 1:
        return shapes[0]
    compound = TopoDS_Compound()
    builder = BRep_Builder()
    builder.MakeCompound(compound)
    for shape in shapes:
        builder.Add(compound, shape)
    return compound


def _bbox(shapes: list[TopoDS_Shape]) -> dict[str, list[float]]:
    box = Bnd_Box()
    for shape in shapes:
        BRepBndLib.AddOptimal_s(shape, box, False, False)
    low, high = box.CornerMin(), box.CornerMax()
    lo = [low.X(), low.Y(), low.Z()]
    hi = [high.X(), high.Y(), high.Z()]
    return {"min": lo, "max": hi, "size": [b - a for a, b in zip(lo, hi, strict=True)]}


def _area(faces: list[TopoDS_Face], ref: Ref | None) -> float:
    if ref is not None and not faces:
        raise QueryError("INVALID_INPUT", "an edge has no area; name a face", ref.label)
    total = 0.0
    for face in faces:
        total += area_of(face).Mass()
    return total


def _box_of(triangles: NDArray[np.float64]) -> dict[str, list[float]]:
    points = triangles.reshape(-1, 3)
    low, high = points.min(axis=0), points.max(axis=0)
    return {"min": low.tolist(), "max": high.tolist(), "size": (high - low).tolist()}


def _distance(a: Ref, b: Ref) -> float:
    if a.triangles is not None and b.triangles is not None:
        return near.between(a.triangles, b.triangles)
    if a.triangles is not None:
        return near.to_shape(a.triangles, _compound(b.shapes))
    if b.triangles is not None:
        return near.to_shape(b.triangles, _compound(a.shapes))
    dist = BRepExtrema_DistShapeShape(_compound(a.shapes), _compound(b.shapes))
    if not dist.IsDone():
        raise QueryError("KERNEL_FAILED", f"the distance between {a.label} and {b.label} "
                         "could not be found")
    return dist.Value()


def _direction(ref: Ref) -> tuple[gp_Dir, bool]:
    """The outward normal of a planar face, or the line of a straight edge,
    and whether it is a line (whose sign means nothing). Several shapes must
    share it."""
    found: list[tuple[gp_Dir, bool]] = []
    for face in ref.faces:
        plane = plane_of(face)
        if plane is None:
            raise QueryError("INVALID_INPUT", "an angle needs planar faces or straight edges",
                             ref.label)
        x, y, z = outward_normal(face, plane)
        found.append((gp_Dir(x, y, z), False))
    for edge in ref.edges:
        curve = BRepAdaptor_Curve(edge)
        if curve.GetType() != GeomAbs_Line:
            raise QueryError("INVALID_INPUT", "an angle needs planar faces or straight edges",
                             ref.label)
        found.append((curve.Line().Direction(), True))
    first, line = found[0]
    for other, _ in found[1:]:
        between = first.Angle(other)
        if min(between, math.pi - between if line else between) > SAME_DIRECTION:
            raise QueryError("INVALID_INPUT", "its faces or edges do not point one way", ref.label)
    return first, line


def _angle(a: Ref, b: Ref) -> float:
    (da, line_a), (db, line_b) = _direction(a), _direction(b)
    between = math.degrees(da.Angle(db))
    if not line_a and not line_b:
        return between
    folded = min(between, 180.0 - between)
    # A line and a plane: the angle to the plane, not to its normal.
    return folded if line_a and line_b else 90.0 - folded


def _length(ref: Ref) -> float:
    if not ref.edges:
        raise QueryError("INVALID_INPUT", "a length is of an edge; name the two faces it lies "
                         "between", ref.label)
    return sum(GCPnts_AbscissaPoint.Length_s(BRepAdaptor_Curve(edge)) for edge in ref.edges)


def _diameter(ref: Ref) -> dict[str, float]:
    """The diameter of a hole, a pin or a round edge, with the hole's depth
    or the pin's length."""
    if any(not body.IsSame(ref.bodies[0]) for body in ref.bodies):
        raise QueryError("INVALID_INPUT", "its faces lie in several bodies", ref.label)
    try:
        if ref.edges:
            return across_edge(ref.edges, ref.beside, ref.bodies[0])
        return across(ref.faces, ref.bodies[0])
    except NotRound as err:
        raise QueryError("INVALID_INPUT", str(err), ref.label) from err


def _radius(ref: Ref) -> float:
    radii = []
    for face in ref.faces:
        surface = BRepAdaptor_Surface(face)
        kind = surface.GetType()
        if kind == GeomAbs_Cylinder:
            radii.append(surface.Cylinder().Radius())
        elif kind == GeomAbs_Sphere:
            radii.append(surface.Sphere().Radius())
        else:
            raise QueryError("INVALID_INPUT", "a radius needs a cylindrical or spherical face, "
                             "or a circular edge", ref.label)
    for edge in ref.edges:
        curve = BRepAdaptor_Curve(edge)
        if curve.GetType() != GeomAbs_Circle:
            raise QueryError("INVALID_INPUT", "a radius needs a cylindrical or spherical face, "
                             "or a circular edge", ref.label)
        radii.append(curve.Circle().Radius())
    if max(radii) - min(radii) > 1e-9:
        raise QueryError("INVALID_INPUT", "its faces or edges have different radii", ref.label)
    return radii[0]


# The deflection of the triangles that find a point on a face, in mm.
POINT_MESH_MM = 0.1


def _inside_point(face: TopoDS_Face) -> gp_Pnt | None:
    """A point on a planar face, away from its edges: the middle of its
    largest triangle, checked to lie on the face, or None. Its centre of
    area can lie in a hole, so the face is meshed instead. The largest
    triangle comes first; ties keep the mesh's order (NF-09)."""
    BRepMesh_IncrementalMesh(face, POINT_MESH_MM, False, 0.5, False)
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is None:
        return None
    moved = location.Transformation()
    candidates = []
    for i in range(1, mesh.NbTriangles() + 1):
        a, b, c = (mesh.Node(n).Transformed(moved) for n in mesh.Triangle(i).Get())
        area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude() / 2
        middle = gp_Pnt((a.X() + b.X() + c.X()) / 3, (a.Y() + b.Y() + c.Y()) / 3,
                        (a.Z() + b.Z() + c.Z()) / 3)
        candidates.append((-area, i, middle))
    for _, _, point in sorted(candidates, key=lambda c: (c[0], c[1])):
        if BRepClass_FaceClassifier(face, point, 1e-7).State() == TopAbs_IN:
            return point
    return None


def _depth(face: TopoDS_Face, hits: IntCurvesFace_ShapeIntersector) -> float | None:
    """How far the body `hits` was loaded with goes straight in from the
    planar `face`, or None."""
    plane = plane_of(face)
    if plane is None:
        return None
    start = _inside_point(face)
    if start is None:
        return None
    x, y, z = outward_normal(face, plane)
    hits.Perform(gp_Lin(start, gp_Dir(-x, -y, -z)), SELF_HIT_MM, math.inf)
    ahead = [hits.WParameter(i) for i in range(1, hits.NbPnt() + 1)]
    ahead = [w for w in ahead if w > SELF_HIT_MM]
    return min(ahead) if ahead else None


def _intersector(body: TopoDS_Shape) -> IntCurvesFace_ShapeIntersector:
    """Rays against `body`, loaded once for all its faces."""
    hits = IntCurvesFace_ShapeIntersector()
    hits.Load(body, 1e-7)
    return hits


def _thickness(ref: Ref | None, whole: list[TopoDS_Shape]) -> float:
    if ref is not None and ref.triangles is not None:
        raise QueryError("INVALID_INPUT", "a mesh has no material to measure a thickness in: "
                         "measure the distance between two of its faces", ref.label)
    if ref is not None:
        if not ref.faces:
            raise QueryError("INVALID_INPUT", "a thickness is measured from a face", ref.label)
        loaded: list[tuple[TopoDS_Shape, IntCurvesFace_ShapeIntersector]] = []
        found = []
        for face, body in zip(ref.faces, ref.bodies, strict=True):
            hits = next((held for shape, held in loaded if shape.IsSame(body)), None)
            if hits is None:
                hits = _intersector(body)
                loaded.append((body, hits))
            if (depth := _depth(face, hits)) is not None:
                found.append(depth)
        if not found:
            raise QueryError("INVALID_INPUT", "a thickness needs a planar face of a solid",
                             ref.label)
        return min(found)
    found = []
    for body in whole:
        hits = _intersector(body)
        found.extend(d for face in faces_of(body) if (d := _depth(face, hits)) is not None)
    if not found:
        raise QueryError("INVALID_INPUT", "the part has no planar face to measure from")
    return min(found)
