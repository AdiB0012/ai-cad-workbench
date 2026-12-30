"""STEP, STL, 3MF and OBJ files as reference bodies (F-700, F-704;
architecture, "Imported files").

An imported file stands beside the bodies of a part, as a bought component
does: it can be seen, picked and measured, and a sketch or a part can stand
on its flat faces. No feature changes it, and nothing that weighs, checks,
compares or exports the part meets it.

The project keeps the file itself, named by the SHA-256 of its bytes. So a
file never changes under its name, and the faces it has are numbered in the
order they stand in it: `motor.face[12]` is the same face as long as the
feature uses this file. A part's own faces have no such numbers, because a
rebuild makes them anew (F-106).

A file is read once and kept in memory. A part that holds one keeps only
where it stands, so an edit of the part neither reads nor copies it, and a
rebuild that asks nothing of it does not open it (NF-02).

What a file says in words, such as the names of its parts, is not read here
and reaches nobody (NF-12).
"""

from __future__ import annotations

import hashlib
import io
import math
import re
from collections import OrderedDict
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import numpy as np
from numpy.typing import NDArray
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_Transform,
)
from OCP.collections import Array1_double, Array1_gp_Pnt, Array1_int
from OCP.GC import GC_MakeArcOfCircle
from OCP.Geom import Geom_BSplineCurve
from OCP.gp import gp_Ax2, gp_Ax3, gp_Circ, gp_Cylinder, gp_Dir, gp_Pln, gp_Pnt, gp_Trsf
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry import cache, drawing, stl, triangles
from acw_geometry.bounds import box_of
from acw_geometry.mesh import Arrays, arrays, write_file
from acw_geometry.naming import Names, faces_of, subshapes
from acw_geometry.placing import frames

Floats = NDArray[np.float64]

STEP = "step"
# The formats that hold triangles and nothing else, by what reads them.
MESHES: dict[str, Callable[[bytes], Floats]] = {
    "stl": stl.read, "3mf": triangles.three_mf, "obj": triangles.obj}
FORMATS = (STEP, *MESHES)
FILE = re.compile(r"[0-9a-f]{64}\.([a-z0-9]{3,4})")

# The largest file that is read, in bytes, and the most faces a STEP file may
# have. A motor of a maker has some thousand; 20,000 take about 15 s to read
# and as long to draw.
MAX_BYTES = 64 * 1024 * 1024
MAX_FACES = 20_000
# The sizes a file may have where it stands, in mm.
SIZES_MM = (1e-3, 1e5)

# A box is taken to this many decimals of a millimetre: the kernel leaves it
# up to 1e-7 mm too large.
BOX_DECIMALS = 6

# The files kept in memory, the one used last at the end, and how large they
# may be together.
KEEP = 8
KEEP_BYTES = 2 * MAX_BYTES


class Unreadable(ValueError):
    """The file cannot be used; the text says why, without naming it. `why`
    says it in one word, from which the window makes the user's sentence:
    `broken`, `empty`, `large` for too many faces or curves, `size`, `locked`
    for a password, `binary` for a DXF file that is no text, or `missing`."""

    def __init__(self, text: str, why: str = "broken") -> None:
        super().__init__(text)
        self.why = why


# ---- Reading -----------------------------------------------------------------


@dataclass
class Loaded:
    """A file as it was read: its faces at the size they stand in the
    project, in the file's own frame."""

    shape: TopoDS_Shape
    faces: list[TopoDS_Face]
    low: Floats
    high: Floats
    solids: int
    # Whether its surfaces close round what they hold, so that a cut through
    # them has an inside.
    closed: bool
    # The triangles of a file of them, whose faces only say what they fit.
    meshed: stl.Meshed | None = None
    # The display mesh, once it was drawn.
    drawn: Arrays | None = None

    def mesh(self) -> Arrays:
        if self.drawn is None:
            self.drawn = arrays(self.shape)[1] if self.meshed is None else _drawn(self.meshed)
        return self.drawn


_loaded: OrderedDict[tuple[str, float], tuple[int, Loaded]] = OrderedDict()


def load(file: str, scale: float) -> Loaded:
    """The file named `file`, made `scale` times as large. It lies in one of
    the folders the running request names (`cache.set_files`)."""
    known = _loaded.get((file, scale))
    if known is not None:
        _loaded.move_to_end((file, scale))
        return known[1]
    data = bytes_of(file, FORMATS)
    made = _read(data, file.rsplit(".", 1)[1], scale)
    _loaded[file, scale] = (len(data), made)
    while len(_loaded) > KEEP or (len(_loaded) > 1
                                  and sum(size for size, _ in _loaded.values()) > KEEP_BYTES):
        _loaded.popitem(last=False)
    return made


def opened_step(file: str) -> Loaded:
    """The STEP file named `file` at its own size, for who reads it once: it
    is not kept in memory."""
    return _read(bytes_of(file, (STEP,)), STEP, 1.0)


def outlines(file: str, *, frame: bool) -> dict[str, Any]:
    """The closed outlines of the drawing named `file`, for a sketch
    (`drawing.outlines`)."""
    data = bytes_of(file, drawing.FORMATS)
    if len(data) > drawing.MAX_BYTES:
        raise Unreadable(f"the drawing is larger than {drawing.MAX_BYTES // 2**20} MB", "large")
    try:
        return drawing.outlines(drawing.read(data, file.rsplit(".", 1)[1]), frame=frame)
    except drawing.DrawingError as err:
        raise Unreadable(str(err), err.why) from err


def bytes_of(file: str, formats: tuple[str, ...]) -> bytes:
    """The bytes of `file`, which its name must match and which has one of
    `formats`. A copy that is not what its name says gives way to the next
    folder's: the user picked it again."""
    named = FILE.fullmatch(file)
    if named is None or named[1] not in formats:
        raise Unreadable("the file is not named by its hash")
    paths = [folder / file for folder in cache.files()]
    if not paths:
        raise Unreadable("the request names no folder with imported files")
    wrong = Unreadable("the file is not in the project's folder: import it again", "missing")
    for path in paths:
        try:
            if not path.is_file() or path.is_symlink():
                continue
            if path.stat().st_size > MAX_BYTES:
                wrong = Unreadable(f"the file is larger than {MAX_BYTES // 2**20} MB", "large")
                continue
            data = path.read_bytes()
        except OSError as err:
            wrong = Unreadable("the file in the project's folder cannot be read: "
                               f"{err.strerror or type(err).__name__}")
            continue
        if hashlib.sha256(data).hexdigest() == file.split(".", 1)[0]:
            return data
        wrong = Unreadable("the file in the project's folder is not the one that was imported: "
                           "import it again", "missing")
    raise wrong


def _read(data: bytes, file_format: str, scale: float) -> Loaded:
    if not (math.isfinite(scale) and scale > 0):
        raise Unreadable("a scale is a number above zero")
    made = _step(data, scale) if file_format == STEP else _mesh(data, file_format, scale)
    size = float((made.high - made.low).max())
    if not SIZES_MM[0] <= size <= SIZES_MM[1]:
        raise Unreadable(f"it would be {size:.3g} mm large, and the app takes "
                         f"{SIZES_MM[0]:g} to {SIZES_MM[1]:,.0f} mm: check its unit and its scale",
                         "size")
    return made


def _step(data: bytes, scale: float) -> Loaded:
    """The surfaces of a STEP file, in mm whatever unit it is in."""
    reader = STEPControl_Reader()
    # From memory: the kernel's messages then name no path (NF-13).
    if reader.ReadStream("import", io.BytesIO(data)) != IFSelect_RetDone:
        raise Unreadable("it is no STEP file, or it is broken")
    reader.SetSystemLengthUnit(1.0)
    if reader.TransferRoots() == 0:
        raise Unreadable("the STEP file holds no shape", "empty")
    shape = reader.OneShape()
    count = 0 if shape is None or shape.IsNull() else len(faces_of(shape))
    if count == 0:
        raise Unreadable("the STEP file holds no surface", "empty")
    if count > MAX_FACES:
        raise Unreadable(f"the STEP file has {count:,} faces, and the most is {MAX_FACES:,}: "
                         "export the parts you need by themselves", "large")
    if scale != 1.0:
        larger = gp_Trsf()
        larger.SetScale(gp_Pnt(), scale)
        shape = BRepBuilderAPI_Transform(shape, larger, True).Shape()
    box = box_of([shape])
    if box.IsVoid():
        raise Unreadable("the STEP file holds no surface", "empty")
    low, high = box.CornerMin(), box.CornerMax()
    return Loaded(shape, faces_of(shape), _round(low.X(), low.Y(), low.Z()),
                  _round(high.X(), high.Y(), high.Z()), len(subshapes(shape, TopAbs_SOLID)),
                  _closed(shape))


def _closed(shape: TopoDS_Shape) -> bool:
    """Whether each face lies in a shell that leaves no edge open."""
    shells = subshapes(shape, TopAbs_SHELL)
    held = sum(len(faces_of(shell)) for shell in shells)
    return held >= len(faces_of(shape)) and all(BRep_Tool.IsClosed_s(shell) for shell in shells)


def _round(*point: float) -> Floats:
    return np.round(np.array(point, dtype=np.float64), BOX_DECIMALS) + 0.0


def _mesh(data: bytes, file_format: str, scale: float) -> Loaded:
    """The faces of a file of triangles. A flat one is a piece of its plane,
    and a round one of its cylinder, so what asks for a plane, an axis or a
    radius finds it. Where they end is up to the triangles. A free face has no
    surface at all."""
    try:
        found = stl.meshed(MESHES[file_format](data), scale)
    except stl.StlError as err:
        raise Unreadable(str(err), err.why) from err
    faces = [_face(fit, found.corners(i)) for i, fit in enumerate(found.fits)]
    builder = BRep_Builder()
    whole = TopoDS_Compound()
    builder.MakeCompound(whole)
    for face in faces:
        builder.Add(whole, face)
    used = found.points[np.unique(found.triangles)]
    return Loaded(whole, faces, _round(*used.min(axis=0)), _round(*used.max(axis=0)), 0,
                  not found.open, found)


def _direction(way: Floats) -> gp_Dir:
    return gp_Dir(*map(float, way))


def _point(at: Floats) -> gp_Pnt:
    return gp_Pnt(*map(float, at))


def _face(fit: stl.Fit | None, corners: Floats) -> TopoDS_Face:
    """A face that says what the triangles `corners` fit."""
    if fit is None:
        free = TopoDS_Face()
        BRep_Builder().MakeFace(free)
        return free
    axes = gp_Ax3(_point(fit.point), _direction(fit.way))
    away = corners.reshape(-1, 3) - fit.point
    x, y, z = (away @ (d.X(), d.Y(), d.Z())
               for d in (axes.XDirection(), axes.YDirection(), axes.Direction()))
    if fit.kind == "plane":
        return BRepBuilderAPI_MakeFace(gp_Pln(axes), float(x.min()), float(x.max()),
                                       float(y.min()), float(y.max())).Face()
    start, turn = _turned(np.arctan2(y, x))
    face = BRepBuilderAPI_MakeFace(gp_Cylinder(axes, fit.radius), start, start + turn,
                                   float(z.min()), float(z.max())).Face()
    return TopoDS.Face(face.Reversed()) if fit.hollow else face


def _turned(angles: Floats) -> tuple[float, float]:
    """Where a round face starts, and how far round it goes: all but the
    widest gap between its corners. A gap as wide as its strips is none."""
    around = np.unique(np.round(angles, 9))
    gaps = np.diff(np.append(around, around[0] + math.tau))
    widest = int(np.argmax(gaps))
    if gaps[widest] <= stl.SMOOTH_RAD * 1.05:
        return 0.0, math.tau
    start = float(around[(widest + 1) % len(around)])
    return start, math.tau - float(gaps[widest])


# ---- Drawing -----------------------------------------------------------------


def _drawn(found: stl.Meshed) -> Arrays:
    """The display mesh of a file of triangles: its own, with each face's
    vertices apart. A flat face has one normal, a round one the way out from
    its axis, and a free one the mean of the triangles at each vertex."""
    face_of = np.repeat(np.arange(found.faces), np.diff(found.starts))
    pairs = np.column_stack([np.repeat(face_of, 3), found.triangles.reshape(-1)])
    apart, place = np.unique(pairs, axis=0, return_inverse=True)
    owner, vertex = apart.T
    positions = found.points[vertex]
    p = found.points[found.triangles]
    cross = np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])
    at = place.reshape(-1)
    normals = np.column_stack([np.bincount(at, weights=np.repeat(cross[:, i], 3),
                                           minlength=len(apart)) for i in range(3)])
    normals /= np.maximum(np.linalg.norm(normals, axis=1), 1e-300)[:, None]
    ends = [*np.searchsorted(owner, np.arange(found.faces + 1)).tolist()]
    for i, fit in enumerate(found.fits):
        if fit is not None and fit.kind == "cylinder":
            some = slice(ends[i], ends[i + 1])
            out = positions[some] - fit.point
            out -= np.outer(out @ fit.way, fit.way)
            normals[some] = out / np.linalg.norm(out, axis=1)[:, None] * (-1 if fit.hollow else 1)
    lines = [found.points[border.line] for border in found.borders]
    starts = np.cumsum([0, *(len(line) for line in lines)]).tolist()
    return Arrays(positions=positions, normals=normals, triangles=at.reshape(-1, 3),
                  face_start=found.starts.tolist(),
                  edges=[border.faces for border in found.borders],
                  edge_smooth=[int(border.smooth) for border in found.borders],
                  edge_start=starts, points=np.concatenate([np.empty((0, 3)), *lines]))


# ---- Standing in a part ------------------------------------------------------

# The axis of the file that points out of the plane it stands on, with the one
# that then runs along the plane's first axis.
UP: dict[str, tuple[tuple[int, int, int], tuple[int, int, int]]] = {
    "+Z": ((0, 0, 1), (1, 0, 0)),
    "-Z": ((0, 0, -1), (1, 0, 0)),
    "+Y": ((0, 1, 0), (1, 0, 0)),
    "-Y": ((0, -1, 0), (1, 0, 0)),
    "+X": ((1, 0, 0), (0, 1, 0)),
    "-X": ((-1, 0, 0), (0, 1, 0)),
}
# What of the file lies at the point it stands on: its own origin, or the
# middle of its underside.
ORIGINS = ("file", "base")


@dataclass(frozen=True)
class Stands:
    """Where a feature puts a file: the point, the way out of the plane and
    the plane's first axis, turned."""

    feature: str
    file: str
    scale: float
    up: str
    origin: str
    at: tuple[float, ...]
    out: tuple[float, ...]
    along: tuple[float, ...]

    def plain(self) -> dict[str, Any]:
        """It as JSON, which `Stands(**plain)` takes back."""
        return {name: list(value) if isinstance(value, tuple) else value
                for name, value in vars(self).items()}

    @classmethod
    def of(cls, plain: dict[str, Any]) -> Stands:
        return cls(**{name: tuple(value) if isinstance(value, list) else value
                      for name, value in plain.items()})

    def body(self) -> Import:
        """The file where it stands. It is read now, if it was not yet."""
        known = _stood.get(self)
        if known is None:
            known = _stood[self] = Import(self, load(self.file, self.scale))
        _stood.move_to_end(self)
        while len(_stood) > KEEP:
            _stood.popitem(last=False)
        return known


_stood: OrderedDict[Stands, Import] = OrderedDict()


def forget() -> None:
    """Drop every file kept in memory."""
    _loaded.clear()
    _stood.clear()


@dataclass
class Import:
    """An imported file where it stands in a part, with the names of its
    faces."""

    stands: Stands
    loaded: Loaded
    move: gp_Trsf = field(init=False)
    shape: TopoDS_Shape = field(init=False)
    names: Names = field(init=False)
    _described: dict[str, Any] | None = None
    _lines: dict[tuple[int, int], list[TopoDS_Edge]] = field(default_factory=dict)

    def __post_init__(self) -> None:
        up, along = UP[self.stands.up]
        low, high = self.loaded.low, self.loaded.high
        origin = np.zeros(3)
        if self.stands.origin == "base":
            origin = (low + high) / 2
            i = next(i for i, c in enumerate(up) if c)
            origin[i] = low[i] if up[i] > 0 else high[i]
        self.move = gp_Trsf()
        self.move.SetDisplacement(
            gp_Ax3(_point(origin), gp_Dir(*up), gp_Dir(*along)),
            gp_Ax3(gp_Pnt(*self.stands.at), gp_Dir(*self.stands.out),
                   gp_Dir(*self.stands.along)))
        place = TopLoc_Location(self.move)
        self.shape = self.loaded.shape.Moved(place)
        self.names = Names()
        # In the order of the file, straight into the list: nothing else has
        # one of these names.
        self.names.faces = {self.name(i): [TopoDS.Face(face)]
                            for i, face in enumerate(faces_of(self.shape))}

    def name(self, face: int) -> str:
        return f"{self.stands.feature}.face[{face + 1}]"

    def number(self, name: str) -> int | None:
        """Which face of the file `name` is, from 0; None when it is none."""
        if name not in self.names.faces:
            return None
        return int(name.rsplit("[", 1)[1][:-1]) - 1

    def triangles(self, faces: list[int]) -> Floats | None:
        """The triangles of an STL file's `faces` where they stand; None for
        a STEP file, whose faces are exact."""
        meshed = self.loaded.meshed
        if meshed is None:
            return None
        corners = np.concatenate([meshed.corners(i) for i in faces])
        return moved(corners, self.move)

    def whole(self) -> Floats:
        """All its triangles where it stands: an STL file's own, and those
        that a STEP file is drawn with."""
        mesh = self.loaded.mesh()
        return moved(mesh.positions[mesh.triangles], self.move)

    def edges(self, one: str, other: str) -> list[TopoDS_Edge]:
        """The lines between two faces of an STL file, each as the straight
        line, the circle or the row of lines its points lie on."""
        meshed = self.loaded.meshed
        a, b = self.number(one), self.number(other)
        if meshed is None or a is None or b is None:
            return []
        pair = (min(a, b), max(a, b))
        if pair not in self._lines:
            self._lines[pair] = [edge_through(moved(meshed.points[border.line], self.move))
                                 for border in meshed.borders if border.faces == pair]
        return self._lines[pair]

    def box(self) -> dict[str, list[float]]:
        """The box round it where it stands."""
        if self.loaded.meshed is None:
            box = box_of([self.shape])
            low, high = box.CornerMin(), box.CornerMax()
            return _box(_round(low.X(), low.Y(), low.Z()), _round(high.X(), high.Y(), high.Z()))
        points = moved(self.loaded.meshed.points[np.unique(self.loaded.meshed.triangles)],
                       self.move)
        return _box(_round(*points.min(axis=0)), _round(*points.max(axis=0)))

    def described(self, folder: Path | None) -> dict[str, Any]:
        """What a rebuild says of it, with its display mesh in `folder`."""
        if self._described is None:
            self._described = {
                "imported": True, "bbox_mm": self.box(), "solids": self.loaded.solids,
                "faces": len(self.names.faces), "names": self.names.counts(),
                "frames": frames(self.names),
            }
        if folder is None:
            return dict(self._described)
        try:
            mesh = self.loaded.mesh().moved(self.move)
            handle = write_file(mesh.packed(), folder, ".bin")
        except OSError as err:
            return {**self._described, "mesh_error": "the mesh could not be written: "
                    f"{err.strerror or type(err).__name__}"}
        except MemoryError:
            raise
        except Exception as err:  # noqa: BLE001 - a view never stops a rebuild
            return {**self._described,
                    "mesh_error": f"the mesh could not be made: {type(err).__name__}"}
        return {**self._described, "mesh": {
            "handle": handle, "triangles": len(mesh.triangles),
            "faces": [[name] for name in self.names.faces],
            **({} if self.loaded.closed else {"open": True}),
            "edges": [list(pair) for pair in mesh.edges]}}


def _box(low: Floats, high: Floats) -> dict[str, list[float]]:
    return {"min": low.tolist(), "max": high.tolist(), "size": (high - low).tolist()}


def moved(points: Floats, to: gp_Trsf) -> Floats:
    """`points`, in lists of any depth, moved and turned by `to`."""
    rows = np.array([[to.Value(i, j) for j in range(1, 5)] for i in range(1, 4)])
    return np.stack([points[..., 0] * row[0] + points[..., 1] * row[1] + points[..., 2] * row[2]
                     + row[3] for row in rows], axis=-1)


def edge_through(line: Floats) -> TopoDS_Edge:
    """The line through the points `line` of a border or of a cut: straight, an
    arc, a circle, or a row of straight lines."""
    reach = float(np.linalg.norm(line - line[0], axis=1).max())
    limit = max(stl.FIT_MM, stl.FIT_SHARE * reach)
    closed = bool((line[0] == line[-1]).all())
    if not closed:
        way = line[-1] - line[0]
        way = way / np.linalg.norm(way)
        off = line - line[0]
        along = off @ way
        if np.linalg.norm(off - np.outer(along, way), axis=1).max() <= limit \
                and (np.diff(along) > 0).all():
            return BRepBuilderAPI_MakeEdge(_point(line[0]), _point(line[-1])).Edge()
    circle = _circle(line, closed, limit)
    if circle is not None:
        return circle
    # A row of straight lines, as one curve.
    count = len(line)
    poles, knots, turns = Array1_gp_Pnt(1, count), Array1_double(1, count), Array1_int(1, count)
    at = np.append(0.0, np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1)))
    for i in range(count):
        poles.SetValue(i + 1, _point(line[i]))
        knots.SetValue(i + 1, float(at[i]))
        turns.SetValue(i + 1, 2 if i in (0, count - 1) else 1)
    return BRepBuilderAPI_MakeEdge(Geom_BSplineCurve(poles, knots, turns, 1)).Edge()


def _circle(line: Floats, closed: bool, limit: float) -> TopoDS_Edge | None:
    """The circle or the arc through the points of `line`, or None."""
    points = line[:-1] if closed else line
    if len(points) < 5:
        return None
    middle = points.mean(axis=0)
    _, _, rows = np.linalg.svd(points - middle, full_matrices=False)
    normal = rows[2]
    if np.abs((points - middle) @ normal).max() > limit:
        return None
    u, v = (points - middle) @ rows[0], (points - middle) @ rows[1]
    (cu, cv, c), *_ = np.linalg.lstsq(np.column_stack([2 * u, 2 * v, np.ones(len(u))]),
                                      u * u + v * v, rcond=None)
    square = c + cu * cu + cv * cv
    if square <= 0:
        return None
    radius = math.sqrt(square)
    if np.abs(np.hypot(u - cu, v - cv) - radius).max() > max(stl.FIT_MM, stl.FIT_SHARE * radius):
        return None
    circle = gp_Circ(gp_Ax2(_point(middle + cu * rows[0] + cv * rows[1]), _direction(normal)),
                     radius)
    if closed:
        return BRepBuilderAPI_MakeEdge(circle).Edge()
    start, half, end = (_point(points[i]) for i in (0, len(points) // 2, -1))
    made = GC_MakeArcOfCircle(start, half, end)
    return BRepBuilderAPI_MakeEdge(made.Value()).Edge() if made.IsDone() else None


# ---- The request -------------------------------------------------------------


def look(params: dict[str, Any], folder: Path | None) -> dict[str, Any]:
    """What a file holds, for the form that imports it: its size, how many
    solids and faces it has, and its display mesh in its own frame."""
    loaded = load(params["file"], params.get("scale", 1.0))
    mesh = loaded.mesh()
    result: dict[str, Any] = {
        "bbox_mm": _box(loaded.low, loaded.high), "solids": loaded.solids,
        "faces": len(loaded.faces), "triangles": len(mesh.triangles),
    }
    if folder is not None:
        result["mesh"] = write_file(mesh.packed(), folder, ".bin")
    return result
