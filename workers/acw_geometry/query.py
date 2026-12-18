"""The `query` method: exact measurements of a part's named faces and edges.

`measure@1` runs here (Appendix A, 3.1). The worker keeps no model between
calls, so a query carries the part's feature list as `rebuild_part` does,
replays it, and measures on the kernel's shapes, never on the mesh (F-109).

Each measurement is a number in mm, mm² or degrees:

- `bbox`: the box around one reference, or around the whole part.
- `area`: the area of one reference, or of the whole part's faces.
- `distance`: the shortest distance between two references.
- `angle`: between two planar faces, the angle between their outward
  normals, 0 to 180 degrees; between two straight edges, or a straight edge
  and a planar face, the smaller angle between their lines or planes, 0 to
  90 degrees.
- `radius`: of a cylindrical or spherical face, or of a circular edge.
- `thickness`: from a planar face straight into its body, the distance to
  the body's other side. With no reference, the smallest such distance over
  the part's planar faces.

A reference is `{"face": name}` or `{"edge": [face, face]}`, as Appendix B,
5 names them: one face or one edge, unless a face reference says
`"expect": "all"`. Then its faces are measured together, and a measurement
that needs one direction or one radius needs them to share it.
"""

from __future__ import annotations

import math
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Builder
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Circle, GeomAbs_Cylinder, GeomAbs_Line, GeomAbs_Plane, GeomAbs_Sphere
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt
from OCP.GProp import GProp_GProps
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_IN, TopAbs_ON
from OCP.TopoDS import TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import faces_of
from acw_geometry.rebuild import Replay, replay, shared_edges
from acw_geometry.sketch import outward_normal

# What `measure@1` can measure (Appendix A, `tools-v1.json`).
QUANTITIES = ("bbox", "distance", "angle", "radius", "area", "thickness")

# How many references each measurement takes.
REFS = {"distance": (2,), "angle": (2,), "radius": (1,), "bbox": (0, 1), "area": (0, 1),
        "thickness": (0, 1)}

# Two directions closer than this, in radians, count as the same.
SAME_DIRECTION = 1e-9
# A ray's hit nearer than this to where it starts, in mm, is the face it starts on.
SELF_HIT_MM = 1e-6


class QueryError(Exception):
    """The measurement cannot be made: `code` is a tool error code."""

    def __init__(self, code: str, detail: str, reference: str | None = None) -> None:
        super().__init__(detail)
        self.code = code
        self.reference = reference
        self.detail = detail

    def data(self) -> dict[str, Any]:
        out: dict[str, Any] = {"code": self.code, "feature": None, "message": self.detail}
        if self.reference is not None:
            out["reference"] = self.reference
        return out


class Ref:
    """One resolved reference: its shapes, all faces or all edges, and for
    each face the body it lies in."""

    def __init__(self, label: str, faces: list[TopoDS_Face], edges: list[TopoDS_Edge],
                 bodies: list[TopoDS_Shape]) -> None:
        self.label = label
        self.faces = faces
        self.edges = edges
        self.bodies = bodies

    @property
    def shapes(self) -> list[TopoDS_Shape]:
        return [*self.faces, *self.edges]


def check(spec: Any) -> str | None:
    """Why `spec`, the query's `measure`, is not one, or None. The core
    checks the same against the tool's schema first."""
    if not isinstance(spec, dict) or spec.get("what") not in QUANTITIES:
        return f"measure takes {{\"what\": one of {', '.join(QUANTITIES)}}}"
    refs = spec.get("refs") or []
    if not isinstance(refs, list) or len(refs) not in REFS[spec["what"]]:
        counts = " or ".join(str(n) for n in REFS[spec["what"]])
        return f"{spec['what']} takes {counts} references"
    for ref in refs:
        face, edge = (ref.get("face"), ref.get("edge")) if isinstance(ref, dict) else (None, None)
        if not (isinstance(face, str) and edge is None) and not (
                face is None and isinstance(edge, list) and len(edge) == 2
                and all(isinstance(name, str) for name in edge)):
            return "a reference is {\"face\": name} or {\"edge\": [face, face]}"
    return None


def query(params: dict[str, Any]) -> dict[str, Any]:
    """Replay the part of `params` and measure what its `measure` asks."""
    spec = params["measure"]
    state, _ = replay(params)
    what = spec["what"]
    refs = [_resolve(state, ref) for ref in spec.get("refs") or []]
    whole = [body.shape for _, body in sorted(state.bodies.items())]
    if not whole:
        raise QueryError("INVALID_INPUT", "the part has no body to measure")
    if what == "bbox":
        return {"bbox_mm": _bbox(refs[0].shapes if refs else whole)}
    if what == "area":
        return {"area_mm2": _area(refs[0].faces if refs else [f for s in whole for f in faces_of(s)],
                                  refs[0] if refs else None)}
    if what == "distance":
        return {"distance_mm": _distance(refs[0], refs[1])}
    if what == "angle":
        return {"angle_deg": _angle(refs[0], refs[1])}
    if what == "radius":
        return {"radius_mm": _radius(refs[0])}
    return {"thickness_mm": _thickness(refs[0] if refs else None, whole)}


def _resolve(state: Replay, ref: dict[str, Any]) -> Ref:
    """The faces or edges a reference names, in whichever body carries them."""
    if "face" in ref:
        name = ref["face"]
        faces = state.faces(name, ref.get("expect", "one"), "measure")
        return Ref(name, faces, [], [_body_of(state, face) for face in faces])
    edges, _, label = shared_edges(lambda n: state.faces(n, "all", "measure"), ref["edge"],
                                   "one", "measure")
    return Ref(label, [], edges, [])


def _body_of(state: Replay, face: TopoDS_Face) -> TopoDS_Shape:
    """The body `face` lies in."""
    for _, body in sorted(state.bodies.items()):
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
        # Each call starts the properties afresh: sum the faces one by one.
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(face, props)
        total += props.Mass()
    return total


def _distance(a: Ref, b: Ref) -> float:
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
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() != GeomAbs_Plane:
            raise QueryError("INVALID_INPUT", "an angle needs planar faces or straight edges",
                             ref.label)
        x, y, z = outward_normal(face, surface.Plane())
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


def _inside_point(face: TopoDS_Face) -> gp_Pnt:
    """A point of a planar face: its centre of area when that lies on the
    face, else the middle of its parameter range, else a vertex."""
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    centre = props.CentreOfMass()
    if BRepClass_FaceClassifier(face, centre, 1e-7).State() in (TopAbs_IN, TopAbs_ON):
        return centre
    surface = BRepAdaptor_Surface(face)
    u = (surface.FirstUParameter() + surface.LastUParameter()) / 2
    v = (surface.FirstVParameter() + surface.LastVParameter()) / 2
    return surface.Value(u, v)


def _depth(face: TopoDS_Face, body: TopoDS_Shape) -> float | None:
    """How far `body` goes straight in from the planar `face`, or None."""
    surface = BRepAdaptor_Surface(face)
    if surface.GetType() != GeomAbs_Plane:
        return None
    x, y, z = outward_normal(face, surface.Plane())
    start = _inside_point(face)
    ray = gp_Lin(start, gp_Dir(-x, -y, -z))
    hits = IntCurvesFace_ShapeIntersector()
    hits.Load(body, 1e-7)
    hits.Perform(ray, SELF_HIT_MM, math.inf)
    ahead = [hits.WParameter(i) for i in range(1, hits.NbPnt() + 1)]
    ahead = [w for w in ahead if w > SELF_HIT_MM]
    return min(ahead) if ahead else None


def _thickness(ref: Ref | None, whole: list[TopoDS_Shape]) -> float:
    if ref is not None:
        if not ref.faces:
            raise QueryError("INVALID_INPUT", "a thickness is measured from a face", ref.label)
        depths = [_depth(face, body) for face, body in zip(ref.faces, ref.bodies, strict=True)]
        found = [d for d in depths if d is not None]
        if not found:
            raise QueryError("INVALID_INPUT", "a thickness needs a planar face of a solid",
                             ref.label)
        return min(found)
    found = [d for body in whole for face in faces_of(body)
             if (d := _depth(face, body)) is not None]
    if not found:
        raise QueryError("INVALID_INPUT", "the part has no planar face to measure from")
    return min(found)
