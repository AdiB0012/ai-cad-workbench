"""The curves of a drawing in the plane: lines, arcs and cubic curves (F-701;
architecture, "Outlines from drawings").

Points are complex numbers here: x is the real part and y the imaginary one.
"""

from __future__ import annotations

import cmath
import math
from collections.abc import Iterable
from dataclasses import dataclass
from typing import NamedTuple

# x and y of the lowest and of the highest corner.
Box = tuple[float, float, float, float]


class Line(NamedTuple):
    start: complex
    end: complex


class Arc(NamedTuple):
    """An arc round `centre`. `turn` is the angle it goes, in radians, above
    zero counter-clockwise; at 2 pi it is a whole circle."""

    start: complex
    end: complex
    centre: complex
    turn: float

    @property
    def radius(self) -> float:
        return abs(self.start - self.centre)

    @property
    def middle(self) -> complex:
        return self.centre + (self.start - self.centre) * cmath.rect(1.0, self.turn / 2)


class Cubic(NamedTuple):
    """A cubic Bezier curve."""

    start: complex
    first: complex
    second: complex
    end: complex


type Curve = Line | Arc | Cubic
type Simple = Line | Arc


def whole(centre: complex, radius: float) -> Arc:
    """A whole circle."""
    return Arc(centre + radius, centre + radius, centre, math.tau)


def cubics(centre: complex, radius: float, start: float, turn: float) -> list[Cubic]:
    """The arc round `centre` from the angle `start` as cubic curves of at
    most 45 degrees, for what a file then stretches to an ellipse. They are
    4e-6 of the radius off."""
    count = max(1, math.ceil(abs(turn) / (math.pi / 4) - 1e-9))
    step = turn / count
    reach = 4 / 3 * math.tan(step / 4)
    made = []
    for n in range(count):
        a = cmath.rect(radius, start + n * step)
        b = cmath.rect(radius, start + (n + 1) * step)
        made.append(Cubic(centre + a, centre + a * (1 + reach * 1j),
                          centre + b * (1 - reach * 1j), centre + b))
    return made


def through(start: complex, middle: complex, end: complex, flat: float) -> Simple:
    """The arc from `start` over `middle` to `end`, or the line when it
    bulges less than `flat`."""
    chord = end - start
    if chord == 0:
        return whole((start + middle) / 2, abs(middle - start) / 2)._replace(start=start, end=end)
    # Where the middle lies, seen along the chord from its start.
    seen = (middle - start) / chord
    if abs(seen.imag) * abs(chord) < flat and -1e-9 <= seen.real <= 1 + 1e-9:
        return Line(start, end)
    # The centre lies on the chord's bisector, as far from the middle as from
    # the start.
    height = (abs(seen) ** 2 - seen.real) / (2 * seen.imag)
    centre = start + chord * complex(0.5, height)
    turn = cmath.phase((middle - centre) / (start - centre)) % math.tau
    whole_turn = cmath.phase((end - centre) / (start - centre)) % math.tau
    if turn > whole_turn:
        whole_turn -= math.tau
    return Arc(start, end, centre, whole_turn)


def moved(curve: Curve, start: complex, end: complex) -> Curve:
    """`curve` from `start` to `end`, which lie next to its own ends."""
    if start == curve.start and end == curve.end:
        return curve
    if isinstance(curve, Line):
        return Line(start, end)
    if isinstance(curve, Cubic):
        return Cubic(start, curve.first + start - curve.start,
                     curve.second + end - curve.end, end)
    return through(start, curve.middle, end, 0.0)


def back(curve: Curve) -> Curve:
    """`curve` the other way round."""
    if isinstance(curve, Line):
        return Line(curve.end, curve.start)
    if isinstance(curve, Cubic):
        return Cubic(*reversed(curve))
    return Arc(curve.end, curve.start, curve.centre, -curve.turn)


@dataclass(frozen=True)
class Matrix:
    """What a transform makes of a point: `a x + c y + e`, `b x + d y + f`."""

    a: float = 1.0
    b: float = 0.0
    c: float = 0.0
    d: float = 1.0
    e: float = 0.0
    f: float = 0.0

    def __matmul__(self, other: Matrix) -> Matrix:
        return Matrix(self.a * other.a + self.c * other.b, self.b * other.a + self.d * other.b,
                      self.a * other.c + self.c * other.d, self.b * other.c + self.d * other.d,
                      self.a * other.e + self.c * other.f + self.e,
                      self.b * other.e + self.d * other.f + self.f)

    def at(self, p: complex) -> complex:
        return complex(self.a * p.real + self.c * p.imag + self.e,
                       self.b * p.real + self.d * p.imag + self.f)

    @property
    def even(self) -> bool:
        """Whether it leaves a circle round."""
        large = max(abs(self.a), abs(self.b), abs(self.c), abs(self.d))
        return (abs(self.a**2 + self.b**2 - self.c**2 - self.d**2) <= 1e-9 * large**2
                and abs(self.a * self.c + self.b * self.d) <= 1e-9 * large**2)

    @property
    def flips(self) -> bool:
        return self.a * self.d - self.b * self.c < 0

    def curve(self, curve: Curve) -> list[Curve]:
        if isinstance(curve, Line):
            return [Line(self.at(curve.start), self.at(curve.end))]
        if isinstance(curve, Cubic):
            return [Cubic(*(self.at(p) for p in curve))]
        if self.even:
            return [Arc(self.at(curve.start), self.at(curve.end), self.at(curve.centre),
                        -curve.turn if self.flips else curve.turn)]
        out = curve.start - curve.centre
        return [Cubic(*(self.at(p) for p in piece))
                for piece in cubics(curve.centre, abs(out), cmath.phase(out), curve.turn)]


def box_round(curves: Iterable[Curve]) -> Box:
    """The box round the points that name `curves`."""
    points = []
    for curve in curves:
        if isinstance(curve, Arc):
            reach = complex(curve.radius, curve.radius)
            points += [curve.centre - reach, curve.centre + reach]
        else:
            points += curve
    if not points:
        return 0.0, 0.0, 0.0, 0.0
    xs, ys = [p.real for p in points], [p.imag for p in points]
    return min(xs), min(ys), max(xs), max(ys)
