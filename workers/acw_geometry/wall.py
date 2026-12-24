"""Whether a hollowed body has the wall that was asked for (F-101).

The kernel can call a shell valid whose wall is missing in places, or whose
edges lie millimetres from the faces they belong to (ACW-200). So the wall of
every shell is measured: a line runs through it at right angles from places on
each face that stays, and has to come out at its far side after the wall that
was asked for.
"""

from __future__ import annotations

from collections.abc import Iterator, Sequence

from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepTools import BRepTools
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt, gp_Pnt2d, gp_Vec
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_IN, TopAbs_OUT, TopAbs_REVERSED, TopAbs_State, TopAbs_VERTEX
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Face, TopoDS_Shape

from acw_geometry.naming import edges_of, subshapes

# How far a wall may be off: this much (mm), or this share of the wall.
OFF_MM, OFF_SHARE = 0.02, 0.02
# How far edges and corners may lie from the faces that meet there (mm), unless
# the body had some as loose before. The kernel hides a gap this way.
LOOSE_MM = 0.02
# Places looked at along and across each face, for a body of up to so many
# faces.
GRIDS = ((60, 3), (240, 2))


def fault(body: TopoDS_Shape, kept: Sequence[TopoDS_Face], result: TopoDS_Shape,
          rims: Sequence[TopoDS_Face], wall: float, outward: bool) -> str | None:
    """What is wrong with the wall of `result`, or None when it is right.

    `kept` are the faces of `body` that were not opened, and `rims` what the
    result has in place of the opened ones.
    """
    loose = max(LOOSE_MM, 1.01 * _loosest(body))
    if _loosest(result) > loose:
        return "its faces do not meet"
    off = max(OFF_MM, OFF_SHARE * wall)
    own = BRep_Builder()
    old = TopoDS_Compound()
    own.MakeCompound(old)
    for face in kept:
        own.Add(old, face)
    line = IntCurvesFace_ShapeIntersector()
    line.Load(result, 1e-4)
    solid = _Solid(result)
    steps = next((n for most, n in GRIDS if len(kept) <= most), 1)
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
                if _apart(p.Translated(way * early), old) < 1e-3:
                    continue
                if solid.at(p.Translated(way * ((early + wall) / 2))) != TopAbs_IN:
                    return f"it is {early:.2f} mm thick in one place"
            beyond = p.Translated(way * (wall + off))
            # Beside an edge the walls of two faces overlap, and only there may
            # a line run on inside them.
            if (not hits or hits[-1][0] < wall - off) and _apart(beyond, old) > wall + off - 1e-3 \
                    and solid.at(beyond) != TopAbs_OUT:
                return "it is too thick in one place"
    return None if measured else "it could not be measured"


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


def _loosest(shape: TopoDS_Shape) -> float:
    """How far an edge may lie from its faces, or a corner from its edges, for
    the kernel to take them as one."""
    edges = (BRep_Tool.Tolerance_s(edge) for edge in edges_of(shape))
    corners = (BRep_Tool.Tolerance_s(TopoDS.Vertex(corner))
               for corner in subshapes(shape, TopAbs_VERTEX))
    return max((*edges, *corners), default=0.0)


def _apart(point: gp_Pnt, faces: TopoDS_Shape) -> float:
    return float(BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(point).Vertex(),
                                            faces).Value())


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
