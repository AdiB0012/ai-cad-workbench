"""How far triangles lie from each other and from exact shapes (F-109, F-704).

The kernel measures between surfaces, and a face of an STL file that is
neither flat nor round has none. So a distance to an imported mesh is found
on its triangles: pairs that cannot be the nearest are left out by the balls
round them, and the others are measured exactly. Against an exact shape the
kernel has the last word, on the few triangles that lie nearest to it.

A mesh is an outside with nothing known about its inside, so the distance is
between the surfaces. It is 0 where they cross.
"""

from __future__ import annotations

import math

import numpy as np
from numpy.typing import NDArray
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_Copy,
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakePolygon,
    BRepBuilderAPI_MakeVertex,
)
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GCPnts import GCPnts_TangentialDeflection
from OCP.gp import gp_Pnt
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Shape
from scipy.spatial import cKDTree

from acw_geometry.closer import mesh_closely, rough_mm
from acw_geometry.naming import subshapes

Floats = NDArray[np.float64]

# How far the triangles that stand for an exact shape may stray from it, in
# mm and in radians, while the nearest ones are looked for.
STRAY_MM = 0.02
STRAY_RAD = 0.2
# How many of the nearest triangles the kernel measures against an exact shape.
LAST = 64
# A triangle narrower than this, in mm, is a segment to the kernel, and one
# shorter than this a point.
POINT_MM = 1e-6
# How many pairs are measured at once.
CHUNK = 50_000


def _dot(a: Floats, b: Floats) -> Floats:
    return np.einsum("ij,ij->i", a, b)


def _segments(p: Floats, a: Floats, q: Floats, b: Floats) -> Floats:
    """The square of the distance between the segments p to p + a and q to
    q + b, pair by pair. A segment may be a point."""
    r = p - q
    aa, bb, ab = _dot(a, a), _dot(b, b), _dot(a, b)
    ar, br = _dot(a, r), _dot(b, r)
    with np.errstate(divide="ignore", invalid="ignore"):
        below = aa * bb - ab * ab
        s = np.where(below > 1e-14 * aa * bb, (ab * br - ar * bb) / below, 0.0)
        s = np.clip(s, 0.0, 1.0)
        t = np.where(bb > 0.0, (ab * s + br) / bb, 0.0)
        cut = np.clip(t, 0.0, 1.0)
        s = np.where((t != cut) | (bb <= 0.0),
                     np.where(aa > 0.0, (ab * cut - ar) / aa, 0.0), s)
    apart = r + a * np.clip(s, 0.0, 1.0)[:, None] - b * cut[:, None]
    return _dot(apart, apart)


def _above(points: Floats, triangles: Floats) -> Floats:
    """The square of the distance from each point to its triangle's plane,
    where the point lies above the triangle, and infinity elsewhere."""
    a, b, c = triangles[:, 0], triangles[:, 1], triangles[:, 2]
    normal = np.cross(b - a, c - a)
    square = _dot(normal, normal)
    inside = square > 0.0
    for one, other in ((a, b), (b, c), (c, a)):
        inside &= _dot(np.cross(other - one, points - one), normal) >= 0.0
    off = _dot(points - a, normal)
    with np.errstate(divide="ignore", invalid="ignore"):
        return np.where(inside, off * off / square, math.inf)


def _pierced(p: Floats, q: Floats, triangles: Floats) -> NDArray[np.bool_]:
    """Whether the segment from p to q goes through its triangle."""
    a, b, c = triangles[:, 0], triangles[:, 1], triangles[:, 2]
    normal = np.cross(b - a, c - a)
    one, other = _dot(p - a, normal), _dot(q - a, normal)
    through = one * other < 0.0
    with np.errstate(divide="ignore", invalid="ignore"):
        at = p + (q - p) * np.where(through, one / (one - other), 0.0)[:, None]
    for first, second in ((a, b), (b, c), (c, a)):
        through &= _dot(np.cross(second - first, at - first), normal) >= 0.0
    return through


def _apart(a: Floats, b: Floats) -> Floats:
    """The distance between two triangles, pair by pair. A triangle may be a
    segment or a point."""
    square = np.full(len(a), math.inf)
    crossed = np.zeros(len(a), dtype=bool)
    turn = ((0, 1), (1, 2), (2, 0))
    for i, j in turn:
        for k, m in turn:
            square = np.minimum(square, _segments(a[:, i], a[:, j] - a[:, i],
                                                  b[:, k], b[:, m] - b[:, k]))
        square = np.minimum(square, np.minimum(_above(a[:, i], b), _above(b[:, i], a)))
        crossed |= _pierced(a[:, i], a[:, j], b) | _pierced(b[:, i], b[:, j], a)
    return np.where(crossed, 0.0, np.sqrt(square))


def _balls(triangles: Floats) -> tuple[Floats, Floats]:
    """A ball round each triangle: its middle and its radius."""
    middle = (triangles.min(axis=1) + triangles.max(axis=1)) / 2
    return middle, np.linalg.norm(triangles - middle[:, None], axis=2).max(axis=1)


def nearest(a: Floats, b: Floats, room: float = 0.0) -> tuple[float, NDArray[np.int64]]:
    """The shortest distance between two lists of triangles, and which of `a`
    lie at most `room` farther than that, the nearest first."""
    at_a, around_a = _balls(a)
    at_b, around_b = _balls(b)
    tree = cKDTree(at_b)
    near, place = tree.query(at_a)
    # A first guess from the pairs whose middles are nearest.
    guess = np.argsort(near - around_a - around_b[place], kind="stable")[:LAST]
    best = float(_apart(a[guess], b[place[guess]]).min())
    each = np.full(len(a), math.inf)
    widest = float(around_b.max())
    # The triangles of `a` that may be the nearest, the likeliest first, so
    # that the guess gets better early.
    order = np.argsort(near - around_a, kind="stable")
    for start in range(0, len(order), 256):
        some = order[start:start + 256]
        some = some[near[some] - around_a[some] - widest <= best + room]
        if not len(some):
            continue
        reach = best + room + around_a[some] + widest
        found = tree.query_ball_point(at_a[some], reach, return_sorted=True)
        counts = np.array([len(js) for js in found])
        i = np.repeat(some, counts)
        j = np.fromiter((j for js in found for j in js), dtype=np.int64, count=counts.sum())
        close = (np.linalg.norm(at_a[i] - at_b[j], axis=1)
                 <= best + room + around_a[i] + around_b[j])
        i, j = i[close], j[close]
        for k in range(0, len(i), CHUNK):
            apart = _apart(a[i[k:k + CHUNK]], b[j[k:k + CHUNK]])
            np.minimum.at(each, i[k:k + CHUNK], apart)
        best = min(best, float(each[some].min()))
    within = np.flatnonzero(each <= best + room)
    return best, within[np.argsort(each[within], kind="stable")]


def _standing_for(shape: TopoDS_Shape) -> Floats:
    """Triangles that stand for the faces, edges or vertices of `shape`."""
    found: list[Floats] = []
    copy = BRepBuilderAPI_Copy(shape).Shape()
    faces = subshapes(copy, TopAbs_FACE)
    if faces:
        # On a copy: a mesh left on a body would change what is meshed next.
        mesh_closely(copy, STRAY_MM, STRAY_RAD)
    for face in faces:
        location = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(TopoDS.Face(face), location)
        if mesh is None:
            continue
        move = location.Transformation()
        nodes = np.array([(p.X(), p.Y(), p.Z()) for p in
                          (mesh.Node(i).Transformed(move) for i in range(1, mesh.NbNodes() + 1))])
        corners = np.array([mesh.Triangle(i).Get() for i in range(1, mesh.NbTriangles() + 1)])
        found.append(nodes[corners - 1])
    if not faces:
        for edge in subshapes(copy, TopAbs_EDGE):
            line = GCPnts_TangentialDeflection(BRepAdaptor_Curve(TopoDS.Edge(edge)),
                                               STRAY_RAD, STRAY_MM)
            at = np.array([(p.X(), p.Y(), p.Z()) for p in
                           (line.Value(i) for i in range(1, line.NbPoints() + 1))])
            found.append(np.stack([at[:-1], at[1:], at[1:]], axis=1))
        if not found:
            at = np.array([(p.X(), p.Y(), p.Z()) for p in
                           (BRep_Tool.Pnt_s(TopoDS.Vertex(v))
                            for v in subshapes(copy, TopAbs_VERTEX))])
            found.append(np.repeat(at[:, None], 3, axis=1))
    return np.concatenate(found)


def _shape_of(triangle: Floats) -> TopoDS_Shape:
    """`triangle` as a face of the kernel, or as the segment or the point it
    is when it has no width."""
    points = [gp_Pnt(*map(float, p)) for p in triangle]
    a, b = max(((p, q) for p in points for q in points), key=lambda pair: pair[0].Distance(pair[1]))
    long = a.Distance(b)
    if long <= POINT_MM:
        return BRepBuilderAPI_MakeVertex(a).Vertex()
    if float(np.linalg.norm(np.cross(triangle[1] - triangle[0], triangle[2] - triangle[0]))) \
            > POINT_MM * long:
        border = BRepBuilderAPI_MakePolygon(*points, True)
        face = BRepBuilderAPI_MakeFace(border.Wire(), True)
        if face.IsDone():
            return face.Face()
    return BRepBuilderAPI_MakeEdge(a, b).Edge()


def to_shape(triangles: Floats, shape: TopoDS_Shape) -> float:
    """The shortest distance between `triangles` and an exact shape."""
    # A triangle that stands for the shape strays from it by at most this, so
    # the nearest one is among those twice as much farther.
    strays = STRAY_MM + rough_mm(shape)
    best, close = nearest(triangles, _standing_for(shape), 2 * strays)
    if best <= 0.0 and len(close) == 0:
        return 0.0
    found = math.inf
    for i in close[:LAST]:
        dist = BRepExtrema_DistShapeShape(_shape_of(triangles[i]), shape)
        if dist.IsDone():
            found = min(found, dist.Value())
        if found <= 0.0:
            break
    return best if math.isinf(found) else found


def between(a: Floats, b: Floats) -> float:
    """The shortest distance between two lists of triangles."""
    return nearest(a, b)[0]


def from_point(at: list[float], triangles: Floats) -> Floats:
    """How far each of the triangles lies from the point `at`."""
    point = np.broadcast_to(np.array(at, dtype=np.float64), triangles[:, 0].shape)
    square = _above(point, triangles)
    for i, j in ((0, 1), (1, 2), (2, 0)):
        square = np.minimum(square, _segments(point, np.zeros_like(point), triangles[:, i],
                                              triangles[:, j] - triangles[:, i]))
    return np.sqrt(square)


def areas(triangles: Floats) -> Floats:
    """The area of each of the triangles."""
    across = np.cross(triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0])
    return np.linalg.norm(across, axis=1) / 2


def area(triangles: Floats) -> float:
    """The area of the triangles together."""
    return float(areas(triangles).sum())
