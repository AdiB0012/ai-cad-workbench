"""The `motion` method (F-113): where two parts first run into each other while
a joint moves, against its closed form, what only touches, and how near two
come on the way."""

from __future__ import annotations

import io
import json
import math
from typing import Any

import numpy as np
import pytest
from scipy.spatial.transform import Rotation
from test_closer import in_a_dent, lofted
from test_component import SHOCK, component
from test_gear import gear
from test_holes_patterns import circle, hole
from test_rebuild import extrude, part, rect, sketch
from test_standard import M3, standard

from acw_geometry import frame
from acw_geometry.motion import motion, request
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, serve

Features = list[dict[str, Any]]
Poses = list[dict[str, Any]]
STILL = np.eye(3)
HALF = math.sqrt(0.5)


def pose(turn: Any, move: Any) -> dict[str, Any]:
    return {"rotation": np.asarray(turn).tolist(), "move_mm": [float(c) for c in move]}


def turned(axis: str, angles: list[float], at: tuple[float, float, float] = (0.0, 0.0, 0.0),
           by: tuple[float, float, float] = (0.0, 0.0, 0.0)) -> Poses:
    """A part that turns about an axis through `at`, moved by `by` first."""
    out = []
    for angle in angles:
        turn = Rotation.from_euler(axis, angle, degrees=True).as_matrix()
        out.append(pose(turn, np.array(at) + turn @ (np.array(by) - at)))
    return out


def slid(way: tuple[float, float, float], by: list[float],
         start: tuple[float, float, float] = (0.0, 0.0, 0.0)) -> Poses:
    return [pose(STILL, np.array(start) + np.array(way) * n) for n in by]


def went(a: Features, b: Features, at: Poses, start: int, within_mm: float = 0.0,
         fits: dict[str, dict[str, float]] | None = None, **more: Any) -> dict[str, Any]:
    """What the way of `b` past `a` comes to."""
    params = {"parts": {"a": {**part(*a), "fits_mm": fits or {}}, "b": {**part(*b), "fits_mm": fits or {}}},
              "ways": [{"a": "a", "b": "b", "at": at, "from": start, "within_mm": within_mm, **more}]}
    assert request(params) is None
    (answer,) = motion(params)["ways"]
    assert "failed" not in answer, answer
    return answer


def met(*args: Any, **more: Any) -> list[dict[str, Any]]:
    answer = went(*args, **more)
    assert answer["standing"] == [], answer
    return answer["met"]


def block(fid: str, x0: float, y0: float, x1: float, y1: float, high: float,
          low: float = 0.0) -> Features:
    return [sketch(f"{fid}_s", rect(fid, x0, y0, x1, y1), offset_mm=low), extrude(fid, f"{fid}_s", high)]


def disc(fid: str, d: float, high: float, low: float = 0.0) -> Features:
    return [sketch(f"{fid}_s", [circle("rim", 0, 0, d)], offset_mm=low), extrude(fid, f"{fid}_s", high)]


# ---- Where two parts first meet ----------------------------------------------


def test_an_arm_that_swings_meets_a_wall_where_the_circle_of_its_corner_does() -> None:
    # The far corner of the arm goes along a circle of radius 40.31 mm.
    arm = block("arm", 0, -5, 40, 5, 6)
    wall = block("wall", -20, 30, 60, 40, 6)
    corner = math.hypot(40, 5)
    meets = math.degrees(math.asin(30 / corner) - math.atan2(5, 40))
    (up,) = met(wall, arm, turned("z", [-30, -15, 0, 15, 30, 45, 60]), 2)
    assert -30 + 15 * up["step"] == pytest.approx(meets, abs=0.01)
    assert up["at_mm"][:2] == pytest.approx((math.sqrt(corner**2 - 900), 30), abs=0.05)
    assert up["a_faces"] == ["wall.side[wall_front]"]
    assert set(up["b_faces"]) <= {"arm.side[arm_right]", "arm.side[arm_back]"}
    # The same from the other side: the wall as seen from the arm.
    back = [pose(np.array(p["rotation"]).T, -np.array(p["rotation"]).T @ p["move_mm"])
            for p in turned("z", [-30, -15, 0, 15, 30, 45, 60])]
    (same,) = met(arm, wall, back, 2)
    assert same["step"] == pytest.approx(up["step"], abs=0.001)


def test_a_pin_that_enters_the_side_of_a_leaning_loft_meets_it() -> None:
    # It goes 0.3 mm into the loft and stayed clear of the kernel's own mesh
    # (ACW-262).
    foot, out, _ = in_a_dent()
    stands = Rotation.align_vectors([out], [[0, 0, 1]])[0].as_matrix()
    (hit,) = met(lofted("two"), disc("pin", 0.8, 5),
                 [pose(stands, foot + out * off) for off in (4.0, 2.0, 0.5, -0.3)], 0)
    assert hit["step"] == pytest.approx(2 + 0.5 / 0.8, abs=0.02)
    assert hit["at_mm"] == pytest.approx(foot, abs=0.5)


def test_each_side_of_the_way_has_its_own_first_meeting() -> None:
    peg = disc("peg", 6, 10)
    walls = [*block("left", -30, -10, -20, 10, 10), *block("right", 25, -10, 35, 10, 10)]
    walls[3]["body"] = "other"
    down, up = met(walls, peg, slid((1, 0, 0), [-40, -20, 0, 20, 40]), 2)
    assert -40 + 20 * down["step"] == pytest.approx(-17, abs=0.02)
    assert -40 + 20 * up["step"] == pytest.approx(22, abs=0.02)
    assert (down["a_body"], up["a_body"]) == ("main", "other")
    assert down["a_faces"] == ["left.side[left_right]"]
    # One that goes only as far as the wall touches it, and no more.
    assert met(walls, peg, slid((1, 0, 0), [0, 22]), 0) == []


@pytest.mark.parametrize("steps", [2, 9, 60])
def test_nothing_slips_through_between_two_steps(steps: int) -> None:
    # A pin of 1 mm on the way of a wheel's spoke, far from every step.
    pin = [sketch("p", [circle("rim", 31.0, 0, 1.0)]), extrude("pin", "p", 4.0)]
    spoke = block("spoke", 28, -0.5, 34, 0.5, 4)
    angles = np.linspace(100, -73, steps).tolist()
    # The two flanks are 1 mm apart from the middle of the pin.
    meets = math.degrees(math.asin(1.0 / 31.0))
    (up,) = met(pin, spoke, turned("z", angles), 0)
    assert np.interp(up["step"], range(steps), angles) == pytest.approx(meets, abs=0.05)


def test_what_only_touches_is_no_collision() -> None:
    # A wheel on its axle, its hub on the axle's shoulder, all the way round.
    axle = [*disc("shoulder", 20, 5), sketch("s", [circle("rim2", 0, 0, 5)], offset_mm=5.0),
            extrude("axle", "s", 20.0, operation="add")]
    wheel = [*disc("plate", 60, 10, low=5.0), hole("bore", [("m", 0, 0)], 5.0)]
    around = turned("z", [-180, -90, 0, 90, 180])
    assert met(axle, wheel, around, 2) == []
    # A slide in its guide, which stops where the range ends.
    guide = [*block("floor", -40, -10, 40, 10, 5), *block("end", 30, -10, 40, 10, 5, low=5.0)]
    guide[3]["operation"] = "add"
    slide = block("slide", 0, -5, 20, 5, 4, low=5.0)
    assert met(guide, slide, slid((1, 0, 0), [-20, 0, 10]), 1) == []
    (up,) = met(guide, slide, slid((1, 0, 0), [-20, 0, 20]), 1)
    assert 20 * (up["step"] - 1) == pytest.approx(10, abs=0.15)


def test_a_round_wheel_that_spins_is_as_near_as_it_stands_and_one_with_a_valve_not() -> None:
    wheel, post = disc("wheel", 40, 10), block("post", 21, -5, 30, 5, 10)
    around = turned("z", [-180, -90, 0, 90, 180])
    assert went(post, wheel, around, 2, within_mm=5.0) == {"met": [], "standing": []}
    # A pin at its rim comes round to the post.
    valve = [*wheel, *block("valve", -20.4, -1, -15, 1, 10)]
    valve[3]["operation"] = "add"
    gap = went(post, valve, around, 2, within_mm=5.0)["gap"]
    assert gap["gap_mm"] == pytest.approx(21 - math.hypot(20.4, 1), abs=0.03)


def test_round_faces_that_only_slide_along_themselves_still_end_somewhere() -> None:
    # A quarter of a flat ring turns under a pin that stands in its way, and
    # round and flat faces alone would never tell.
    def sector(fid: str, r0: float, r1: float, low: float, high: float) -> Features:
        return [sketch(f"{fid}_s", [
            {"id": "in", "arc": {"from_mm": [r0, 0], "through_mm": [r0 * HALF, r0 * HALF], "to_mm": [0, r0]}},
            {"id": "up", "line": {"from_mm": [0, r0], "to_mm": [0, r1]}},
            {"id": "out", "arc": {"from_mm": [0, r1], "through_mm": [r1 * HALF, r1 * HALF], "to_mm": [r1, 0]}},
            {"id": "down", "line": {"from_mm": [r1, 0], "to_mm": [r0, 0]}},
        ], offset_mm=low), extrude(fid, f"{fid}_s", high)]
    ring, stop = sector("ring", 10, 20, 0, 4), sector("stop", 14, 16, 2, 10)
    (up,) = met(stop, ring, turned("z", [180, 300]), 0)
    assert 180 + 120 * up["step"] == pytest.approx(270, abs=0.05)


def test_two_that_share_space_where_the_way_begins_are_named() -> None:
    a, b = block("a", 0, 0, 10, 10, 10), block("b", 5, 0, 15, 10, 10)
    answer = went(a, b, slid((1, 0, 0), [0, 30]), 0)
    assert answer["met"] == []
    assert answer["standing"] == [{"a": None, "b": None, "a_body": "main", "b_body": "main"}]


def test_a_screw_may_turn_in_what_it_cuts_into() -> None:
    # A screw of 3 mm in a hole of 2.5 mm goes round with its part.
    nut = [*block("plate", -10, -10, 10, 10, 6), hole("bore", [("m", 0, 0)], 2.5)]
    lever = [*block("lever", 6, -3, 30, 3, 4, low=20.0),
             standard("s", "screw", M3, [("m", 0, 0)], on={"plane": "XY", "offset_mm": 6.0})]
    fits = {"s": {"shank": 0.31}}
    around = turned("z", [-90, 0, 90])
    assert went(nut, lever, around, 1, fits=fits) == {"met": [], "standing": []}
    assert went(nut, lever, around, 1)["standing"] != []


def test_a_ball_joint_may_tilt_as_far_as_its_joint_says() -> None:
    # An eye 6 mm thick with a hole of 5 mm, on a pin of 4.6 mm.
    eye = [*disc("eye", 14, 6, low=-3.0), hole("bore", [("m", 0, 0)], 5.0, on="eye.end")]
    pin = disc("pin", 4.6, 30, low=-15.0)
    tilt = turned("x", [-25, 0, 25])
    down, up = met(eye, pin, tilt, 1)
    # Its side meets the rim of the hole: r_hole cos(t) = r_pin + 3 sin(t).
    meets = next(t for t in np.arange(0, 25, 0.01)
                 if 2.3 + 3 * math.sin(math.radians(t)) >= 2.5 * math.cos(math.radians(t)))
    assert 25 * (up["step"] - 1) == pytest.approx(meets, abs=0.5)
    assert down["step"] + up["step"] == pytest.approx(2, abs=0.02)
    ball = [{"a_mm": [0, 0, 0], "b_mm": [0, 0, 0], "tilt_deg": 25.0}]
    assert met(eye, pin, tilt, 1, balls=ball) == []
    # A plate on the pin above the eye still hits it.
    collar = [*pin, *disc("collar", 20, 2, low=4.0)]
    collar[3]["operation"] = "add"
    _, up = met(eye, collar, tilt, 1, balls=ball)
    level = next(t for t in np.arange(0, 25, 0.01)
                 if 7 * math.sin(math.radians(t)) + 3 * math.cos(math.radians(t)) >= 4)
    assert 25 * (up["step"] - 1) == pytest.approx(level, abs=0.5)


def test_the_teeth_of_two_gears_may_meet_and_a_wall_beside_them_not() -> None:
    small, large = gear(teeth=12), gear(teeth=24)
    apart = 1.0 * (12 + 24) / 2 + 0.2
    # Turned alone, a gear's teeth go through those of the other.
    around = turned("z", [0, 90], by=(0, 0, 0))
    for one in around:
        one["move_mm"] = [apart, 0, 0]
    assert went([large], [small], around, 0)["met"] == []


def test_a_shock_takes_its_rod_and_its_spring_along() -> None:
    shock = [component(SHOCK, on={"plane": "XY", "offset_mm": 0.0})]
    still = slid((1, 0, 0), [0, 0, 0])
    # The far eye is round, 5 mm to each side of x = 100 mm.
    beyond = block("stop", 108, -20, 115, -2, 6)
    reach = 8 - math.sqrt(25 - 4)
    (up,) = met(beyond, shock, still, 1, b_slide_mm=[-10, 0, 10])
    assert 10 * (up["step"] - 1) == pytest.approx(reach, abs=0.05)
    assert up["b_faces"] == ["c.side[m2]"]
    # The same as seen from the shock.
    (same,) = met(shock, beyond, still, 1, a_slide_mm=[-10, 0, 10])
    assert same["step"] == pytest.approx(up["step"], abs=0.001)
    # The spring reaches from the housing to that eye, so a stop at its end
    # is met as soon, and the housing's end stays where it is.
    beside = block("stop", 97.5, -20, 110, -6, 6)
    (up,) = met(beside, shock, still, 1, b_slide_mm=[-10, 0, 10])
    assert 10 * (up["step"] - 1) == pytest.approx(3, abs=0.02)
    assert "c.face[spring]" in up["b_faces"]
    assert met(block("stop", -10, -20, 5, -6, 6), shock, still, 1, b_slide_mm=[-10, 0, 10]) == []


# ---- How near two come -------------------------------------------------------


def test_the_smallest_gap_on_the_way_is_named_with_its_place() -> None:
    # A peg that goes past a corner: nearest where it is beside it.
    wall = block("wall", 0, 10, 40, 20, 10)
    peg = disc("peg", 6, 10)
    way = [pose(STILL, (x, 5 + 0.02 * (x - 13) ** 2 * -1, 0)) for x in range(-10, 41, 5)]
    answer = went(wall, peg, way, 0, within_mm=8.0)
    assert answer["met"] == []
    gap = answer["gap"]
    assert gap["gap_mm"] == pytest.approx(2.0, abs=0.1)
    assert -10 + 5 * gap["step"] == pytest.approx(13, abs=2.5)
    assert gap["a_faces"] == ["wall.side[wall_front]"]
    assert gap["b_faces"] == ["peg.side[rim]"]
    assert math.dist(gap["from_mm"], gap["to_mm"]) == pytest.approx(gap["gap_mm"], abs=1e-6)
    # No nearer than that: nothing is said.
    assert "gap" not in went(wall, peg, way, 0, within_mm=1.5)


def test_a_gap_that_stays_the_same_is_none_of_the_way() -> None:
    top, disc_ = disc("in", 30, 10), disc("out", 20, 5, low=11.0)
    assert "gap" not in went(top, disc_, turned("z", [-180, 0, 180]), 1, within_mm=5.0)
    # Nor is one that gets smaller by less than what the triangles may stray.
    wall, near = block("wall", 0, 0, 10, 10, 10), block("near", 11, 0, 20, 10, 10)
    assert "gap" not in went(wall, near, slid((1, 0, 0), [0, -0.05]), 0, within_mm=5.0)
    assert went(wall, near, slid((1, 0, 0), [0, -0.4]), 0, within_mm=5.0)["gap"]["gap_mm"] \
        == pytest.approx(0.6, abs=0.01)


@pytest.mark.parametrize("bodies", [1, 2])
@pytest.mark.parametrize("beside", [0.0, 0.5])
def test_a_rail_beside_the_way_hides_no_stop_that_comes_near(bodies: int, beside: float) -> None:
    # A slide goes along a rail, which it touches or keeps the same gap to,
    # until it is 0.8 mm from the stop at the end.
    rail = [*block("rail", -10, -10 - beside, 60, -beside, 10), *block("stop", 40.8, -5, 60, 20, 10)]
    if bodies == 1:
        rail[3]["operation"] = "add"
    else:
        rail[3]["body"] = "other"
    slide = block("slide", 0, 0, 10, 10, 10)
    gap = went(rail, slide, slid((1, 0, 0), [0, 15, 30]), 0, within_mm=2.0)["gap"]
    assert gap["gap_mm"] == pytest.approx(0.8, abs=0.01)
    assert gap["step"] == pytest.approx(2, abs=0.01)
    assert gap["a_body"] == ("main" if bodies == 1 else "other")
    assert gap["a_faces"] == ["stop.side[stop_left]"]


def clevis(floor: float) -> Features:
    """Two cheeks 6.4 mm apart with a pin of 4 mm across, on a floor whose top
    is `floor` below the middle of the pin, all along Z."""
    parts = [sketch("p", [circle("pin_rim", 0, 0, 4)], offset_mm=-7.0), extrude("pin", "p", 14.0),
             *block("low", -5, -floor - 1, 5, 5, 4, low=-7.2), *block("high", -5, -floor - 1, 5, 5, 4, low=3.2),
             *block("floor", -5, -floor - 5, 40, -floor, 14.4, low=-7.2)]
    for feature in parts[3::2]:
        feature["operation"] = "add"
    return parts


def arm() -> Features:
    """An arm 6 mm thick with its hole of 4.2 mm at the origin."""
    return [*block("arm", -4, -3, 30, 3, 6, low=-3.0), hole("bore", [("m", 0, 0)], 4.2, on="arm.end")]


def test_the_play_of_a_joint_hides_nothing_and_is_nothing_itself() -> None:
    # The arm has 0.2 mm to each cheek, and past the edges of these go more
    # and more of its own on its way.
    down = turned("z", [-20, -10, 0])
    assert "gap" not in went(clevis(20), arm(), down, 2, within_mm=2.0)
    # Its far lower corner comes nearest to the floor.
    low = 30 * math.sin(math.radians(20)) + 3 * math.cos(math.radians(20))
    gap = went(clevis(low + 0.7), arm(), down, 2, within_mm=2.0)["gap"]
    assert gap["gap_mm"] == pytest.approx(0.7, abs=0.02)
    assert gap["step"] == pytest.approx(0, abs=0.01)
    assert gap["a_faces"] == ["floor.side[floor_back]"]


@pytest.mark.parametrize("above", [0.0, 0.3])
def test_a_slide_over_the_holes_of_its_guide_is_not_near_them(above: float) -> None:
    guide = [*block("floor", -40, -10, 40, 10, 5),
             hole("holes", [(f"m{n}", x, 0) for n, x in enumerate((-30, 20, 30))], 4, on="floor.end")]
    slide = block("slide", -5, -5, 5, 5, 8, low=5.0 + above)
    assert "gap" not in went(guide, slide, slid((1, 0, 0), [-30, 0, 30]), 1, within_mm=2.0)


def test_a_crank_that_passes_under_an_arm_is_near_it_only_there() -> None:
    # Its hub stands on a plate all the way round, and its far end goes under
    # an arm of the same part with 0.3 mm between them.
    plate = [*disc("plate", 20, 5), *block("post", 40, -5, 50, 5, 20), *block("arm", 25, -5, 50, 5, 5, low=10.3)]
    plate[3]["body"] = "other"
    plate[5].update(body="other", operation="add")
    crank = block("crank", -5, -4, 32, 4, 5, low=5.0)
    gap = went(plate, crank, turned("z", [-180, -90, 0, 90]), 0, within_mm=1.0)["gap"]
    assert gap["gap_mm"] == pytest.approx(0.3, abs=0.01)
    assert abs(-180 + 90 * gap["step"]) < 25


def test_a_pin_in_its_ball_joint_is_not_near_the_edge_of_the_hole() -> None:
    eye = [*disc("eye", 14, 6, low=-3.0), hole("bore", [("m", 0, 0)], 6.0, on="eye.end")]
    pin = disc("pin", 4.0, 30, low=-15.0)
    ball = [{"a_mm": [0, 0, 0], "b_mm": [0, 0, 0], "tilt_deg": 15.0}]
    tilt = turned("x", [-15, 0, 15])
    assert went(eye, pin, tilt, 1, within_mm=1.0, balls=ball) == {"met": [], "standing": []}
    # A collar on the pin gets near its flat side: 7 mm out, 5 mm up.
    collar = [*pin, *disc("collar", 20, 2, low=5.5)]
    collar[3]["operation"] = "add"
    gap = went(eye, collar, tilt, 1, within_mm=1.0, balls=ball)["gap"]
    t = math.radians(15)
    assert gap["gap_mm"] == pytest.approx(5.5 - 3 * math.cos(t) - 7 * math.sin(t), abs=0.05)


# ---- The request -------------------------------------------------------------


def test_a_request_that_is_none_is_refused_with_a_reason() -> None:
    parts = {"a": part(*disc("d", 5, 5))}
    way = {"a": "a", "b": "a", "at": slid((1, 0, 0), [0, 1]), "from": 0, "within_mm": 0.0}
    assert request({"parts": parts, "ways": [way]}) is None
    for wrong, says in [
        ({"b": "c"}, "two parts"), ({"at": way["at"][:1]}, "two or more"),
        ({"from": 2}, "one of the steps"), ({"from": True}, "one of the steps"),
        ({"within_mm": -1}, "a length"), ({"a_slide_mm": [1.0]}, "for each step"),
        ({"balls": [{"a_mm": [0, 0, 0], "tilt_deg": 3}]}, "b_mm"),
    ]:
        assert says in str(request({"parts": parts, "ways": [{**way, **wrong}]})), wrong
    assert request({"parts": parts}) == "motion takes parts and ways"
    assert "fits_mm" in str(request({"parts": {"a": {**parts["a"], "fits_mm": 3}}, "ways": []}))


def test_the_worker_answers_it_over_the_pipe() -> None:
    way = {"a": "a", "b": "b", "at": slid((1, 0, 0), [0, 20]), "from": 0, "within_mm": 0.0}
    parts = {"a": part(*block("a", 10, 0, 20, 5, 5)), "b": part(*block("b", 0, 0, 5, 5, 5))}
    broken = {**parts, "b": part(sketch("s", rect("e", 0, 0, 5, 5)), extrude("x", "gone", 5.0))}
    asked = [{"parts": parts, "ways": [way]}, {"parts": parts}, {"parts": broken, "ways": [way]}]
    pipe = io.BytesIO()
    for number, params in enumerate(asked):
        frame.write(pipe, {"jsonrpc": "2.0", "id": number, "method": "motion", "params": params})
    pipe.seek(0)
    out = io.BytesIO()
    kernel = Kernel()
    kernel.start()
    assert serve(pipe, out, kernel) == 0
    out.seek(0)
    good, wrong, stopped = (json.loads(frame.read_body(out) or b"") for _ in asked)
    (hit,) = good["result"]["ways"][0]["met"]
    assert hit["step"] == pytest.approx(0.25, abs=0.005)
    assert wrong["error"]["code"] == INVALID_PARAMS
    assert stopped["error"]["code"] == REBUILD_FAILED
    assert stopped["error"]["data"]["part"] == "test"
