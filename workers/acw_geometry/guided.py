"""A loft that follows lines along it (F-101): its guides.

A smooth loft knows its profiles alone, so between two of them it goes its own
way. A guide is a line drawn along the loft that says how far the loft reaches
to one side, such as the upper edge of a nose cone in a side view. The
profiles then give the shape of the loft, and the guides its size:

- Where a guide says how high the loft is, each profile is stretched until it
  reaches the guide, and no other way. So a profile keeps its shape, and a
  round one becomes an oval.
- Between two profiles the shape goes over from the one to the other, level at
  neither unless the profiles are, and never past either of them (Fritsch and
  Carlson, "Monotone Piecewise Cubic Interpolation", SIAM Journal on Numerical
  Analysis 17 (2), 1980).
- On a side without a guide, the size goes over in the same way.

The loft is then an ordinary smooth one (`acw_geometry.loft`) through more
sections than it has profiles. They stand close where a guide bends and wide
apart where it runs straight, until the surface lies within `NEAR_MM` of every
guide.
"""

from __future__ import annotations

from collections.abc import Callable, Sequence
from dataclasses import dataclass

import numpy as np
from numpy.typing import NDArray
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.Geom import Geom_BSplineCurve
from OCP.gp import gp_Pnt
from OCP.TopAbs import TopAbs_REVERSED
from OCP.TopoDS import TopoDS_Wire
from scipy.interpolate import PchipInterpolator

from acw_geometry import stitch
from acw_geometry.match import edges_round

Floats = NDArray[np.float64]

# The spline a smooth loft lays through its sections, from the places that say
# how far apart they lie: weights of the sections, one row for each of so many
# places from every section on, and one for the last section.
Spline = Callable[[Floats, int], Floats]

# How near the loft comes to its guides (mm): a tenth of what a printer can
# show.
NEAR_MM = 0.02
# The most sections of a guided loft, its profiles among them. More would not
# come nearer to a guide with a corner, and each costs the kernel time.
MOST_SECTIONS = 48
# How many sections lie between two ends at least, so that the shape goes over
# from profile to profile as it should.
FEWEST_STEPS = 6
# Two sections closer than this share of the loft's length are one place.
SAME_PLACE = 1e-3
# Points on each side of a section by which its size is found, and every how
# manyth of them says how far apart two sections lie (`loft.SPREAD`).
AROUND = 48
SPREAD = 3
# Points along the loft, from one section to the next, that are held against
# the guides while it is made, and once it is.
LOOKS = 4
LAST_LOOKS = 12
# Points on each curve of a guide.
ON_GUIDE = 400
# A line may run back by this much before it counts as running back (mm), and
# end this much before the profile it should reach.
SLACK_MM = 0.01
# The least a loft measures from side to side (mm).
LEAST_MM = 0.05


class GuideError(Exception):
    """A guide the loft cannot follow. `line` says which, counted from 0, or
    None where the profiles are at fault."""

    def __init__(self, line: int | None, message: str) -> None:
        super().__init__(message)
        self.line = line


@dataclass(frozen=True)
class Guide:
    """A line along the loft. `points` holds places on it, by how far along the
    loft they lie and how far across. It is the edge of the loft on the side of
    `across`, a base axis, that `sense` points to, 1 or -1. `mirrored` makes
    its mirror image the edge on the other side."""

    points: Floats
    across: int
    sense: int
    mirrored: bool

    def reaches(self, along: Floats) -> Floats:
        """How far across the line lies at the places `along`."""
        return np.interp(along, self.points[:, 0], self.points[:, 1])


@dataclass
class Followed:
    """How far the loft lies from a guide at most (mm), and where along it."""

    mm: float
    at_mm: float


@dataclass
class Guided:
    """The sections of a guided loft: the strips of `loft._strips` with more
    curves in each, for each section the profile it stands at or follows, and
    how near the loft stays to each guide."""

    strips: list[list[Geom_BSplineCurve]]
    profiles: list[int]
    followed: list[Followed]


def line_along(wire: TopoDS_Wire, axis: int, across: int) -> Floats:
    """Places on the line `wire`, along the base axis `axis`. Raises
    `ValueError` with the place where the line runs back."""
    rows = []
    for edge in edges_round(wire):
        curve = BRepAdaptor_Curve(edge)
        ends = curve.FirstParameter(), curve.LastParameter()
        if edge.Orientation() == TopAbs_REVERSED:
            ends = ends[1], ends[0]
        for t in np.linspace(*ends, ON_GUIDE):
            point = curve.Value(float(t)).Coord()
            rows.append((point[axis], point[across]))
    points = np.array(rows)
    if points[-1, 0] < points[0, 0]:
        points = points[::-1]
    furthest = np.maximum.accumulate(points[:, 0])
    back = furthest - points[:, 0]
    if back.max() > SLACK_MM:
        raise ValueError(float(points[int(back.argmax()), 0]))
    # Upright for a moment, or a hair back: each place once.
    keep = np.concatenate([[True], np.diff(furthest) > 1e-9])
    # Of several points above each other the first stays, where the line came from.
    return points[keep]


def _extents(points: Floats, sides: int) -> tuple[Floats, Floats]:
    """The least and the greatest of `points` along its second to last axis,
    which holds `AROUND` + 1 places on each of `sides` curves: between two
    places where the greatest lies between them."""
    shape = points.shape
    curves = points.reshape(*shape[:-2], sides, AROUND + 1, shape[-1])

    def greatest(values: Floats) -> Floats:
        peak = values.max(axis=(-3, -2))
        # The top of the parabola through three places in a row.
        a, b, c = values[..., :-2, :], values[..., 1:-1, :], values[..., 2:, :]
        bend = a - 2 * b + c
        top = (b >= a) & (b >= c) & (bend < -1e-15)
        rise = np.where(top, -(a - c) ** 2 / np.where(top, 8 * bend, 1.0), 0.0)
        return np.maximum(peak, np.where(top, b + rise, -np.inf).max(axis=(-3, -2)))

    return -greatest(-curves), greatest(curves)


class _Shape:
    """The shape of the profiles, freed from their size, and how it goes over
    from one to the next. `rows[i]` holds the control points of profile i and
    then places on it, each by its two coordinates across the loft."""

    def __init__(self, at: Floats, rows: Floats, poles: int, sides: int) -> None:
        self.poles, self.sides = poles, sides
        low, high = _extents(rows[:, poles:], sides)
        self.low, self.high = PchipInterpolator(at, low), PchipInterpolator(at, high)
        middle, half = (low + high) / 2, (high - low) / 2
        self.shape = PchipInterpolator(at, (rows - middle[:, None]) / half[:, None])

    def sections(self, along: Floats, guides: Sequence[Guide], ways: tuple[int, int]) -> Floats:
        """The control points and places of the sections at `along`."""
        low, high = self.low(along), self.high(along)
        for guide in guides:
            edge = guide.reaches(along)
            side, other = (high, low) if guide.sense > 0 else (low, high)
            side[:, ways.index(guide.across)] = edge
            if guide.mirrored:
                other[:, ways.index(guide.across)] = -edge
        wide = high - low
        if wide.min() < LEAST_MM:
            place = along[int(wide.min(axis=1).argmin())]
            raise GuideError(None, f"its sides meet at {place:.2f} mm along the loft, so nothing "
                                   "is left between them; let the loft start or end before that")
        rows = self.shape(along)
        own_low, own_high = _extents(rows[:, self.poles:], self.sides)
        share = wide / (own_high - own_low)
        made: Floats = low[:, None] + (rows - own_low[:, None]) * share[:, None]
        return made


def _off(line: Floats, along: Floats, edge: Floats) -> Floats:
    """How far each of the places (`along`, `edge`) lies from `line`."""
    a, b = line[:-1], line[1:]
    way = b - a
    square = (way ** 2).sum(axis=1)
    places = np.stack([along, edge], axis=1)
    out = np.empty(len(places))
    for i, place in enumerate(places):
        share = np.clip(((place - a) * way).sum(axis=1) / square, 0, 1)
        out[i] = np.sqrt((((a + way * share[:, None]) - place) ** 2).sum(axis=1).min())
    return out


def follow(strips: Sequence[Sequence[Geom_BSplineCurve]], axis: int, guides: Sequence[Guide],
           spline: Spline) -> Guided:
    """The sections of the loft through `strips` along the base axis `axis`
    that follows `guides`. Its profiles stand square to the axis."""
    ways = tuple(way for way in range(3) if way != axis)
    assert len(ways) == 2
    count = len(strips[0])
    sides = len(strips)
    poles = [strip[0].NbPoles() for strip in strips]
    rows = np.empty((count, sum(poles) + sides * (AROUND + 1), 3))
    for i in range(count):
        held = [curve[i].Pole(k + 1).Coord() for curve in strips for k in range(curve[i].NbPoles())]
        for curve in strips:
            first, last = curve[i].FirstParameter(), curve[i].LastParameter()
            held += [curve[i].Value(float(t)).Coord()
                     for t in np.linspace(first, last, AROUND + 1)]
        rows[i] = held
    at = rows[:, 0, axis].copy()
    if np.abs(rows[:, :, axis] - at[:, None]).max() > SLACK_MM:
        raise GuideError(None, "the profiles of a loft with guides stand square to one axis of "
                               "the part")
    turned = at[-1] < at[0]
    if turned:
        rows, at = rows[::-1], at[::-1].copy()
    if np.diff(at).min() <= 0:
        raise GuideError(None, "the profiles of a loft with guides stand one behind the other "
                               "along an axis of the part")
    for i, guide in enumerate(guides):
        first, last = guide.points[0, 0], guide.points[-1, 0]
        if first > at[0] + SLACK_MM or last < at[-1] - SLACK_MM:
            raise GuideError(i, f"the line runs from {first:.2f} to {last:.2f} mm, and the loft "
                                f"from {at[0]:.2f} to {at[-1]:.2f} mm; a guide is as long as the "
                                "loft at least")
    shape = _Shape(at, rows[:, :, list(ways)], sum(poles), sides)

    along = _first_steps(at)
    while True:
        made = shape.sections(along, guides, ways)
        far = _stray(along, made[:, shape.poles:], sides, guides, ways, spline, LOOKS)
        worst = np.max([off.reshape(-1, LOOKS).max(axis=1) for off, _ in far], axis=0)
        gaps = np.diff(along)
        wanted = np.flatnonzero((worst > NEAR_MM) & (gaps > 2 * SAME_PLACE * (at[-1] - at[0])))
        room = MOST_SECTIONS - len(along)
        if not len(wanted) or room <= 0:
            break
        # The worst first, where there is no room for all.
        wanted = wanted[np.argsort(-worst[wanted], kind="stable")][:room]
        along = np.sort(np.concatenate([along, along[wanted] + gaps[wanted] / 2]))

    followed = []
    for off, place in _stray(along, made[:, shape.poles:], sides, guides, ways, spline,
                             LAST_LOOKS):
        k = int(off.argmax())
        followed.append(Followed(round(float(off[k]), 3), round(float(place[k]), 2)))
    profile = np.clip(np.searchsorted(at, along, side="right") - 1, 0, count - 2)
    if turned:
        # From the first profile on again, which is the last one along the axis.
        along, made, profile = along[::-1], made[::-1], (count - 2 - profile)[::-1]
    return Guided(_curves(strips, along, made, poles, axis, ways), profile.tolist(), followed)


def _first_steps(at: Floats) -> Floats:
    """Where the sections stand at first: at the profiles, and evenly between
    them where they stand far apart."""
    step = (at[-1] - at[0]) / FEWEST_STEPS
    pieces = [np.linspace(a, b, int(np.ceil((b - a) / step - 1e-6)) + 1)[:-1]
              for a, b in zip(at, at[1:], strict=False)]
    return np.concatenate([*pieces, at[-1:]])


def _stray(along: Floats, points: Floats, sides: int, guides: Sequence[Guide],
           ways: tuple[int, int], spline: Spline, looks: int) -> list[tuple[Floats, Floats]]:
    """How far the surface through sections at `along` lies from each guide, at
    `looks` places from each section to the next, and where these are."""
    # Between two sections, where the loft runs along the axis and how far it
    # reaches across are both the spline's.
    places = np.concatenate([np.broadcast_to(along[:, None, None], (*points.shape[:2], 1)),
                             points], axis=2)
    spread = places.reshape(len(along), sides, AROUND + 1, 3)[:, :, :-1:SPREAD]
    weights = spline(spread.reshape(len(along), -1, 3), looks)[:-1]
    surface = np.tensordot(weights, places, axes=1)
    low, high = _extents(surface[:, :, 1:], sides)
    where = surface[:, 0, 0]
    out = []
    for guide in guides:
        way = ways.index(guide.across)
        off = _off(guide.points, where, (high if guide.sense > 0 else low)[:, way])
        if guide.mirrored:
            other = (low if guide.sense > 0 else high)[:, way]
            off = np.maximum(off, _off(guide.points, where, -other))
        out.append((off, where))
    return out


def _same_form(curve: Geom_BSplineCurve) -> Geom_BSplineCurve:
    """A curve of its own with the control points and the knots of `curve`."""
    knots = range(1, curve.NbKnots() + 1)
    return Geom_BSplineCurve(
        stitch.row([curve.Pole(k) for k in range(1, curve.NbPoles() + 1)]),
        stitch.doubles([curve.Knot(k) for k in knots]),
        stitch.ints([curve.Multiplicity(k) for k in knots]), curve.Degree())


def _curves(strips: Sequence[Sequence[Geom_BSplineCurve]], along: Floats, made: Floats,
            poles: Sequence[int], axis: int, ways: Sequence[int]) -> list[list[Geom_BSplineCurve]]:
    """The curves of the sections, in the form the strips have."""
    out = []
    start = 0
    for strip, count in zip(strips, poles, strict=True):
        curves = []
        for place, row in zip(along, made, strict=True):
            curve = _same_form(strip[0])
            for k in range(count):
                point = [0.0, 0.0, 0.0]
                point[axis] = float(place)
                point[ways[0]], point[ways[1]] = map(float, row[start + k])
                curve.SetPole(k + 1, gp_Pnt(*point))
            curves.append(curve)
        out.append(curves)
        start += count
    return out
