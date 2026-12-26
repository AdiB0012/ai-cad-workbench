"""The surface of a smooth loft (F-101, ACW-187): a section out of line shapes
the loft near it and no longer makes the far end swing."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from test_profiles import arc, circle, line, loft
from test_rebuild import main, part, rect, sketch, stops

from acw_geometry.loft import spline_rows, spline_weights
from acw_geometry.naming import edges_of
from acw_geometry.rebuild import Body, rebuild_part, replay

GAP_MM = 30.0


def through(sections: list[list[dict[str, Any]]], gap_mm: float = GAP_MM,
            ruled: bool = False) -> list[dict[str, Any]]:
    """Sketches one above the other, `gap_mm` apart, and the loft `l`."""
    ids = [f"s{i}" for i in range(len(sections))]
    return [*(sketch(sid, entities, offset_mm=gap_mm * i)
              for i, (sid, entities) in enumerate(zip(ids, sections, strict=True))),
            loft("l", ids, ruled=ruled)]


def tube(xs: list[float]) -> list[list[dict[str, Any]]]:
    """Round sections of 20 mm, each `x` to the side."""
    return [[circle("c", [x, 0.0], 20.0)] for x in xs]


def built(features: list[dict[str, Any]]) -> Body:
    return replay(part(*features))[0].bodies["main"]


def strays(body: Body, xs: list[float]) -> list[float]:
    """How far the tube's outline strays between each two sections, in mm,
    from the straight line between them. The seam runs along the outline."""
    faces = body.names.faces["l.side[c]"]
    seam = next(c for c in map(BRepAdaptor_Curve, edges_of(faces[0]))
                if abs(c.Value(c.FirstParameter()).Z() - c.Value(c.LastParameter()).Z()) > 1)
    out = [0.0] * (len(xs) - 1)
    first, last = seam.FirstParameter(), seam.LastParameter()
    for i in range(2001):
        p = seam.Value(first + (last - first) * i / 2000)
        gap = min(max(int(p.Z() // GAP_MM), 0), len(xs) - 2)
        share = p.Z() / GAP_MM - gap
        out[gap] = max(out[gap], abs(p.X() - 10 - xs[gap] - share * (xs[gap + 1] - xs[gap])))
    return out


# ---- The spline ----------------------------------------------------------


def value(at: list[float], values: list[float], t: float) -> float:
    """The spline through `values` at `t`, from its control points (de Boor)."""
    points = [sum(w * v for w, v in zip(row, values, strict=True)) for row in spline_rows(at)]
    knots = [at[0]] * 3 + at + [at[-1]] * 3
    k = next(i for i in range(3, len(points)) if t < knots[i + 1] or i == len(points) - 1)
    d = points[k - 3:k + 1]
    for r in range(1, 4):
        for j in range(3, r - 1, -1):
            low, high = knots[j + k - 3], knots[j + 1 + k - r]
            share = (t - low) / (high - low)
            d[j] = (1 - share) * d[j - 1] + share * d[j]
    return d[3]


UNEVEN = [0.0, 0.1, 0.35, 0.4, 0.8, 1.0]


def test_the_spline_runs_through_its_values() -> None:
    values = [3.0, -1.0, 4.0, 1.0, -5.0, 9.0]
    assert [value(UNEVEN, values, t) for t in UNEVEN] == pytest.approx(values)


@pytest.mark.parametrize("curve", [
    lambda t: 7.0, lambda t: 2 - 3 * t, lambda t: 1 + t - 4 * t * t,
])
def test_the_spline_keeps_a_constant_a_line_and_a_parabola(curve: Any) -> None:
    values = [curve(t) for t in UNEVEN]
    for i in range(41):
        assert value(UNEVEN, values, i / 40) == pytest.approx(curve(i / 40))


def test_the_weights_of_the_spline_give_its_values() -> None:
    values = [3.0, -1.0, 4.0, 1.0, -5.0, 9.0]
    places = [a + (b - a) * k / 4 for a, b in zip(UNEVEN, UNEVEN[1:], strict=False)
              for k in range(4)] + [1.0]
    assert spline_weights(UNEVEN, spline_rows(UNEVEN), 4) @ values == pytest.approx(
        [value(UNEVEN, values, t) for t in places])


def test_the_spline_bends_without_a_jump() -> None:
    values = [3.0, -1.0, 4.0, 1.0, -5.0, 9.0]
    step = 1e-3

    def bend(at: float, side: int) -> float:
        """The second derivative beside `at`, exact at its middle point for a
        cubic, carried on to `at` along a straight line."""
        def around(t: float) -> float:
            return (value(UNEVEN, values, t - step) - 2 * value(UNEVEN, values, t)
                    + value(UNEVEN, values, t + step)) / step**2
        return 2 * around(at + side * step) - around(at + 2 * side * step)

    for t in UNEVEN[1:-1]:
        assert bend(t, -1) == pytest.approx(bend(t, 1), rel=1e-4, abs=1e-2)


# ---- The loft ------------------------------------------------------------


@pytest.mark.parametrize("count", [7, 9, 10, 17])
def test_a_section_out_of_line_leaves_the_far_end_calm(count: int) -> None:
    # The kernel's own loft strays 1.98 mm in the last gap of seven sections
    # and 1.56 mm in that of nine, and 27 mm in the first of ten.
    xs = [0.0] * count
    xs[1] = 20.0
    found = strays(built(through(tube(xs))), xs)
    assert max(found) < 6.0
    assert found[4:] == sorted(found[4:], reverse=True)
    assert max(found[5:]) < 0.05
    # The same, read from the other end.
    assert strays(built(through(tube(xs[::-1]))), xs[::-1]) == pytest.approx(
        found[::-1], abs=1e-3)


def test_sections_in_line_give_a_straight_loft() -> None:
    body = main(rebuild_part(part(*through(tube([0.0] * 7)))))
    assert body["volume_mm3"] == pytest.approx(math.pi * 100 * 180, rel=1e-6)
    assert body["bbox_mm"]["size"] == pytest.approx([20, 20, 180], abs=1e-5)


SLOT = [line("s", [-10, -10], [10, -10]), arc("e", [10, -10], [20, 0], [10, 10]),
        line("n", [10, 10], [-10, 10]), arc("w", [-10, 10], [-20, 0], [-10, -10])]


@pytest.mark.parametrize("gap_mm", [25.0, -25.0])
def test_a_smooth_loft_meets_every_section_and_bends_without_a_jump(gap_mm: float) -> None:
    # Sections with other numbers of curves, drawn either way round.
    clockwise = [line("a", [-9, -9], [-9, 9]), line("b", [-9, 9], [9, 9]),
                 line("c", [9, 9], [9, -9]), line("d", [9, -9], [-9, -9])]
    sections = [SLOT, [circle("c", [0, 0], 20)], clockwise, SLOT]
    made, _ = replay(part(*through(sections, gap_mm)))
    body = made.bodies["main"]
    assert set(body.names.faces) == {"l.start", "l.end", *(f"l.side[{e}]" for e in "senw")}
    sides = [f for name, faces in body.names.faces.items() if "side" in name for f in faces]
    for i in range(len(sections)):
        for edge in made.sketch(f"s{i}", "test")[0].edges.values():
            curve = BRepAdaptor_Curve(edge)
            for share in (0.0, 0.3, 0.7):
                first, last = curve.FirstParameter(), curve.LastParameter()
                point = BRepBuilderAPI_MakeVertex(curve.Value(first + share * (last - first)))
                assert min(BRepExtrema_DistShapeShape(point.Vertex(), side).Value()
                           for side in sides) < 1e-6
    # Each side holds the curve that names it.
    for eid, edge in made.sketch("s0", "test")[0].edges.items():
        curve = BRepAdaptor_Curve(edge)
        middle = curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2)
        vertex = BRepBuilderAPI_MakeVertex(middle).Vertex()
        assert min(BRepExtrema_DistShapeShape(vertex, side).Value()
                   for side in body.names.faces[f"l.side[{eid}]"]) < 1e-6
    for side in sides:
        assert BRep_Tool.Surface_s(side).IsCNv(2)


@pytest.mark.parametrize("gap_mm", [20.0, -20.0])
@pytest.mark.parametrize("cap", ["l.start", "l.end"])
def test_the_rim_of_a_smooth_loft_can_be_rounded_whichever_way_it_runs(
        gap_mm: float, cap: str) -> None:
    features = through([SLOT, [circle("c", [0, 0], 20)], SLOT], gap_mm)
    before = main(rebuild_part(part(*features)))["volume_mm3"]
    after = main(rebuild_part(part(*features, {
        "id": "rim", "type": "fillet", "body": "main", "radius_mm": 1.0,
        "edges": [{"id": "r", "edge": [cap, "l.side[s]"], "expect": "all"}]})))
    assert 20 < before - after["volume_mm3"] < 80
    assert after["names"]["rim.face"] >= 4


def test_two_profiles_in_one_place_are_named() -> None:
    err = stops(part(
        sketch("a", rect("e", -5, -5, 5, 5)),
        sketch("b", rect("e", -5, -5, 5, 5), offset_mm=10.0),
        sketch("c", rect("e", -5, -5, 5, 5), offset_mm=10.0),
        loft("l", ["a", "b", "c"]),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "l")
    assert "'b' and 'c' lie in one place" in err.detail


@pytest.mark.parametrize("offsets", [[0, 20, 10], [0, 30, 20], [0, 10, -10], [0, 20, 20.5, 10]])
def test_profiles_out_of_order_are_named(offsets: list[float]) -> None:
    # The surface would run up and back down through itself.
    ids = [f"s{i}" for i in range(len(offsets))]
    err = stops(part(
        *(sketch(sid, [circle("c", [0, 0], 20)], offset_mm=z)
          for sid, z in zip(ids, offsets, strict=True)),
        loft("l", ids),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "l")
    top = ids[offsets.index(max(offsets))]
    before, after = ids[ids.index(top) - 1], ids[ids.index(top) + 1]
    assert f"{before!r} and {after!r} lie on the same side of {top!r}" in err.detail


def test_a_loft_can_turn_back_the_way_it_came() -> None:
    # A bend like a handle: up, across and down again. Each section lies
    # between its neighbours, though the first and the last share a plane.
    body = main(rebuild_part(part(
        sketch("a", [circle("c", [0, 0], 10)]),
        sketch("b", [circle("c", [0, 20], 10)], plane="YZ", offset_mm=20.0),
        sketch("c", [circle("c", [40, 0], 10)]),
        loft("l", ["a", "b", "c"]),
    )))
    assert body["bbox_mm"]["min"][2] == pytest.approx(0, abs=1e-5)
    assert body["bbox_mm"]["max"][2] > 24


def test_sections_the_kernel_turns_round_do_not_twist_the_loft() -> None:
    # The kernel matches the last two of these to the first back to front.
    corners = [[-7.8, 4.1], [-3.1, 14.2], [6.5, 16.2], [15.0, 6.3], [16.9, -3.1], [5.4, -8.2],
               [-4.4, -7.3]]
    seven = [line(f"p{i}", a, b)
             for i, (a, b) in enumerate(zip(corners, corners[1:] + corners[:1], strict=True))]
    slot = [line("s", [-11.5, -4.2], [11.5, -4.2]),
            arc("e", [11.5, -4.2], [15.7, 0], [11.5, 4.2]),
            line("n", [11.5, 4.2], [-11.5, 4.2]),
            arc("w", [-11.5, 4.2], [-15.7, 0], [-11.5, -4.2])]
    sections = [[circle("c", [0, 0], 25)], slot, seven]
    volume = main(rebuild_part(part(*through(sections, 20.0))))["volume_mm3"]
    # Simpson's rule over the areas of the three sections.
    assert volume == pytest.approx(40 / 6 * (490.9 + 4 * 248.6 + 433.5), rel=0.05)


def test_a_loft_that_runs_through_itself_is_refused() -> None:
    err = stops(part(
        *(sketch(f"s{i}", [circle("c", [x, 0], 20)], offset_mm=z)
          for i, (x, z) in enumerate([(0, 0), (40, 0), (-40, 0), (0, 10)])),
        loft("l", ["s0", "s1", "s2", "s3"]),
    ))
    assert (err.code, err.detail) == ("KERNEL_FAILED", (
        "loft profiles 's0' and 's1' lie beside each other in one plane, so the sides between them "
        "would enclose nothing; move one of them out of that plane"))


def test_what_the_message_advises_makes_the_loft() -> None:
    # A smooth surface cannot turn through a waist of 0.5 mm this fast.
    ends = [[circle("c", [0, 0], 30)], [circle("c", [0, 0], 30)]]
    thin = [rect("a", -5, -0.25, 5, 0.25), rect("b", -25, -1.3, 25, 1.3)]
    sections = [ends[0], *thin, ends[1]]
    err = stops(part(*through(sections)))
    assert "the loft runs through itself between 's1' and 's2'" in err.detail
    assert main(rebuild_part(part(*through(sections, ruled=True))))["volume_mm3"] > 0
    for piece in (sections[:2], sections[1:3], sections[2:]):
        assert main(rebuild_part(part(*through(piece))))["volume_mm3"] > 0


def test_a_ruled_loft_stays_straight_between_its_sections() -> None:
    xs = [0.0, 20.0, 0.0, 0.0]
    body = main(rebuild_part(part(*through(tube(xs), ruled=True))))
    assert body["volume_mm3"] == pytest.approx(math.pi * 100 * 90, rel=1e-5)
    assert body["bbox_mm"]["size"][0] == pytest.approx(40, abs=1e-5)
