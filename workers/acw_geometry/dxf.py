"""DXF files: the curves drawn in their model space (F-701; architecture,
"Outlines from drawings").

A DXF file is a list of pairs, a number that says what follows and a value,
one on each line. This reader takes the lines, polylines, arcs, circles,
ellipses and splines, and the blocks that hold them, from a text file of any
release. It bounds how much a small file can grow by blocks in blocks.

It is no library: the one at hand, ezdxf, looks through the computer's fonts
and writes to the user's home folder when it is loaded.
"""

from __future__ import annotations

import cmath
import math
from collections.abc import Iterator
from dataclasses import dataclass, field

from acw_geometry.drawing import MAX_DEPTH, MAX_READ, DrawingError, Raw, too_much
from acw_geometry.drawing_curves import Arc, Cubic, Curve, Line, Matrix, cubics, through, whole
from acw_geometry.drawing_loops import Strand

BINARY = b"AutoCAD Binary DXF"
# The most entities that are looked at, copies of blocks included.
MAX_ENTITIES = 200_000
# The highest degree a spline may have.
MAX_DEGREE = 11

# What `$INSUNITS` stands for, in mm. Without a unit the user says it.
UNITS_MM = {1: 25.4, 2: 304.8, 4: 1.0, 5: 10.0, 6: 1000.0, 8: 25.4e-6, 9: 0.0254, 10: 914.4,
            12: 1e-6, 13: 1e-3, 14: 100.0, 15: 1e4}

TEXTS = {"TEXT", "MTEXT", "ATTRIB", "ATTDEF", "RTEXT", "ARCALIGNEDTEXT"}
IMAGES = {"IMAGE", "PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY", "OLE2FRAME", "OLEFRAME"}
# What draws nothing that could be an outline.
SILENT = {"POINT", "VIEWPORT", "SEQEND", "VERTEX", "WIPEOUT", "LIGHT", "SUN", "ENDBLK"}
# The layer whose points only mark where dimensions start. It is never
# plotted.
MARKS = "DEFPOINTS"

FROZEN = 1
CLOSED, SPLINE_FIT, SPATIAL, MESH, FACES = 1, 4, 8, 16, 64
FRAME_POINT = 16


@dataclass
class Entity:
    """An entity and its pairs, in the order of the file."""

    kind: str
    pairs: list[tuple[int, bytes]]
    # The points of a polyline that stand after it, as entities of their own.
    vertices: list[Entity] = field(default_factory=list)

    @property
    def size(self) -> int:
        """How many bytes it has in the file at least."""
        return 4 * (1 + len(self.pairs) + sum(1 + len(v.pairs) for v in self.vertices))

    def text(self, code: int, other: str = "") -> str:
        return next((value.decode("utf-8", "replace") for at, value in self.pairs if at == code),
                    other)

    def number(self, code: int, other: float = 0.0) -> float:
        return next((_float(value) for at, value in self.pairs if at == code), other)

    def whole(self, code: int, other: int = 0) -> int:
        return int(self.number(code, other))

    def numbers(self, code: int) -> list[float]:
        return [_float(value) for at, value in self.pairs if at == code]

    def point(self, code: int) -> complex:
        return complex(self.number(code), self.number(code + 10))

    def points(self, code: int) -> list[complex]:
        xs, ys = self.numbers(code), self.numbers(code + 10)
        if len(xs) != len(ys):
            raise DrawingError("a point in it has no second number")
        return [complex(x, y) for x, y in zip(xs, ys, strict=True)]


@dataclass
class Block:
    base: complex
    entities: list[Entity] = field(default_factory=list)


def _float(value: bytes) -> float:
    try:
        number = float(value)
    except ValueError as err:
        raise DrawingError("a number in it cannot be read") from err
    if not math.isfinite(number) or abs(number) > 1e15:
        raise DrawingError("a number in it is too large")
    return number


def _pairs(data: bytes) -> Iterator[tuple[int, bytes]]:
    """The pairs of a text file. A comment (999) is none."""
    lines = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n").split(b"\n")
    try:
        for n in range(0, len(lines) - 1, 2):
            code = int(lines[n])
            if code != 999:
                yield code, lines[n + 1].strip()
            if code == 0 and lines[n + 1].strip() == b"EOF":
                return
    except ValueError as err:
        raise DrawingError("it is no DXF file, or it is broken") from err


class File:
    """What a file defines, sorted by its sections."""

    def __init__(self, data: bytes) -> None:
        if data.startswith(BINARY):
            raise DrawingError("it is a binary DXF file: save it as text (ASCII)", "binary")
        self.unit = 0
        self.hidden = {MARKS}
        self.blocks: dict[str, Block] = {}
        self.entities: list[Entity] = []
        self._read(data)

    def _read(self, data: bytes) -> None:
        section = ""
        asks_unit = False
        # The block that is being read, and the polyline whose points follow.
        block: Block | None = None
        line: Entity | None = None
        found = whole = False
        for entity in _entities(data):
            whole = entity.kind in ("ENDSEC", "EOF")
            if entity.kind == "SECTION":
                section = entity.text(2)
                found = True
                if section == "HEADER":
                    for code, value in entity.pairs:
                        if code == 9:
                            asks_unit = value == b"$INSUNITS"
                        elif asks_unit and code == 70:
                            self.unit = int(_float(value))
            elif entity.kind == "ENDSEC":
                section, block, line = "", None, None
            elif section == "TABLES":
                # A colour below zero says that the layer is off.
                if entity.kind == "LAYER" and (entity.whole(70) & FROZEN or entity.number(62) < 0):
                    self.hidden.add(entity.text(2).upper())
            elif section == "BLOCKS" and entity.kind == "BLOCK":
                block = self.blocks.setdefault(entity.text(2).upper(), Block(entity.point(10)))
                line = None
            elif section in ("BLOCKS", "ENTITIES"):
                to = block.entities if section == "BLOCKS" and block else self.entities
                if section == "BLOCKS" and block is None:
                    continue
                if entity.kind == "ENDBLK":
                    block = None
                elif entity.kind == "VERTEX":
                    if line is not None:
                        line.vertices.append(entity)
                else:
                    line = entity if entity.kind == "POLYLINE" else None
                    to.append(entity)
        if not found:
            raise DrawingError("it is no DXF file, or it is broken")
        # Half a plate must not pass for a plate.
        if not whole:
            raise DrawingError("the file ends too early, it is broken")


def _entities(data: bytes) -> Iterator[Entity]:
    """Everything that a pair with the number 0 starts."""
    entity: Entity | None = None
    for code, value in _pairs(data):
        if code == 0:
            if entity is not None:
                yield entity
            entity = Entity(value.decode("ascii", "replace").upper(), [])
        elif entity is not None:
            entity.pairs.append((code, value))
    if entity is not None:
        yield entity


class Reader:
    def __init__(self, data: bytes) -> None:
        self.file = File(data)
        self.raw = Raw(unit_mm=UNITS_MM.get(self.file.unit), bytes=len(data))
        self.seen = 0

    def read(self) -> Raw:
        self._draw(self.file.entities, Matrix(), "0", 0)
        return self.raw

    def _draw(self, entities: list[Entity], matrix: Matrix, layer: str, depth: int) -> None:
        """Draws `entities`, which stand on `layer` where they name layer 0,
        as those of a block do."""
        if depth > MAX_DEPTH:
            raise DrawingError("its blocks lie too deep in each other", "large")
        for entity in entities:
            self._look()
            self.raw.spend(entity.size)
            on = entity.text(8, "0").upper()
            on = layer if on == "0" else on
            # Paper space (67), and what is not seen (60).
            if on in self.file.hidden or entity.whole(67) or entity.whole(60):
                continue
            if entity.kind in TEXTS:
                self.raw.left["text"] += 1
            elif entity.kind in IMAGES:
                self.raw.left["image"] += 1
            elif entity.kind == "INSERT":
                self._insert(entity, matrix, on, depth)
            elif entity.kind not in SILENT:
                self._curves(entity, matrix)

    def _look(self) -> None:
        """Counts an entity that is looked at, and a copy of a block, which
        may be empty."""
        self.seen += 1
        if self.seen > MAX_ENTITIES:
            raise DrawingError("its blocks hold too much", "large")

    def _insert(self, entity: Entity, matrix: Matrix, layer: str, depth: int) -> None:
        """The copies of a block."""
        block = self.file.blocks.get(entity.text(2).upper())
        side = _side(entity)
        if block is None or side is None:
            self.raw.left["other"] += 1
            return
        way = cmath.rect(1.0, math.radians(entity.number(50)))
        sx, sy = entity.number(41, 1.0) or 1.0, entity.number(42, 1.0) or 1.0
        at = entity.point(10)
        turned = Matrix(way.real, way.imag, -way.imag, way.real)
        inner = (turned @ Matrix(sx, 0, 0, sy)) @ Matrix(e=-block.base.real, f=-block.base.imag)
        columns, rows = max(1, entity.whole(70, 1)), max(1, entity.whole(71, 1))
        if columns * rows > MAX_READ:
            raise too_much()
        for row in range(rows):
            for column in range(columns):
                self._look()
                step = at + way * complex(column * entity.number(44), row * entity.number(45))
                place = matrix @ side @ Matrix(e=step.real, f=step.imag) @ inner
                self._draw(block.entities, place, layer, depth + 1)

    def _curves(self, entity: Entity, matrix: Matrix) -> None:
        made = _made(entity)
        if made is None:
            self.raw.left["other"] += 1
            return
        curves, closed = made
        placed = [new for curve in curves if curve.start != curve.end or isinstance(curve, Arc)
                  for new in matrix.curve(curve)]
        if placed:
            self.raw.add(Strand(placed, closed))


def _side(entity: Entity) -> Matrix | None:
    """Where the frame of an entity lies that has one of its own: seen from
    above as the drawing itself, or from below, mirrored. None for one that
    stands upright or leans."""
    nx, ny, nz = entity.number(210), entity.number(220), entity.number(230, 1.0)
    length = math.hypot(nx, ny, nz)
    if length == 0 or math.hypot(nx, ny) > 1e-6 * length:
        return None
    return Matrix() if nz > 0 else Matrix(a=-1.0)


def _made(entity: Entity) -> tuple[list[Curve], bool] | None:
    """The curves of an entity, and whether it says that it is closed. None
    for a kind that is no curve."""
    kind = entity.kind
    if kind == "LINE":
        return [Line(entity.point(10), entity.point(11))], False
    if kind == "SPLINE":
        made = _spline(entity)
        return None if made is None else (made, False)
    side = _side(entity)
    if side is None:
        return None
    curves: list[Curve] | None = None
    closed = False
    if kind == "CIRCLE":
        curves, closed = [whole(entity.point(10), abs(entity.number(40)))], True
    elif kind == "ARC":
        start, end = math.radians(entity.number(50)), math.radians(entity.number(51))
        turn = (end - start) % math.tau or math.tau
        centre, radius = entity.point(10), abs(entity.number(40))
        curves = [Arc(centre + cmath.rect(radius, start), centre + cmath.rect(radius, end),
                      centre, turn)]
    elif kind == "ELLIPSE":
        # It stands in the drawing's own frame, and only its way round
        # follows the side it is seen from.
        long, ratio = entity.point(11), entity.number(40, 1.0)
        turn = (entity.number(42, math.tau) - entity.number(41)) % math.tau or math.tau
        closed = turn > math.tau * (1 - 1e-9)
        short = long * 1j * ratio * (1 if side.a > 0 else -1)
        centre = entity.point(10)
        there = Matrix(long.real, long.imag, short.real, short.imag, centre.real, centre.imag)
        start = entity.number(41)
        unit = Arc(cmath.rect(1.0, start), cmath.rect(1.0, start + turn), 0j, turn)
        return (there.curve(unit) if there.even
                else [new for piece in cubics(0j, 1.0, start, turn) for new in there.curve(piece)],
                closed)
    elif kind == "LWPOLYLINE":
        closed = bool(entity.whole(70) & CLOSED)
        curves = _polyline(_bulged(entity), closed=closed)
    elif kind == "POLYLINE":
        flags = entity.whole(70)
        if flags & (MESH | FACES):
            return None
        closed = bool(flags & CLOSED)
        curves = _polyline([(v.point(10), 0.0 if flags & SPATIAL else v.number(42))
                            for v in entity.vertices
                            if not (flags & SPLINE_FIT and v.whole(70) & FRAME_POINT)],
                           closed=closed)
    if curves is None:
        return None
    return [new for curve in curves for new in side.curve(curve)], closed


def _bulged(entity: Entity) -> list[tuple[complex, float]]:
    """The points of a light polyline, and how far the way to the next one
    bulges. The bulge stands after its point, and only where there is one."""
    points: list[tuple[complex, float]] = []
    x = 0.0
    for code, value in entity.pairs:
        if code == 10:
            x = _float(value)
        elif code == 20:
            points.append((complex(x, _float(value)), 0.0))
        elif code == 42 and points:
            points[-1] = (points[-1][0], _float(value))
    return points


def _polyline(points: list[tuple[complex, float]], *, closed: bool) -> list[Curve]:
    curves: list[Curve] = []
    ends = [*points[1:], points[0]] if closed and points else points[1:]
    for (a, bulge), (b, _) in zip(points, ends, strict=False):
        if a == b:
            continue
        if abs(bulge) < 1e-9:
            curves.append(Line(a, b))
            continue
        turn = 4 * math.atan(bulge)
        curves.append(Arc(a, b, (a + b) / 2 + (b - a) / 2 * 1j / math.tan(turn / 2), turn))
    return curves


# ---- Splines -----------------------------------------------------------------


def _spline(entity: Entity) -> list[Curve] | None:
    """A spline as cubic curves, one for each piece between two knots. That
    is the spline itself up to the third degree. One with weights that goes
    round a circle becomes that arc."""
    degree = entity.whole(71, 3)
    poles, knots, weights = entity.points(10), entity.numbers(40), entity.numbers(41)
    if len(poles) > MAX_READ:
        raise too_much()
    if (not 1 <= degree <= MAX_DEGREE or len(poles) <= degree
            or len(knots) != len(poles) + degree + 1
            or any(b < a for a, b in zip(knots, knots[1:], strict=False))
            or (weights and (len(weights) != len(poles) or min(weights) <= 0))):
        return None
    even = not weights or max(weights) - min(weights) < 1e-9 * max(weights)
    homogeneous = [(p * w, w) for p, w in zip(poles, weights or [1.0] * len(poles), strict=True)]
    curves: list[Curve] = []
    for k in range(degree, len(poles)):
        low, high = knots[k], knots[k + 1]
        if high - low <= 1e-12 * max(abs(low), abs(high), 1.0):
            continue
        if even and degree <= 3:
            curves.append(_piece(homogeneous, knots, degree, k, low, high))
            continue
        if not even:
            arc = _round(homogeneous, knots, degree, k)
            if arc is not None:
                curves.append(arc)
                continue
        steps = 8
        at = [low + (high - low) * n / steps for n in range(steps + 1)]
        curves += [_piece(homogeneous, knots, degree, k, a, b)
                   for a, b in zip(at, at[1:], strict=False)]
        if len(curves) > MAX_READ:
            raise too_much()
    return curves


def _at(poles: list[tuple[complex, float]], knots: list[float], degree: int, k: int, u: float,
        ) -> tuple[complex, complex]:
    """The point of a spline at `u` in its piece from the knot `k` on, and
    its speed there (de Boor's algorithm)."""
    row = poles[k - degree:k + 1]
    before = row
    for r in range(1, degree + 1):
        before = row
        row = []
        for j in range(degree - r + 1):
            i = j + k - degree + r
            share = (u - knots[i]) / (knots[i + degree - r + 1] - knots[i])
            (p, v), (q, w) = before[j], before[j + 1]
            row.append((p + (q - p) * share, v + (w - v) * share))
    point, weight = row[0]
    speed = degree / (knots[k + 1] - knots[k])
    moves, gains = (before[1][0] - before[0][0]) * speed, (before[1][1] - before[0][1]) * speed
    return point / weight, (moves - gains * point / weight) / weight


def _piece(poles: list[tuple[complex, float]], knots: list[float], degree: int, k: int,
           low: float, high: float) -> Cubic:
    (a, leaves), (b, comes) = (_at(poles, knots, degree, k, u) for u in (low, high))
    third = (high - low) / 3
    return Cubic(a, a + leaves * third, b - comes * third, b)


def _round(poles: list[tuple[complex, float]], knots: list[float], degree: int, k: int,
           ) -> Arc | None:
    """The arc that a piece with weights is, or None."""
    low, high = knots[k], knots[k + 1]
    points = [_at(poles, knots, degree, k, low + (high - low) * n / 8)[0] for n in range(9)]
    size = max(abs(p - points[0]) for p in points)
    if size == 0 or points[0] == points[8]:
        return None
    arc = through(points[0], points[4], points[8], 1e-9 * size)
    if isinstance(arc, Arc) and all(abs(abs(p - arc.centre) - arc.radius) < 1e-7 * arc.radius
                                    for p in points):
        return arc
    return None


def read(data: bytes) -> Raw:
    """The curves in the bytes of a DXF file."""
    return Reader(data).read()
