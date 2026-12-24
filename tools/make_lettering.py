# /// script
# requires-python = ">=3.12"
# dependencies = ["fonttools==4.69.1", "shapely==2.2.0"]
# ///
"""Draws the app's lettering from its font (ACW-99; Appendix B, 4.3).

    uv run tools/make_lettering.py MPLUSRounded1c-Bold.ttf

The app cuts text into parts and raises it on them. It carries no font file
and no font engine: `crates/acw-rules/data/lettering/letters.json` holds each
letter as lines and arcs, so a part rebuilds the same on every system
(NF-09), and the kernel meets only planes and cylinders. This script makes
that file. It runs when the font or the set of letters changes, never in a
build.

The font is M PLUS Rounded 1c Bold, version 1.060, under the SIL Open Font
License 1.1 (licenses/OFL-1.1-Rounded-Mplus.txt):
https://github.com/google/fonts/blob/main/ofl/mplusrounded1c/MPLUSRounded1c-Bold.ttf

What it changes: the curves become arcs, at most `OFF` away from the font's
own; each letter gets `TRACKING` more room, since a nozzle needs a wider gap
than a page does; and a letter whose accent reaches out of its room, such as
"î", gets so much more that no two letters meet, whichever they are.

Units: 10,000 to the height of a capital letter.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from pathlib import Path

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont
from shapely import maximum_inscribed_circle
from shapely.geometry import LineString, Polygon
from shapely.geometry.base import BaseGeometry
from shapely.ops import unary_union

OUT = Path(__file__).resolve().parents[1] / "crates/acw-rules/data/lettering/letters.json"
SHA256 = "c698330e24aadd0da80cab1f321eee9c052d41b66ef84e7e5379e81fb084a890"
SOURCE = ("Rounded Mplus 1c Bold 1.060, Copyright 2016 The Rounded M+ Project Authors, "
          "SIL Open Font License 1.1")

UNIT = 10_000
# How far an arc may leave the font's own curve: 0.2 % of a capital's height,
# 0.01 mm on a letter 5 mm high.
OFF = 20.0
# Room added after each letter, so the gap between two letters is about as
# wide as their thinnest stroke: a printer needs both. No gap is smaller than
# this.
TRACKING = 1000
# Two pieces of an outline meet smoothly when they turn by less than this, in
# degrees; otherwise there is a corner.
SMOOTH_DEG = 4.0
# How far one arc may bend away from the way a curve goes at its end, in
# degrees. The window draws no line where faces turn by less than 1 degree.
BEND_DEG = 0.45
# How far apart the points lie that an arc is fitted to.
STEP = 40.0
# A piece shorter than this is left out.
SHORT = 15.0
# An arc that rises less than this above its chord is drawn as a line.
FLAT = 2.0

# ASCII, Latin-1 and Latin Extended-A, which write the languages of Europe
# that use Latin letters, the Romanian letters with a comma, and signs that
# parts carry: arrows, the diameter sign, degrees.
SIGNS = "ȘșȚț" "←↑→↓↔↕↖↗↘↙" "⌀Ω€™" "–—‘’‚“”„•…"
LETTERS = [chr(c) for c in (*range(0x21, 0x7F), *range(0xA1, 0x180)) if c != 0xAD] + list(SIGNS)

P = tuple[float, float]
# A line: its end. An arc: a point on it and its end.
Piece = tuple[P] | tuple[P, P]


def sub(a: P, b: P) -> P:
    return (a[0] - b[0], a[1] - b[1])


def dot(a: P, b: P) -> float:
    return a[0] * b[0] + a[1] * b[1]


def cross(a: P, b: P) -> float:
    return a[0] * b[1] - a[1] * b[0]


def unit(a: P) -> P:
    size = math.hypot(*a)
    return (a[0] / size, a[1] / size)


def turn(a: P, b: P) -> float:
    return math.degrees(abs(math.atan2(cross(a, b), dot(a, b))))


# ---- The font's outlines ---------------------------------------------------


def outlines(font: TTFont, glyphs: object, name: str, scale: float) -> list[list[tuple[P, ...]]]:
    """Each contour as its pieces: a line (from, to) or a quadratic curve
    (from, control, to)."""
    pen = DecomposingRecordingPen(glyphs)
    glyphs[name].draw(pen)  # type: ignore[index]
    contours: list[list[tuple[P, ...]]] = []
    pieces: list[tuple[P, ...]] = []
    at: P = (0.0, 0.0)
    start: P = at

    def put(*points: P) -> None:
        nonlocal at
        if math.hypot(*sub(points[-1], at)) > 1e-9:
            pieces.append((at, *points))
            at = points[-1]

    def scaled(p: P) -> P:
        return (p[0] * scale, p[1] * scale)

    for op, args in pen.value:
        if op == "moveTo":
            pieces, at = [], scaled(args[0])
            start = at
        elif op == "lineTo":
            put(scaled(args[0]))
        elif op == "qCurveTo":
            *controls, end = args
            if end is None:
                # A contour of controls alone starts halfway between two.
                at = start = end = ((controls[-1][0] + controls[0][0]) / 2,
                                    (controls[-1][1] + controls[0][1]) / 2)
                at = start = scaled(start)
                pieces = []
            for i, control in enumerate(controls):
                last = i == len(controls) - 1
                to = end if last else ((control[0] + controls[i + 1][0]) / 2,
                                       (control[1] + controls[i + 1][1]) / 2)
                put(scaled(control), scaled(to))
        elif op == "closePath":
            put(start)
            contours.append(pieces)
        else:
            raise SystemExit(f"{name}: {op} is not read")
    return contours


def ends(piece: tuple[P, ...]) -> tuple[P, P]:
    """The way a piece runs at its start and at its end."""
    return unit(sub(piece[1], piece[0])), unit(sub(piece[-1], piece[-2]))


def on(piece: tuple[P, ...], t: float) -> P:
    a, c, b = piece
    s = 1 - t
    return (s * s * a[0] + 2 * s * t * c[0] + t * t * b[0],
            s * s * a[1] + 2 * s * t * c[1] + t * t * b[1])


# ---- Curves to arcs --------------------------------------------------------


class Run:
    """Points along a smooth run of curves, with the way it goes at each."""

    def __init__(self, curves: list[tuple[P, ...]], first: P | None, last: P | None) -> None:
        self.points: list[P] = [curves[0][0]]
        self.ways: list[P] = [first or ends(curves[0])[0]]
        for curve in curves:
            a, c, b = curve
            n = max(4, math.ceil((math.hypot(*sub(c, a)) + math.hypot(*sub(b, c))) / STEP))
            for k in range(1, n + 1):
                t = k / n
                self.points.append(on(curve, t))
                self.ways.append(unit((
                    (1 - t) * (c[0] - a[0]) + t * (b[0] - c[0]),
                    (1 - t) * (c[1] - a[1]) + t * (b[1] - c[1]))))
        if last is not None:
            self.ways[-1] = last

    def fits(self, i: int, j: int) -> list[Piece] | None:
        """One or two arcs from point i to point j that go the run's way at
        both, or None where they leave it by more than `OFF`."""
        pieces = biarc(self.points[i], self.ways[i], self.points[j], self.ways[j])
        if pieces is None:
            return None
        one = single(self.points[i], self.ways[i], pieces, self.ways[j])
        for tried in ([one] if one else []) + [pieces]:
            if self.near(i, j, tried):
                return tried
        return None

    def near(self, i: int, j: int, pieces: list[Piece]) -> bool:
        checks = [Arc.through(a, p) for a, p in zip(
            [self.points[i], *(p[-1] for p in pieces)], pieces, strict=False)]
        for p in self.points[i + 1:j]:
            if min(arc.off(p) for arc in checks) > OFF:
                return False
        return True

    def pieces(self) -> list[Piece]:
        out: list[Piece] = []
        i, last = 0, len(self.points) - 1
        while i < last:
            found = None
            for j in range(last, i, -1):
                found = self.fits(i, j)
                if found is not None:
                    break
            if found is None:
                raise SystemExit(f"no arc fits at {self.points[i]}")
            out.extend(found)
            i = j
        return out


class Arc:
    def __init__(self, centre: P, r: float, a: P, m: P, b: P) -> None:
        self.centre, self.r, self.a, self.m, self.b = centre, r, a, m, b

    @staticmethod
    def through(a: P, piece: Piece) -> Arc:
        if len(piece) == 1:
            return Arc((0.0, 0.0), 0.0, a, a, piece[0])
        m, b = piece
        ab, am = sub(b, a), sub(m, a)
        d = 2 * cross(am, ab)
        ux = (ab[1] * dot(am, am) - am[1] * dot(ab, ab)) / d
        uy = (am[0] * dot(ab, ab) - ab[0] * dot(am, am)) / d
        return Arc((a[0] + ux, a[1] + uy), math.hypot(ux, uy), a, m, b)

    def off(self, p: P) -> float:
        """How far `p` lies from the arc."""
        near = min(math.hypot(*sub(p, self.a)), math.hypot(*sub(p, self.b)))
        if self.r == 0.0:
            along = sub(self.b, self.a)
            t = dot(sub(p, self.a), along) / dot(along, along)
            return abs(cross(unit(along), sub(p, self.a))) if 0 <= t <= 1 else near
        # Inside the arc's span: on the middle's side of the chord.
        chord = sub(self.b, self.a)
        same = cross(chord, sub(p, self.a)) * cross(chord, sub(self.m, self.a)) > 0
        return min(abs(math.hypot(*sub(p, self.centre)) - self.r), near) if same else near


def biarc(a: P, u: P, b: P, v: P) -> list[Piece] | None:
    """Two arcs that leave `a` along `u`, reach `b` along `v` and meet
    smoothly between them, or one line where that is straight."""
    w = sub(b, a)
    size = math.hypot(*w)
    if size < 1e-9:
        return None
    if turn(u, w) < 0.05 and turn(v, w) < 0.05:
        return [(b,)]
    # The control points lie `d` along each end's way, as Bolton's equal
    # chords have it: |w - d (u + v)| = 2 d.
    s = (u[0] + v[0], u[1] + v[1])
    qa, qb, qc = 4 - dot(s, s), 2 * dot(w, s), -dot(w, w)
    if abs(qa) < 1e-12:
        if abs(qb) < 1e-12:
            return None
        d = -qc / qb
    else:
        root = qb * qb - 4 * qa * qc
        if root < 0:
            return None
        d = (-qb + math.sqrt(root)) / (2 * qa)
    if d <= 0 or d > 4 * size:
        return None
    p, q = (a[0] + d * u[0], a[1] + d * u[1]), (b[0] - d * v[0], b[1] - d * v[1])
    joint = ((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
    out: list[Piece] = []
    for start, corner, end in ((a, p, joint), (joint, q, b)):
        middle = tip(start, corner, end)
        out.append((end,) if middle is None else (middle, end))
    return out


def single(a: P, u: P, pieces: list[Piece], v: P) -> list[Piece] | None:
    """One arc for the two of a biarc, where it still goes the same ways at
    its ends, near enough that no corner shows."""
    if len(pieces) != 2:
        return None
    middle, b = pieces[0][-1], pieces[1][-1]
    if abs(cross(sub(b, a), sub(middle, a))) < FLAT * math.dist(a, b):
        return None
    arc = Arc.through(a, (middle, b))
    out, back = sub(a, arc.centre), sub(b, arc.centre)
    sense = 1.0 if cross(sub(middle, a), sub(b, middle)) > 0 else -1.0
    first, last = (-sense * out[1], sense * out[0]), (-sense * back[1], sense * back[0])
    return [(middle, b)] if turn(u, first) < BEND_DEG and turn(v, last) < BEND_DEG else None


def tip(a: P, corner: P, b: P) -> P | None:
    """The middle of the arc from `a` to `b` whose ends run toward and from
    `corner`; None where the three lie on a line."""
    half = math.hypot(*sub(b, a)) / 2
    mid = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
    out = sub(corner, mid)
    rise = math.hypot(*out)
    if half < 1e-9 or rise < 1e-3:
        return None
    # The arc rises above its chord by half * tan(theta / 2), the corner by
    # half * tan(theta).
    up = half * math.tan(math.atan2(rise, half) / 2)
    return (mid[0] + out[0] / rise * up, mid[1] + out[1] / rise * up)


def finely(piece: tuple[P, ...]) -> list[P]:
    """Points along a piece, from its start, its end left out."""
    return [piece[0]] if len(piece) == 2 else [on(piece, k / 16) for k in range(16)]


def drawn(contour: list[tuple[P, ...]]) -> list[Piece]:
    """A contour as lines and arcs, from its first corner or straight side
    on; its last piece ends where the first starts."""
    n = len(contour)

    def smooth(i: int) -> bool:
        return turn(ends(contour[i - 1])[1], ends(contour[i])[0]) < SMOOTH_DEG

    # Start at a line or behind a corner, so no run of curves wraps round.
    start = next((i for i in range(n) if len(contour[i]) == 2 or not smooth(i)
                  or len(contour[i - 1]) == 2), 0)
    pieces = contour[start:] + contour[:start]
    out: list[Piece] = []
    i = 0
    while i < n:
        if len(pieces[i]) == 2:
            out.append((pieces[i][1],))
            i += 1
            continue
        j = i + 1
        while j < n and len(pieces[j]) == 3 and turn(ends(pieces[j - 1])[1], ends(pieces[j])[0]) < SMOOTH_DEG:
            j += 1

        # A curve that runs into a line takes the line's own way.
        def way(k: int, end: int) -> P | None:
            line = pieces[k % n]
            if len(line) != 2:
                return None
            here = ends(line)[0]
            there = ends(pieces[j - 1])[1] if end else ends(pieces[i])[0]
            return here if turn(here, there) < SMOOTH_DEG else None

        out.extend(Run(pieces[i:j], way(i - 1, 0), way(j, 1)).pieces())
        i = j
    return out


def rounded(pieces: list[Piece]) -> list[tuple[tuple[int, int], ...]]:
    """The pieces in whole units, without those too short to matter."""
    points = [tuple((round(p[0]), round(p[1])) for p in piece) for piece in pieces]
    out: list[tuple[tuple[int, int], ...]] = []
    at = points[-1][-1]
    for piece in points:
        if math.dist(at, piece[-1]) < SHORT:
            # Its neighbour takes over its end.
            if out:
                out[-1] = (*out[-1][:-1], piece[-1])
            continue
        out.append(piece)
        at = piece[-1]
    if out[-1][-1] != points[-1][-1]:
        out[-1] = (*out[-1][:-1], points[-1][-1])
    # An arc that rises less than `FLAT` above its chord is a line.
    at = out[-1][-1]
    for i, piece in enumerate(out):
        end = piece[-1]
        if len(piece) == 2 and abs(cross(sub(end, at), sub(piece[0], at))) < FLAT * math.dist(at, end):
            out[i] = (end,)
        at = end
    return out


# ---- What a letter measures ------------------------------------------------


def ring(pieces: list[tuple[tuple[int, int], ...]]) -> list[P]:
    """The outline as a fine polygon."""
    points: list[P] = []
    at: P = pieces[-1][-1]
    for piece in pieces:
        if len(piece) == 1:
            points.append(piece[0])
        else:
            arc = Arc.through(at, piece)
            a0 = math.atan2(at[1] - arc.centre[1], at[0] - arc.centre[0])
            sweep = 0.0
            for p, q in ((at, piece[0]), (piece[0], piece[1])):
                u, v = sub(p, arc.centre), sub(q, arc.centre)
                sweep += math.atan2(cross(u, v), dot(u, v))
            n = max(2, math.ceil(abs(sweep) / math.radians(5)))
            points.extend((arc.centre[0] + arc.r * math.cos(a0 + sweep * k / n),
                           arc.centre[1] + arc.r * math.sin(a0 + sweep * k / n))
                          for k in range(1, n))
            points.append(piece[1])
        at = piece[-1]
    return points


def extent(loops: list[list[tuple[tuple[int, int], ...]]]) -> list[int]:
    """The box round the outlines: left, bottom, right and top."""
    points: list[P] = []
    for loop in loops:
        at: P = loop[-1][-1]
        for piece in loop:
            points.append(piece[-1])
            if len(piece) == 2:
                arc = Arc.through(at, piece)
                # Where the arc runs level or plumb, if it gets there.
                points.extend(p for p in ((arc.centre[0] + arc.r * x, arc.centre[1] + arc.r * y)
                                          for x, y in ((1, 0), (0, 1), (-1, 0), (0, -1)))
                              if arc.off(p) < 1e-6)
            at = piece[-1]
    xs, ys = zip(*points, strict=True)
    return [math.floor(min(xs)), math.floor(min(ys)), math.ceil(max(xs)), math.ceil(max(ys))]


def parts(shape: BaseGeometry) -> list[Polygon]:
    return [g for g in getattr(shape, "geoms", [shape]) if not g.is_empty]


def stroke(shape: BaseGeometry) -> float:
    """The width of the letter's thinnest stroke: the widest round pen that
    still draws all of it. A pen misses a sharp corner of any letter, so what
    it misses counts only when it is a stroke: a whole piece, or a place
    longer than the pen is wide."""
    pieces = parts(shape)

    def draws(width: float) -> bool:
        for piece in pieces:
            left = piece.buffer(-width / 2, quad_segs=16)
            if left.is_empty:
                return False
            missed = piece.difference(left.buffer(width / 2 + 1.0, quad_segs=16))
            if any(m.area > 1.2 * width * width for m in parts(missed)):
                return False
        return True

    low, high = 0.0, 4000.0
    while high - low > 2.0:
        middle = (low + high) / 2
        low, high = (middle, high) if draws(middle) else (low, middle)
    return low


def opening(shape: BaseGeometry) -> float | None:
    """The width of the letter's smallest hole, such as that of an e: the
    circle that fits into it."""
    circles = [2 * maximum_inscribed_circle(Polygon(hole), tolerance=1.0).length
               for piece in parts(shape) for hole in piece.interiors]
    return min(circles, default=None)


def letter(char: str, font: TTFont, glyphs: object, scale: float) -> dict[str, object]:
    name = font.getBestCmap().get(ord(char))
    if name is None:
        raise SystemExit(f"the font has no {char!r}")
    loops = [rounded(drawn(c)) for c in outlines(font, glyphs, name, scale)]
    rings = [Polygon(ring(loop)) for loop in loops]
    for i, one in enumerate(rings):
        if not one.is_valid:
            raise SystemExit(f"{char!r}: outline {i} crosses itself")
    # An outline inside an odd number of others is a hole of the smallest.
    around = [[j for j, other in enumerate(rings) if j != i and other.contains(one)]
              for i, one in enumerate(rings)]
    pieces = []
    shapes = []
    for i, loop in enumerate(loops):
        if len(around[i]) % 2:
            continue
        inner = [j for j in range(len(loops)) if i in around[j] and len(around[j]) == len(around[i]) + 1]
        shapes.append(Polygon(rings[i].exterior, [rings[j].exterior for j in inner]))
        pieces.append([(loop, ring_is_ccw(rings[i]))]
                      + [(loops[j], not ring_is_ccw(rings[j])) for j in inner])
    whole = unary_union(shapes)
    if abs(whole.area - sum(s.area for s in shapes)) > 1.0:
        raise SystemExit(f"{char!r}: two outlines overlap")
    # How far the outline strays from the font's own, both ways.
    lines = [LineString([p for piece in c for p in finely(piece)] + [c[0][0]])
             for c in outlines(font, glyphs, name, scale)]
    off = max(line.hausdorff_distance(LineString([*one.exterior.coords]))
              for line, one in zip(lines, rings, strict=True))
    if off > 2 * OFF:
        raise SystemExit(f"{char!r}: an outline strays {off:.0f} from the font's")
    detail = min(w for w in (stroke(whole), opening(whole)) if w is not None)
    # An accent may reach out of the letter's room, on the page over the letter
    # beside it. Here the room grows to hold it.
    left, bottom, right, top = extent(loops)
    by = max(0, -left)
    width = round(glyphs[name].width * scale)  # type: ignore[index]
    return {"advance": by + max(width, right) + TRACKING,
            "box": [left + by, bottom, right + by, top], "detail": int(detail),
            "pieces": [[path(loop, forward, by) for loop, forward in piece] for piece in pieces]}


def ring_is_ccw(polygon: Polygon) -> bool:
    return bool(polygon.exterior.is_ccw)


def path(loop: list[tuple[tuple[int, int], ...]], forward: bool, by: int) -> str:
    """An outline in words, moved right `by`: `M x y`, then `L x y` for a line
    and `A mx my x y` for an arc through a point. Outer ones run
    counter-clockwise, holes clockwise."""
    loop = [tuple((x + by, y) for x, y in piece) for piece in loop]
    if not forward:
        starts = [loop[-1][-1], *(p[-1] for p in loop[:-1])]
        loop = [(*piece[:-1], start) for piece, start in zip(loop, starts, strict=True)][::-1]
    x, y = loop[-1][-1]
    words = [f"M{x} {y}"]
    for piece in loop:
        numbers = " ".join(str(v) for p in piece for v in p)
        words.append(("L" if len(piece) == 1 else "A") + numbers)
    return "".join(words)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("font", type=Path)
    args = parser.parse_args()
    if hashlib.sha256(args.font.read_bytes()).hexdigest() != SHA256:
        raise SystemExit("this is not the font file the letters were drawn from; see SHA256")
    font = TTFont(args.font)
    glyphs = font.getGlyphSet()
    scale = UNIT / font["glyf"]["H"].yMax
    letters = {char: letter(char, font, glyphs, scale) for char in sorted(set(LETTERS))}
    space = round(glyphs[font.getBestCmap()[0x20]].width * scale) + TRACKING
    lines = [f'  {json.dumps(c, ensure_ascii=False)}: {json.dumps(v, separators=(",", ":"))}'
             for c, v in letters.items()]
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("{\n" + f'"source": {json.dumps(SOURCE)},\n"capital": {UNIT},\n"space": {space},\n'
                   + '"letters": {\n' + ",\n".join(lines) + "\n}\n}\n", encoding="utf-8", newline="\n")
    count = sum(p.count("L") + p.count("A") for v in letters.values() for q in v["pieces"] for p in q)
    print(f"{len(letters)} letters, {count} lines and arcs, {OUT.stat().st_size} bytes", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
