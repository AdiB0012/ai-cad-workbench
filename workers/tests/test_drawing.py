"""The closed outlines of a drawing (F-701): lines and arcs for free curves,
curves that meet, outlines that cross, and the text a sketch keeps."""

from __future__ import annotations

import cmath
import hashlib
import math
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import numpy as np
import pytest

from acw_geometry import cache, drawing, imported, server
from acw_geometry.drawing import Raw, outlines
from acw_geometry.drawing_curves import Arc, Cubic, Curve, Line, cubics, through, whole
from acw_geometry.drawing_fit import FIT, TooManyError, fitted
from acw_geometry.drawing_loops import Loop, Strand, around, crossing


def polygon(*points: complex) -> list[Curve]:
    return [Line(a, b) for a, b in zip(points, [*points[1:], points[0]], strict=True)]


def square(x: float, y: float, side: float) -> list[Curve]:
    return polygon(complex(x, y), complex(x + side, y), complex(x + side, y + side),
                   complex(x, y + side))


def used(*shapes: list[Curve], **more: Any) -> dict[str, Any]:
    """The outlines of shapes that say nothing of being closed."""
    return outlines(Raw([Strand(shape) for shape in shapes]), **more)


def far(points: np.ndarray, curves: list[Any]) -> float:
    """How far the one of `points` lies from `curves` that is off most."""
    gaps = []
    for curve in curves:
        if isinstance(curve, Arc):
            gaps.append(np.abs(np.abs(points - curve.centre) - curve.radius))
        else:
            way = curve.end - curve.start
            along = np.clip(((points - curve.start) * way.conjugate()).real / abs(way) ** 2, 0, 1)
            gaps.append(np.abs(points - curve.start - along * way))
    return float(np.min(gaps, axis=0).max())


def on(curve: Cubic) -> np.ndarray:
    t = np.linspace(0, 1, 200)
    return ((1 - t) ** 3 * curve.start + 3 * (1 - t) ** 2 * t * curve.first
            + 3 * (1 - t) * t**2 * curve.second + t**3 * curve.end)


# ---- Lines and arcs --------------------------------------------------------------


@pytest.mark.parametrize("curve", [
    Cubic(0j, 30 + 40j, 70 - 40j, 100 + 0j), Cubic(0j, 0 + 60j, 100 + 60j, 100 + 0j),
    # A loop, and a tip that turns back.
    Cubic(0j, 150 + 100j, -50 + 100j, 100 + 0j), Cubic(0j, 100 + 100j, 0 + 100j, 100 + 0j),
    # Handles that lie on their ends.
    Cubic(0j, 0j, 50 + 50j, 100 + 0j), Cubic(0j, 0j, 100 + 0j, 100 + 0j),
])
def test_arcs_follow_a_free_curve(curve: Cubic) -> None:
    made = fitted([curve], 100, closed=False)
    assert (made[0].start, made[-1].end) == (curve.start, curve.end)
    assert all(a.end == b.start for a, b in zip(made, made[1:], strict=False))
    # Between the points that are compared it may be a little more.
    assert far(on(curve), made) <= FIT * 100 * 1.1
    assert len(made) < 40


def test_a_quarter_circle_of_a_free_curve_keeps_its_radius() -> None:
    reach = 4 / 3 * math.tan(math.pi / 8)
    quarter = Cubic(10 + 0j, 10 + reach * 10j, 10j + reach * 10, 10j)
    (arc,) = fitted([quarter], 20, closed=False)
    assert isinstance(arc, Arc)
    assert arc.radius == pytest.approx(10, abs=1e-9)
    assert arc.turn == pytest.approx(math.pi / 2)


def test_curves_that_go_on_as_they_were_are_one() -> None:
    lines = [Line(0j, 5 + 0j), Line(5 + 0j, 10 + 0j), Line(10 + 0j, 10 + 10j), Line(10 + 10j, 0j)]
    assert len(fitted(lines, 10, closed=True)) == 3
    # Also over the point where the outline starts.
    assert len(fitted([lines[1], *lines[2:], lines[0]], 10, closed=True)) == 3
    (circle,) = fitted(cubics(3 + 4j, 5, 0.3, math.tau), 10, closed=True)
    assert isinstance(circle, Arc)
    assert (circle.centre, circle.radius) == (pytest.approx(3 + 4j, abs=1e-4),
                                              pytest.approx(5, abs=1e-4))


def test_the_same_curve_gives_the_same_arcs_at_any_size() -> None:
    curve = Cubic(0j, 30 + 40j, 70 - 40j, 100 + 0j)
    large = Cubic(*(1000 * p for p in curve))
    assert len(fitted([curve], 100, closed=False)) == len(fitted([large], 100_000, closed=False))


def test_curves_that_need_too_many_arcs_are_refused() -> None:
    waves = [Cubic(complex(n, 0), complex(n + 0.5, 1), complex(n + 0.5, -1), complex(n + 1, 0))
             for n in range(200)]
    # They run on smoothly, so they are one piece of work.
    assert len(fitted(waves, 100, closed=False)) > 200
    with pytest.raises(TooManyError):
        fitted(waves, 100, closed=False, most=10)


@pytest.mark.parametrize("turn", [0.1, 2.0, 3.0, 4.0, 6.0, -0.1, -3.0, -5.0])
def test_an_arc_through_three_points_goes_over_the_middle_one(turn: float) -> None:
    start, middle, end = (3j + 7 * cmath.exp(1j * (0.4 + turn * share)) for share in (0, 0.5, 1))
    arc = through(start, middle, end, 0)
    assert isinstance(arc, Arc)
    assert arc.turn == pytest.approx(turn)
    assert arc.centre == pytest.approx(3j)
    assert arc.middle == pytest.approx(middle)


# ---- Curves that meet -------------------------------------------------------------


def test_curves_close_an_outline_where_they_meet_in_any_order_and_direction() -> None:
    a, b, c, d = square(0, 0, 10)
    found = used([c], [Line(a.end, a.start)], [d], [b])
    assert found["left_out"] == {}
    assert found["size"] == [10, 10]
    assert found["loops"][0].count("L") == 4


def test_a_small_gap_is_closed_and_a_wide_one_is_not() -> None:
    a, b, c, _ = square(0, 0, 10)
    assert len(used([a], [b], [c], [Line(0 + 10j, 0.0005j)])["loops"]) == 1
    found = used([a], [b], [c], [Line(0 + 10j, 0.1j)])
    assert (found["loops"], found["left_out"]) == ([], {"open": 1})


def test_a_curve_that_is_there_twice_counts_once() -> None:
    a, b, c, d = square(0, 0, 10)
    found = used([a], [b], [Line(b.end, b.start)], [c], [d])
    assert (len(found["loops"]), found["left_out"]) == (1, {})
    # A shape too, wherever it starts.
    assert len(used([a, b, c, d], [c, d, a, b])["loops"]) == 1


def test_where_more_than_two_curves_meet_nothing_is_guessed() -> None:
    found = used(*([line] for line in square(0, 0, 10)), [Line(0j, -5 - 5j)],
                 square(20, 0, 10))
    assert len(found["loops"]) == 1
    assert found["left_out"] == {"crossing": 2}


# ---- Outlines that cross ------------------------------------------------------------


@pytest.mark.parametrize(("other", "meets"), [
    (square(5, 5, 10), True), (square(10, 0, 5), True), (square(10.5, 0, 5), False),
    (square(2, 2, 3), False), ([whole(15 + 5j, 5)], True), ([whole(15.01 + 5j, 5)], False),
    ([whole(5 + 5j, 5)], True), ([whole(5 + 5j, 4.9)], False), ([whole(10 + 10j, 2)], True),
    (square(0, 0, 10), True),
])
def test_outlines_that_cross_or_touch_are_found(other: list[Any], meets: bool) -> None:
    loops = [Loop([*square(0, 0, 10)]), Loop(other)]  # type: ignore[list-item]
    assert crossing(loops, 20) == ({0, 1} if meets else set())


@pytest.mark.parametrize(("a", "b", "meets"), [
    (whole(0j, 5), whole(8 + 0j, 5), True), (whole(0j, 5), whole(10 + 0j, 5), True),
    (whole(0j, 5), whole(10.01 + 0j, 5), False), (whole(0j, 5), whole(1 + 0j, 4), True),
    (whole(0j, 5), whole(1 + 0j, 3.9), False), (whole(0j, 5), whole(0j, 4), False),
])
def test_circles_that_cross_or_touch_are_found(a: Arc, b: Arc, meets: bool) -> None:
    assert crossing([Loop([a]), Loop([b])], 20) == ({0, 1} if meets else set())


def test_an_outline_that_crosses_itself_is_left_out() -> None:
    found = used(polygon(0j, 10 + 10j, 10 + 0j, 10j), square(20, 0, 10))
    assert len(found["loops"]) == 1
    assert found["left_out"] == {"crossing": 1}
    assert len(found["left"]) == 1


def test_an_outline_that_goes_back_on_itself_is_left_out() -> None:
    found = used([*polygon(0j, 10 + 0j, 10 + 10j, 20 + 10j, 10 + 10j, 0 + 10j)])
    assert found["left_out"] == {"crossing": 1}


def test_the_corners_of_an_outline_are_no_crossing() -> None:
    # A lens has two arcs that meet twice, and a drop a sharp tip.
    lens = [through(0j, 5 + 2j, 10 + 0j, 0), through(10 + 0j, 5 - 2j, 0j, 0)]
    drop = [Line(20 + 0j, 30 + 1j), through(30 + 1j, 31 + 0j, 30 - 1j, 0), Line(30 - 1j, 20 + 0j)]
    assert crossing([Loop(lens), Loop(drop)], 40) == set()


def test_which_outline_lies_in_which() -> None:
    ring = Loop([whole(0j, 10)])
    # An arc over most of a circle: what lies in it is seen from its chord.
    most = Loop([through(3 + 0j, 0 - 8j, -3 + 0j, 0), Line(-3 + 0j, 3 + 0j)])
    dot = Loop([whole(-6j, 1)])
    beside = Loop([whole(2j, 1)])
    assert [sorted(found) for found in around([ring, most, dot, beside])] == [[], [0], [0, 1], [0]]


# ---- What a sketch keeps ------------------------------------------------------------


def test_places_are_relative_to_the_middle_and_short() -> None:
    found = used(square(100, 200, 12.5), square(101, 201, 1 / 3))
    assert found["loops"][0] == ("M -6.25 -6.25 L 6.25 -6.25 L 6.25 6.25 L -6.25 6.25 "
                                 "L -6.25 -6.25")
    assert "0.333333" not in found["loops"][1]
    assert max(len(word) for word in found["loops"][1].split()) <= 9


def test_the_outline_round_all_others_can_be_left_out() -> None:
    frame, *inner = square(0, 0, 100), square(10, 10, 20), square(50, 10, 30)
    with_it = used(frame, *inner)
    assert (with_it["size"], with_it["inside"]) == ([100, 100], [70, 30])
    without = used(frame, *inner, frame=False)
    assert (without["size"], len(without["loops"])) == ([70, 30], 2)
    # It comes first, wherever it stands in the file.
    assert used(*inner, frame)["loops"][0] == with_it["loops"][0]
    # Where none lies round all others, there is nothing to leave out.
    assert used(*inner)["inside"] is None
    assert len(used(*inner, frame=False)["loops"]) == 2


def test_specks_are_left_out() -> None:
    found = used(square(0, 0, 100), square(10, 10, 0.05))
    assert (len(found["loops"]), found["left_out"]) == (1, {"specks": 1})


def test_a_drawing_without_a_closed_outline_says_what_it_holds() -> None:
    found = used([Line(0j, 10 + 0j)])
    assert (found["loops"], found["left_out"], found["size"]) == ([], {"open": 1}, [0, 0])
    assert outlines(Raw())["loops"] == []


def test_an_outline_of_very_many_short_lines_is_simplified_whole() -> None:
    # A circle of 20,000 corners, as some programs write one, on a square.
    corners = [50 * cmath.exp(2j * math.pi * n / 20_000) for n in range(20_000)]
    found = used(polygon(*corners))
    assert found["size"] == pytest.approx([100, 100], abs=0.01)
    assert found["curves"] < 1_000


def test_too_many_curves_are_refused(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(drawing, "MAX_CURVES", 7)
    with pytest.raises(drawing.DrawingError) as stop:
        used(square(0, 0, 10), square(20, 0, 10))
    assert stop.value.why == "large"
    # Before all of them are worked out.
    with pytest.raises(drawing.DrawingError):
        used([Cubic(0j, 30 + 40j, 70 - 40j, 100 + 0j), Line(100 + 0j, 0j)])


# ---- The worker ----------------------------------------------------------------------


@pytest.fixture
def folder(tmp_path: Path) -> Iterator[Path]:
    root = tmp_path / "car"
    (root / "references").mkdir(parents=True)
    (root / "project.toml").write_text("")
    yield root / "references"
    cache.set_files(None)
    imported.forget()


def reply(folder: Path, data: bytes, kind: str = "svg", **more: Any) -> dict[str, Any]:
    file = f"{hashlib.sha256(data).hexdigest()}.{kind}"
    (folder / file).write_bytes(data)
    kernel = server.Kernel()
    kernel._status = ("ready", None)
    kernel._ready.set()
    return server.answer(7, "read_drawing", {"file": file, "files_dirs": [str(folder)], **more},
                         kernel)


LOGO = (b'<svg width="40mm" viewBox="0 0 80 80"><rect width="80" height="80"/>'
        b'<circle cx="40" cy="40" r="10" fill="#fff"/></svg>')


def test_the_worker_answers_with_the_outlines_of_a_file(folder: Path) -> None:
    found = reply(folder, LOGO)["result"]
    assert (len(found["loops"]), found["size"], found["unit_mm"]) == (2, [80, 80], 0.5)
    assert reply(folder, LOGO, frame=False)["result"]["loops"] == ["O 0 0 20"]


def test_the_worker_says_why_it_cannot_use_a_file(
        folder: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    assert reply(folder, b"nothing")["error"]["data"]["why"] == "broken"
    # Another kind of file is none of its own.
    assert reply(folder, b"solid", "stl")["error"]["data"]["why"] == "broken"
    assert reply(folder, LOGO, frame=3)["error"]["code"] == server.INVALID_PARAMS
    monkeypatch.setattr(drawing, "MAX_BYTES", 10)
    assert reply(folder, LOGO)["error"]["data"]["why"] == "large"
