"""SVG files: the curves of their shapes (F-701; architecture, "Outlines from
drawings").

A reader of its own, since a file comes from anywhere: it opens nothing
beside the file, runs nothing in it, and bounds how much a small file can
grow by copies of copies. It reads what drawing programs write: the shapes
and paths of SVG 1.1 with their transforms, groups, symbols and copies, and
styles by class, id or element.

A file whose own width is in millimetres, inches or points says how large it
is. In pixels, or without a width, it does not.
"""

from __future__ import annotations

import cmath
import math
import re
from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from xml.parsers import expat

from acw_geometry.drawing import MAX_BYTES, MAX_DEPTH, MAX_READ, DrawingError, Raw, too_much
from acw_geometry.drawing_curves import Arc, Box, Cubic, Curve, Line, Matrix, box_round, whole
from acw_geometry.drawing_loops import Strand

# The most elements a file may have, copies included, and the longest text that
# a name in it may stand for.
MAX_ELEMENTS = 200_000
MAX_ENTITY = 200
# The most rules a file's style sheets may have.
MAX_RULES = 5_000
# The longest text of a clip that may be an upright rectangle.
MAX_CLIP = 1_000
# What it takes to hold a rule against a shape, in bytes read (`Raw.spend`).
RULE = 16

# How many of a file's own units (CSS pixels) each unit is.
UNITS = {"": 1.0, "px": 1.0, "mm": 96 / 25.4, "cm": 96 / 2.54, "q": 96 / 101.6, "in": 96.0,
         "pt": 96 / 72, "pc": 16.0}
# Those that say how large something is on paper.
REAL = ("mm", "cm", "q", "in", "pt", "pc")
MM_PER_PIXEL = 25.4 / 96
# `em` and `ex` for a text of 16 pixels, as a browser has them.
UNITS |= {"em": 16.0, "ex": 8.0, "rem": 16.0}

# None of these goes back over what it has read (`++`, `*+`), nor starts in the
# middle of a word: a long text that fits nowhere takes no longer than another.
NUMBER = re.compile(r"[+-]?(?:\d++(?:\.\d*+)?|\.\d++)(?:[eE][+-]?\d++)?")
LENGTH = re.compile(rf"\s*+({NUMBER.pattern})\s*+([a-zA-Z]*+|%)\s*+")
CALL = re.compile(r"(?<![a-zA-Z])([a-zA-Z]++)\s*+\(([^()]*+)\)")
SELECTOR = re.compile(r"([a-zA-Z][\w-]*|\*)?((?:[.#][\w-]+)*)")
GAP = re.compile(r"[\s,]*")
REFERENCE = re.compile(r"url\(\s*+['\"]?#([^'\")]++)['\"]?\s*+\)")

# What is drawn only where something else uses it, or never.
HIDDEN = {"defs", "symbol", "clipPath", "mask", "pattern", "marker", "linearGradient",
          "radialGradient", "filter", "metadata", "title", "desc", "script", "style", "font",
          "glyph", "namedview"}
GROUPS = {"svg", "g", "a", "switch"}
SHAPES = {"path", "rect", "circle", "ellipse", "line", "polyline", "polygon"}
TEXTS = {"text", "flowRoot", "textArea"}
# The properties that say what is seen of a shape. All but `display`,
# `opacity`, `clip-path` and `mask` pass on to what a group holds.
INHERITED = ("fill", "stroke", "fill-rule", "visibility", "fill-opacity", "stroke-opacity",
             "stroke-width")
READ = (*INHERITED, "display", "opacity", "clip-path", "mask")


@dataclass
class Element:
    tag: str
    attributes: dict[str, str]
    children: list[Element] = field(default_factory=list)
    text: list[str] = field(default_factory=list)
    # What the style sheets and its own style say of it, once that is known.
    given: dict[str, str] | None = None
    # How many bytes there are to read each time it is drawn.
    size: int = field(init=False)

    def __post_init__(self) -> None:
        self.size = sum(len(name) + len(value) for name, value in self.attributes.items())


@dataclass(frozen=True)
class Style:
    """What a shape inherits."""

    fill: str = "black"
    stroke: str = "none"
    fill_rule: str = "nonzero"
    visibility: str = "visible"
    fill_opacity: str = "1"
    stroke_opacity: str = "1"
    stroke_width: str = "1"


# ---- The file ----------------------------------------------------------------


def _tree(data: bytes) -> tuple[Element, dict[str, Element]]:
    """The elements of a file, and those with an id."""
    parser = expat.ParserCreate()
    parser.buffer_text = True
    top = Element("", {})
    stack = [top]
    ids: dict[str, Element] = {}
    count = 0
    # A program may put `svg:` before each of its elements, and what comes
    # from another namespace is none of ours.
    ours: set[str] = {"", "svg"}

    def start(name: str, attributes: dict[str, str]) -> None:
        nonlocal count
        count += 1
        if count > MAX_ELEMENTS or len(stack) > 4 * MAX_DEPTH:
            raise DrawingError("it holds too many elements, or they lie too deep in each other",
                               "large")
        prefix, _, tag = name.rpartition(":")
        if len(stack) == 1:
            if tag != "svg":
                raise DrawingError("it is no SVG file")
            ours.add(prefix)
        element = Element(tag if prefix in ours else "", {
            key.rpartition(":")[2] if key.startswith("xlink:") else key: value
            for key, value in attributes.items()})
        stack[-1].children.append(element)
        stack.append(element)
        if "id" in attributes:
            ids.setdefault(attributes["id"], element)

    def end(_name: str) -> None:
        stack.pop()

    def words(text: str) -> None:
        if stack[-1].tag == "style":
            stack[-1].text.append(text)

    def named(_name: str, is_parameter: int, value: str | None, *_: object) -> None:
        # Names for the namespaces of Adobe Illustrator are short and hold no
        # other name, so a file cannot grow by them.
        if is_parameter or value is None or len(value) > MAX_ENTITY or "&" in value:
            raise DrawingError("it defines names in a way this app does not read")
        if data.count(b"&") * MAX_ENTITY > MAX_BYTES:
            raise DrawingError("it uses the names it defines too often", "large")

    parser.StartElementHandler = start
    parser.EndElementHandler = end
    parser.CharacterDataHandler = words
    parser.EntityDeclHandler = named
    try:
        parser.Parse(data, True)
    except expat.ExpatError as err:
        raise DrawingError("it is no SVG file, or it is broken") from err
    if not top.children:
        raise DrawingError("it is no SVG file")
    return top.children[0], ids


# ---- Styles ------------------------------------------------------------------


class Sheet:
    """The rules of a file's style sheets: by element, class and id. Other
    rules, such as for an element inside another one, are not read."""

    def __init__(self, root: Element) -> None:
        self.rules: dict[str, list[tuple[tuple[int, int, int], int, str, frozenset[str],
                                         dict[str, str]]]] = {}
        self.count = 0
        waiting = [root]
        while waiting:
            element = waiting.pop()
            if element.tag == "style":
                self._add("".join(element.text))
            waiting += reversed(element.children)

    def _add(self, text: str) -> None:
        for selectors, body in _rules(text):
            values = _declared(body)
            if not values:
                continue
            for selector in selectors.split(","):
                found = SELECTOR.fullmatch(selector.strip())
                if found is None or not selector.strip():
                    continue
                self.count += 1
                if self.count > MAX_RULES:
                    raise DrawingError("it has too many styles", "large")
                tag = found[1] if found[1] not in (None, "*") else ""
                marks = frozenset(re.findall(r"[.#][\w-]+", found[2]))
                ids = sum(mark.startswith("#") for mark in marks)
                weight = (ids, len(marks) - ids, 1 if tag else 0)
                # Kept under one of its marks, so that a shape asks few rules.
                key = min(marks) if marks else tag
                self.rules.setdefault(key, []).append((weight, self.count, tag, marks, values))

    def of(self, element: Element, raw: Raw) -> dict[str, str]:
        """The values the rules give to `element`."""
        if not self.rules:
            return {}
        marks = {"." + name for name in element.attributes.get("class", "").split()}
        if "id" in element.attributes:
            marks.add("#" + element.attributes["id"])
        near = [self.rules.get(key, []) for key in (*marks, element.tag, "")]
        raw.spend(RULE * sum(map(len, near)))
        fit = [rule for rules in near for rule in rules
               if rule[2] in ("", element.tag) and rule[3] <= marks]
        values: dict[str, str] = {}
        for _, _, _, _, found in sorted(fit, key=lambda rule: rule[:2]):
            values |= found
        return values


def _rules(text: str) -> Iterator[tuple[str, str]]:
    """The selectors and the values of each rule in a style sheet. One within
    another rule, such as `@media`, counts as the others do."""
    parts = re.split(r"([{}])", _uncommented(text))
    for n in range(0, len(parts) - 3, 2):
        # What ends before the selectors is a rule without values, such as
        # `@import`.
        selectors = parts[n].rpartition(";")[2]
        if parts[n + 1] == "{" and parts[n + 3] == "}" and "@" not in selectors:
            yield selectors, parts[n + 2]


def _uncommented(text: str) -> str:
    kept = []
    at = 0
    while (start := text.find("/*", at)) >= 0:
        kept.append(text[at:start])
        end = text.find("*/", start + 2)
        at = end + 2 if end >= 0 else len(text)
    return " ".join([*kept, text[at:]])


def _declared(text: str) -> dict[str, str]:
    """The properties in `a: b; c: d` that say what is seen of a shape."""
    found = {}
    for part in text.split(";"):
        name, colon, value = part.partition(":")
        name = name.strip().lower()
        if colon and name in READ:
            value = value.replace("!important", "").strip()
            found[name] = value if name in ("clip-path", "mask") else value.lower()
    return found


# ---- Drawing -----------------------------------------------------------------


@dataclass(frozen=True)
class Place:
    """Where a group stands: its transform, what it hands on, the sides that
    a percentage is of, and how deep it lies."""

    matrix: Matrix
    style: Style
    sides: tuple[float, float]
    depth: int = 0


class Reader:
    def __init__(self, data: bytes) -> None:
        self.root, self.ids = _tree(data)
        self.sheet = Sheet(self.root)
        self.raw = Raw(bytes=len(data))
        self.paths = 0
        # How many elements were looked at, copies included.
        self.seen = 0
        # The box of each clip, by its id and where it lies: None for one that
        # may cut within its own box.
        self.clips: dict[tuple[str, Matrix, tuple[float, float]], Box | None] = {}

    def read(self) -> Raw:
        width, wide = self._length(self.root, "width", 0.0)
        height, tall = self._length(self.root, "height", 0.0)
        box = _numbers(self.root.attributes.get("viewBox", ""))
        if len(box) == 4 and box[2] > 0 and box[3] > 0:
            sides = (box[2], box[3])
            scales = [side / own for side, unit, own in ((width, wide, box[2]),
                                                         (height, tall, box[3]))
                      if unit in REAL and side > 0]
            if scales:
                self.raw.unit_mm = min(scales) * MM_PER_PIXEL
        else:
            sides = (width or 100.0, height or 100.0)
            if wide in REAL and width > 0:
                self.raw.unit_mm = MM_PER_PIXEL
        # y goes down in an SVG file and up in a sketch.
        place = Place(Matrix(d=-1.0), Style(), sides)
        styled = self._styled(self.root, place)
        if styled is not None:
            for child in self.root.children:
                self._draw(child, styled)
        return self.raw

    def _length(self, element: Element, name: str, other: float, whole: float = 0.0,
                ) -> tuple[float, str]:
        """A length in the file's own units, and the unit it was in."""
        found = LENGTH.fullmatch(element.attributes.get(name, ""))
        if found is None:
            return other, ""
        value, unit = float(found[1]), found[2].lower()
        if not math.isfinite(value):
            raise DrawingError("a length in it is no number")
        if unit == "%":
            return value / 100 * whole, unit
        return (value * UNITS[unit], unit) if unit in UNITS else (other, "")

    def _styled(self, element: Element, place: Place) -> Place | None:
        """`place` with the style of `element`, or None when nothing of it is
        seen."""
        values = {name: element.attributes[name].strip().lower() for name in READ
                  if name in element.attributes and name not in ("clip-path", "mask")}
        values |= self._given(element)
        if values.get("display") == "none" or _zero(values.get("opacity", "1")):
            return None
        own = {name.replace("-", "_"): values[name] for name in INHERITED
               if values.get(name, "inherit") != "inherit"}
        return replace(place, style=replace(place.style, **own)) if own else place

    def _given(self, element: Element) -> dict[str, str]:
        """What the style sheets and its own style say of `element`."""
        if element.given is None:
            element.given = self.sheet.of(element, self.raw) | _declared(
                element.attributes.get("style", ""))
        return element.given

    def _cut_by(self, element: Element) -> list[str]:
        """The ids of the clips and masks that `element` names."""
        found = []
        given = self._given(element)
        for name in ("clip-path", "mask"):
            named = REFERENCE.match(given.get(name, element.attributes.get(name, "")).strip())
            if named is not None:
                found.append(named[1])
        return found

    def _draw(self, element: Element, place: Place) -> None:
        tag = element.tag
        self.seen += 1
        if self.seen > MAX_ELEMENTS or place.depth > MAX_DEPTH:
            raise DrawingError("its groups and copies hold too much, or lie too deep in each "
                               "other", "large")
        self.raw.spend(element.size)
        if not tag or tag in HIDDEN:
            return
        place = replace(place, depth=place.depth + 1)
        styled = self._styled(element, place)
        if styled is None:
            return
        if "transform" in element.attributes:
            styled = replace(styled, matrix=styled.matrix
                             @ _transform(element.attributes["transform"]))
        first = len(self.raw.strands)
        if tag in GROUPS:
            if tag == "svg":
                styled = self._window(element, styled)
            for child in element.children:
                self._draw(child, styled)
        elif tag == "use":
            self._copy(element, styled)
        elif tag in SHAPES:
            self._shape(element, styled)
        elif tag in TEXTS:
            self.raw.left["text"] += styled.style.visibility == "visible"
        elif tag == "image":
            self.raw.left["image"] += 1
        elif tag == "foreignObject":
            self.raw.left["other"] += 1
        for name in self._cut_by(element):
            if len(self.raw.strands) > first and self._cuts(name, styled, first):
                self.raw.left["clipped"] += 1

    def _window(self, element: Element, place: Place, other: Element | None = None) -> Place:
        """The place inside an `svg` or a `symbol`, whose sides `other` may
        give, a `use`."""
        sides = other or element
        width, _ = self._length(sides, "width", place.sides[0], place.sides[0])
        height, _ = self._length(sides, "height", place.sides[1], place.sides[1])
        x, _ = self._length(element, "x", 0.0, place.sides[0])
        y, _ = self._length(element, "y", 0.0, place.sides[1])
        box = _numbers(element.attributes.get("viewBox", ""))
        if len(box) != 4 or box[2] <= 0 or box[3] <= 0:
            return replace(place, matrix=place.matrix @ Matrix(e=x, f=y), sides=(width, height))
        along, up = width / box[2], height / box[3]
        fit = element.attributes.get("preserveAspectRatio", "xMidYMid").split()
        if fit and fit[0] == "none":
            return replace(place, sides=(box[2], box[3]), matrix=place.matrix @ Matrix(
                along, 0, 0, up, x - box[0] * along, y - box[1] * up))
        scale = max(along, up) if "slice" in fit else min(along, up)
        name = fit[0].lower() if fit else ""
        # What is left beside the content, before it.
        shares = [0.0 if low in name else 1.0 if high in name else 0.5
                  for low, high in (("xmin", "xmax"), ("ymin", "ymax"))]
        dx = x + shares[0] * (width - box[2] * scale) - box[0] * scale
        dy = y + shares[1] * (height - box[3] * scale) - box[1] * scale
        return replace(place, sides=(box[2], box[3]),
                       matrix=place.matrix @ Matrix(scale, 0, 0, scale, dx, dy))

    def _copy(self, element: Element, place: Place) -> None:
        """What a `use` puts there."""
        name = element.attributes.get("href", "").strip()
        meant = self.ids.get(name[1:]) if name.startswith("#") else None
        if meant is None:
            self.raw.left["other"] += 1
            return
        x, _ = self._length(element, "x", 0.0, place.sides[0])
        y, _ = self._length(element, "y", 0.0, place.sides[1])
        place = replace(place, matrix=place.matrix @ Matrix(e=x, f=y))
        if meant.tag != "symbol":
            self._draw(meant, place)
            return
        styled = self._styled(meant, place)
        if styled is None:
            return
        styled = self._window(meant, replace(styled, depth=styled.depth + 1), element)
        for child in meant.children:
            self._draw(child, styled)

    # ---- Shapes ----

    def _shape(self, element: Element, place: Place) -> None:
        style = place.style
        filled = style.fill not in ("none", "transparent") and not _zero(style.fill_opacity)
        lined = (style.stroke not in ("none", "transparent") and not _zero(style.stroke_opacity)
                 and not _zero(style.stroke_width))
        if style.visibility != "visible" or element.tag == "line" and not lined or not (
                filled or lined):
            return
        self.paths += 1
        one = self.paths if filled and style.fill_rule != "evenodd" else None
        drawn = False
        for curves, closed in self._curves(element, place):
            made = [new for curve in curves for new in place.matrix.curve(curve)]
            if made:
                self.raw.add(Strand(made, closed, filled and element.tag != "line", one))
                drawn = drawn or closed
        # What is seen of a line with a width is its two edges, and its middle
        # is what is read.
        self.raw.left["strokes"] += drawn and not filled

    def _curves(self, element: Element, place: Place) -> Iterator[tuple[list[Curve], bool]]:
        """The curves of a shape in its own frame, and whether each run of
        them is closed."""
        tag, (wide, high) = element.tag, place.sides
        diagonal = math.hypot(wide, high) / math.sqrt(2)

        def length(name: str, whole: float, other: float = 0.0) -> float:
            return self._length(element, name, other, whole)[0]

        if tag == "path":
            yield from path(element.attributes.get("d", ""))
        elif tag == "rect":
            x, y = length("x", wide), length("y", high)
            w, h = length("width", wide), length("height", high)
            if w <= 0 or h <= 0:
                return
            rx, ry = length("rx", wide, -1.0), length("ry", high, -1.0)
            rx, ry = (ry if rx < 0 else rx), (rx if ry < 0 else ry)
            yield _rectangle(x, y, w, h, min(max(rx, 0.0), w / 2), min(max(ry, 0.0), h / 2)), True
        elif tag == "circle":
            r = length("r", diagonal)
            if r > 0:
                yield [whole(complex(length("cx", wide), length("cy", high)), r)], True
        elif tag == "ellipse":
            rx, ry = length("rx", wide, -1.0), length("ry", high, -1.0)
            rx, ry = (ry if rx < 0 else rx), (rx if ry < 0 else ry)
            if rx > 0 and ry > 0:
                there = Matrix(rx, 0, 0, ry, length("cx", wide), length("cy", high))
                yield there.curve(whole(0j, 1.0)), True
        elif tag == "line":
            yield [Line(complex(length("x1", wide), length("y1", high)),
                        complex(length("x2", wide), length("y2", high)))], False
        else:
            numbers = _numbers(element.attributes.get("points", ""))
            points = [complex(x, y) for x, y in zip(numbers[::2], numbers[1::2], strict=False)]
            if len(points) > 1:
                if tag == "polygon" and points[-1] != points[0]:
                    points.append(points[0])
                yield ([Line(a, b) for a, b in zip(points, points[1:], strict=False)],
                       tag == "polygon")

    # ---- Clips ----

    def _cuts(self, name: str, place: Place, first: int) -> bool:
        """Whether the clip or the mask `name` cuts into what was drawn since
        `first`. Drawing programs put one round the whole page, and that one
        cuts nothing."""
        clip = self.ids.get(name)
        if clip is None:
            return False
        where = name, place.matrix, place.sides
        if where not in self.clips:
            self.clips[where] = self._opening(clip, place)
        box = self.clips[where]
        if box is None:
            return True
        drawn = box_round([curve for strand in self.raw.strands[first:] for curve in strand.curves])
        slack = 1e-3 * max(box[2] - box[0], box[3] - box[1], 1e-12)
        return (drawn[0] < box[0] - slack or drawn[1] < box[1] - slack
                or drawn[2] > box[2] + slack or drawn[3] > box[3] + slack)

    def _opening(self, clip: Element, place: Place) -> Box | None:
        """The box of a clip that is one upright rectangle, or None for any
        other, which may cut within its own box."""
        shapes = [child for child in clip.children if child.tag]
        units = clip.attributes.get("clipPathUnits", clip.attributes.get("maskContentUnits", ""))
        if (len(shapes) != 1 or shapes[0].tag not in SHAPES or units == "objectBoundingBox"
                or shapes[0].size > MAX_CLIP):
            return None
        self.raw.spend(clip.size + shapes[0].size)
        matrix = place.matrix
        for element in (clip, shapes[0]):
            matrix = matrix @ _transform(element.attributes.get("transform", ""))
        lines = [new for curves, _ in self._curves(shapes[0], place) for curve in curves
                 for new in matrix.curve(curve)]
        lines = [curve for curve in lines if curve.start != curve.end]
        if not lines:
            return None
        box = box_round(lines)
        slack = 1e-6 * max(box[2] - box[0], box[3] - box[1], 1e-12)
        upright = all(isinstance(curve, Line)
                      and min(abs((curve.end - curve.start).real),
                              abs((curve.end - curve.start).imag)) <= slack
                      for curve in lines)
        return box if upright else None


def _zero(text: str) -> bool:
    """Whether a value is zero, as an opacity that hides a shape. A group may
    hand a long one on to all it holds."""
    found = LENGTH.fullmatch(text) if len(text) <= MAX_ENTITY else None
    return found is not None and float(found[1]) == 0


def _numbers(text: str) -> list[float]:
    """The numbers of a list, as far as it can be read."""
    found = []
    at = GAP.match(text).end()  # type: ignore[union-attr] - it matches nothing too
    while number := NUMBER.match(text, at):
        value = float(number[0])
        if not math.isfinite(value) or len(found) > 4 * MAX_READ:
            raise too_much() if math.isfinite(value) else DrawingError("a number in it is too large")
        found.append(value)
        at = GAP.match(text, number.end()).end()  # type: ignore[union-attr]
    return found


def _transform(text: str) -> Matrix:
    """The transform that a list such as `translate(1 2) rotate(30)` says."""
    made = Matrix()
    for name, inside in CALL.findall(text):
        n = _numbers(inside)
        match name, len(n):
            case "matrix", 6:
                made = made @ Matrix(*n)
            case "translate", 1 | 2:
                made = made @ Matrix(e=n[0], f=n[1] if len(n) > 1 else 0.0)
            case "scale", 1 | 2:
                made = made @ Matrix(a=n[0], d=n[-1])
            case "rotate", 1 | 3:
                c, s = math.cos(math.radians(n[0])), math.sin(math.radians(n[0]))
                x, y = n[1:] if len(n) == 3 else (0.0, 0.0)
                made = made @ Matrix(c, s, -s, c, x - c * x + s * y, y - s * x - c * y)
            case "skewX", 1:
                made = made @ Matrix(c=math.tan(math.radians(n[0])))
            case "skewY", 1:
                made = made @ Matrix(b=math.tan(math.radians(n[0])))
            case _:
                raise DrawingError("it moves a shape in a way this app does not read")
    return made


def _rectangle(x: float, y: float, w: float, h: float, rx: float, ry: float) -> list[Curve]:
    """The sides and the corners of a rectangle."""
    if rx <= 0 or ry <= 0:
        p = [complex(x, y), complex(x + w, y), complex(x + w, y + h), complex(x, y + h)]
        return [Line(a, b) for a, b in zip(p, [*p[1:], p[0]], strict=True)]
    made: list[Curve] = []
    corners = [(x + w - rx, y + ry, -90), (x + w - rx, y + h - ry, 0), (x + rx, y + h - ry, 90),
               (x + rx, y + ry, 180)]
    for cx, cy, start in corners:
        there = Matrix(rx, 0, 0, ry, cx, cy)
        a, b = (cmath.rect(1.0, math.radians(start + turn)) for turn in (0, 90))
        corner = there.curve(Arc(a, b, 0j, math.pi / 2))
        if made and abs(made[-1].end - corner[0].start) > 1e-12 * (w + h):
            made.append(Line(made[-1].end, corner[0].start))
        made += corner
    if abs(made[-1].end - made[0].start) > 1e-12 * (w + h):
        made.append(Line(made[-1].end, made[0].start))
    return made


# ---- Paths -------------------------------------------------------------------


def path(text: str) -> Iterator[tuple[list[Curve], bool]]:
    """The curves of path data, and whether each part of it is closed. As in
    a browser, what comes after a mistake is not drawn."""
    curves: list[Curve] = []
    here = start = 0j
    # The last handle of the curve before, which a smooth one mirrors.
    cubic = quadratic = None
    count = 0
    for command, n in _commands(text):
        count += 1
        if count > MAX_READ:
            raise too_much()
        base = here if command.islower() else 0j
        kind = command.upper()
        points = [base + complex(x, y) for x, y in zip(n[::2], n[1::2], strict=False)]
        first, last = cubic, quadratic
        cubic = quadratic = None
        if kind == "M":
            if curves:
                yield curves, False
            curves, here = [], points[0]
            start = here
            continue
        if kind == "Z":
            if curves:
                if here != start:
                    curves.append(Line(here, start))
                yield curves, True
            curves, here = [], start
            continue
        if kind in "HV":
            to = (complex(base.real + n[0], here.imag) if kind == "H"
                  else complex(here.real, base.imag + n[0]))
            curves.append(Line(here, to))
        elif kind == "L":
            curves.append(Line(here, points[0]))
        elif kind in "CS":
            if kind == "S":
                points.insert(0, 2 * here - first if first is not None else here)
            cubic = points[1]
            curves.append(Cubic(here, *points))
        elif kind in "QT":
            if kind == "T":
                points.insert(0, 2 * here - last if last is not None else here)
            quadratic, to = points
            curves.append(Cubic(here, here + 2 / 3 * (quadratic - here),
                                to + 2 / 3 * (quadratic - to), to))
        else:
            curves += _elliptic(here, base + complex(n[5], n[6]), *n[:5])
        here = curves[-1].end if curves else here
    if curves:
        yield curves, False


COUNTS = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "S": 4, "Q": 4, "T": 2, "A": 7, "Z": 0}


def _commands(text: str) -> Iterator[tuple[str, list[float]]]:
    """The commands of path data with their numbers, until a mistake."""
    at = GAP.match(text).end()  # type: ignore[union-attr] - it matches nothing too
    command = ""
    while at < len(text):
        if text[at].upper() in COUNTS and text[at] not in "eE":
            # The first one is a move.
            if not command and text[at] not in "mM":
                return
            command = text[at]
            at = GAP.match(text, at + 1).end()  # type: ignore[union-attr]
        elif not command or command in "zZ":
            return
        numbers = []
        for n in range(COUNTS[command.upper()]):
            # The two flags of an arc may stand without a gap after them.
            if command in "aA" and n in (3, 4):
                if text[at:at + 1] not in ("0", "1"):
                    return
                numbers.append(float(text[at]))
                at = GAP.match(text, at + 1).end()  # type: ignore[union-attr]
                continue
            found = NUMBER.match(text, at)
            if found is None:
                return
            value = float(found[0])
            if not math.isfinite(value):
                raise DrawingError("a number in it is too large")
            numbers.append(value)
            at = GAP.match(text, found.end()).end()  # type: ignore[union-attr]
        yield command, numbers
        # More points after a move are lines.
        if command in "mM":
            command = "l" if command == "m" else "L"


def _elliptic(a: complex, b: complex, rx: float, ry: float, turned: float, large: float,
              sweep: float) -> list[Curve]:
    """The arc of an ellipse from `a` to `b` (SVG 1.1, F.6.5)."""
    if a == b:
        return []
    rx, ry = abs(rx), abs(ry)
    if rx == 0 or ry == 0:
        return [Line(a, b)]
    way = cmath.rect(1.0, math.radians(turned))
    # Seen where the ellipse is a circle of radius one.
    half = (a - b) / 2 * way.conjugate()
    at = complex(half.real / rx, half.imag / ry)
    far = abs(at)
    if far >= 1:
        rx, ry, at, far = rx * far, ry * far, at / far, 1.0
    side = math.sqrt(max(0.0, 1 - far**2)) / far * (-1 if bool(large) == bool(sweep) else 1)
    middle = complex(at.imag, -at.real) * side
    start, end = at - middle, -at - middle
    turn = cmath.phase(end / start)
    if sweep and turn < 0:
        turn += math.tau
    elif not sweep and turn > 0:
        turn -= math.tau
    centre = complex(middle.real * rx, middle.imag * ry) * way + (a + b) / 2
    if abs(rx - ry) <= 1e-9 * rx:
        return [Arc(a, b, centre, turn)]
    there = Matrix(rx * way.real, rx * way.imag, -ry * way.imag, ry * way.real,
                   centre.real, centre.imag)
    made = there.curve(Arc(start, end, 0j, turn))
    made[0] = made[0]._replace(start=a)
    made[-1] = made[-1]._replace(end=b)
    return made


def read(data: bytes) -> Raw:
    """The curves in the bytes of an SVG file."""
    return Reader(data).read()
