"""The block cut out of a part around one hole, seat or joint, to print it
before the whole part (F-513; architecture, "Test pieces").

A request's `cut` names the feature, and the numbers the core gives the
block: `side_mm` of the part beside the hole or joint, `under_mm` below it,
and `most_mm` of its length. `rebuild_part` and `check` then answer for the
block in place of the part, and `export_plate` writes it.

The block is cut from the part as it lies on the plate, so what fits is what
the part prints: the same faces, on the same side of the same walls, layer
by layer the same way up. Nothing is drawn again. It is what a box holds of
the body the feature lies on:

- The box stands on the plate. It is turned about the vertical alone, to
  lie along the axis of a hole that lies on its side, or along a joint's
  run. The block itself is not: it lies on the plate the way the part does,
  since a printer is not equally exact along X and along Y.
- Its sides lie `side_mm` past the feature's faces, and its floor `under_mm`
  below them. On the side the feature opens to, or stands out to, it ends
  with them.
- A deep hole, or a joint that runs along a seam, is cut to `most_mm` of its
  length: from the mouth of a hole, and round the middle of a joint. Along
  that way its cross-section stays the same, so the rest would fit the same.
  Without a `most_mm` it stays whole, as a snap fit does: the arm bends over
  all its length. A pin always does, since the foot it stands on is at the
  other end than its tip.
- Where the part ends inside the box, the block ends with the part's own
  surface. So a wall thinner than `side_mm` is as thin in the block.
- What the box holds of the body without a face of the feature, such as a
  wall across a gap, is left out.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopoDS import TopoDS_Face, TopoDS_Shape

from acw_geometry.errors import RebuildError
from acw_geometry.flat import plane_of
from acw_geometry.naming import BuilderHistory, FaceIndex, Names, subshapes
from acw_geometry.orient import AS_MODELED, Lost, moved, rotation, up_of
from acw_geometry.packing import unpack
from acw_geometry.rebuild import Anchor, Body, Replay, _area, _check, _compound, _shapes
from acw_geometry.sketch import outward_normal

# Two directions whose sine is below this are one.
ALONG = 1e-9
# The box reaches this far past a side where the body ends, in mm, so that no
# side of it lies in the body's own surface.
PAST_MM = 1.0
# A body that ends this close to a side of the box ends there, in mm.
SAME_MM = 1e-6

# The faces that fit, by the feature's type and, for a hole, its kind: what
# goes into them has nothing to do with the others. The screw hole behind a
# nut's pocket and the opening behind a bearing's seat may run on for long.
FITS: dict[tuple[str, str | None], tuple[str, ...]] = {
    ("hole", "captive_nut"): ("nut",),
    ("hole", "bearing_seat"): ("wall", "seat"),
    ("gear", None): ("bore", "flat"),
}
# The features whose cross-section is the same all along the hole.
DRILLED = ("hole", "pin", "alignment_pin")
# The ones whose cross-section is the same all along a seam, and the faces
# that end it.
RUNNING = ("dovetail", "split_joint")
ENDS = ("start", "end", "outer")

Vec = tuple[float, float, float]


def cut_out(state: Replay, params: dict[str, Any]) -> dict[str, Body]:
    """The block that `params["cut"]`, a checked request, asks for, by the
    name of the body it is cut from, as it lies on the plate. Raises
    `RebuildError` for a feature that is not there or that left nothing to
    try."""
    cut = params["cut"]
    feature = next((f for f in params["features"] if f["id"] == cut["feature"]), None)
    if feature is None:
        raise RebuildError("INVALID_INPUT", None, f"there is no feature {cut['feature']!r}")
    fid = feature["id"]
    anchor = _anchor(state, fid, cut.get("point"))
    prefix = f"{fid if anchor is None else anchor.label}."
    name, body = _body_with(state, fid, prefix)
    spec = params.get("orientation")
    try:
        up = AS_MODELED if spec is None else up_of(state, spec)
    except Lost as lost:
        raise RebuildError(lost.code, None, lost.detail, reference=lost.reference) from lost
    trsf = gp_Trsf()
    if up != AS_MODELED:
        r = rotation(up)
        trsf.SetValues(*r[0], 0.0, *r[1], 0.0, *r[2], 0.0)
    kind = feature.get("kind") if feature["type"] == "hole" else None
    roles = FITS.get((feature["type"], kind))
    laid = moved(body, trsf)
    faces = _faces(laid, prefix, roles)
    opens = None if anchor is None else _vec(anchor.normal.Transformed(trsf))
    run = _run(feature, opens, faces, _faces(laid, prefix, None, ENDS))
    # A round thing that stands upright fits a box along X and Y as well as
    # any, also with the flats of a nut or a shaft.
    flats = [] if feature["type"] in (*DRILLED, "gear") else faces
    turn = _level_turn(opens, run, flats)
    about = gp_Trsf()
    if turn:
        about.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), -turn)
        trsf = about.Multiplied(trsf)
        laid = moved(body, trsf)
        faces = _faces(laid, prefix, roles)
        opens = None if anchor is None else _vec(anchor.normal.Transformed(trsf))
        run = _run(feature, opens, faces, _faces(laid, prefix, None, ENDS))
    point = None if anchor is None else _coords(anchor.point.Transformed(trsf))
    low, high = _limits(faces, opens, run, point, cut)
    block = _kept(laid, prefix, roles, _open_ended(laid.shape, low, high), fid)
    return {name: moved(block, about.Inverted()) if turn else block}


def _anchor(state: Replay, fid: str, point: str | None) -> Anchor | None:
    """Where the feature `fid` stands: at `point`, or at its first one. A
    gear has none."""
    if fid not in state.copied:
        return None
    anchors = [anchor for made in unpack(state.copied[fid]) for anchor in made.anchors
               if not anchor.follows]
    if point is None:
        return anchors[0] if anchors else None
    for anchor in anchors:
        if anchor.label in (f"{fid}[{point}]", fid):
            return anchor
    raise RebuildError("INVALID_INPUT", fid, f"it has no point {point!r}")


def _body_with(state: Replay, fid: str, prefix: str) -> tuple[str, Body]:
    """The body with the faces whose names start with `prefix`."""
    for name, body in sorted(state.bodies.items()):
        if any(face.startswith(prefix) for face in body.names.faces):
            return name, body
    raise RebuildError("INVALID_INPUT", fid, "nothing of it is left in the part")


def _faces(body: Body, prefix: str, roles: tuple[str, ...] | None,
           but: tuple[str, ...] = ()) -> list[TopoDS_Face]:
    """The faces of `body` that fit: those named `prefix` and one of
    `roles`, or all of the feature when these are gone or not told apart.
    Those with a role of `but` are left out."""
    named = {name.removeprefix(prefix): faces for name, faces in sorted(body.names.faces.items())
             if name.startswith(prefix) and name.removeprefix(prefix) not in but}
    fitting = [face for role in roles or () for face in named.get(role, [])]
    return fitting or [face for faces in named.values() for face in faces]


@dataclass(frozen=True)
class _Run:
    """A way along which the feature's cross-section stays the same."""

    along: Vec
    # Whether it starts at the mouth of a hole, and is not a seam's.
    drilled: bool


def _run(feature: dict[str, Any], opens: Vec | None, faces: list[TopoDS_Face],
         along: list[TopoDS_Face]) -> _Run | None:
    """The run of `feature`, which opens to `opens`. `along` are its faces
    without those that end a seam. A pin has none: it stays whole."""
    kind = feature["type"]
    if kind == "gear":
        cylinders = [BRepAdaptor_Surface(face) for face in faces]
        axes = [_vec(c.Cylinder().Axis().Direction()) for c in cylinders
                if c.GetType() == GeomAbs_Cylinder]
        return _Run(axes[0], False) if axes else None
    if opens is None:
        return None
    if kind in DRILLED:
        return None if feature.get("end") == "pin" else _Run(opens, True)
    if kind not in RUNNING:
        return None
    # The largest face beside the seam lies along it.
    beside = [(cross, _area([face])) for face in along
              if (cross := _across(opens, face)) is not None]
    if not beside:
        return None
    largest = max(area for _, area in beside)
    # Of faces as large, the first in the order of the names.
    return _Run(next(cross for cross, area in beside if area >= largest * (1 - 1e-9)), False)


def _across(opens: Vec, face: TopoDS_Face) -> Vec | None:
    """The way that lies in the flat `face` and square to `opens`, or None
    for a curved face and for one that looks along `opens`."""
    plane = plane_of(face)
    if plane is None:
        return None
    cross = _cross(opens, outward_normal(face, plane))
    size = math.hypot(*cross)
    # A dovetail's flank leans by its angle; the floor of a slot does not.
    if size < 0.1:
        return None
    return cross[0] / size, cross[1] / size, cross[2] / size


def _level_turn(opens: Vec | None, run: _Run | None, faces: list[TopoDS_Face]) -> float:
    """How far the box is turned about the vertical, in radians: along the
    way a hole on its side opens, else along the run, else along the first
    flat face that stands upright. Zero when that is along X or Y."""
    ways: list[Vec] = [way for way in (opens, None if run is None else run.along) if way is not None]
    for face in faces:
        plane = plane_of(face)
        if plane is not None:
            ways.append(outward_normal(face, plane))
    for x, y, _ in ways:
        if math.hypot(x, y) > 1e-3:
            if min(abs(x), abs(y)) <= ALONG:
                return 0.0
            # A quarter turn more gives the same box.
            return math.remainder(math.atan2(y, x), math.pi / 2)
    return 0.0


def _limits(faces: list[TopoDS_Face], opens: Vec | None, run: _Run | None, point: Vec | None,
            cut: dict[str, Any]) -> tuple[list[float], list[float]]:
    """The corners of the box around `faces`, as the module says."""
    inner_low, inner_high = _box_of(faces)
    low, high = list(inner_low), list(inner_high)
    side, under, most = float(cut["side_mm"]), float(cut["under_mm"]), cut.get("most_mm")
    for i in range(3):
        axis: Vec = (float(i == 0), float(i == 1), float(i == 2))
        below, above = under if i == 2 else side, side
        if opens is not None and _parallel(opens, axis):
            if opens[i] > 0:
                above = 0.0
            else:
                below = 0.0
        if most is not None and run is not None and _parallel(run.along, axis) \
                and inner_high[i] - inner_low[i] > most:
            if run.drilled and opens is not None and opens[i] > 0:
                low[i], below = inner_high[i] - most, 0.0
            elif run.drilled:
                high[i], above = inner_low[i] + most, 0.0
            else:
                middle = (inner_low[i] + inner_high[i]) / 2 if point is None else point[i]
                start = min(max(middle - most / 2, inner_low[i]), inner_high[i] - most)
                low[i], high[i], below, above = start, start + most, 0.0, 0.0
        low[i] -= below
        high[i] += above
    return low, high


def _open_ended(shape: TopoDS_Shape, low: list[float], high: list[float],
                ) -> tuple[list[float], list[float]]:
    """The box from `low` to `high`, with each side past which `shape` does
    not reach moved clear of it."""
    ends = _box_of([shape])
    return ([at if end < at - SAME_MM else end - PAST_MM
             for at, end in zip(low, ends[0], strict=True)],
            [at if end > at + SAME_MM else end + PAST_MM
             for at, end in zip(high, ends[1], strict=True)])


def _kept(body: Body, prefix: str, roles: tuple[str, ...] | None,
          box: tuple[list[float], list[float]], fid: str) -> Body:
    """What `box` holds of `body` and is of one piece with the faces that
    fit."""
    tool = BRepPrimAPI_MakeBox(gp_Pnt(*box[0]), gp_Pnt(*box[1]))
    tool.Build()
    common = BRepAlgoAPI_Common()
    common.SetArguments(_shapes([body.shape]))
    common.SetTools(_shapes([tool.Shape()]))
    common.Build()
    if not common.IsDone():
        raise RebuildError("KERNEL_FAILED", fid, "the kernel could not cut the block out")
    names = Names()
    names.faces = {name: list(faces) for name, faces in body.names.faces.items()}
    names.pieces = dict(body.names.pieces)
    names.carry(BuilderHistory(common), common.Shape(), fid)
    whole = Body(common.Shape(), names, letter_sides=body.letter_sides, teeth=body.teeth)
    fitting = _faces(whole, prefix, roles)
    solids = [solid for solid in subshapes(whole.shape, TopAbs_SOLID)
              if any(FaceIndex(solid).find(face) is not None for face in fitting)]
    if not solids:
        raise RebuildError("INVALID_INPUT", fid, "nothing of it is left in the part")
    shape = _compound(solids)
    _check(shape, fid)
    names.bind(shape)
    return Body(shape, names, letter_sides=body.letter_sides, teeth=body.teeth)


def _box_of(shapes: Sequence[TopoDS_Shape]) -> tuple[list[float], list[float]]:
    box = Bnd_Box()
    for shape in shapes:
        BRepBndLib.AddOptimal_s(shape, box, False, False)
    low, high = box.CornerMin(), box.CornerMax()
    return [low.X(), low.Y(), low.Z()], [high.X(), high.Y(), high.Z()]


def _vec(way: gp_Dir) -> Vec:
    return way.X(), way.Y(), way.Z()


def _coords(point: gp_Pnt) -> Vec:
    return point.X(), point.Y(), point.Z()


def _cross(a: Sequence[float], b: Sequence[float]) -> Vec:
    return a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]


def _parallel(a: Sequence[float], b: Sequence[float]) -> bool:
    return math.hypot(*_cross(a, b)) < ALONG
