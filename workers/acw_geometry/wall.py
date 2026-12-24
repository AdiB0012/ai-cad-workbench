"""Whether a hollowed body has the wall that was asked for (F-101).

The kernel can call a shell valid whose wall is missing in places, or whose
edges lie millimetres from the faces they belong to (ACW-200). So the wall of
every shell is measured from both sides. A line runs through it at right angles
from places on each face that stays, and has to come out after the wall that was
asked for. And no place on the wall's far side may lie nearer to those faces:
the far side of a boss no thicker than the wall turns inside out, and a line
then finds it where it should be.
"""

from __future__ import annotations

from collections.abc import Iterator, Sequence

from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Check
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape, BRepExtrema_IsOnEdge
from OCP.BRepGProp import BRepGProp_Face
from OCP.BRepTools import BRepTools
from OCP.collections import (
    IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as FacesOfEdges,
)
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt, gp_Pnt2d, gp_Vec
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import (
    TopAbs_EDGE,
    TopAbs_FACE,
    TopAbs_IN,
    TopAbs_OUT,
    TopAbs_REVERSED,
    TopAbs_State,
    TopAbs_VERTEX,
)
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import ShapeSet, edges_of, faces_of, subshapes

# How far a wall may be off: this much (mm), or this share of the wall.
OFF_MM, OFF_SHARE = 0.02, 0.02
# How far edges and corners may lie from the faces that meet there (mm), unless
# the body had some as loose before. The kernel hides a gap this way.
LOOSE_MM = 0.02
# Places looked at along and across each face, for a body of up to so many
# faces.
GRIDS = ((60, 3), (240, 2))


def slack(wall: float) -> float:
    """How far a wall of `wall` may be off (mm)."""
    return max(OFF_MM, OFF_SHARE * abs(wall))


def fault(body: TopoDS_Shape, kept: Sequence[TopoDS_Face], result: TopoDS_Shape,
          rims: Sequence[TopoDS_Face], wall: float, outward: bool) -> str | None:
    """What is wrong with the wall of `result`, or None when it is right.

    `kept` are the faces of `body` that were not opened, and `rims` what the
    result has in place of the opened ones.
    """
    loose = max(LOOSE_MM, 1.01 * _loosest(body))
    if _loosest(result) > loose:
        return "its faces do not meet"
    off = slack(wall)
    near = _Near(kept)
    steps = next((n for most, n in GRIDS if len(kept) <= most), 1)
    stays = ShapeSet([*kept, *rims])
    for face in faces_of(result):
        if stays.find(face) is None:
            thinnest = min((near.apart(p) for p, _ in _places(face, steps)), default=wall)
            if thinnest < wall - off:
                return f"it is {thinnest:.2f} mm thick in one place"
    line = IntCurvesFace_ShapeIntersector()
    line.Load(result, 1e-4)
    solid = _Solid(result)
    corners: _Corners | None = None
    measured = False
    for face in kept:
        for p, normal in _places(face, steps):
            way = normal if outward else normal.Reversed()
            line.Perform(gp_Lin(p, gp_Dir(way)), -off, wall + off)
            hits = sorted((line.WParameter(i), i) for i in range(1, line.NbPnt() + 1))
            if any(line.Face(i).IsSame(rim) for _, i in hits for rim in rims):
                # The line leaves through the opening.
                continue
            measured = True
            if not hits or hits[0][0] > off:
                if solid.at(p.Translated(way * off)) != TopAbs_IN:
                    return "a face of the body is gone"
            early = next((at for at, _ in hits if off < at < wall - off), None)
            if early is not None:
                # Where the body itself is thinner than the wall, the line
                # leaves it on its other side.
                if near.apart(p.Translated(way * early)) < 1e-3:
                    continue
                if solid.at(p.Translated(way * ((early + wall) / 2))) != TopAbs_IN:
                    return f"it is {early:.2f} mm thick in one place"
            beyond = p.Translated(way * (wall + off))
            # Beside an edge the walls of two faces overlap, and only there may
            # a line run on inside them.
            if (not hits or hits[-1][0] < wall - off) and near.apart(beyond) > wall + off - 1e-3 \
                    and solid.at(beyond) != TopAbs_OUT:
                corners = corners or _Corners(body, kept, wall, outward)
                if not corners.hold(beyond):
                    return "it is too thick in one place"
    return None if measured else "it could not be measured"


def crosses(shape: TopoDS_Shape) -> bool:
    """Whether faces of a solid run through each other. The kernel lays a
    hollow across itself where the walls of two faces meet that do not touch,
    as those of a step and of a blind hole below it, and calls it valid. Then
    the wall is missing though every face is in its place."""
    return not BRepAlgoAPI_Check(shape, False, True).IsValid()


class _Near:
    """How far a point lies from the nearest of some faces. The kernel gets the
    faces ready once, and not again for each point."""

    def __init__(self, faces: Sequence[TopoDS_Face]) -> None:
        build, together = BRep_Builder(), TopoDS_Compound()
        build.MakeCompound(together)
        for face in faces:
            build.Add(together, face)
        self._asked = BRepExtrema_DistShapeShape()
        self._asked.LoadS2(together)

    def apart(self, point: gp_Pnt) -> float:
        self._asked.LoadS1(BRepBuilderAPI_MakeVertex(point).Vertex())
        self._asked.Perform()
        return float(self._asked.Value())


class _Solid:
    """Where a point lies to a solid. A line now and then misses a face, so
    what it finds wrong is asked again this slower way."""

    def __init__(self, shape: TopoDS_Shape) -> None:
        self._shape = shape
        self._asked: BRepClass3d_SolidClassifier | None = None

    def at(self, point: gp_Pnt) -> TopAbs_State:
        if self._asked is None:
            self._asked = BRepClass3d_SolidClassifier(self._shape)
        self._asked.Perform(point, 1e-6)
        return self._asked.State()


class _Corners:
    """Where the walls of two faces part at the edge between them, and are run on
    until they meet. The wall is thicker there than it is over a face: up to
    1.4 times beside an edge of 90 degrees. A step lower than the wall lets a
    line from another face end in such a corner."""

    # The two faces may be curved, and the corner is taken from the planes that
    # touch them at the edge: it may reach this much further than the wall.
    LEEWAY = 1.05

    def __init__(self, body: TopoDS_Shape, kept: Sequence[TopoDS_Face], wall: float,
                 outward: bool) -> None:
        self._reach = self.LEEWAY * wall
        self._sign = 1.0 if outward else -1.0
        self._edges: list[tuple[TopoDS_Edge, list[TopoDS_Face]]] = []
        stays = ShapeSet(kept)
        around = FacesOfEdges()
        TopExp.MapShapesAndAncestors_s(body, TopAbs_EDGE, TopAbs_FACE, around)
        solid = _Solid(body)
        for i in range(1, around.Extent() + 1):
            edge = TopoDS.Edge(around.FindKey(i))
            faces = [TopoDS.Face(face) for face in around.FindFromIndex(i)]
            if len(faces) != 2 or any(stays.find(face) is None for face in faces):
                continue
            curve = BRepAdaptor_Curve(edge)
            t = (curve.FirstParameter() + curve.LastParameter()) / 2
            one, other = (_unit(normal_at(edge, face, t)) for face in faces)
            # Inward the walls part where the body is hollow beside its edge,
            # and outward where it is not.
            beside = curve.Value(t).Translated((one - other) * 0.01)
            if solid.at(beside) == (TopAbs_OUT if outward else TopAbs_IN):
                self._edges.append((edge, faces))

    def hold(self, point: gp_Pnt) -> bool:
        """Whether `point` lies in such a corner."""
        at = BRepBuilderAPI_MakeVertex(point).Vertex()
        for edge, faces in self._edges:
            near = BRepExtrema_DistShapeShape(at, edge)
            foot, curve = near.PointOnShape2(1), BRepAdaptor_Curve(edge)
            first, last = curve.FirstParameter(), curve.LastParameter()
            if near.SupportTypeShape2(1) == BRepExtrema_IsOnEdge:
                t = near.ParOnEdgeS2(1)[0]
            else:
                t = min((first, last), key=lambda end: curve.Value(end).Distance(foot))
            way, p, along = gp_Vec(foot, point), gp_Pnt(), gp_Vec()
            curve.D1(t, p, along)
            depths = [self._sign * way.Dot(_unit(normal_at(edge, face, t))) for face in faces]
            if min(depths) > -OFF_MM and max(*depths, abs(way.Dot(_unit(along)))) <= self._reach:
                return True
        return False


def _unit(way: gp_Vec) -> gp_Vec:
    """`way` with a length of 1, or of 0 where it has no direction."""
    return way.Normalized() if way.Magnitude() > 1e-12 else gp_Vec()


def normal_at(edge: TopoDS_Edge, face: TopoDS_Face, t: float) -> gp_Vec:
    """The outward normal of `face` at parameter `t` of one of its edges."""
    uv = BRepAdaptor_Curve2d(edge, face).Value(t)
    point, vec = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal(uv.X(), uv.Y(), point, vec)
    return vec


def _loosest(shape: TopoDS_Shape) -> float:
    """How far an edge may lie from its faces, or a corner from its edges, for
    the kernel to take them as one."""
    edges = (BRep_Tool.Tolerance_s(edge) for edge in edges_of(shape))
    corners = (BRep_Tool.Tolerance_s(TopoDS.Vertex(corner))
               for corner in subshapes(shape, TopAbs_VERTEX))
    return max((*edges, *corners), default=0.0)


def _places(face: TopoDS_Face, steps: int) -> Iterator[tuple[gp_Pnt, gp_Vec]]:
    """Places spread over a face, each with the normal that points out of the
    body."""
    surface = BRepAdaptor_Surface(face)
    u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
    turn = -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0
    for i in range(steps):
        for j in range(steps):
            u, v = (a + (b - a) * (k + 0.5) / steps for a, b, k in ((u0, u1, i), (v0, v1, j)))
            if BRepClass_FaceClassifier(face, gp_Pnt2d(u, v), 1e-6).State() != TopAbs_IN:
                continue
            p, along, across = gp_Pnt(), gp_Vec(), gp_Vec()
            surface.D1(u, v, p, along, across)
            normal = along.Crossed(across)
            if normal.Magnitude() > 1e-9:
                yield p, normal.Normalized() * turn
