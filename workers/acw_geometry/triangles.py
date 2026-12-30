"""3MF and OBJ files: their triangles, as `stl` reads those of an STL file
(F-700; architecture, "Imported files").

A 3MF file is a ZIP folder with parts of XML. It says its unit, so its
triangles are in millimetres here. An OBJ file is text and says none. What a
file says of colours, materials and prints is not read, and neither are its
names (NF-12).
"""

from __future__ import annotations

import io
import math
import posixpath
import zipfile
from collections.abc import Callable
from dataclasses import dataclass, field
from xml.parsers import expat

import numpy as np

from acw_geometry.stl import MAX_TRIANGLES, Floats, StlError, too_many

# The most bytes the parts of a 3MF file may have once they are unpacked:
# some times what the most triangles take.
MAX_UNPACKED = 512 * 1024 * 1024
# How deep the objects of a 3MF file may be made of other objects.
MAX_DEPTH = 32
# The most copies of objects in one file.
MAX_COPIES = 10_000

UNITS_MM = {"micron": 1e-3, "millimeter": 1.0, "centimeter": 10.0, "inch": 25.4, "foot": 304.8,
            "meter": 1000.0}
MODEL = "/3dmodel"
RELATIONS = "_rels/.rels"


# ---- 3MF ---------------------------------------------------------------------


@dataclass
class Object:
    """An object of a 3MF file: triangles, or other objects."""

    vertices: list[float] = field(default_factory=list)
    triangles: list[int] = field(default_factory=list)
    # The part and the number of each object it is made of, and where that one
    # stands.
    parts: list[tuple[str, str, Floats]] = field(default_factory=list)


@dataclass
class Model:
    unit: float
    objects: dict[str, Object] = field(default_factory=dict)
    items: list[tuple[str, str, Floats]] = field(default_factory=list)


def _xml(data: bytes, start: Callable[[str, dict[str, str]], None]) -> None:
    """Hands each element of `data` to `start`, by its name without the
    namespace."""
    parser = expat.ParserCreate()

    def begin(name: str, attributes: dict[str, str]) -> None:
        start(name.rpartition(":")[2], attributes)

    def named(*_: object) -> None:
        raise StlError("it defines names, which a 3MF file does not")

    parser.StartElementHandler = begin
    parser.EntityDeclHandler = named
    try:
        parser.Parse(data, True)
    except expat.ExpatError as err:
        raise StlError("a part of the 3MF file is broken") from err


def _placed(text: str | None) -> Floats:
    """The four rows of a transform, the last of which moves."""
    if text is None:
        return np.eye(4, 3)
    numbers = [float(word) for word in text.split()]
    if len(numbers) != 12 or not all(map(math.isfinite, numbers)):
        raise StlError("a transform in the 3MF file cannot be read")
    return np.array(numbers).reshape(4, 3)


class Package:
    """The parts of a 3MF file, each read when it is asked for."""

    def __init__(self, data: bytes) -> None:
        try:
            self.files = zipfile.ZipFile(io.BytesIO(data))
        except zipfile.BadZipFile as err:
            raise StlError("it is no 3MF file, or it is broken") from err
        self.left = MAX_UNPACKED
        self.names = {name.lower(): name for name in self.files.namelist()}
        self.models: dict[str, Model] = {}
        self.triangles = 0

    def part(self, name: str) -> bytes:
        """The bytes of a part. As many are unpacked as are allowed, whatever
        the file says of their number."""
        stored = self.names.get(name.lstrip("/").lower())
        if stored is None:
            raise StlError("a part of the 3MF file is missing")
        try:
            with self.files.open(stored) as part:
                data = part.read(self.left + 1)
        except (zipfile.BadZipFile, NotImplementedError, RuntimeError, EOFError, OSError) as err:
            raise StlError("a part of the 3MF file cannot be unpacked") from err
        self.left -= len(data)
        if self.left < 0:
            raise StlError("the 3MF file is too large once it is unpacked", "large")
        return data

    def first(self) -> str:
        """The name of the part that says what is built."""
        found: list[str] = []

        def start(name: str, attributes: dict[str, str]) -> None:
            if name == "Relationship" and attributes.get("Type", "").endswith(MODEL):
                found.append(attributes.get("Target", ""))

        _xml(self.part(RELATIONS), start)
        if not found:
            raise StlError("the 3MF file names no model")
        return posixpath.normpath("/" + found[0].lstrip("/"))

    def model(self, name: str) -> Model:
        """What the part `name` holds."""
        key = name.lower()
        if key not in self.models:
            self.models[key] = self._model(name)
        return self.models[key]

    def _model(self, name: str) -> Model:
        model = Model(1.0)
        current = Object()

        def place(attributes: dict[str, str]) -> tuple[str, str, Floats]:
            # Another part may hold the object (the production extension, as
            # in the projects of Bambu Studio).
            path = next((value for key, value in attributes.items()
                         if key.rpartition(":")[2] == "path"), name)
            return path, attributes.get("objectid", ""), _placed(attributes.get("transform"))

        def start(tag: str, attributes: dict[str, str]) -> None:
            nonlocal current
            if tag == "vertex":
                current.vertices += (float(attributes["x"]), float(attributes["y"]),
                                     float(attributes["z"]))
            elif tag == "triangle":
                self.triangles += 1
                if self.triangles > MAX_TRIANGLES:
                    raise StlError(f"it has more than {MAX_TRIANGLES:,} triangles: make the mesh "
                                   "coarser first", "large")
                current.triangles += (int(attributes["v1"]), int(attributes["v2"]),
                                      int(attributes["v3"]))
            elif tag == "object":
                current = Object()
                # Supports are made for the printer.
                if attributes.get("type", "model") not in ("support", "solidsupport"):
                    model.objects[attributes.get("id", "")] = current
            elif tag == "component":
                current.parts.append(place(attributes))
            elif tag == "item":
                model.items.append(place(attributes))
            elif tag == "model":
                model.unit = UNITS_MM.get(attributes.get("unit", "millimeter"), 0.0)

        try:
            _xml(self.part(name), start)
        except StlError:
            raise
        except (KeyError, ValueError) as err:
            raise StlError("a number in the 3MF file cannot be read") from err
        if not model.unit:
            raise StlError("the 3MF file has a unit that does not exist")
        return model


def three_mf(data: bytes) -> Floats:
    """The triangles of what a 3MF file builds, in mm."""
    package = Package(data)
    name = package.first()
    model = package.model(name)
    found: list[Floats] = []
    count = copies = 0

    def build(part: str, number: str, place: Floats, depth: int) -> None:
        nonlocal count, copies
        copies += 1
        if depth > MAX_DEPTH or copies > MAX_COPIES:
            raise StlError("the objects of the 3MF file lie too deep in each other, or are too "
                           "many", "large")
        made = package.model(part).objects.get(number)
        if made is None:
            return
        if made.triangles:
            count += len(made.triangles) // 3
            if count > MAX_TRIANGLES:
                raise StlError(too_many(count), "large")
            points = np.array(made.vertices, dtype=np.float64).reshape(-1, 3)
            corners = np.array(made.triangles, dtype=np.int64).reshape(-1, 3)
            if corners.min() < 0 or corners.max() >= len(points):
                raise StlError("a triangle of the 3MF file has a corner that does not exist")
            placed = (points @ place[:3] + place[3])[corners]
            # A mirrored copy would be inside out.
            found.append(placed[:, ::-1] if np.linalg.det(place[:3]) < 0 else placed)
        for inner, of, where in made.parts:
            build(inner, of, np.vstack([where[:3] @ place[:3], where[3] @ place[:3] + place[3]]),
                  depth + 1)

    for part, number, place in model.items:
        build(part, number, place, 0)
    if not found:
        raise StlError("the 3MF file builds nothing", "empty")
    return _sound(np.concatenate(found) * model.unit)


# ---- OBJ ---------------------------------------------------------------------


def obj(data: bytes) -> Floats:
    """The triangles of an OBJ file, at the size of its numbers. A face with
    more corners is cut into triangles."""
    points: list[tuple[float, float, float]] = []
    triangles: list[tuple[int, int, int]] = []
    try:
        for line in data.replace(b"\\\n", b" ").replace(b"\\\r\n", b" ").splitlines():
            words = line.split()
            if not words:
                continue
            if words[0] == b"v":
                points.append((float(words[1]), float(words[2]), float(words[3])))
                if len(points) > 3 * MAX_TRIANGLES:
                    raise StlError("it has too many points", "large")
            elif words[0] == b"f":
                corners = [int(word.split(b"/", 1)[0]) for word in words[1:]]
                # A number below zero counts back from the last point so far.
                corners = [n - 1 if n > 0 else len(points) + n for n in corners]
                if len(corners) < 3 or min(corners) < 0 or max(corners) >= len(points):
                    raise StlError("a face of the OBJ file has a corner that does not exist")
                triangles += (_fan(corners) if len(corners) < 4
                              else _cut(corners, [points[n] for n in corners]))
                if len(triangles) > MAX_TRIANGLES:
                    raise StlError(f"it has more than {MAX_TRIANGLES:,} triangles: make the mesh "
                                   "coarser first", "large")
    except StlError:
        raise
    except (ValueError, IndexError) as err:
        raise StlError("a number in the OBJ file cannot be read") from err
    if not triangles:
        raise StlError("the OBJ file holds no faces", "empty")
    return _sound(np.array(points, dtype=np.float64)[np.array(triangles, dtype=np.int64)])


def _fan(corners: list[int]) -> list[tuple[int, int, int]]:
    return [(corners[0], b, c) for b, c in zip(corners[1:], corners[2:], strict=False)]


def _cut(corners: list[int], points: list[tuple[float, float, float]],
         ) -> list[tuple[int, int, int]]:
    """A flat face with four corners or more as triangles that do not
    overlap. All its corners stand out where it is convex, and then they are
    a fan; otherwise corners that stand out are cut off one by one."""
    p = np.array(points)
    ahead = np.roll(p, -1, axis=0)
    normal = np.cross(p, ahead).sum(axis=0)
    turns = np.cross(p - np.roll(p, 1, axis=0), ahead - p) @ normal
    if (turns >= 0).all() or len(corners) > 1000:
        return _fan(corners)
    ring = list(range(len(corners)))
    made: list[tuple[int, int, int]] = []
    while len(ring) > 3:
        for n in range(len(ring)):
            i, j, k = ring[n - 1], ring[n], ring[(n + 1) % len(ring)]
            if np.cross(p[j] - p[i], p[k] - p[j]) @ normal <= 0:
                continue
            others = p[[m for m in ring if m not in (i, j, k)]]
            within = [np.cross(p[b] - p[a], others - p[a]) @ normal >= 0
                      for a, b in ((i, j), (j, k), (k, i))]
            if not np.logical_and.reduce(within).any():
                made.append((corners[i], corners[j], corners[k]))
                del ring[n]
                break
        else:
            break
    return made + _fan([corners[n] for n in ring])


def _sound(triangles: Floats) -> Floats:
    if not np.isfinite(triangles).all():
        raise StlError("a corner of a triangle has no place")
    return triangles
