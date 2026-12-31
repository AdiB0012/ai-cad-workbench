"""An outline as a file: DXF or SVG (F-703; architecture, "Worker API").

Every outline is one closed curve: a cutter reads single lines that only touch
as open. So a DXF holds a circle for a round hole and a closed polyline, with
its arcs as bulges, for anything else, all on the one layer `0`. It is written
for AutoCAD 2000, the oldest release whose files say their unit, with every
table that AutoCAD asks of one. An SVG is as large as the outline and says so
in millimetres.
"""

from __future__ import annotations

import itertools
import math
from collections.abc import Iterator, Sequence

from acw_geometry.drawing_curves import Arc, Simple

# The decimals of a length in a file: a millionth of a millimetre, as a 3MF.
DECIMALS = 6
# The decimals of a bulge: a polyline a metre wide stays as exact as its ends.
BULGE_DECIMALS = 12

# The closed curves of an outline, each of lines and arcs that follow each other.
Loops = Sequence[Sequence[Simple]]


def drawn(loops: Loops, size_mm: tuple[float, float], file_format: str) -> bytes:
    """The file of `loops`, whose lowest left corner is the origin and whose
    box is `size_mm`, the same bytes for the same outline (NF-09)."""
    text = _dxf(loops, size_mm) if file_format == "dxf" else _svg(loops, size_mm)
    return text.encode("ascii")


def rounded(value: float) -> float:
    """`value` as a file holds it, without a negative zero."""
    return round(value, DECIMALS) + 0.0


def _text(value: float, decimals: int = DECIMALS) -> str:
    """A number as text, such as `12.5`: never an exponent, a negative zero or
    zeros at the end."""
    text = f"{round(value, decimals) + 0.0:.{decimals}f}".rstrip("0")
    return text + "0" if text.endswith(".") else text


def _halves(loop: Sequence[Simple]) -> Iterator[Simple]:
    """`loop` with each arc of more than half a circle as two: such an arc has
    a bulge above one, and in an SVG a flag that programs get wrong."""
    for curve in loop:
        if isinstance(curve, Arc) and abs(curve.turn) > math.pi:
            middle = curve.middle
            yield Arc(curve.start, middle, curve.centre, curve.turn / 2)
            yield Arc(middle, curve.end, curve.centre, curve.turn / 2)
        else:
            yield curve


def _circle(loop: Sequence[Simple]) -> Arc | None:
    """The circle that `loop` is, or None."""
    only = loop[0] if len(loop) == 1 else None
    return only if isinstance(only, Arc) else None


# ---- SVG ---------------------------------------------------------------------


def _svg(loops: Loops, size_mm: tuple[float, float]) -> str:
    """An SVG document as large as the outline, drawn as thin black lines. Its
    Y runs down, so every height is taken from the upper edge."""
    width, height = size_mm

    def at(point: complex) -> tuple[str, str]:
        return _text(point.real), _text(height - point.imag)

    lines = ['<?xml version="1.0" encoding="UTF-8"?>',
             ('<svg xmlns="http://www.w3.org/2000/svg" version="1.1"'
              f' width="{_text(width)}mm" height="{_text(height)}mm"'
              f' viewBox="0 0 {_text(width)} {_text(height)}">'),
             '  <g fill="none" stroke="#000000" stroke-width="0.1">']
    for loop in loops:
        circle = _circle(loop)
        if circle is not None:
            x, y = at(circle.centre)
            lines.append(f'    <circle cx="{x}" cy="{y}" r="{_text(circle.radius)}"/>')
            continue
        steps = ["M", *at(loop[0].start)]
        for curve in _halves(loop):
            if isinstance(curve, Arc):
                radius = _text(curve.radius)
                # Seen on the screen, whose Y runs down, a turn to the left
                # goes against the angles.
                steps += ["A", radius, radius, "0", "0", str(int(curve.turn < 0)), *at(curve.end)]
            else:
                steps += ["L", *at(curve.end)]
        lines.append(f'    <path d="{" ".join(steps)} Z"/>')
    return "\n".join([*lines, "  </g>", "</svg>", ""])


# ---- DXF ---------------------------------------------------------------------

# A group of a DXF: its code and its value.
Group = tuple[int, str | int | float]

# The names (handles) of what each file holds, in hexadecimal digits. The
# outlines are numbered from `FIRST` on.
VPORTS, LTYPES, LAYERS, STYLES, VIEWS, UCSS, APPIDS, DIMSTYLES, BLOCKS = "123456789"
MODEL, PAPER, ROOT, GROUPS, PLOTSTYLES, NORMAL = "10", "11", "12", "13", "14", "15"
FIRST = 0x100
# How much of the first view stays empty round the outline.
ROOM = 1.1


def _dxf(loops: Loops, size_mm: tuple[float, float]) -> str:
    """A DXF of AutoCAD 2000 with one closed curve for each of `loops`."""
    handles = (f"{n:X}" for n in itertools.count(FIRST))
    entities = [group for loop in loops for group in _entity(loop, next(handles))]
    groups: list[Group] = [
        *_section("HEADER", _header(size_mm, next(handles))),
        *_section("CLASSES", []),
        *_section("TABLES", _tables(size_mm)),
        *_section("BLOCKS", [*_block("*Model_Space", MODEL, "20"),
                             *_block("*Paper_Space", PAPER, "22")]),
        *_section("ENTITIES", entities),
        *_section("OBJECTS", _objects()),
        (0, "EOF"),
    ]
    return "".join(f"{code:>3}\n{_text(value) if isinstance(value, float) else value}\n"
                   for code, value in groups)


def _entity(loop: Sequence[Simple], handle: str) -> list[Group]:
    """The circle or the closed polyline of `loop`."""
    circle = _circle(loop)
    kind = "LWPOLYLINE" if circle is None else "CIRCLE"
    head: list[Group] = [(0, kind), (5, handle), (330, MODEL), (100, "AcDbEntity"), (8, "0")]
    if circle is not None:
        return [*head, (100, "AcDbCircle"), *_point(10, circle.centre), (30, 0.0),
                (40, circle.radius)]
    curves = list(_halves(loop))
    corners: list[Group] = []
    for curve in curves:
        corners += _point(10, curve.start)
        if isinstance(curve, Arc):
            corners.append((42, _text(math.tan(curve.turn / 4), BULGE_DECIMALS)))
    # Flag 1: it closes, from its last corner to the first.
    return [*head, (100, "AcDbPolyline"), (90, len(curves)), (70, 1), *corners]


def _point(code: int, at: complex) -> list[Group]:
    return [(code, at.real), (code + 10, at.imag)]


def _section(name: str, groups: list[Group]) -> list[Group]:
    return [(0, "SECTION"), (2, name), *groups, (0, "ENDSEC")]


def _header(size_mm: tuple[float, float], next_handle: str) -> list[Group]:
    width, height = size_mm
    return [
        (9, "$ACADVER"), (1, "AC1015"),
        (9, "$DWGCODEPAGE"), (3, "ANSI_1252"),
        # Millimetres, and the metric patterns for lines.
        (9, "$INSUNITS"), (70, 4),
        (9, "$MEASUREMENT"), (70, 1),
        (9, "$EXTMIN"), (10, 0.0), (20, 0.0), (30, 0.0),
        (9, "$EXTMAX"), (10, width), (20, height), (30, 0.0),
        (9, "$HANDSEED"), (5, next_handle),
    ]


def _tables(size_mm: tuple[float, float]) -> list[Group]:
    width, height = size_mm

    def record(kind: str, named: str, table: str, handle: str, name: str,
               *groups: Group) -> list[Group]:
        # Only a style of dimensions has its handle under another code.
        code = 105 if kind == "DIMSTYLE" else 5
        return [(0, kind), (code, handle), (330, table), (100, "AcDbSymbolTableRecord"),
                (100, f"AcDb{named}TableRecord"), (2, name), *groups]

    def table(kind: str, handle: str, *records: list[Group]) -> list[Group]:
        more: list[Group] = [(100, "AcDbDimStyleTable")] if kind == "DIMSTYLE" else []
        return [(0, "TABLE"), (2, kind), (5, handle), (330, "0"), (100, "AcDbSymbolTable"),
                (70, len(records)), *more, *(group for one in records for group in one),
                (0, "ENDTAB")]

    # What a program shows first: the outline in the middle, seen from above.
    view: list[Group] = [
        (70, 0), *_point(10, 0j), *_point(11, 1 + 1j), *_point(12, complex(width, height) / 2),
        *_point(13, 0j), *_point(14, 10 + 10j), *_point(15, 10 + 10j),
        (16, 0.0), (26, 0.0), (36, 1.0), (17, 0.0), (27, 0.0), (37, 0.0),
        (40, max(width, height) * ROOM), (41, 1.0), (42, 50.0), (43, 0.0), (44, 0.0),
        (50, 0.0), (51, 0.0), (71, 0), (72, 1000), (73, 1), (74, 3), (75, 0), (76, 0),
        (77, 0), (78, 0)]
    plain: list[Group] = [(70, 0), (3, ""), (72, 65), (73, 0), (40, 0.0)]
    return [
        *table("VPORT", VPORTS, record("VPORT", "Viewport", VPORTS, "30", "*Active", *view)),
        *table("LTYPE", LTYPES,
               *(record("LTYPE", "Linetype", LTYPES, handle, name, *plain)
                 for handle, name in (("31", "ByBlock"), ("32", "ByLayer"), ("33", "Continuous")))),
        # Colour 7 is black on white paper and white on a dark screen.
        *table("LAYER", LAYERS, record("LAYER", "Layer", LAYERS, "34", "0", (70, 0), (62, 7),
                                       (6, "Continuous"), (370, -3), (390, NORMAL))),
        *table("STYLE", STYLES, record("STYLE", "TextStyle", STYLES, "35", "Standard", (70, 0),
                                       (40, 0.0), (41, 1.0), (50, 0.0), (71, 0), (42, 2.5),
                                       (3, "txt"), (4, ""))),
        *table("VIEW", VIEWS),
        *table("UCS", UCSS),
        *table("APPID", APPIDS, record("APPID", "RegApp", APPIDS, "36", "ACAD", (70, 0))),
        *table("DIMSTYLE", DIMSTYLES,
               record("DIMSTYLE", "DimStyle", DIMSTYLES, "37", "Standard", (70, 0))),
        *table("BLOCK_RECORD", BLOCKS,
               record("BLOCK_RECORD", "Block", BLOCKS, MODEL, "*Model_Space", (340, "0")),
               record("BLOCK_RECORD", "Block", BLOCKS, PAPER, "*Paper_Space", (340, "0"))),
    ]


def _block(name: str, record: str, handle: str) -> list[Group]:
    """The empty frame of the model or of the paper."""
    end = f"{int(handle, 16) + 1:X}"
    return [(0, "BLOCK"), (5, handle), (330, record), (100, "AcDbEntity"), (8, "0"),
            (100, "AcDbBlockBegin"), (2, name), (70, 0), *_point(10, 0j), (30, 0.0),
            (3, name), (1, ""),
            (0, "ENDBLK"), (5, end), (330, record), (100, "AcDbEntity"), (8, "0"),
            (100, "AcDbBlockEnd")]


def _objects() -> list[Group]:
    """The list of groups, which is empty, and the one plot style that the
    layer names."""
    def dictionary(handle: str, owner: str, *entries: Group) -> list[Group]:
        return [(5, handle), (330, owner), (100, "AcDbDictionary"), (281, 1), *entries]

    return [
        (0, "DICTIONARY"), *dictionary(ROOT, "0", (3, "ACAD_GROUP"), (350, GROUPS),
                                       (3, "ACAD_PLOTSTYLENAME"), (350, PLOTSTYLES)),
        (0, "DICTIONARY"), *dictionary(GROUPS, ROOT),
        (0, "ACDBDICTIONARYWDFLT"), *dictionary(PLOTSTYLES, ROOT, (3, "Normal"), (350, NORMAL)),
        (100, "AcDbDictionaryWithDefault"), (340, NORMAL),
        (0, "ACDBPLACEHOLDER"), (5, NORMAL), (330, PLOTSTYLES),
    ]
