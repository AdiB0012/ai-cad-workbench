"""How a part lies on the plate (F-506).

A part is modeled one way and may print another. A request's `orientation`
says which way it prints: `{"face": name}` lays that flat face on the plate,
and `{"up": "+X"}`, or another axis with its sign, points that direction of
the model up. Without the field the part prints as modeled, its +Z up.

The part turns as one, the shortest way round, so its bodies keep their
places to each other. A part that points straight down turns about X.
`check` and `export` turn it before they measure or write it, so everything
they do along +Z holds for the orientation too. The model itself never
turns: `rebuild_part` describes the bodies as modeled, and its
`orientation` holds the box of the turned part beside them, for the fit in
the printer (F-802).

A face can carry the part only when it is flat and nothing of the part
reaches past it. When an edit takes the face away, or lets the part reach
past it, the rebuild still counts: its `orientation` holds `lost`, which
says why. Nothing falls back to another face (F-106).

`query` with `{"what": "orientations", …}` measures the ways to lay the part
down, for the core to score. It takes the limits of the print checks that
say what prints without support (`checks.py`): `max_deg`, `max_ledge_mm`,
`max_rim_mm`, `min_gap_mm`, `max_d_mm` and `max_span_mm`. They are the six directions of
the model's axes and every named flat face that can carry the part, at most
`MAX_FACES` of them, the largest contact first. With a `face`, they are the
one way that lays the part on it, for a part laid on a face that is not
among those. Each holds:

- `up`, the direction of the model that points up, and `axis`, its name
  when it is one of the six;
- `face`, the name of the flat face that lies on the plate, when one does;
- `size_mm`, the box of the turned part, and `contact_mm2`, how much of the
  part lies flat on the plate;
- `reach_mm`, how far it reaches over the plate each way round (`reach.py`),
  when a side of that box along the plate is over `LONG_MM`;
- `foot_mm`, how wide that contact is at its narrowest: the short side of
  the rectangle with the same area and the same resistance to tipping, its
  least second moment. A strip is as narrow as it looks, and feet that stand
  apart are as wide as they stand;
- `overhang_deg`, the steepest overhang, leaving out what prints by itself:
  the top of a small hole that lies on its side, a short bridge and a narrow
  ledge;
- `support_mm3`, the volume between each surface that needs support and what
  lies under it, the plate or the part itself. It is summed over a grid of
  columns, `COLUMNS` for the part's outline;
- `rough_share`, the share of the surface that layers leave rough: each
  part of it counts by how far it leans from the vertical, since a step's
  height grows with the cosine to the build direction. A level surface has
  no steps and counts nothing, and one steeper than `max_deg` counts whole,
  bridged or on supports.

The numbers come from the display mesh's fixed tolerances and are rounded,
so the same part gives the same answer (NF-09).
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

import numpy as np
from OCP.gp import gp_Pln, gp_Trsf
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Face

from acw_geometry import bounds
from acw_geometry.flat import plane_of
from acw_geometry.freeform import area_of, volume_of
from acw_geometry.naming import Names
from acw_geometry.reach import LONG_MM, reach_of
from acw_geometry.rebuild import SAME_FACING_RAD, Body, Replay, _angle
from acw_geometry.roofs import Hang, needing_support, roofs_of
from acw_geometry.sketch import outward_normal
from acw_geometry.skin import Skin, Vec, skin_of

# The directions of the model's axes, by the names a request gives them.
AXES: dict[str, Vec] = {
    "+X": (1.0, 0.0, 0.0), "-X": (-1.0, 0.0, 0.0),
    "+Y": (0.0, 1.0, 0.0), "-Y": (0.0, -1.0, 0.0),
    "+Z": (0.0, 0.0, 1.0), "-Z": (0.0, 0.0, -1.0),
}
AS_MODELED = AXES["+Z"]

# A direction this close to an axis, in each part, is the axis.
AXIS_SLACK = 1e-9
# How far the part may reach past a face, in mm, and still lie on it: far
# below a layer, far above the kernel's rounding.
REACH_MM = 1e-4
# A flat face this close to the part's lowest point, in mm, lies on the
# plate, and one whose normal is this close to straight down faces it: the
# numbers of the `overhang` check.
ON_PLATE_MM = 1e-6
STRAIGHT = 1e-9
# An overhang counts as steeper than the limit only past this many degrees,
# as in the `overhang` check.
ANGLE_SLACK_DEG = 1e-6
# The most faces that are measured, besides the six axes.
MAX_FACES = 24
# Into how many columns the part's outline is cut to add up its support.
COLUMNS = 40_000
# No column is thinner than this, in mm: a quarter of a 0.4 mm line.
MIN_COLUMN_MM = 0.1
# Digits kept of each number: far finer than a print, and past the last
# bits that another order of the same sums would change.
DIGITS = 6


class Lost(Exception):
    """The part cannot lie on the face its orientation names, `reference`,
    for the reason `detail`; `code` is a tool error code."""

    def __init__(self, code: str, detail: str, reference: str) -> None:
        super().__init__(detail)
        self.code = code
        self.detail = detail
        self.reference = reference

    def data(self) -> dict[str, Any]:
        return {"code": self.code, "reference": self.reference, "message": self.detail}


def orientation_request(spec: Any) -> str | None:
    """Why `spec`, the request's `orientation`, is not one, or None."""
    if isinstance(spec, dict):
        if set(spec) == {"face"} and isinstance(spec["face"], str):
            return None
        if set(spec) == {"up"} and isinstance(spec["up"], str) and spec["up"] in AXES:
            return None
    return f"orientation is {{\"face\": name}} or {{\"up\": one of {', '.join(AXES)}}}"


def up_of(state: Replay, spec: dict[str, Any]) -> Vec:
    """The direction of the model that points up when the part lies as
    `spec` says. Raises `Lost` when it cannot."""
    if "up" in spec:
        return AXES[spec["up"]]
    name = spec["face"]
    faces = [face for _, body in sorted(state.bodies.items())
             for face in body.names.faces.get(name, [])]
    if not faces:
        raise Lost("REF_NOT_FOUND", _gone(state, name), name)
    planes = [plane for plane in map(plane_of, faces) if plane is not None]
    if len(planes) < len(faces):
        raise Lost("INVALID_INPUT", "it is not flat", name)
    normals = sorted(outward_normal(face, plane)
                     for face, plane in zip(faces, planes, strict=True))
    if any(_angle(normals[0], other) >= SAME_FACING_RAD for other in normals[1:]):
        raise Lost("INVALID_INPUT", "its pieces face different ways", name)
    up = _snapped(_scaled(normals[0], -1.0))
    lowest = box_of([turned(body, up) for _, body in sorted(state.bodies.items())])[0][2]
    height = min(_dot(_origin(plane), up) for plane in planes)
    if height - lowest > REACH_MM:
        raise Lost("INVALID_INPUT", f"the part reaches {height - lowest:.2f} mm past it", name)
    return up


def _gone(state: Replay, name: str) -> str:
    """Why no body has a face `name`."""
    for _, body in sorted(state.bodies.items()):
        if name in body.names.lost:
            return f"its faces were removed by feature {body.names.lost[name]!r}"
    if any(name in held.names.faces for held in state.standard.values()):
        return "it is a face of a standard part, which is not printed with the part"
    if name.partition(".")[0] in state.imported:
        return "it is a face of an imported file, which is not printed with the part"
    return "no feature made a face with this name"


def laid(state: Replay, spec: dict[str, Any] | None) -> dict[str, Body]:
    """The part's bodies as they print: turned as `spec` says, or as they
    are without one. Raises `Lost`."""
    if spec is None or not state.bodies:
        return state.bodies
    up = up_of(state, spec)
    return {name: turned(body, up) for name, body in state.bodies.items()}


def described(state: Replay, spec: dict[str, Any]) -> dict[str, Any]:
    """The `orientation` of a `rebuild_part` result: which way is up and the
    box of the turned part, or why the part cannot lie that way."""
    try:
        up = up_of(state, spec)
    except Lost as lost:
        return {"lost": lost.data()}
    if not state.bodies:
        return {"up": list(up)}
    low, high = box_of([turned(body, up) for _, body in sorted(state.bodies.items())])
    return {"up": list(up), "bbox_mm": {
        "min": low, "max": high, "size": [b - a for a, b in zip(low, high, strict=True)]}}


def turned(body: Body, up: Vec) -> Body:
    """`body` turned the shortest way so that `up` points along +Z, with the
    names of its faces."""
    if up == AS_MODELED:
        return body
    r = rotation(up)
    turn = gp_Trsf()
    turn.SetValues(*r[0], 0.0, *r[1], 0.0, *r[2], 0.0)
    return moved(body, turn)


def moved(body: Body, trsf: gp_Trsf) -> Body:
    """`body` moved by `trsf`, with the names of its faces."""
    location = TopLoc_Location(trsf)
    shape = body.shape.Moved(location)
    names = Names()
    names.faces = {name: [TopoDS.Face(face.Moved(location)) for face in faces]
                   for name, faces in body.names.faces.items()}
    names.lost = dict(body.names.lost)
    names.pieces = dict(body.names.pieces)
    names.bind(shape)
    return Body(shape, names, letter_sides=body.letter_sides, teeth=body.teeth)


def rotation(up: Vec) -> tuple[Vec, Vec, Vec]:
    """The rows of the matrix that turns `up` to +Z the shortest way: exact
    for the axes, whose rows are ones and zeros."""
    x, y, z = up
    if z <= -1.0 + STRAIGHT:
        # Straight down has no shortest way; half a turn about X.
        return (1.0, 0.0, 0.0), (0.0, -1.0, 0.0), (0.0, 0.0, -1.0)
    # Rodrigues' formula about the axis `up` × +Z = (y, -x, 0).
    k = 1.0 / (1.0 + z)
    return (1.0 - k * x * x, -k * x * y, -x), (-k * x * y, 1.0 - k * y * y, -y), (x, y, z)


def _snapped(direction: Sequence[float]) -> Vec:
    """`direction`, or the axis it is, so rounding in the kernel does not
    turn a part by a hair."""
    for axis in AXES.values():
        if all(abs(a - b) <= AXIS_SLACK for a, b in zip(direction, axis, strict=True)):
            return axis
    x, y, z = direction
    return x, y, z


def _scaled(v: Sequence[float], by: float) -> Vec:
    return v[0] * by, v[1] * by, v[2] * by


def _dot(a: Sequence[float], b: Sequence[float]) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _origin(plane: gp_Pln) -> Vec:
    at = plane.Location()
    return at.X(), at.Y(), at.Z()


def box_of(bodies: list[Body]) -> tuple[list[float], list[float]]:
    """The two corners of the box around `bodies`."""
    box = bounds.box_of(body.shape for body in bodies)
    low, high = box.CornerMin(), box.CornerMax()
    return [low.X(), low.Y(), low.Z()], [high.X(), high.Y(), high.Z()]


@dataclass(frozen=True)
class _Flat:
    """A flat face: which way it faces, how far out along that way it lies,
    its area with the middle and the second moments of it, and its names."""

    normal: Vec
    offset: float
    area: float
    middle: Vec
    # The integral of each product of two coordinates over the face, about
    # its middle: xx, yy, zz, xy, xz, yz.
    moments: tuple[float, float, float, float, float, float]
    names: list[str]


@dataclass(frozen=True)
class _Surface:
    """The part's surface as numbers: its skin, the corners, the outward
    normal and the area of each triangle, and whether a flat face holds it
    and which."""

    skin: Skin
    corners: np.ndarray
    normals: np.ndarray
    areas: np.ndarray
    flat_of: np.ndarray
    flats: list[_Flat]
    # The names that a curved face carries: the part cannot lie on one.
    curved_names: set[str]

    def facing(self, way: Vec) -> list[bool]:
        """Which of the flat faces face along `way`."""
        if not self.flats:
            return []
        normals = np.array([flat.normal for flat in self.flats])
        across = np.cross(normals, np.array(way))
        small = np.sqrt((across * across).sum(axis=1)) < SAME_FACING_RAD
        return [bool(yes) for yes in small & (_along(normals, way) > 0.0)]

    @staticmethod
    def of(bodies: list[Body]) -> _Surface:
        skin = skin_of(bodies)
        flats: list[_Flat] = []
        curved_names: set[str] = set()
        # Which of `flats` each face of the skin is, or -1.
        number = np.full(len(skin.faces), -1, dtype=np.int64)
        for i, held in enumerate(skin.faces):
            names = bodies[held.body].names.names_of(held.face)
            plane = plane_of(held.face)
            if plane is None:
                curved_names.update(names)
                continue
            normal = _snapped(outward_normal(held.face, plane))
            number[i] = len(flats)
            flats.append(_Flat(normal, _dot(_origin(plane), normal), *_spread(held.face), names))
        corners = skin.points[skin.corners]
        across = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
        length = np.sqrt((across * across).sum(axis=1))
        flat_of = number[skin.face_of]
        # A flat face gives its triangles its own normal, a curved one theirs.
        normals = np.where((flat_of >= 0)[:, None], skin.normals[skin.corners[:, 0]],
                           across / np.where(length == 0.0, 1.0, length)[:, None])
        return _Surface(skin, corners, normals, length / 2.0, flat_of, flats, curved_names)


def _spread(face: TopoDS_Face) -> tuple[float, Vec, tuple[float, float, float, float, float, float]]:
    """The area of `face`, its middle and its second moments about it."""
    props = area_of(face)
    at = props.CentreOfMass()
    # The kernel gives the tensor of inertia: about X it holds yy + zz, and
    # beside the diagonal it holds the products with their sign turned.
    inertia = props.MatrixOfInertia()
    x, y, z = (inertia.Value(i, i) for i in (1, 2, 3))
    half = (x + y + z) / 2.0
    return props.Mass(), (at.X(), at.Y(), at.Z()), (
        half - x, half - y, half - z,
        -inertia.Value(1, 2), -inertia.Value(1, 3), -inertia.Value(2, 3))


@dataclass(frozen=True)
class Unsupported:
    """The limits of what prints without support, as the checks take them."""

    hang: Hang
    max_d_mm: float
    max_span_mm: float

    @staticmethod
    def of(spec: dict[str, Any]) -> Unsupported:
        """The limits of an `orientations` query."""
        deg, ledge, rim, gap, d, span = (float(spec[key]) for key in LIMITS)
        return Unsupported(Hang(deg, ledge, rim, gap), d, span)


# The limits an `orientations` query takes.
LIMITS = ("max_deg", "max_ledge_mm", "max_rim_mm", "min_gap_mm", "max_d_mm", "max_span_mm")


def orientations_request(spec: dict[str, Any]) -> str | None:
    """Why an `orientations` query is not one, or None."""
    if set(spec) - {"face"} != {"what", *LIMITS}:
        return f"orientations takes {', '.join(LIMITS)}, and may take a face"
    if "face" in spec and not isinstance(spec["face"], str):
        return "face is the name of a face"
    for key in LIMITS:
        limit = spec[key]
        if isinstance(limit, bool) or not isinstance(limit, (int, float)) \
                or not math.isfinite(limit) or limit < 0:
            return f"{key} is a finite number of at least 0"
    if not 0 < spec["max_deg"] < 90:
        return "max_deg is a number above 0 and below 90"
    return None


def orientations(state: Replay, limits: Unsupported, face: str | None = None) -> dict[str, Any]:
    """The ways to lay the part down, each measured, with the part's volume
    and its box as modeled. With `face`, only the way that lays the part on
    it. Raises `Lost` when it cannot lie there."""
    bodies = [body for _, body in sorted(state.bodies.items())]
    surface = _Surface.of(bodies)
    low, high = box_of(bodies)
    size = [b - a for a, b in zip(low, high, strict=True)]
    found = []
    if face is not None:
        up = up_of(state, {"face": face})
        corner, far = box_of([turned(body, up) for body in bodies])
        around = [b - a for a, b in zip(corner, far, strict=True)]
        axis = next((name for name, way in AXES.items() if way == up), None)
        found.append(_measured(surface, up, axis, _seat(surface, up, corner[2]), around,
                               corner[2], limits))
    for axis, up in AXES.items() if face is None else ():
        # The box of a part turned by quarters is its box as modeled, turned.
        lowest = min(_dot(low, up), _dot(high, up))
        rows = rotation(up)
        around = [abs(_dot(row, size)) for row in rows]
        found.append(_measured(surface, up, axis, _seat(surface, up, lowest), around,
                               lowest, limits))
    for up, seat in _face_ways(surface) if face is None else ():
        corner, far = box_of([turned(body, up) for body in bodies])
        # The mesh said that nothing reaches past the face; the exact box
        # has the last word, as it has for a request's own face.
        if seat.height - corner[2] > REACH_MM:
            continue
        around = [b - a for a, b in zip(corner, far, strict=True)]
        found.append(_measured(surface, up, None, seat, around, corner[2], limits))
    volume = 0.0
    for body in bodies:
        volume += volume_of(body.shape).Mass()
    return {"orientations": found, "volume_mm3": _rounded(volume),
            "size_mm": [_rounded(side) for side in size]}


@dataclass(frozen=True)
class _Seat:
    """What a part lies on: the flat faces at one height that face down."""

    height: float
    area: float
    # How wide they are at the narrowest, all taken together.
    foot: float
    # The name that lays the part on them; None when no feature named one.
    face: str | None


def _seat(surface: _Surface, up: Vec, height: float) -> _Seat:
    """The flat faces that face down with `up` up, `height` along it."""
    under = [flat for flat in surface.flats
             if _dot(flat.normal, up) <= -1.0 + STRAIGHT
             and abs(flat.offset + height) <= REACH_MM]
    return _Seat(height, sum(flat.area for flat in under), _foot(under, up), _name(surface, under))


def _foot(under: list[_Flat], up: Vec) -> float:
    """The short side of the rectangle that tips as easily as the faces
    `under` together: of the same area and the same least second moment."""
    area = sum(flat.area for flat in under)
    if area <= 0.0:
        return 0.0
    # Two directions of the plate, and each face's middle along them.
    along = rotation(up)[:2]
    places = [[_dot(flat.middle, way) for way in along] for flat in under]
    middle = [sum(flat.area * place[i] for flat, place in zip(under, places, strict=True)) / area
              for i in (0, 1)]

    def moment(i: int, j: int) -> float:
        a, b = along[i], along[j]
        total = 0.0
        for flat, place in zip(under, places, strict=True):
            xx, yy, zz, xy, xz, yz = flat.moments
            total += (xx * a[0] * b[0] + yy * a[1] * b[1] + zz * a[2] * b[2]
                      + xy * (a[0] * b[1] + a[1] * b[0]) + xz * (a[0] * b[2] + a[2] * b[0])
                      + yz * (a[1] * b[2] + a[2] * b[1])
                      + flat.area * (place[i] - middle[i]) * (place[j] - middle[j]))
        return total

    u, v, uv = moment(0, 0), moment(1, 1), moment(0, 1)
    least = (u + v) / 2.0 - math.hypot((u - v) / 2.0, uv)
    return math.sqrt(12.0 * max(least, 0.0) / area)


def _name(surface: _Surface, under: list[_Flat]) -> str | None:
    """The name that lays the part on the flat faces `under`: the one that
    holds the most of them by area, then the one the fewest faces carry,
    then the first by name. A name that a curved face or a face turned
    another way carries too lays the part on nothing, and does not count."""
    if not under:
        return None
    counts: dict[str, int] = {}
    others = set(surface.curved_names)
    for flat, same in zip(surface.flats, surface.facing(under[0].normal), strict=True):
        for name in flat.names:
            counts[name] = counts.get(name, 0) + 1
            if not same:
                others.add(name)
    held: dict[str, float] = {}
    for flat in under:
        for name in flat.names:
            if name not in others:
                held[name] = held.get(name, 0.0) + flat.area
    return min(held, key=lambda n: (-_rounded(held[n]), counts[n], n), default=None)


def _face_ways(surface: _Surface) -> list[tuple[Vec, _Seat]]:
    """The named flat faces that can carry the part, besides those that face
    along an axis: each way once, the largest contact first, at most
    `MAX_FACES` of them."""
    points = surface.corners.reshape(-1, 3)
    ways: list[tuple[Vec, _Seat]] = []
    met = [flat.normal in AXES.values() for flat in surface.flats]
    for i, flat in enumerate(surface.flats):
        if met[i]:
            continue
        same = surface.facing(flat.normal)
        met = [a or b for a, b in zip(met, same, strict=True)]
        # Nothing of the part may lie past the outermost face that faces
        # this way.
        out = max(other.offset for other, yes in zip(surface.flats, same, strict=True) if yes)
        if float(_along(points, flat.normal).max()) > out + REACH_MM:
            continue
        up = _scaled(flat.normal, -1.0)
        seat = _seat(surface, up, -out)
        if seat.face is not None:
            ways.append((up, seat))
    ways.sort(key=lambda way: (-_rounded(way[1].area), way[1].face))
    return ways[:MAX_FACES]


def _along(points: np.ndarray, way: Sequence[float]) -> np.ndarray:
    """How far each of `points` lies along `way`. Written out, so that the
    sum's order, and with it the last bit, does not depend on the machine."""
    return points[..., 0] * way[0] + points[..., 1] * way[1] + points[..., 2] * way[2]


def _measured(surface: _Surface, up: Vec, axis: str | None, seat: _Seat, size: Sequence[float],
              lowest: float, limits: Unsupported) -> dict[str, Any]:
    """One way to lay the part down, with its measurements."""
    # Which flat faces lie on the plate, as the `overhang` check says it.
    on_plate = np.array(
        [_dot(flat.normal, up) <= -1.0 + STRAIGHT and abs(flat.offset + lowest) <= ON_PLATE_MM
         for flat in surface.flats] + [False])
    down = -_along(surface.normals, up)
    carried = on_plate[surface.flat_of]
    steep = (down > math.sin(math.radians(limits.hang.max_deg + ANGLE_SLACK_DEG))) & ~carried
    # A small hole, a short bridge or a narrow ledge hangs over too, but
    # prints by itself.
    roofs = roofs_of(surface.skin.turned(rotation(up)), lowest, limits.hang)
    needing = needing_support(roofs, limits.max_d_mm, limits.max_span_mm)
    propped = np.zeros(len(steep), dtype=bool)
    for roof in needing:
        own = roof.triangles
        # An island whose faces all lean less needs support where it starts
        # all the same.
        gentle = roof.kind == "island" and not steep[own].any()
        propped[own] |= down[own] > STRAIGHT if gentle else steep[own]
    # A step is as high as its layer times this, so it says how rough a
    # surface that leans comes out; a level one has no steps.
    lean = np.abs(down)
    rough = np.where(steep, 1.0, np.where(lean >= 1.0 - STRAIGHT, 0.0, lean))
    total = float(surface.areas.sum())
    entry: dict[str, Any] = {
        "up": [c + 0.0 for c in up],
        "size_mm": [_rounded(side) for side in size],
        "contact_mm2": _rounded(seat.area),
        "foot_mm": _rounded(seat.foot),
        "overhang_deg": _rounded(max([roofs.steepest_deg, *(roof.angle_deg for roof in needing)])),
        "support_mm3": _rounded(_support(surface, up, down, propped, lowest)),
        "rough_share": _rounded(float((surface.areas * rough).sum()) / total) if total else 0.0,
    }
    if max(size[0], size[1]) > LONG_MM:
        entry["reach_mm"] = reach_of([(surface.skin.points, surface.skin.deflection_mm)],
                                     rotation(up))
    if axis is not None:
        entry["axis"] = axis
    if seat.face is not None:
        entry["face"] = seat.face
    return entry


def _support(surface: _Surface, up: Vec, down: np.ndarray, steep: np.ndarray,
             lowest: float) -> float:
    """The volume, in mm³, between the `steep` triangles and what lies under
    them: the part's own surface or the plate at `lowest`.

    The part is cut into columns along `up`. Each column's middle meets the
    surface at some heights; from every steep one that faces down, the
    column holds support to the next one below, or to the plate. The rows
    and columns are half open, so a middle on the edge between two
    triangles meets one of them."""
    if not steep.any():
        return 0.0
    rows = rotation(up)
    x = _along(surface.corners, rows[0])
    y = _along(surface.corners, rows[1])
    z = _along(surface.corners, rows[2])
    left, front = float(x.min()), float(y.min())
    width, depth = float(x.max()) - left, float(y.max()) - front
    if width <= 0.0 or depth <= 0.0:
        return 0.0
    # A whole number of columns fills the outline each way.
    column = max(MIN_COLUMN_MM, math.sqrt(width * depth / COLUMNS))
    wide, deep = width / math.ceil(width / column), depth / math.ceil(depth / column)
    # A triangle on edge covers no column.
    seen = np.abs(down) > STRAIGHT
    x, y, z = (x[seen] - left) / wide, (y[seen] - front) / deep, z[seen]
    down, steep = down[seen], steep[seen]
    # The rows whose middle lines cross each triangle, one entry for each
    # pair of a triangle and a row.
    first = np.ceil(y.min(axis=1) - 0.5).astype(np.int64)
    tri, row = _runs(first, np.ceil(y.max(axis=1) - 0.5).astype(np.int64))
    line = row + 0.5
    # Where the line enters and leaves the triangle: two of its sides cross
    # it. A side is taken from its lower end, so the two triangles that
    # share it find the same point.
    start = np.full(len(tri), np.inf)
    end = np.full(len(tri), -np.inf)
    for a, b in ((0, 1), (1, 2), (2, 0)):
        ya, yb, xa, xb = y[tri, a], y[tri, b], x[tri, a], x[tri, b]
        swap = ya > yb
        ya, yb = np.where(swap, yb, ya), np.where(swap, ya, yb)
        xa, xb = np.where(swap, xb, xa), np.where(swap, xa, xb)
        crossed = (ya <= line) & (line < yb)
        at = xa[crossed] + (line[crossed] - ya[crossed]) / (yb[crossed] - ya[crossed]) \
            * (xb[crossed] - xa[crossed])
        start[crossed] = np.minimum(start[crossed], at)
        end[crossed] = np.maximum(end[crossed], at)
    crossed = start < end
    tri, row, start, end = tri[crossed], row[crossed], start[crossed], end[crossed]
    which, col = _runs(np.ceil(start - 0.5).astype(np.int64), np.ceil(end - 0.5).astype(np.int64))
    tri, row = tri[which], row[which]
    # The height of the triangle over the column's middle: its plane there,
    # kept within the triangle where it stands nearly on edge.
    normal = np.cross(np.stack([x[:, 1] - x[:, 0], y[:, 1] - y[:, 0], z[:, 1] - z[:, 0]], axis=1),
                      np.stack([x[:, 2] - x[:, 0], y[:, 2] - y[:, 0], z[:, 2] - z[:, 0]], axis=1))
    flat = normal[:, 2] == 0.0
    normal[flat] = (0.0, 0.0, 1.0)
    height = z[tri, 0] - (normal[tri, 0] * (col + 0.5 - x[tri, 0])
                          + normal[tri, 1] * (row + 0.5 - y[tri, 0])) / normal[tri, 2]
    height = np.clip(height, z.min(axis=1)[tri], z.max(axis=1)[tri])
    # Up each column in turn. At one height a surface that faces up comes
    # first, so bodies that touch leave no gap between them.
    order = np.lexsort((tri, down[tri] > 0.0, height, col, row))
    tri, row, col, height = tri[order], row[order], col[order], height[order]
    below = np.full(len(height), lowest)
    same = (row[1:] == row[:-1]) & (col[1:] == col[:-1])
    below[1:][same] = height[:-1][same]
    gap = np.maximum(height - below, 0.0)
    return float(gap[steep[tri]].sum()) * wide * deep


def _runs(first: np.ndarray, last: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Every whole number from `first` up to but not including `last`, for
    each pair of them: the pair's place in the arrays, and the number."""
    count = np.maximum(last - first, 0)
    which = np.repeat(np.arange(len(first)), count)
    ends = np.cumsum(count)
    return which, np.arange(len(which)) - np.repeat(ends - count, count) + first[which]


def _rounded(value: float) -> float:
    # Adding 0.0 turns a negative zero into zero.
    return round(float(value), DIGITS) + 0.0
