"""The `motion` method: where two parts first run into each other while a joint
moves, and how near they come on the way (F-113).

The core sends pairs of parts, each with where the second one stands as seen
from the first at every step of a way (`at`), and the step the way begins at
(`from`), from which it goes both up and down the steps. As for `collide`, a
part is taken item by item: its bodies, and each bought part in it. A way
comes to:

- `met`: for each side of it, up the steps and down, the first `step` at which
  two items run into each other. It lies between two steps as a rule. `at_mm`
  is a point where they do, and `a_faces` and `b_faces` name the faces.
- `standing`: items that share space where the way begins, more than their fit
  explains. What becomes of these on the way says nothing.
- `gap`: when nothing meets, the two items that the way brings nearest to each
  other, if that is nearer than `within_mm`: how near, at which step, the two
  points and the faces these lie on. A gap that is there where the way begins
  and gets no smaller is none of it, and hides no other.

Every place is in the first part's own space.

**Nothing slips through between two steps.** Between them the second part goes
along a screw, on which each of its points has one speed. So for every two
patches of triangles it is known how far the one goes past the other on a
stretch of the way at the most. A stretch is free when no two of them go as far
on it as they are apart in the middle of it. Any other is halved, until what
could meet moves by no more than `FINE_MM` (conservative advancement: B.
Mirtich, "Impulse-based Dynamic Simulation of Rigid Body Systems", 1996,
chapter 2.3).

**A face that only slides along itself**, as the round of a wheel's hub and its
flat sides do, meets no other such face: the first of two items to touch the
other has a face there that goes somewhere. So two of them are not compared,
which is most of what lies close together in a joint.

**The play of a joint** is a gap that stays: between two faces that lie near
each other where the way begins and only slide along themselves. Where the two
parts go past each other there, the edges of these faces are as near, and what
lies behind the edges hardly farther. So for the smallest gap both items lose
all that is within half of `within_mm` of such a face. What is left of the one
is then at least `within_mm` from what is left of the other across that gap, and
what comes nearer does so elsewhere.

**What only touches is no collision:** a wheel on its axle, a slide in its
guide, or a stop that is reached at the end of a joint's range. So the search
is done on items that are drawn in a little, by `DRAWN_IN_MM` and what their
triangles stray from the surfaces. Once two of these run into each other, the
place where the items themselves first touched is looked for from there
backwards. A bought part in a printed one is drawn in by what its fit
explains, as in `collide` (`fits_mm`, AD-04). The teeth of two gears may meet,
since nothing here turns the one with the other.

**In a ball joint** (`balls`) a pin tilts in a hole and would cut into it, as
both are drawn round and straight. Nothing counts inside a ball that takes in
the hole and the room the pin needs there for the tilt the core names. `a_mm`
and `b_mm` are its middle in each of the two parts.

**A shock** gets longer and shorter: `a_slide_mm` and `b_slide_mm` say for each
step how far its rod has come out. The spring reaches from the one end to the
other.

It is all measured on triangles, which stray from the surfaces by at most
`STRAY_MM`.
"""

from __future__ import annotations

import math
from collections import OrderedDict
from dataclasses import dataclass, field
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_Copy
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.GeomAbs import (
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_Torus,
)
from OCP.Standard import Standard_Failure
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopLoc import TopLoc_Location
from scipy.spatial.transform import Rotation

from acw_geometry.collide import NAMED, Item, _items, _length
from acw_geometry.collide import request as parts_request
from acw_geometry.mounting import SLACK_MM
from acw_geometry.naming import ShapeSet, faces_of
from acw_geometry.near import _apart, _shape_of, from_point
from acw_geometry.query import QueryError, _is_pose

Floats = NDArray[np.float64]
Ints = NDArray[np.int64]
Mask = NDArray[np.bool_]
# Patches of the one mesh and of the other, pair by pair.
Pairs = tuple[Ints, Ints]

# How far the triangles stray from the surfaces: this share of the item's
# size, within these limits (mm), and by this angle (rad).
STRAY_SHARE = 0.0005
STRAY_MM = (0.01, 0.05)
STRAY_RAD = 0.35

# How much an item is drawn in, beside what its triangles stray (mm). Joints
# that close a loop hold their parts to 0.01 mm, and what touches to the
# printer's hundredth is no finding (NF-21).
DRAWN_IN_MM = 0.02
# Two items this near each other where the way begins touch there (mm).
TOUCH_MM = 0.05

# A stretch of the way is halved no further once what could meet moves by no
# more than this from its middle to either end (mm): two that only graze each
# other by less may go unseen.
FINE_MM = 0.05
# What touches where the way begins is near all along: there it is this (mm).
STRIDE_MM = 0.125
# The first touch is found this exactly (mm).
EXACT_MM = 0.002
# The smallest gap may be this much less than what is given (mm), or this
# share of it.
GAP_MM = 0.1
GAP_SHARE = 0.1
# A gap has to get smaller by this much for the way to be the reason (mm).
NEARER_MM = 0.1
# A way on which no point of an item goes this far is none (mm).
STILL_MM = 0.02
# A face slides along itself when no point of it leaves its surface by more
# than this (mm) on the whole way.
ALONG_MM = 0.005

# How many triangles of a face lie in one patch at the most: this many, or
# this share of the item's.
PATCH = 32
PATCH_SHARE = 1 / 400
# How many pairs of triangles are measured one by one at once. A stretch with
# more is halved first.
MEASURED = 4096

# A ball needs this much more room than its hole and its tilt say (mm), and no
# tilt counts for more than this (degrees). Its round face has it on its axis
# within `ON_AXIS_MM`.
BALL_ROOM_MM = 0.2
STEEPEST_DEG = 60.0
ON_AXIS_MM = 0.1

# Where something round is cut out of an item, the triangles at its edge are
# cut to this size (mm). So many versions of an item with less are kept.
CUT_EDGE_MM = 0.4
CLIPPED = 16

# The solids of a shock that go with its rod: the one all the way, and the
# other from nothing at its near end to all of it at the far one.
ROD, SPRING = "rod", "spring"

NONE: Ints = np.empty(0, dtype=np.int64)


# ---- What the core asks ------------------------------------------------------


def request(params: Any) -> str | None:
    """Why `params` is not a `motion` request, or None. Its parts are those of
    `collide`."""
    if not isinstance(params, dict) or not isinstance(params.get("ways"), list):
        return "motion takes parts and ways"
    refused = parts_request({"parts": params.get("parts"), "pairs": []})
    if refused is not None:
        return refused
    for way in params["ways"]:
        if not isinstance(way, dict) or way.get("a") not in params["parts"] \
                or way.get("b") not in params["parts"]:
            return "a way names its two parts"
        at, start = way.get("at"), way.get("from")
        if not isinstance(at, list) or len(at) < 2 or not all(map(_is_pose, at)):
            return "at is where the second part stands at each step, of which there are two or more"
        if type(start) is not int or not 0 <= start < len(at):
            return "from is one of the steps"
        if not _length(way.get("within_mm")):
            return "within_mm is a length"
        for name in ("a_slide_mm", "b_slide_mm"):
            slide = way.get(name)
            if slide is not None and not (isinstance(slide, list) and len(slide) == len(at)
                                          and all(map(_is_number, slide))):
                return f"{name} is a length for each step"
        balls = way.get("balls", [])
        if not isinstance(balls, list) or not all(map(_is_ball, balls)):
            return "each of balls has a_mm, b_mm and tilt_deg"
    return None


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and _length(abs(value))


def _is_ball(ball: Any) -> bool:
    return isinstance(ball, dict) and _length(ball.get("tilt_deg")) and all(
        isinstance(at := ball.get(name), list) and len(at) == 3 and all(map(_is_number, at))
        for name in ("a_mm", "b_mm"))


def motion(params: dict[str, Any]) -> dict[str, Any]:
    """What each of the ways of `params` comes to, in their order."""
    parts = {key: _items(part) for key, part in params["parts"].items()}
    return {"ways": [_way(parts[way["a"]], parts[way["b"]], way) for way in params["ways"]]}


def _way(ones: list[Item], others: list[Item], way: dict[str, Any]) -> dict[str, Any]:
    path = Path.of(way)
    standing: list[dict[str, Any]] = []
    failed: list[dict[str, Any]] = []
    # The first meeting on each side, down the steps and up, and with it the
    # end of what is still to be looked at there.
    met: dict[int, dict[str, Any]] = {}
    ends = {-1: 0.0, 1: float(path.last)}
    apart: list[tuple[dict[str, Any], Couple]] = []
    for one in ones:
        for other in others:
            names = {"a": one.name, "b": other.name, "a_body": one.body, "b_body": other.body}
            try:
                couple = Couple(_skin(one), _skin(other), path, way.get("balls", []))
                if couple.still:
                    continue
                if couple.stands_in:
                    standing.append(names)
                    continue
                for side, end in ends.items():
                    hit = couple.first(end)
                    if hit is not None:
                        ends[side] = hit["step"]
                        met[side] = {**names, **hit}
                apart.append((names, couple))
            except (Standard_Failure, QueryError, ValueError) as err:
                failed.append({**names, "message": str(err) or type(err).__name__})
    gap: dict[str, Any] | None = None
    within = float(way["within_mm"])
    for names, couple in [] if met else apart:
        near = couple.narrowest(within)
        if near is not None:
            within = near["gap_mm"]
            gap = {**names, **near}
    return {"met": [met[side] for side in sorted(met)], "standing": standing,
            **({} if gap is None else {"gap": gap}), **({"failed": failed} if failed else {})}


# ---- The way -----------------------------------------------------------------


class Path:
    """Where the second item stands as seen from the first, all along the way,
    and how far the rod of each is out."""

    def __init__(self, turns: Floats, moves: Floats, slides: tuple[Floats, Floats],
                 start: int) -> None:
        self.turns, self.moves, self.slides, self.start = turns, moves, slides, start
        # The screw from each step to the next, in the second item's space:
        # what it turns about and by, and how its origin goes.
        between = np.einsum("nji,njk->nik", turns[:-1], turns[1:])
        self.about: Floats = Rotation.from_matrix(between).as_rotvec().reshape(-1, 3)
        away = np.einsum("nji,nj->ni", turns[:-1], moves[1:] - moves[:-1])
        self.along: Floats = np.array([np.linalg.solve(_reach(turn), move)
                                       for turn, move in zip(self.about, away, strict=True)])
        # The same screws in the first item's space.
        self.about_there: Floats = np.einsum("nij,nj->ni", turns[:-1], self.about)
        self.along_there: Floats = np.einsum("nij,nj->ni", turns[:-1], self.along) \
            - np.cross(self.about_there, moves[:-1])

    @staticmethod
    def of(way: dict[str, Any]) -> Path:
        count = len(way["at"])
        a, b = (np.array(way.get(name) or [0.0] * count, dtype=np.float64)
                for name in ("a_slide_mm", "b_slide_mm"))
        return Path(np.array([at["rotation"] for at in way["at"]], dtype=np.float64),
                    np.array([at["move_mm"] for at in way["at"]], dtype=np.float64),
                    (a, b), way["from"])

    @property
    def last(self) -> int:
        return len(self.turns) - 1

    def pose(self, step: float) -> tuple[Floats, Floats]:
        """Where the second item stands at `step`."""
        before = min(int(step), self.last - 1)
        share = step - before
        turn, move = self.turns[before], self.moves[before]
        about = self.about[before] * share
        return (turn @ Rotation.from_rotvec(about).as_matrix(),
                move + turn @ _reach(about) @ (self.along[before] * share))

    def out(self, step: float, item: int) -> float:
        """How far the rod of the first (0) or the second (1) item is out."""
        before = min(int(step), self.last - 1)
        near, far = self.slides[item][before:before + 2]
        return float(near + (far - near) * (step - before))


def _reach(about: Floats) -> Floats:
    """What the turn `about` makes of a speed along its screw: how far the
    origin goes (Lynch and Park, "Modern Robotics", 2017, 3.3.3)."""
    x, y, z = about
    over = np.array([[0.0, -z, y], [z, 0.0, -x], [-y, x, 0.0]])
    angle = float(np.linalg.norm(about))
    if angle < 1e-6:
        return np.eye(3) + over / 2
    out: Floats = (np.eye(3) + over * (1 - math.cos(angle)) / angle**2
                   + over @ over * (angle - math.sin(angle)) / angle**3)
    return out


# ---- The triangles of an item ------------------------------------------------


@dataclass
class Mesh:
    """Triangles, sorted into patches that lie close together."""

    corners: Floats
    # The face each triangle is of, and whether that is a gear's teeth.
    face: Ints
    teeth: Mask
    # How far each corner goes with the rod of a shock, from 0 to 1.
    share: Floats
    # Which way that rod goes.
    way: Floats
    # Where the patches begin, and one more for the end.
    begins: Ints = field(init=False)
    # The box of each patch, by its middle and half its size, and the same of
    # its shares.
    middle: Floats = field(init=False)
    half: Floats = field(init=False)
    goes: Floats = field(init=False)
    goes_half: Floats = field(init=False)
    # The face each patch is of.
    of: Ints = field(init=False)

    def __post_init__(self) -> None:
        order, self.begins = _patches(self.corners.mean(axis=1), self.face)
        self.corners, self.face, self.teeth, self.share = (
            self.corners[order], self.face[order], self.teeth[order], self.share[order])
        starts = self.begins[:-1]
        if not len(starts):
            self.middle = self.half = np.empty((0, 3))
            self.goes = self.goes_half = np.empty(0)
            self.of = NONE
            return
        self.of = self.face[starts]
        low = np.minimum.reduceat(self.corners.min(axis=1), starts)
        high = np.maximum.reduceat(self.corners.max(axis=1), starts)
        self.middle, self.half = (low + high) / 2, (high - low) / 2
        least = np.minimum.reduceat(self.share.min(axis=1), starts)
        most = np.maximum.reduceat(self.share.max(axis=1), starts)
        self.goes, self.goes_half = (least + most) / 2, (most - least) / 2

    def boxes(self, out: float) -> tuple[Floats, Floats]:
        """The box of each patch with the rod out by `out`."""
        if out == 0.0:
            return self.middle, self.half
        return (self.middle + out * self.goes[:, None] * self.way,
                self.half + abs(out) * self.goes_half[:, None] * np.abs(self.way))

    def triangles(self, which: Ints, out: float) -> Floats:
        """The corners of the triangles `which`, with the rod out by `out`."""
        corners = self.corners[which]
        return corners if out == 0.0 else corners + out * self.share[which][:, :, None] * self.way


def _patches(middles: Floats, face: Ints) -> tuple[Ints, Ints]:
    """The triangles in order, patch by patch, and where each begins. A patch
    is of one face: that of many triangles is halved across its longest side
    until they are few."""
    few = max(PATCH, math.ceil(len(middles) * PATCH_SHARE))
    order: list[Ints] = []
    by_face = np.argsort(face, kind="stable")
    waiting = np.split(by_face, np.flatnonzero(np.diff(face[by_face])) + 1)[::-1] if len(face) else []
    while waiting:
        some = waiting.pop()
        if len(some) <= few:
            order.append(some)
            continue
        at = middles[some]
        sort = np.argsort(at[:, int(np.argmax(np.ptp(at, axis=0)))], kind="stable")
        half = len(some) // 2
        waiting += [some[sort[half:]], some[sort[:half]]]
    begins = np.cumsum([0, *map(len, order)])
    return (np.concatenate(order) if order else NONE), begins


class Skin:
    """The surface of an item in triangles, as it is and drawn in."""

    def __init__(self, item: Item) -> None:
        self.item = item
        across = 0.0 if item.box.IsVoid() else item.box.CornerMin().Distance(item.box.CornerMax())
        self.strays = min(max(STRAY_SHARE * across, STRAY_MM[0]), STRAY_MM[1])
        # On a copy: a finer mesh left on the item would change its pictures.
        copy = BRepBuilderAPI_Copy(item.shape, True, False).Shape()
        BRepMesh_IncrementalMesh(copy, self.strays, False, STRAY_RAD, False)
        nodes, normals, triangles, of, begins = [], [], [], [], [0]
        for number, face in enumerate(faces_of(copy)):
            points, corners = _triangles(face)
            nodes.append(points)
            normals.append(_normals(points, corners))
            triangles.append(corners + begins[-1])
            of.append(np.full(len(corners), number, dtype=np.int64))
            begins.append(begins[-1] + len(points))
        self.nodes, self.normals = np.concatenate(nodes), np.concatenate(normals)
        self._triangles, self._of = np.concatenate(triangles), np.concatenate(of)
        # Where the nodes of each face begin.
        self.begins = begins
        self.teeth = np.array([name is not None and name.endswith(".teeth") for name in item.called])
        self._share, self._way = self._rod()
        self._outward: list[Floats | None] | None = None
        self._raw: Mesh | None = None
        self._in: dict[bool, Mesh] = {}
        self._clipped: OrderedDict[tuple[Any, ...], Mesh] = OrderedDict()

    def _rod(self) -> tuple[Floats, Floats]:
        """How far each node goes with the rod of a shock, and which way."""
        share, way = np.zeros(len(self.nodes)), np.array([1.0, 0.0, 0.0])
        placed = self.item.placed
        if placed is None or not self.item.pieces:
            return share, way
        way = _xyz(placed.along)
        for piece, solid in zip(placed.solid["pieces"], self.item.pieces, strict=True):
            if piece["name"] not in (ROD, SPRING):
                continue
            own = ShapeSet(faces_of(solid))
            mine = np.concatenate([np.arange(self.begins[n], self.begins[n + 1])
                                   for n, face in enumerate(self.item.faces)
                                   if own.index(face) is not None])
            at = self.nodes[mine] @ way
            share[mine] = 1.0 if piece["name"] == ROD else (at - at.min()) / max(np.ptp(at), 1e-9)
        return share, way

    def _mesh(self, nodes: Floats) -> Mesh:
        return Mesh(nodes[self._triangles], self._of, self.teeth[self._of],
                    self._share[self._triangles], self._way)

    def raw(self) -> Mesh:
        """The item as it is."""
        if self._raw is None:
            self._raw = self._mesh(self.nodes)
        return self._raw

    def drawn_in(self, fitted: bool) -> Mesh:
        """The item a little smaller. `fitted` draws a bought part in by as
        much as a printed one gives way to it."""
        item = self.item
        if fitted not in self._in:
            depths = np.full(len(item.faces), self.strays + DRAWN_IN_MM)
            if fitted and item.placed is not None:
                depths += SLACK_MM
            elif fitted:
                for role, own in item.round:
                    for number, face in enumerate(item.faces):
                        if face.IsSame(own):
                            depths[number] += item.fits.get(role, 0.0)
            self._in[fitted] = self._mesh(_inset(
                self.nodes, self.normals, np.repeat(depths, np.diff(self.begins))))
        return self._in[fitted]

    def without(self, mesh: Mesh, spots: list[Spot]) -> Mesh:
        """`mesh` without what lies in the `spots`."""
        if not spots:
            return mesh
        key = (id(mesh), *(spot.key for spot in spots))
        if key not in self._clipped:
            self._clipped[key] = _cut_out(mesh, spots)
            while len(self._clipped) > CLIPPED:
                self._clipped.popitem(last=False)
        self._clipped.move_to_end(key)
        return self._clipped[key]

    def beside(self, faces: Ints, reach: float) -> list[Beside]:
        """What lies within `reach` of the surfaces of these faces."""
        return [Beside(BRepAdaptor_Surface(self.item.faces[number]), number, reach)
                for number in np.unique(faces).tolist()]

    def along_itself(self, abouts: Floats, alongs: Floats) -> Mask:
        """Which faces stay in their own surface when the item goes along
        these screws, each given in the item's space. A free-form face says
        no."""
        if self._outward is None:
            self._outward = [_outward(face, self.nodes[self.begins[n]:self.begins[n + 1]])
                             for n, face in enumerate(self.item.faces)]
        stays = np.zeros(len(self.item.faces), dtype=bool)
        for number, normals in enumerate(self._outward):
            some = slice(self.begins[number], self.begins[number + 1])
            if normals is None or self._share[some].any():
                continue
            speeds = np.cross(abouts[:, None], self.nodes[some][None]) + alongs[:, None]
            leaves = np.abs(np.einsum("knj,nj->kn", speeds, normals)).sum(axis=0)
            stays[number] = leaves.max() <= ALONG_MM
        return stays

    def hole(self, at: Floats, tilt_deg: float) -> float:
        """How far from the ball `at` one that tilts in a round face of the
        item reaches, or 0 when no such face has it in its middle."""
        reach = 0.0
        tilt = math.radians(min(tilt_deg, STEEPEST_DEG))
        for number, face in enumerate(self.item.faces):
            surface = BRepAdaptor_Surface(face)
            kind = surface.GetType()
            if kind == GeomAbs_Sphere:
                ball = surface.Sphere()
                if np.linalg.norm(at - _xyz(ball.Location())) <= ON_AXIS_MM:
                    reach = max(reach, ball.Radius())
            if kind != GeomAbs_Cylinder:
                continue
            axis = surface.Cylinder().Axis()
            along, on = _xyz(axis.Direction()), at - _xyz(axis.Location())
            if np.linalg.norm(on - (on @ along) * along) > ON_AXIS_MM:
                continue
            some = slice(self.begins[number], self.begins[number + 1])
            points, normals = self.nodes[some] - at, self.normals[some]
            level = points @ along
            if np.einsum("ij,ij->i", points - level[:, None] * along, normals).mean() > 0.0:
                continue  # It bulges out: a pin.
            high, r = float(np.abs(level).max()), surface.Cylinder().Radius()
            reach = max(reach, math.hypot(high, high * math.tan(tilt) + r / math.cos(tilt)))
        return reach


def _skin(item: Item) -> Skin:
    """The triangles of `item`, made once."""
    if item.skin is None:
        item.skin = Skin(item)
    return item.skin


def _triangles(face: Any) -> tuple[Floats, Ints]:
    """The points of a face's mesh and its triangles, seen from outside."""
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is None:
        raise QueryError("KERNEL_FAILED", "a face of it has no mesh")
    stands = location.Transformation()
    points = np.array([(p.X(), p.Y(), p.Z()) for p in
                       (mesh.Node(n).Transformed(stands) for n in range(1, mesh.NbNodes() + 1))])
    corners = np.array([mesh.Triangle(n).Get() for n in range(1, mesh.NbTriangles() + 1)],
                       dtype=np.int64) - 1
    return points, corners[:, ::-1] if face.Orientation() == TopAbs_REVERSED else corners


def _normals(points: Floats, corners: Ints) -> Floats:
    """Which way the face looks out at each of its points."""
    a, b, c = (points[corners[:, n]] for n in range(3))
    across = np.cross(b - a, c - a)
    out = np.zeros_like(points)
    for n in range(3):
        np.add.at(out, corners[:, n], across)
    return out / np.maximum(np.linalg.norm(out, axis=1), 1e-300)[:, None]


def _outward(face: Any, points: Floats) -> Floats | None:
    """The normals of a flat or round face at `points` of it, to either side,
    or None for any other."""
    surface = BRepAdaptor_Surface(face)
    kind = surface.GetType()
    if kind == GeomAbs_Plane:
        along = surface.Plane().Axis().Direction()
        return np.broadcast_to([along.X(), along.Y(), along.Z()], points.shape)
    if kind == GeomAbs_Sphere:
        out = points - _xyz(surface.Sphere().Location())
    elif kind in (GeomAbs_Cylinder, GeomAbs_Cone, GeomAbs_Torus):
        round_ = {GeomAbs_Cylinder: surface.Cylinder, GeomAbs_Cone: surface.Cone,
                  GeomAbs_Torus: surface.Torus}[kind]()
        axis = _xyz(round_.Axis().Direction())
        away = points - _xyz(round_.Location())
        level = away @ axis
        radial = away - level[:, None] * axis
        radial /= np.maximum(np.linalg.norm(radial, axis=1), 1e-12)[:, None]
        if kind == GeomAbs_Cylinder:
            return radial
        if kind == GeomAbs_Cone:
            slope = round_.SemiAngle()
            return radial * math.cos(slope) - axis * math.sin(slope)
        out = away - radial * round_.MajorRadius()
    else:
        return None
    normals: Floats = out / np.maximum(np.linalg.norm(out, axis=1), 1e-12)[:, None]
    return normals


def _xyz(of: Any) -> Floats:
    """A point or a direction of the kernel in numbers."""
    return np.array([of.X(), of.Y(), of.Z()])


def _inset(nodes: Floats, normals: Floats, depths: Floats) -> Floats:
    """`nodes` moved so that each face lies `depths` further in. One that
    several faces share moves so that it does for all of them."""
    _, group = np.unique(np.round(nodes, 5), axis=0, return_inverse=True)
    group = group.reshape(-1)
    count = int(group.max()) + 1
    # The shortest move o with n · o = -depth for every normal n there.
    square = np.zeros((count, 3, 3))
    np.add.at(square, group, normals[:, :, None] * normals[:, None, :])
    side = np.zeros((count, 3))
    np.add.at(side, group, -depths[:, None] * normals)
    values, ways = np.linalg.eigh(square)
    # Normals up to some 20 degrees apart are one: a smooth edge.
    use = values > 0.03 * values[:, -1:]
    parts = np.einsum("nij,ni->nj", ways, side) / np.where(use, values, 1.0) * use
    moves = np.einsum("nij,nj->ni", ways, parts)
    deepest = np.zeros(count)
    np.maximum.at(deepest, group, depths)
    long = np.linalg.norm(moves, axis=1)
    moves *= np.minimum(1.0, 4 * deepest / np.maximum(long, 1e-300))[:, None]
    return nodes + moves[group]


# ---- What is cut out of an item ----------------------------------------------


# Which triangles lie in a spot, and which are to be cut in two: from which of
# their corners on, or -1 for none, and at which share of the side to the next.
Cut = tuple[Mask, Ints, Floats]


@dataclass
class Ball:
    """What lies in a ball. A small triangle at its edge does not."""

    at: Floats
    r: float

    @property
    def key(self) -> tuple[Any, ...]:
        return "ball", *np.round(self.at, 4), round(self.r, 4)

    def cut(self, corners: Floats, _face: Ints) -> Cut:
        inside = np.linalg.norm(corners - self.at, axis=2).max(axis=1) <= self.r
        return inside, *_halved(corners, ~inside & (from_point(list(self.at), corners) < self.r))


@dataclass
class Beside:
    """What lies within `reach` of the surface of a face, and that face."""

    surface: Any
    number: int
    reach: float

    @property
    def key(self) -> tuple[Any, ...]:
        return "beside", self.number, round(self.reach, 4)

    def cut(self, corners: Floats, face: Ints) -> Cut:
        of_it, kind = face == self.number, self.surface.GetType()
        whole = np.full(len(corners), -1), np.zeros(len(corners))
        if kind == GeomAbs_Plane:
            plane = self.surface.Plane()
            off = (corners - _xyz(plane.Location())) @ _xyz(plane.Axis().Direction())
            inside = of_it | (np.abs(off) <= self.reach + 1e-9).all(axis=1)
            begin, share = whole
            for level in (-self.reach, self.reach):
                for n in range(3):
                    a, b = off[:, n], off[:, (n + 1) % 3]
                    across = (begin < 0) & ~inside & (np.minimum(a, b) < level - 1e-9) \
                        & (np.maximum(a, b) > level + 1e-9)
                    begin[across] = n
                    share[across] = (level - a[across]) / (b - a)[across]
            return inside, begin, share
        if kind == GeomAbs_Sphere:
            ball = self.surface.Sphere()
            middle, r, seen = _xyz(ball.Location()), ball.Radius(), corners
        elif kind == GeomAbs_Cylinder:
            round_ = self.surface.Cylinder()
            axis = _xyz(round_.Axis().Direction())
            # Seen along the axis, a triangle's distance to it is one to a point.
            middle, r = np.zeros(3), round_.Radius()
            seen = corners - _xyz(round_.Location())
            seen = seen - (seen @ axis)[:, :, None] * axis
        else:
            # Its edges are those of a face of the other kinds as a rule.
            return of_it, *whole
        nearest = from_point(list(middle), seen) if len(seen) else np.zeros(0)
        farthest = np.linalg.norm(seen - middle, axis=2).max(axis=1)
        clear = (nearest >= r + self.reach) | (farthest <= r - self.reach)
        inside = of_it | (nearest >= r - self.reach) & (farthest <= r + self.reach)
        begin, share = _halved(corners, ~inside & ~clear)
        return inside | ~clear & (begin < 0), begin, share


Spot = Ball | Beside


def _halved(corners: Floats, which: Mask) -> tuple[Ints, Floats]:
    """Those of `which` that are not small yet, cut across the middle of their
    longest side."""
    sides = np.linalg.norm(corners - corners[:, [1, 2, 0]], axis=2)
    begin = np.where(which & (sides.max(axis=1) > CUT_EDGE_MM), sides.argmax(axis=1), -1)
    return begin, np.full(len(corners), 0.5)


def _cut_out(mesh: Mesh, spots: list[Spot]) -> Mesh:
    """`mesh` without the triangles in the `spots`. Those at the edge of one
    are cut first."""
    corners, face, teeth, share = mesh.corners, mesh.face, mesh.teeth, mesh.share
    for spot in spots:
        while True:
            inside, begin, at = spot.cut(corners, face)
            corners, face, teeth, share, begin, at = (
                some[~inside] for some in (corners, face, teeth, share, begin, at))
            cut = begin >= 0
            if not cut.any():
                break
            turn = (begin[cut][:, None] + np.arange(3)) % 3
            row = np.arange(len(turn))[:, None]
            some, shares, at = corners[cut][row, turn], share[cut][row, turn], at[cut][:, None]
            new = some[:, 0] + (some[:, 1] - some[:, 0]) * at
            new_share = shares[:, 0] + (shares[:, 1] - shares[:, 0]) * at[:, 0]
            one, other = some.copy(), some.copy()
            one[:, 1], other[:, 0] = new, new
            one_share, other_share = shares.copy(), shares.copy()
            one_share[:, 1], other_share[:, 0] = new_share, new_share
            corners = np.concatenate([corners[~cut], one, other])
            share = np.concatenate([share[~cut], one_share, other_share])
            face = np.concatenate([face[~cut], face[cut], face[cut]])
            teeth = np.concatenate([teeth[~cut], teeth[cut], teeth[cut]])
    return Mesh(corners, face, teeth, share, mesh.way)


# ---- Two meshes on the way ---------------------------------------------------


def _runs(starts: Ints, counts: Ints) -> tuple[Ints, Ints]:
    """The numbers of several ranges in a row, and which range each is of."""
    of = np.repeat(np.arange(len(counts)), counts)
    before = np.cumsum(counts) - counts
    return of, starts[of] + np.arange(len(of)) - before[of]


def _between(middle: Floats, half: Floats, middles: Floats, halves: Floats) -> Floats:
    """How far two boxes are from each other at the least, pair by pair."""
    out: Floats = np.linalg.norm(
        np.maximum(np.abs(middle - middles) - half - halves, 0.0), axis=1)
    return out


class Sweep:
    """Two meshes, of which the second goes along the way. `stays` says of the
    faces of each which only slide along themselves."""

    def __init__(self, one: Mesh, other: Mesh, path: Path, stays: tuple[Mask, Mask]) -> None:
        self.one, self.other, self.path = one, other, path
        self._teeth = bool(one.teeth.any() and other.teeth.any())
        self._stays = tuple(some[mesh.of] for some, mesh in zip(stays, (one, other), strict=True))
        # How far any point of a patch has gone at each step, at the most, as
        # seen from the other mesh. Between two steps it goes evenly. How far
        # two patches go past each other is no more than either says.
        self._gone = (_gone(one, path.about_there, path.along_there),
                      _gone(other, path.about, path.along))
        self._slid = tuple(_slid(mesh, slides, path.about)
                           for mesh, slides in zip((one, other), path.slides, strict=True))

    def furthest(self, low: float, high: float) -> float:
        """How far any point goes at the most between two steps."""
        first, second = (float(_went(gone, low, high).max(initial=0.0)) for gone in self._gone)
        return min(first, second) + sum(float(_went(slid, low, high).max(initial=0.0))
                                        for slid in self._slid)

    def pairs(self, all_of_them: bool = False) -> Pairs:
        """The pairs of patches that may come to meet on the way."""
        i = np.repeat(np.arange(len(self.one.middle)), len(self.other.middle))
        j = np.tile(np.arange(len(self.other.middle)), len(self.one.middle))
        if all_of_them:
            return i, j
        go = ~(self._stays[0][i] & self._stays[1][j])
        return i[go], j[go]

    def both_stay(self) -> Pairs:
        """The pairs of patches that both only slide along themselves."""
        i, j = self.pairs(True)
        stay = self._stays[0][i] & self._stays[1][j]
        return i[stay], j[stay]

    def goes(self, low: float, high: float, pairs: Pairs) -> Floats:
        """How far the two patches of each pair go past each other between two
        steps, at the most."""
        i, j = pairs
        out: Floats = np.minimum(_went(self._gone[0], low, high)[i], _went(self._gone[1], low, high)[j])
        return out + _went(self._slid[0], low, high)[i] + _went(self._slid[1], low, high)[j]

    def near(self, step: float, pairs: Pairs, within: Floats) -> Mask:
        """Which pairs of patches may be `within` of each other at `step`."""
        turn, move = self.path.pose(step)
        middle, half = self.one.boxes(self.path.out(step, 0))
        middles, halves = self.other.boxes(self.path.out(step, 1))
        middles, halves = middles @ turn.T + move, halves @ np.abs(turn).T
        i, j = pairs
        return _between(middle[i], half[i], middles[j], halves[j]) <= within

    def triangles(self, step: float, pairs: Pairs, within: Floats) -> Close:
        """The pairs of triangles in those of patches whose boxes are `within`
        of each other at `step`."""
        turn, move = self.path.pose(step)
        i, j = pairs
        of_a, a = _runs(self.one.begins[i], np.diff(self.one.begins)[i])
        of_b, b = _runs(self.other.begins[j], np.diff(self.other.begins)[j])
        at_a = self.one.triangles(a, self.path.out(step, 0))
        at_b = self.other.triangles(b, self.path.out(step, 1)) @ turn.T + move
        box_a, box_b = _boxes(at_a), _boxes(at_b)
        # First each triangle against the box of all those of its patch that
        # it may meet, and then each against each.
        for _ in range(2):
            low, high = _around(box_b, of_b, len(i))
            keep = _between(*box_a, (low[of_a] + high[of_a]) / 2, (high[of_a] - low[of_a]) / 2) \
                <= within[of_a]
            of_a, a, at_a, box_a = of_a[keep], a[keep], at_a[keep], (box_a[0][keep], box_a[1][keep])
            low, high = _around(box_a, of_a, len(i))
            keep = _between(*box_b, (low[of_b] + high[of_b]) / 2, (high[of_b] - low[of_b]) / 2) \
                <= within[of_b]
            of_b, b, at_b, box_b = of_b[keep], b[keep], at_b[keep], (box_b[0][keep], box_b[1][keep])
        counts = np.bincount(of_b, minlength=len(i))
        left, right = _runs((np.cumsum(counts) - counts)[of_a], counts[of_a])
        apart = _between(box_a[0][left], box_a[1][left], box_b[0][right], box_b[1][right])
        pair = of_a[left]
        keep = apart <= within[pair]
        if self._teeth:
            keep &= ~(self.one.teeth[a[left]] & self.other.teeth[b[right]])
        left, right = left[keep], right[keep]
        return Close(pair[keep], a[left], b[right], at_a[left], at_b[right], apart[keep])


def _gone(mesh: Mesh, abouts: Floats, alongs: Floats) -> Floats:
    """How far each patch has gone at each step along these screws, at the
    most."""
    speeds = np.linalg.norm(np.cross(abouts[:, None], mesh.middle[None]) + alongs[:, None], axis=2) \
        + np.linalg.norm(abouts, axis=1)[:, None] * np.linalg.norm(mesh.half, axis=1)
    return np.concatenate([np.zeros((1, speeds.shape[1])), np.cumsum(speeds, axis=0)])


def _slid(mesh: Mesh, slides: Floats, abouts: Floats) -> Floats:
    """How much further each patch has gone since the rod of its shock goes
    in and out."""
    each = np.abs(np.diff(slides)) \
        + np.linalg.norm(abouts, axis=1) * np.maximum(np.abs(slides[:-1]), np.abs(slides[1:]))
    return np.concatenate([[0.0], np.cumsum(each)])[:, None] * (mesh.goes + mesh.goes_half)


def _went(gone: Floats, low: float, high: float) -> Floats:
    """How far between two steps, by what was `gone` at each."""
    def at(step: float) -> Floats:
        before = min(int(step), len(gone) - 2)
        there: Floats = gone[before] + (gone[before + 1] - gone[before]) * (step - before)
        return there

    return at(high) - at(low)


def _boxes(corners: Floats) -> tuple[Floats, Floats]:
    low, high = corners.min(axis=1), corners.max(axis=1)
    return (low + high) / 2, (high - low) / 2


def _around(boxes: tuple[Floats, Floats], of: Ints, count: int) -> tuple[Floats, Floats]:
    """The box round those of each of `count` groups. One without any is far
    from everything."""
    low, high = np.full((count, 3), 1e30), np.full((count, 3), 1e30)
    if len(of):
        starts = np.flatnonzero(np.diff(of, prepend=-1))
        middle, half = boxes
        low[of[starts]] = np.minimum.reduceat(middle - half, starts)
        high[of[starts]] = np.maximum.reduceat(middle + half, starts)
    return low, high


@dataclass
class Close:
    """Pairs of triangles, in the first item's space."""

    # The pair of patches each is of, and the two triangles.
    pair: Ints
    a: Ints
    b: Ints
    at_a: Floats
    at_b: Floats
    # How far their boxes are from each other.
    boxes: Floats

    def crossing(self) -> tuple[Floats, Ints, Ints]:
        """The points where an edge of the one mesh goes through a triangle of
        the other, and those triangles of the one and of the other."""
        some = np.flatnonzero(self.boxes <= 0.0)
        points, through = [np.empty((0, 3))], ([NONE], [NONE])
        for of, which, one, other in ((1, self.b, self.at_a, self.at_b), (0, self.a, self.at_b, self.at_a)):
            for i, j in ((0, 1), (1, 2), (2, 0)):
                goes, at = _through(one[some, i], one[some, j], other[some])
                points.append(at)
                through[of].append(which[some[goes]])
        return np.concatenate(points), np.concatenate(through[0]), np.concatenate(through[1])


def _through(p: Floats, q: Floats, triangles: Floats) -> tuple[Mask, Floats]:
    """Which of the segments from p to q go through their triangle, and
    where."""
    a, b, c = triangles[:, 0], triangles[:, 1], triangles[:, 2]
    normal = np.cross(b - a, c - a)
    one, other = (np.einsum("ij,ij->i", end - a, normal) for end in (p, q))
    through = one * other < 0.0
    share = np.zeros(len(p))
    share[through] = one[through] / (one[through] - other[through])
    at = p + (q - p) * share[:, None]
    for first, second in ((a, b), (b, c), (c, a)):
        through &= np.einsum("ij,ij->i", np.cross(second - first, at - first), normal) >= 0.0
    return through, at[through]


# ---- Two items ---------------------------------------------------------------


class Couple:
    """Two items on the way."""

    def __init__(self, one: Skin, other: Skin, path: Path, balls: list[dict[str, Any]]) -> None:
        self.one, self.other, self.path = one, other, path
        self._balls: tuple[list[Spot], list[Spot]] = ([], [])
        for ball in balls:
            here, there = (np.array(ball[name], dtype=np.float64) for name in ("a_mm", "b_mm"))
            reach = max(one.hole(here, ball["tilt_deg"]), other.hole(there, ball["tilt_deg"]))
            if reach > 0.0:
                self._balls[0].append(Ball(here, reach + BALL_ROOM_MM))
                self._balls[1].append(Ball(there, reach + BALL_ROOM_MM))
        self._stays = (one.along_itself(path.about_there, path.along_there),
                       other.along_itself(path.about, path.along))
        self.raw = self._sweep(one.raw(), other.raw(), self._balls)
        # One that is round all over looks the same however far it turns.
        is_round = any(bool(stays.all()) for stays in self._stays)
        self.still = self.raw.furthest(0.0, path.last) < STILL_MM \
            or is_round and not any(bool(slide.any()) for slide in path.slides)
        self.touching = self.stands_in = False
        if self.still:
            return
        start = float(path.start)
        near = TOUCH_MM + 2 * (one.strays + other.strays)
        self.touching = self._least(self.raw, start, self.raw.pairs(True), near) is not None
        self.slim = self._sweep(one.drawn_in(False), other.drawn_in(False), self._balls)
        if self.touching and self._crosses(self.slim, start, True):
            self.stands_in = True
            if one.item.bought != other.item.bought:
                self.slim = self._sweep(one.drawn_in(one.item.bought), other.drawn_in(other.item.bought),
                                        self._balls)
                self.stands_in = self._crosses(self.slim, start, True)

    def _sweep(self, one: Mesh, other: Mesh, less: tuple[list[Spot], list[Spot]]) -> Sweep:
        """The two on the way, without what lies in the spots of each."""
        return Sweep(self.one.without(one, less[0]), self.other.without(other, less[1]),
                     self.path, self._stays)

    # ---- The first meeting -----------------------------------------------

    def first(self, end: float) -> dict[str, Any] | None:
        """Where the two first run into each other between where the way
        begins and `end`, or None."""
        found = self._first(self.slim, float(self.path.start), end,
                            STRIDE_MM if self.touching else FINE_MM)
        if found is None:
            return None
        free, step = found
        sweep = self.slim
        if not self.touching and self._crosses(self.raw, step):
            # The items themselves touched a little earlier.
            sweep = self.raw
            free, step = self._backwards(step)
        step = self._closer(sweep, free, step)
        # A little further it shows which faces meet, and not only edges.
        deeper = step + (end - step) * min(
            1.0, DRAWN_IN_MM / max(sweep.furthest(*sorted((step, end))), 1e-9))
        return {"step": step, **(self._met(sweep, deeper) or self._met(sweep, step) or {})}

    def _first(self, sweep: Sweep, start: float, end: float,
               fine: float) -> tuple[float, float] | None:
        """Two steps near each other: at the first the two are apart, at the
        second they have just met."""
        waiting = [(start, end, sweep.pairs())]
        free, met = start, None
        while waiting:
            near, far, pairs = waiting.pop()
            middle = (near + far) / 2
            goes = np.maximum(self._goes(sweep, near, middle, pairs),
                              self._goes(sweep, middle, far, pairs))
            pairs, goes = self._left(sweep, middle, pairs, goes)
            if not len(goes):
                continue
            close = sweep.triangles(middle, pairs, goes)
            if len(close.crossing()[0]):
                met, waiting = middle, []
                if goes.max() > EXACT_MM:
                    waiting = [(near, middle, pairs)]
                continue
            free = middle
            if goes.max() <= fine:
                continue
            left = np.zeros(len(goes), dtype=bool)
            if len(close.pair) <= MEASURED:
                left[close.pair[_apart(close.at_a, close.at_b) <= goes[close.pair]]] = True
            else:
                left[close.pair] = True
            if left.any() and goes[left].max() > fine:
                pairs = pairs[0][left], pairs[1][left]
                waiting += [(middle, far, pairs), (near, middle, pairs)]
        return None if met is None else (free, met)

    @staticmethod
    def _goes(sweep: Sweep, one: float, other: float, pairs: Pairs) -> Floats:
        return sweep.goes(min(one, other), max(one, other), pairs)

    @staticmethod
    def _left(sweep: Sweep, step: float, pairs: Pairs, within: Floats) -> tuple[Pairs, Floats]:
        keep = sweep.near(step, pairs, within)
        return (pairs[0][keep], pairs[1][keep]), within[keep]

    def _crosses(self, sweep: Sweep, step: float, all_of_them: bool = False) -> bool:
        """Whether the two run into each other at `step`."""
        return len(self._crossing(sweep, step, all_of_them)[0]) > 0

    def _crossing(self, sweep: Sweep, step: float,
                  all_of_them: bool = False) -> tuple[Floats, Ints, Ints]:
        pairs = sweep.pairs(all_of_them)
        pairs, within = self._left(sweep, step, pairs, np.zeros(len(pairs[0])))
        return sweep.triangles(step, pairs, within).crossing()

    def _backwards(self, step: float) -> tuple[float, float]:
        """From where the drawn in items met back to where the items
        themselves did: a step where they are apart, and one a little further
        where they are not."""
        start, back = float(self.path.start), FINE_MM
        while True:
            # As far back as the fastest point takes for `back`.
            free = start + (step - start) * max(
                0.0, 1 - back / max(self.raw.furthest(*sorted((start, step))), 1e-9))
            if abs(free - start) < 1e-9 or not self._crosses(self.raw, free):
                return free, step
            step, back = free, 2 * back

    def _closer(self, sweep: Sweep, free: float, met: float) -> float:
        """Where between `free` and `met` the two begin to meet."""
        while sweep.furthest(*sorted((free, met))) > EXACT_MM:
            middle = (free + met) / 2
            if middle in (free, met):
                break
            if self._crosses(sweep, middle):
                met = middle
            else:
                free = middle
        return met

    def _met(self, sweep: Sweep, step: float) -> dict[str, Any] | None:
        """Where the two run into each other at `step`, or None when they do
        not."""
        points, a, b = self._crossing(sweep, step)
        if not len(points):
            return None
        # The point nearest to the middle of them all, which lies on both.
        at = points[np.argmin(np.linalg.norm(points - points.mean(axis=0), axis=1))]
        return {"at_mm": at.tolist(), "a_faces": self._names(self.one, sweep.one, a),
                "b_faces": self._names(self.other, sweep.other, b)}

    @staticmethod
    def _names(skin: Skin, mesh: Mesh, triangles: Ints) -> list[str]:
        """What a finding calls the faces of these triangles, the ones with
        the most of them first."""
        counts = np.bincount(mesh.face[np.unique(triangles)], minlength=len(skin.item.called))
        order = np.argsort(-counts, kind="stable")[:np.count_nonzero(counts)]
        names = [name for n in order if (name := skin.item.called[n]) is not None]
        return list(dict.fromkeys(names))[:NAMED]

    # ---- The smallest gap ------------------------------------------------

    def narrowest(self, within: float) -> dict[str, Any] | None:
        """Where the way brings the two nearest to each other, when that is
        nearer than `within`."""
        # A pin that tilts in its hole gets near the edge of it.
        less: tuple[list[Spot], list[Spot]] = (
            [Ball(ball.at, ball.r + within) for ball in self._balls[0]],
            [Ball(ball.at, ball.r + within) for ball in self._balls[1]])
        start = float(self.path.start)
        for with_play in (True, False) if within > 0.0 else ():
            if not with_play:
                play = self._play(within)
                if not play[0]:
                    break
                less = [*less[0], *play[0]], [*less[1], *play[1]]
            sweep = self._sweep(self.one.raw(), self.other.raw(), less)
            here = self._least(sweep, start, sweep.pairs(True), within)
            near = self._narrowest(sweep, within if here is None else here[0] - NEARER_MM)
            if near is not None or here is None:
                return near
        return None

    def _play(self, within: float) -> tuple[list[Beside], list[Beside]]:
        """What lies beside the faces between which the two have play: those
        that are `within` of each other where the way begins and only slide
        along themselves."""
        sweep, step = self.raw, float(self.path.start)
        pairs = sweep.both_stay()
        pairs, limits = self._left(sweep, step, pairs, np.full(len(pairs[0]), within))
        close = sweep.triangles(step, pairs, limits)
        return self.one.beside(sweep.one.face[close.a], within / 2), \
            self.other.beside(sweep.other.face[close.b], within / 2)

    def _least(self, sweep: Sweep, step: float, pairs: Pairs,
               within: float) -> tuple[float, Floats, Floats, int, int] | None:
        """The two triangles that are nearest each other at `step`, and how
        near, when that is less than `within`."""
        found = None
        pairs, _ = self._left(sweep, step, pairs, np.full(len(pairs[0]), within))
        # What lies nearer than half of it is looked at first: it often leaves
        # little of the rest.
        for share in (0.25, 1.0):
            reach = within if found is None else found[0]
            some, limits = self._left(sweep, step, pairs, np.full(len(pairs[0]), reach * share))
            close = sweep.triangles(step, some, limits)
            order = np.argsort(close.boxes, kind="stable")
            for start in range(0, len(order), MEASURED):
                which = order[start:start + MEASURED]
                if close.boxes[which[0]] >= reach:
                    break
                apart = _apart(close.at_a[which], close.at_b[which])
                n = int(np.argmin(apart))
                if apart[n] < reach:
                    k = which[n]
                    reach = float(apart[n])
                    found = (reach, close.at_a[k], close.at_b[k], int(close.a[k]), int(close.b[k]))
            if found is not None and found[0] <= within * share:
                break
        return found

    def _narrowest(self, sweep: Sweep, within: float) -> dict[str, Any] | None:
        """The same with what `sweep` has of them, wherever that is."""
        start, best = float(self.path.start), None
        waiting = [(start, end, sweep.pairs()) for end in (0.0, float(self.path.last))] \
            if within > 0.0 else []
        while waiting:
            one, other, pairs = waiting.pop()
            middle = (one + other) / 2
            goes = np.maximum(self._goes(sweep, one, middle, pairs),
                              self._goes(sweep, middle, other, pairs))
            slack = max(GAP_MM, GAP_SHARE * within)
            pairs, goes = self._left(sweep, middle, pairs, goes + max(within - slack, 0.0))
            if not len(goes):
                continue
            near = self._least(sweep, middle, pairs, within)
            if near is not None:
                within, best = near[0], (middle, near)
                slack = max(GAP_MM, GAP_SHARE * within)
            goes = np.maximum(self._goes(sweep, one, middle, pairs),
                              self._goes(sweep, middle, other, pairs))
            if goes.max() > slack:
                waiting += [(middle, other, pairs), (one, middle, pairs)]
        if best is None:
            return None
        step, (gap, at_a, at_b, a, b) = self._settled(sweep, *best)
        points = BRepExtrema_DistShapeShape(_shape_of(at_a), _shape_of(at_b))
        ends = [points.PointOnShape1(1), points.PointOnShape2(1)]
        return {"gap_mm": gap, "step": step,
                "from_mm": [ends[0].X(), ends[0].Y(), ends[0].Z()],
                "to_mm": [ends[1].X(), ends[1].Y(), ends[1].Z()],
                "a_faces": self._names(self.one, sweep.one, np.array([a])),
                "b_faces": self._names(self.other, sweep.other, np.array([b]))}

    def _settled(self, sweep: Sweep, step: float, near: Any) -> tuple[float, Any]:
        """The smallest gap close to `step`, step by step in smaller ones."""
        whole = max(sweep.furthest(0.0, self.path.last), 1e-9)
        by = self.path.last * max(GAP_MM, GAP_SHARE * near[0]) / whole
        while by * whole > EXACT_MM * self.path.last:
            for beside in (step - by, step + by):
                if 0.0 <= beside <= self.path.last:
                    found = self._least(sweep, beside, sweep.pairs(True), near[0])
                    if found is not None:
                        step, near = beside, found
                        break
            else:
                by /= 2
        return step, near
