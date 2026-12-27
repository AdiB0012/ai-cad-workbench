"""Where a part takes a bevel or a rounding that helps it print or hold
(F-505).

Two queries look for the places. The core decides the sizes and tries each on
a copy of the part, as it does with every fix (AD-04).

`{"what": "foot", "max_lean_deg", "distance_mm"}` gives the outer edges of
what lies flat on the plate, as the request's `orientation` lays the part.
The first layer stands out there, and a small chamfer gives it room. An edge
counts where the wall above it leans at most `max_lean_deg` from the vertical.
Holes that open on the plate stay as they are.

`{"what": "corners", "load", "max_turn_deg", "max_deg"}` gives the sharp
inside corners that the `sharp_corner` check counts (`corners.py`), each with
what its radius depends on: `wall_mm`, the thinner of the two walls that meet
there (null when no ray measures one), and `holes`, the round openings in its
flat faces with `d_mm`, how wide each is, and `gap_mm`, how far its rim is
from the corner. `under` says that a rounding would hang over there by more
than `max_deg` as the part prints, so a chamfer is what holds.

The kernel bevels or rounds an edge together with those that run on from it
smoothly, and refuses two references to one such line. So each answer names a
line once, by the two faces beside one of its edges, and `several` says that
these faces share more than one edge. A line that a feature with a fit of its
own touches stays as it is, and `kept` lists those features. An edge without a
name beside it is left out: no reference can name it. A foot edge is given
only if the kernel makes a chamfer of `distance_mm` there, with its
`length_mm`, and `contact_mm2` says how much of the part lies on the plate.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
from OCP.BRepGProp import BRepGProp
from OCP.BRepTools import BRepTools
from OCP.GCPnts import GCPnts_AbscissaPoint
from OCP.GeomAbs import GeomAbs_Circle
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_WIRE
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.corners import FITTED, LOADS, made_by, rounded_off, sharp_corners
from acw_geometry.flat import plane_of
from acw_geometry.naming import ShapeSet, edges_of, faces_of, name_of, subshapes
from acw_geometry.orient import AS_MODELED, ON_PLATE_MM, STRAIGHT, box_of, laid, up_of
from acw_geometry.rebuild import Body, Replay
from acw_geometry.sketch import outward_normal
from acw_geometry.skin import skin_of
from acw_geometry.wall import FacesOfEdges, normal_at

FOOT, CORNERS = "foot", "corners"
# The limits each query takes, all numbers of at least 0.
TAKES = {FOOT: ("max_lean_deg", "distance_mm"), CORNERS: ("max_turn_deg", "max_deg")}

# The features whose bottom edge stays: those with a fit, and a gear's teeth
# and a text's letters, whose outline is what they are for.
KEEP_THEIR_EDGE = (*FITTED, "gear", "text", "standard_part", "component", "import")
# How far a wall may lean past the limit, in degrees: the kernel's rounding.
ANGLE_SLACK_DEG = 1e-6
# The parts of an edge at which the walls beside it are measured, and how far
# from it, in mm: near enough to be the wall that meets there, and past the
# edge itself.
ALONG = (0.1, 0.3, 0.5, 0.7, 0.9)
AWAY_MM = (0.5, 1.0, 2.0)
# A ray starts this far outside its face, in mm.
OUTSIDE_MM = 0.01
# Any radius tells which edges the kernel rounds as one line.
ANY_MM = 0.1


def request(spec: dict[str, Any]) -> str | None:
    """Why a `foot` or a `corners` query is not one, or None."""
    what = spec["what"]
    takes = TAKES[what]
    if set(spec) != {"what", *takes, *(("load",) if what == CORNERS else ())}:
        return f"{what} takes {', '.join(takes)}{' and load' if what == CORNERS else ''}"
    for key in takes:
        limit = spec[key]
        if isinstance(limit, bool) or not isinstance(limit, (int, float)) \
                or not math.isfinite(limit) or limit < 0:
            return f"{key} is a finite number of at least 0"
    if what == CORNERS and spec["load"] not in LOADS:
        return f"load is one of {', '.join(LOADS)}"
    if what == FOOT and spec["distance_mm"] <= 0:
        return "distance_mm is above 0"
    return None


@dataclass(frozen=True)
class Line:
    """An edge that is named by the two faces beside it, `names`."""

    names: tuple[str, str]
    # The edges the two names share.
    edges: list[TopoDS_Edge]
    # How long all of it is, with the edges that run on from these.
    length_mm: float


def foot(state: Replay, params: dict[str, Any]) -> dict[str, Any]:
    """The outer edges of what lies flat on the plate, for the request
    `params`. Raises `Lost` when the part cannot lie as it says."""
    spec = params["measure"]
    bodies = sorted(laid(state, params.get("orientation")).items())
    lowest = box_of([body for _, body in bodies])[0][2]
    kept = _of_type(params, KEEP_THEIR_EDGE)
    steep = math.sin(math.radians(float(spec["max_lean_deg"]) + ANGLE_SLACK_DEG))
    found: list[dict[str, Any]] = []
    left: set[str] = set()
    contact = 0.0
    for name, body in bodies:
        down = ShapeSet(face for face in faces_of(body.shape) if _on_plate(face, lowest))
        beside = _beside(body.shape)
        border = _Border(body, beside)
        for face in down.items:
            for edge in edges_of(BRepTools.OuterWire_s(TopoDS.Face(face))):
                wall = next((f for f in _faces(beside, edge) if down.find(f) is None), None)
                if wall is not None and _lean(edge, wall) <= steep:
                    border.add(edge, wall, TopoDS.Face(face))
        builder = BRepFilletAPI_MakeChamfer(body.shape)
        distance = float(spec["distance_mm"])
        lines, stays = border.lines(builder, lambda edge, b=builder: b.Add(distance, edge), kept)
        left |= stays
        contact += sum(_area(face) for face in down.items)
        found += [{**_told(name, line), "length_mm": line.length_mm}
                  for line in _that_work(body.shape, lines, distance)]
    return {"edges": found, "kept": sorted(left), "contact_mm2": contact}


def corners(state: Replay, params: dict[str, Any]) -> dict[str, Any]:
    """The sharp inside corners across the load, on the part of `params` as
    modeled."""
    spec, orientation = params["measure"], params.get("orientation")
    up = AS_MODELED if orientation is None else up_of(state, orientation)
    named = sorted(state.bodies.items())
    bodies = [body for _, body in named]
    skin = skin_of(bodies)
    fitted = _of_type(params, FITTED)
    pairs = sharp_corners(skin, LOADS[spec["load"]], float(spec["max_turn_deg"]),
                          rounded_off(bodies, skin, fitted))
    down = -math.sin(math.radians(float(spec["max_deg"]) + ANGLE_SLACK_DEG))
    found: list[dict[str, Any]] = []
    left: set[str] = set()
    for place, (name, body) in enumerate(named):
        border = _Border(body, _beside(body.shape))
        for one, other in pairs:
            if skin.faces[one].body == place:
                a, b = skin.faces[one].face, skin.faces[other].face
                on = ShapeSet(edges_of(a))
                for edge in edges_of(b):
                    if on.find(edge) is not None:
                        border.add(edge, a, b)
        builder = BRepFilletAPI_MakeFillet(body.shape)
        lines, stays = border.lines(builder, lambda edge, b=builder: b.Add(ANY_MM, edge), fitted)
        left |= stays
        rays = IntCurvesFace_ShapeIntersector()
        rays.Load(body.shape, 1e-7)
        for line in lines:
            sides = [(edge, faces) for edge in line.edges if (faces := border.at(edge)) is not None]
            found.append({
                **_told(name, line),
                "wall_mm": min((mm for edge, faces in sides for mm in _walls(rays, edge, faces)),
                               default=None),
                "holes": [hole for edge, faces in sides for face in faces
                          for hole in _holes(body, border.beside, edge, face)],
                "under": any(_height(edge, face, up) < down for edge, faces in sides for face in faces),
            })
    return {"corners": found, "kept": sorted(left)}


def _of_type(params: dict[str, Any], types: Iterable[str]) -> set[str]:
    return {f["id"] for f in params["features"] if f["type"] in types}


def _told(body: str, line: Line) -> dict[str, Any]:
    return {"body": body, "faces": list(line.names), "several": len(line.edges) > 1}


def _beside(shape: TopoDS_Shape) -> FacesOfEdges:
    beside = FacesOfEdges()
    TopExp.MapShapesAndAncestors_s(shape, TopAbs_EDGE, TopAbs_FACE, beside)
    return beside


def _faces(beside: FacesOfEdges, edge: TopoDS_Shape) -> list[TopoDS_Face]:
    return [TopoDS.Face(face) for face in beside.FindFromKey(edge)] if beside.Contains(edge) else []


class _Border:
    """The edges of a body that could take a bevel or a rounding."""

    def __init__(self, body: Body, beside: FacesOfEdges) -> None:
        self.body = body
        self.beside = beside
        self._counts = body.names.counts()
        self._edges = ShapeSet()
        self._sides: list[tuple[TopoDS_Face, TopoDS_Face]] = []

    def add(self, edge: TopoDS_Edge, one: TopoDS_Face, other: TopoDS_Face) -> None:
        if self._edges.add(edge):
            self._sides.append((one, other))

    def at(self, edge: TopoDS_Shape) -> tuple[TopoDS_Face, TopoDS_Face] | None:
        """The two faces beside `edge`, if it is one of these."""
        place = self._edges.index(edge)
        return None if place is None else self._sides[place]

    def lines(self, builder: Any, add: Callable[[TopoDS_Edge], None],
              kept: set[str]) -> tuple[list[Line], set[str]]:
        """Each line of edges that `builder` takes as one, named once, and
        the features of `kept` that hold a line back."""
        def makers(edge: TopoDS_Shape) -> set[str]:
            return {made_by(name) for face in _faces(self.beside, edge)
                    for name in self.body.names.names_of(face)} & kept

        named: dict[tuple[str, str], None] = {}
        held: set[str] = set()
        for edge, sides in zip(self._edges.items, self._sides, strict=True):
            if stay := makers(edge):
                held |= stay
                continue
            names = [name_of(self.body.names, face, self._counts) for face in sides]
            if names[0] is not None and names[1] is not None:
                named[names[0], names[1]] = None
            if not builder.Contour(TopoDS.Edge(edge)):
                add(TopoDS.Edge(edge))
        # Which lines run on along an edge that is none of these, or beside a
        # face that stays.
        stays: set[int] = set()
        long: dict[int, float] = {}
        for line in range(1, builder.NbContours() + 1):
            along = [builder.Edge(line, i) for i in range(1, builder.NbEdges(line) + 1)]
            long[line] = sum(_length(TopoDS.Edge(edge)) for edge in along)
            stay = set().union(*map(makers, along))
            held |= stay
            if stay or any(self._edges.find(edge) is None for edge in along):
                stays.add(line)
        lines: list[Line] = []
        taken: set[int] = set()
        for names in sorted(named):
            edges = self._shared(names)
            on = {builder.Contour(edge) for edge in edges}
            if 0 in on or on & stays or on & taken:
                continue
            taken |= on
            lines.append(Line(names, edges, sum(long[line] for line in on)))
        return lines, held

    def _shared(self, names: tuple[str, str]) -> list[TopoDS_Edge]:
        """Every edge that lies between faces of the two names, as a
        reference finds them."""
        one, other = (self.body.names.faces[name] for name in names)
        on = ShapeSet(edge for face in one for edge in edges_of(face))
        return [TopoDS.Edge(edge) for edge in
                ShapeSet(edge for face in other for edge in edges_of(face)
                         if on.find(edge) is not None).items]


def _that_work(shape: TopoDS_Shape, lines: list[Line], distance: float) -> list[Line]:
    """The lines at which the kernel makes a chamfer, all at once: one that
    fails at a tight corner is no reason to leave the others out."""
    if not lines or _bevels(shape, lines, distance):
        return lines
    good: list[Line] = []
    for line in lines:
        if _bevels(shape, [*good, line], distance):
            good.append(line)
    return good


def _bevels(shape: TopoDS_Shape, lines: list[Line], distance: float) -> bool:
    builder = BRepFilletAPI_MakeChamfer(shape)
    for line in lines:
        for edge in line.edges:
            if not builder.Contour(edge):
                builder.Add(distance, edge)
    try:
        builder.Build()
        return bool(builder.IsDone()) and bool(BRepCheck_Analyzer(builder.Shape()).IsValid())
    except Exception:  # noqa: BLE001 - the kernel's exceptions share no class
        return False


def _on_plate(face: TopoDS_Face, lowest: float) -> bool:
    plane = plane_of(face)
    return (plane is not None and outward_normal(face, plane)[2] <= -1.0 + STRAIGHT
            and plane.Location().Z() - lowest <= ON_PLATE_MM)


def _area(face: TopoDS_Shape) -> float:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    return float(props.Mass())


def _length(edge: TopoDS_Edge) -> float:
    return float(GCPnts_AbscissaPoint.Length_s(BRepAdaptor_Curve(edge)))


def _middle(edge: TopoDS_Edge) -> float:
    curve = BRepAdaptor_Curve(edge)
    return float((curve.FirstParameter() + curve.LastParameter()) / 2)


def _height(edge: TopoDS_Edge, face: TopoDS_Face, up: tuple[float, float, float]) -> float:
    """How much the face's normal at the middle of the edge points `up`: 1
    for a floor, 0 for a wall, -1 for a ceiling."""
    normal = normal_at(edge, face, _middle(edge))
    size = normal.Magnitude()
    return 0.0 if size <= 0.0 else float(normal.Dot(gp_Vec(*up)) / size)


def _lean(edge: TopoDS_Edge, wall: TopoDS_Face) -> float:
    return abs(_height(edge, wall, AS_MODELED))


def _walls(rays: IntCurvesFace_ShapeIntersector, edge: TopoDS_Edge,
           faces: tuple[TopoDS_Face, TopoDS_Face]) -> list[float]:
    """How thick the material is behind either face, near `edge`."""
    curve = BRepAdaptor_Curve(edge)
    first, last = curve.FirstParameter(), curve.LastParameter()
    found = []
    for share in ALONG:
        t = first + share * (last - first)
        at = curve.Value(t)
        normals = [normal_at(edge, face, t) for face in faces]
        if any(normal.Magnitude() <= 0.0 for normal in normals):
            continue
        one, other = (gp_Vec(gp_Dir(normal)) for normal in normals)
        for out, over in ((one, other), (other, one)):
            # In an inside corner each face runs on in front of the other.
            along = over - out * over.Dot(out)
            if along.Magnitude() <= 0.0:
                continue
            for away in AWAY_MM:
                start = at.Translated(gp_Vec(gp_Dir(along)) * away + out * OUTSIDE_MM)
                found += _through(rays, start, out)
    return found


def _through(rays: IntCurvesFace_ShapeIntersector, start: gp_Pnt, out: gp_Vec) -> list[float]:
    """The way through the material from `start`, just outside a face that
    looks `out`: none where that is no longer the face."""
    rays.Perform(gp_Lin(start, gp_Dir(out * -1.0)), 0.0, math.inf)
    hits = sorted(rays.WParameter(i) for i in range(1, rays.NbPnt() + 1))
    if len(hits) < 2 or hits[0] > 2 * OUTSIDE_MM:
        return []
    beyond = next((hit for hit in hits if hit > hits[0] + OUTSIDE_MM), None)
    return [] if beyond is None else [float(beyond - hits[0])]


def _holes(body: Body, beside: FacesOfEdges, edge: TopoDS_Edge,
           face: TopoDS_Face) -> list[dict[str, Any]]:
    """The round openings in the flat `face`, by the name of the wall behind
    each. One with a roof is round but for its top, which may come nearer."""
    if plane_of(face) is None:
        return []
    counts = body.names.counts()
    outer = BRepTools.OuterWire_s(face)
    found = []
    for wire in subshapes(face, TopAbs_WIRE):
        rims = [TopoDS.Edge(rim) for rim in edges_of(wire)]
        arcs = _round(rims)
        if wire.IsSame(outer) or not arcs:
            continue
        radius, wall = max(arcs, key=lambda arc: arc[0])
        behind = next((f for f in _faces(beside, wall) if not f.IsSame(face)), None)
        name = None if behind is None else name_of(body.names, behind, counts)
        gaps = [BRepExtrema_DistShapeShape(edge, rim) for rim in rims]
        found.append({"face": name, "d_mm": 2 * radius,
                      "gap_mm": min((float(gap.Value()) for gap in gaps if gap.IsDone()), default=0.0)})
    return found


def _round(rims: list[TopoDS_Edge]) -> list[tuple[float, TopoDS_Edge]]:
    """The arcs of an opening that is round, each with its radius: circles
    alone, or one that goes more than half the way round, as under a roof. A
    pocket's rounded corners and a slot's ends are none."""
    curves = [(BRepAdaptor_Curve(rim), rim) for rim in rims]
    arcs = [(curve, rim) for curve, rim in curves if curve.GetType() == GeomAbs_Circle]
    if len(arcs) < len(curves):
        arcs = [(curve, rim) for curve, rim in arcs
                if curve.LastParameter() - curve.FirstParameter() > math.pi + 1e-6]
    return [(float(curve.Circle().Radius()), rim) for curve, rim in arcs]
