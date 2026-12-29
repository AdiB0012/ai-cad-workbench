"""Smooth sections of a reference, to lay a body over it (F-704, ACW-240)."""

from __future__ import annotations

import math
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from build123d import Box, Cylinder, Pos, Rot
from test_imported import feature, keep, step_of_motor
from test_rebuild import part

from acw_geometry import cache, imported
from acw_geometry.query import check, query
from acw_geometry.sections import Asked, Floats, NoSection, cut, smooth_sections

# A skin through rings of points along x: `ring(x)` gives those of one.
Ring = Callable[[float], Floats]


def skin(ring: Ring, xs: Floats, closed: bool = True) -> Floats:
    """The triangles between the rings at `xs`. No end is closed."""
    rows = np.stack([np.column_stack([np.full(len(ring(x)), x), ring(x)]) for x in xs])
    after = np.roll(rows, -1, axis=1) if closed else rows[:, 1:]
    here = rows if closed else rows[:, :-1]
    a, b, c, d = here[:-1], here[1:], after[1:], after[:-1]
    return np.concatenate([np.stack([a, b, c], axis=2), np.stack([a, c, d], axis=2)]
                          ).reshape(-1, 3, 3)


def oval(half: float, high: float, middle: tuple[float, float] = (0.0, 0.0),
         turn: tuple[float, float] = (0.0, math.tau), count: int = 180) -> Floats:
    around = np.linspace(*turn, count, endpoint=turn[1] - turn[0] < 6)
    return np.column_stack([middle[0] + half * np.cos(around), middle[1] + high * np.sin(around)])


def tube(low: float = 0.0, high: float = 100.0, **more: Any) -> Floats:
    """An oval nose of 40 x 30 mm that gets 10 mm wider and higher along 100."""
    return skin(lambda x: oval(20 + x / 20, 15 + x / 20, **more), np.linspace(low, high, 41))


def box(low: tuple[float, float, float], high: tuple[float, float, float]) -> Floats:
    lines = [(low[1], low[2]), (high[1], low[2]), (high[1], high[2]), (low[1], high[2])]
    sides = skin(lambda _: np.array(lines, dtype=float), np.array([low[0], high[0]]))
    caps = [[(x, *lines[i]) for i in some] for x in (low[0], high[0])
            for some in ((0, 1, 2), (0, 2, 3))]
    return np.concatenate([sides, np.array(caps, dtype=float)])


def asked(**more: Any) -> Asked:
    return Asked(**{"axis": 0, "start": 5.0, "end": 95.0, "loose": (False, False), "every": 30.0,
                    "detail": 6.0, **more})


def off_oval(points: list[list[float]], half: float, high: float) -> float:
    """How far points lie from an oval about the origin, nearly."""
    p = np.array(points)
    share = np.hypot(p[:, 0] / half, p[:, 1] / high)
    return float(np.abs((share - 1) * np.hypot(p[:, 0], p[:, 1])).max())


def test_the_sections_follow_the_model() -> None:
    found = smooth_sections(tube(), asked())

    assert found["at_mm"] == [5.0, 35.0, 65.0, 95.0]
    for x, points in zip(found["at_mm"], found["points_mm"], strict=True):
        assert off_oval(points, 20 + x / 20, 15 + x / 20) < 0.1
        # From the bottom of the middle to the left, seen against the axis.
        assert points[0][0] == 0
        assert points[0][1] == min(v for _, v in points)
        assert points[1][0] > 0
    assert found["off"]["most_mm"] < 0.2
    assert found["middle_mm"] == 0


def test_both_sides_are_alike_and_every_run_gives_the_same() -> None:
    first, again = (smooth_sections(tube(), asked()) for _ in range(2))

    assert first == again
    for points in first["points_mm"]:
        turned = [[-u + 0.0, v] for u, v in points[:1] + points[:0:-1]]
        assert points == turned


def test_a_flat_underside_starts_and_ends_at_its_height() -> None:
    found = smooth_sections(tube(), asked(above=-4.0))

    for points in found["points_mm"]:
        assert points[0][1] == points[-1][1] == -4
        assert points[0][0] == -points[-1][0] > 0
        assert min(v for _, v in points) == -4


def test_what_hangs_over_is_filled_down_unless_it_stays() -> None:
    # The widest place lies at height 0, 10 mm above the underside.
    filled = smooth_sections(tube(), asked(above=-10.0))["points_mm"][0]
    kept = smooth_sections(tube(), asked(above=-10.0, undercuts=True))["points_mm"][0]

    assert filled[0][0] == pytest.approx(20.25, abs=0.1)
    # The oval itself: 20.25 * sqrt(1 - (10 / 15.25) ** 2). The body goes on
    # straight down from there, and the ball rounds that corner a little.
    assert kept[0][0] == pytest.approx(15.29, abs=0.6)
    assert max(u for u, _ in kept) == pytest.approx(20.25, abs=0.1)


def test_a_wing_casts_nothing_down_to_the_underside() -> None:
    # A plate 2 mm thick that stands out 40 mm on both sides, 5 mm above the
    # flat underside: it goes before what hangs over is filled down.
    plate = box((0, -60, 0), (100, 60, 2))
    found = smooth_sections(np.concatenate([tube(), plate]), asked(above=-7.0))

    for x, points in zip(found["at_mm"], found["points_mm"], strict=True):
        assert max(u for u, _ in points) < 20 + x / 20 + 1.5


def test_an_open_skin_and_one_that_crosses_another_do_no_harm() -> None:
    # Only the upper half, and beside it a second skin that runs through it.
    half = tube(turn=(-0.2, math.pi + 0.2))
    inner = skin(lambda x: oval(16, 14 + x / 20), np.linspace(0, 100, 11))
    whole = smooth_sections(tube(), asked(above=2.0))["points_mm"]
    loose = smooth_sections(np.concatenate([half, inner]), asked(above=2.0))["points_mm"]

    assert np.abs(np.array(whole) - np.array(loose)).max() < 0.1


def test_a_gap_finer_than_the_detail_is_closed() -> None:
    # 3 mm of the skin are missing at the bottom, and as much on the left.
    gap = 1.5 / 20
    left, right = ((-math.pi / 2 + gap, math.pi - gap), (math.pi + gap, 3 * math.pi / 2 - gap))
    torn = np.concatenate([tube(turn=left), tube(turn=right)])

    found = smooth_sections(torn, asked())
    for x, points in zip(found["at_mm"], found["points_mm"], strict=True):
        assert off_oval(points, 20 + x / 20, 15 + x / 20) < 0.6


def test_fine_parts_and_pieces_beside_it_are_left_out() -> None:
    fin = box((0, -1, 10), (100, 1, 40))
    wing = box((40, -60, 0), (60, 60, 2))
    wheels = np.concatenate([box((0, 40, -30), (100, 90, 30)), box((0, -90, -30), (100, -40, 30))])

    found = smooth_sections(np.concatenate([tube(), fin, wing, wheels]), asked())

    # Where a part 2 mm thick stood, the ball of 6 mm leaves a low swell.
    for x, points in zip(found["at_mm"], found["points_mm"], strict=True):
        assert off_oval(points, 20 + x / 20, 15 + x / 20) < 1.5


def test_a_step_grows_in_over_the_way_between_two_sections() -> None:
    pods = box((50, -40, -10), (100, 40, 10))

    found = smooth_sections(np.concatenate([tube(), pods]), asked(every=15.0))

    wide = [max(u for u, _ in points) for points in found["points_mm"]]
    assert wide == sorted(wide)
    assert wide[0] == pytest.approx(20.25, abs=0.5)
    assert wide[-1] == pytest.approx(40, abs=0.5)
    # No section swings past the pod, and the answer names the step.
    assert max(wide) < 40.5
    assert found["off"]["most_mm"] > 5
    assert found["off"]["at_mm"] == pytest.approx(50, abs=8)


def test_a_step_grows_in_more_slowly_where_the_wall_needs_room() -> None:
    model = np.concatenate([tube(), box((50, -40, -10), (100, 40, 10))])
    solid, thin, thick = (smooth_sections(model, asked(every=5.0, wall=wall))
                          for wall in (None, 1.0, 2.0))

    # A thin wall has room as it is. A thick one would run into itself there.
    assert thin == solid
    steepest = [max(np.diff([max(u for u, _ in points) for points in found["points_mm"]]))
                for found in (solid, thick)]
    assert steepest[1] < 0.9 * steepest[0]


def test_an_outline_with_no_room_for_the_wall_says_where() -> None:
    # The tips of an oval of 60 x 12 mm bend about 1.2 mm.
    flat = skin(lambda x: oval(30, 6 if x < 60 else 6.5), np.linspace(0, 100, 41))
    assert smooth_sections(flat, asked(detail=2.0, wall=0.8))
    with pytest.raises(NoSection) as stopped:
        smooth_sections(flat, asked(detail=2.0, wall=2.0))

    assert stopped.value.why == "tight"
    assert 5 <= stopped.value.at_mm <= 95


def test_the_middle_is_the_models_own() -> None:
    aside = tube() + (0.0, 30.0, 0.0)
    found = smooth_sections(aside, asked())

    assert found["middle_mm"] == 30
    assert found["points_mm"][0][0][0] == 30


def test_a_part_on_one_side_does_not_move_the_middle() -> None:
    plain = box((0, 10, 0), (100, 70, 30))
    # A stalk the ball leaves out, and a mirror it does not.
    stalk = box((50, 70, 15), (50.5, 85, 15.5))
    mirror = box((60, 78, 8), (75, 96, 24))
    whole = smooth_sections(plain, asked())

    assert whole["middle_mm"] == 40
    assert smooth_sections(np.concatenate([plain, stalk]), asked()) == whole
    beside = smooth_sections(np.concatenate([plain, stalk, mirror]), asked())
    assert beside["middle_mm"] == pytest.approx(40, abs=0.1)
    wide = np.array(beside["points_mm"])[:, :, 0]
    assert (wide.min(), wide.max()) == pytest.approx((10, 70), abs=0.3)


def test_a_model_with_two_different_sides_keeps_them() -> None:
    pod = box((-10, 0, -10), (110, 40, 10))
    found = smooth_sections(np.concatenate([tube(), pod]), asked(mirrored=False))

    assert found["middle_mm"] is None
    for points in found["points_mm"]:
        assert max(u for u, _ in points) == pytest.approx(40, abs=0.3)
        assert min(u for u, _ in points) > -25


def test_an_end_that_is_not_asked_for_lies_where_the_model_starts() -> None:
    found = smooth_sections(tube(), asked(start=-60.0, end=95.0, loose=(True, False)))

    assert 0 <= found["at_mm"][0] <= 15
    assert found["at_mm"][-1] == 95


@pytest.mark.parametrize(("more", "why", "at"), [
    ({"start": -60.0}, "nothing", -60),
    ({"above": 60.0}, "nothing", 5),
    ({"detail": 60.0}, "nothing", 5),
    ({"above": -30.0, "undercuts": True}, "hangs", 5),
    ({"start": 200.0, "end": 300.0, "loose": (True, True)}, "nothing", 200),
])
def test_without_an_outline_it_says_where_and_why(more: dict[str, Any], why: str, at: float
                                                  ) -> None:
    with pytest.raises(NoSection) as stopped:
        smooth_sections(tube(), asked(**more))

    assert (stopped.value.why, stopped.value.at_mm) == (why, at)


def test_a_cut_through_corners_still_closes() -> None:
    # The rings of the skin lie on the planes, also at its two ends.
    found = smooth_sections(tube(), asked(start=0.0, end=100.0, every=25.0))

    assert len(found["points_mm"]) == 5
    assert len(cut(tube(), 0, 50.0)) >= 180


@pytest.mark.parametrize("axis", [1, 2])
def test_the_other_axes(axis: int) -> None:
    turned = tube()[:, :, [1, 0, 2] if axis == 1 else [1, 2, 0]]
    points = smooth_sections(turned, asked(axis=axis))["points_mm"]

    assert off_oval(points[0], 20.25, 15.25) < 0.1


# ---- As the core asks -------------------------------------------------------


@pytest.fixture
def project(tmp_path: Path) -> Iterator[Path]:
    (tmp_path / "project.toml").write_text("")
    (tmp_path / "references").mkdir()
    imported.forget()
    cache.set_files([str(tmp_path / "references")])
    yield tmp_path
    cache.set_files(None)
    imported.forget()


def spec(**more: Any) -> dict[str, Any]:
    return {"what": "sections", "feature": "motor", "axis": "x", "from_mm": 5.0, "to_mm": 95.0,
            "loose": [False, False], "every_mm": 30.0, "detail_mm": 6.0, "undercuts": False,
            "mirrored": True, **more}


def stl_of(triangles: Floats) -> bytes:
    rows = np.zeros(len(triangles), dtype=[("n", "<3f4"), ("p", "<9f4"), ("x", "<u2")])
    rows["p"] = triangles.reshape(-1, 9)
    return bytes(80) + len(triangles).to_bytes(4, "little") + rows.tobytes()


def test_a_step_file_gives_the_sections_an_stl_does(project: Path) -> None:
    # A round bar of 40 mm along x, with a block on it.
    bar = Pos(50, 0, 0) * Rot(0, 90, 0) * Cylinder(20, 100) + Pos(50, 0, 20) * Box(100, 16, 20)
    step = keep(project, step_of_motor(project, shape=bar.wrapped), "step")
    line = skin(lambda _: oval(20, 20), np.array([0.0, 100.0]))
    stl = keep(project, stl_of(np.concatenate([line, box((0, -8, 10), (100, 8, 30))])), "stl")
    answers = [query({**part(feature(file)), "measure": spec()})["sections"]
               for file in (step, stl)]

    exact, triangles = (np.array(answer["points_mm"]) for answer in answers)
    assert exact.shape == triangles.shape
    assert np.abs(exact - triangles).max() < 0.15


def test_the_place_of_the_import_counts(project: Path) -> None:
    stl = keep(project, stl_of(tube()), "stl")
    moved = part(feature(stl, at_mm=[10.0, 7.0], offset_mm=3.0))
    found = query({**moved, "measure": spec(from_mm=15.0, to_mm=105.0)})["sections"]

    assert found["middle_mm"] == 7
    assert found["points_mm"][0][0] == pytest.approx([7, 3 - 15.25], abs=0.1)


def test_no_outline_is_an_answer(project: Path) -> None:
    stl = keep(project, stl_of(tube()), "stl")
    found = query({**part(feature(stl)), "measure": spec(from_mm=-40.0)})

    assert found == {"sections": {"none": "nothing", "at_mm": -40.0}}


def test_the_same_question_again_takes_no_second_look(
        project: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    looked: list[Asked] = []

    def look(triangles: Floats, asked: Asked) -> dict[str, Any]:
        looked.append(asked)
        return smooth_sections(triangles, asked)

    monkeypatch.setattr("acw_geometry.query.smooth_sections", look)
    one = part(feature(keep(project, stl_of(tube()), "stl")))
    other = part(feature(keep(project, stl_of(tube(count=90)), "stl")))
    first = query({**one, "measure": spec()})
    first["sections"]["points_mm"].clear()
    again = query({**one, "measure": spec()})
    assert len(looked) == 1
    assert again["sections"]["points_mm"]

    query({**one, "measure": spec(detail_mm=7.0)})
    query({**other, "measure": spec(detail_mm=7.0)})
    assert len(looked) == 3


@pytest.mark.parametrize("more", [
    {"axis": "w"}, {"from_mm": 95.0}, {"every_mm": 0.0}, {"detail_mm": math.nan},
    {"loose": [True]}, {"mirrored": 1}, {"above_mm": "5"}, {"wall_mm": 0.0},
    {"wall_mm": None}, {"extra": 1},
])
def test_a_request_that_is_none_is_refused(more: dict[str, Any]) -> None:
    assert check(spec()) is None
    assert check(spec(above_mm=3.0, wall_mm=1.6)) is None
    assert check(spec(**more)) is not None
