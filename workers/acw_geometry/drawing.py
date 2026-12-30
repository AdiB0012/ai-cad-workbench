"""Outlines from SVG and DXF drawings, for a sketch (F-701; architecture,
"Outlines from drawings").

A reader for each format (`svg`, `dxf`) hands over the curves of a file. Here
they become closed outlines of lines and arcs, which a sketch keeps in the
project as text. What a sketch cannot use, such as an open line, is left out,
and the reply counts it by its kind.

What a file says in words, such as the names of its layers and its texts, is
not in a reply (NF-12).
"""

from __future__ import annotations

import math
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import Any

from acw_geometry.drawing_curves import Arc, Box, Cubic, Curve, Simple
from acw_geometry.drawing_fit import TooManyError, fitted
from acw_geometry.drawing_loops import Loop, Strand, around, crossing, edges, joined

SVG, DXF = "svg", "dxf"
FORMATS = (SVG, DXF)

# The largest file that is read, in bytes. A logo has some hundred kilobytes.
MAX_BYTES = 16 * 1024 * 1024
# The most curves that a reader takes from a file, and the most that stand in
# a sketch: a part with an engraving of 2,000 takes about 10 s to rebuild.
MAX_READ = 50_000
MAX_CURVES = 2_000
# The most bytes that are read again for the copies in a file, beside the file
# itself. The most curves a drawing may have take less.
MAX_AGAIN = 8 * 1024 * 1024
# How deep the groups, copies and blocks of a file may lie in each other.
MAX_DEPTH = 64
# An outline smaller than this share of the drawing is a speck.
SPECK = 1e-3
# How many digits a number keeps of the drawing's larger side.
DIGITS = 8


class DrawingError(ValueError):
    """The bytes are no drawing this app reads; the text says why, and `why`
    in one word, as `imported.Unreadable` does."""

    def __init__(self, text: str, why: str = "broken") -> None:
        super().__init__(text)
        self.why = why


def too_much() -> DrawingError:
    return DrawingError(f"it holds more than {MAX_READ:,} curves: leave out what you do not need, "
                        "such as hatching", "large")


@dataclass
class Raw:
    """What a reader found in a file, y up."""

    strands: list[Strand] = field(default_factory=list)
    # How many things of each kind it could not use, such as `text`.
    left: Counter[str] = field(default_factory=Counter)
    # How long one unit of the file is in mm, when the file says so.
    unit_mm: float | None = None
    curves: int = 0
    # How long the file is, and how many bytes were read, copies included.
    bytes: int = 0
    spent: int = 0

    def add(self, strand: Strand) -> None:
        self.curves += len(strand.curves)
        if self.curves > MAX_READ:
            raise too_much()
        self.strands.append(strand)

    def spend(self, size: int) -> None:
        """Counts `size` more bytes that are read, again for each copy."""
        self.spent += size
        if self.spent > self.bytes + MAX_AGAIN:
            raise DrawingError("its groups, copies and blocks hold too much", "large")


def read(data: bytes, file_format: str) -> Raw:
    """The curves in the bytes of a drawing."""
    if file_format == SVG:
        from acw_geometry import svg  # noqa: PLC0415 - a reader is loaded with its first file

        return svg.read(data)
    from acw_geometry import dxf  # noqa: PLC0415 - as above

    return dxf.read(data)


def outlines(raw: Raw, *, frame: bool = True) -> dict[str, Any]:
    """The closed outlines of a drawing as a sketch keeps them, and what was
    left out. Without `frame`, the outline round all others is left out too.

    `size` is how wide and how high the used outlines are, in units of the
    file, and `inside` the same without the outline round all others, when
    there is one: it is the first then. Every place is relative to the middle
    of that box.
    """
    left = Counter(raw.left)
    size = _size(raw.strands)
    loops: list[Loop] = []
    bad: list[list[Simple]] = []
    if size > 0:
        closed, open_, forked = joined(raw.strands, size)
        left["open"] += len(open_)
        left["crossing"] += len(forked)
        bad = _pictured([*open_, *forked], size)
        loops = _loops(closed, size, left)
        crossed = crossing(loops, size)
        left["crossing"] += len(crossed)
        bad += [loop.curves for n, loop in enumerate(loops) if n in crossed]
        loops = [loop for n, loop in enumerate(loops) if n not in crossed]
        loops = [loops[n] for n in edges(loops)]
    outer = [n for n, others in enumerate(around(loops)) if not others]
    framed = len(outer) == 1 and len(loops) > 1
    if framed:  # The outline round all others comes first.
        loops.insert(0, loops.pop(outer[0]))
    within = loops[1:] if framed else []
    used = loops if frame or not framed else within
    box = _box(used)
    middle = complex((box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
    text = _Text(middle, size)
    return {
        "size": text.size(box),
        "inside": text.size(_box(within)) if framed else None,
        "unit_mm": float(f"{raw.unit_mm:.12g}") if raw.unit_mm else None,
        "curves": sum(len(loop.curves) for loop in used),
        "loops": [text.loop(loop.curves) for loop in used],
        "left": [text.loop(curves) for curves in bad if curves],
        "left_out": {kind: count for kind, count in sorted(left.items()) if count},
    }


def _size(strands: Sequence[Strand]) -> float:
    """The larger side of the box round the points that name the curves."""
    points = [point for strand in strands for curve in strand.curves
              for point in _named(curve)]
    if not points:
        return 0.0
    xs, ys = [p.real for p in points], [p.imag for p in points]
    size = max(max(xs) - min(xs), max(ys) - min(ys))
    if not math.isfinite(size) or max(map(abs, (*xs, *ys))) > 1e12:
        raise DrawingError("a point of it has no place")
    return size


def _named(curve: Curve) -> tuple[complex, ...]:
    if isinstance(curve, Arc):
        reach = complex(curve.radius, curve.radius)
        if abs(curve.turn) >= math.pi:
            return curve.centre - reach, curve.centre + reach
        return curve.start, curve.middle, curve.end
    return curve if isinstance(curve, Cubic) else (curve.start, curve.end)


def _pictured(strands: list[Strand], size: float) -> list[list[Simple]]:
    """What was left out as lines and arcs, as much as its picture shows."""
    found: list[list[Simple]] = []
    room = MAX_CURVES
    for strand in strands:
        try:
            curves = fitted(strand.curves, size, closed=False, most=room)
        except TooManyError:
            continue
        room -= len(curves)
        if room < 0:
            break
        found.append(curves)
    return found


def _loops(closed: list[Strand], size: float, left: Counter[str]) -> list[Loop]:
    """The closed strands as loops of lines and arcs."""
    loops: list[Loop] = []
    count = 0
    for strand in closed:
        try:
            curves = fitted(strand.curves, size, closed=True, most=MAX_CURVES)
        except TooManyError as err:
            raise _too_fine() from err
        loop = Loop(curves, strand.path) if curves else None
        if loop is None or loop.larger < SPECK * size:
            left["specks"] += 1
            continue
        count += len(curves)
        if count > MAX_CURVES:
            raise _too_fine()
        loops.append(loop)
    return loops


def _too_fine() -> DrawingError:
    return DrawingError(f"its outlines need more than {MAX_CURVES:,} lines and arcs: make it "
                        "simpler first, such as with fewer points, or import a part of it", "large")


def _box(loops: Sequence[Loop]) -> Box:
    if not loops:
        return 0.0, 0.0, 0.0, 0.0
    boxes = [loop.box for loop in loops]
    return (min(b[0] for b in boxes), min(b[1] for b in boxes),
            max(b[2] for b in boxes), max(b[3] for b in boxes))


class _Text:
    """Outlines as the text that a sketch keeps (Appendix B, "Drawings")."""

    def __init__(self, middle: complex, size: float) -> None:
        self.middle = middle
        self.decimals = max(0, DIGITS - math.ceil(math.log10(size))) if size > 0 else 0

    def number(self, value: float) -> str:
        text = f"{round(value, self.decimals):.{self.decimals}f}"
        if "." in text:
            text = text.rstrip("0").rstrip(".")
        return "0" if text == "-0" else text

    def point(self, point: complex) -> str:
        at = point - self.middle
        return f"{self.number(at.real)} {self.number(at.imag)}"

    def size(self, box: Box) -> list[float]:
        return [float(self.number(box[2] - box[0])), float(self.number(box[3] - box[1]))]

    def loop(self, curves: Sequence[Simple]) -> str:
        """`M x y`, then `L x y` for a line and `A mx my x y` for an arc over
        a point to its end; `O x y d` is a circle."""
        first = curves[0]
        if isinstance(first, Arc) and len(curves) == 1 and abs(first.turn) >= math.tau * (1 - 1e-9):
            return f"O {self.point(first.centre)} {self.number(2 * first.radius)}"
        parts = [f"M {self.point(first.start)}"]
        for curve in curves:
            if isinstance(curve, Arc):
                parts.append(f"A {self.point(curve.middle)} {self.point(curve.end)}")
            else:
                parts.append(f"L {self.point(curve.end)}")
        return " ".join(parts)
