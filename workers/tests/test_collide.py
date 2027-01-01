"""The `collide` method (F-112): what two parts share against its closed
form, how near they come, what a printed part gives way to, and what sits in
its own hole."""

from __future__ import annotations

import io
import json
import math
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from test_bounds import barrel
from test_closer import in_a_dent, lofted
from test_component import MOTOR, SHOCK, component, screws
from test_export import project
from test_holes_patterns import circle, hole, linear
from test_rebuild import extrude, main, part, plate, rect, sketch
from test_standard import B608, M3, M3_INSERT, M3_NUT, ring, standard

from acw_geometry import collide as module
from acw_geometry import frame
from acw_geometry.collide import collide, forget, request
from acw_geometry.mesh import HEADER, MAGIC
from acw_geometry.query import QueryError
from acw_geometry.rebuild import rebuild_part
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, serve

Features = list[dict[str, Any]]

# A wheel of 60 mm, 26 mm wide, its axis along Z.
WHEEL = [sketch("ring", [circle("rim", 0, 0, 60.0)]), extrude("wheel", "ring", 26.0)]
# A chassis whose flat side looks at it: 40 x 20 mm, 60 mm high.
CHASSIS = [sketch("outline", rect("e", -20, -10, 20, 10)), extrude("plate", "outline", 60.0)]
TOP = {"face": "plate.end", "expect": "one"}


def at(x: float = 0.0, y: float = 0.0, z: float = 0.0, turned: bool = False) -> dict[str, Any]:
    """A place; `turned` stands upside down, half a turn round X."""
    s = -1.0 if turned else 1.0
    return {"rotation": [[1.0, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, s]], "move_mm": [x, y, z]}


def pair(a: Features, b: Features, where: dict[str, Any], clearance_mm: float = 0.5,
         fits: dict[str, dict[str, float]] | None = None, folder: Path | None = None) -> dict[str, Any]:
    """What `a` and `b`, which stands at `where`, come to."""
    params = {"parts": {"a": {**part(*a), "fits_mm": fits or {}},
                        "b": {**part(*b), "fits_mm": fits or {}}},
              "pairs": [{"a": "a", "b": "b", "at": where, "clearance_mm": clearance_mm}]}
    assert request(params) is None
    (answer,) = collide(params, folder)["pairs"]
    assert "failed" not in answer, answer
    return answer


def found(*args: Any, **more: Any) -> list[dict[str, Any]]:
    return pair(*args, **more)["found"]


def inside(*features: dict[str, Any], fits: dict[str, dict[str, float]] | None = None) -> list[dict[str, Any]]:
    """What the bought parts of one part run into in it."""
    params = {"parts": {"a": {**part(*features), "fits_mm": fits or {}}}, "pairs": [{"a": "a"}]}
    assert request(params) is None
    (answer,) = collide(params, None)["pairs"]
    assert "failed" not in answer, answer
    return answer["found"]


def meshes(tmp_path: Path) -> Path:
    """The mesh folder of a project, as the app makes it."""
    folder = project(tmp_path).parent / "mesh"
    folder.mkdir(parents=True)
    return folder


def cap(r: float, deep: float) -> float:
    """The area of a circle past a line `deep` inside it."""
    return r * r * math.acos((r - deep) / r) - (r - deep) * math.sqrt(2 * r * deep - deep * deep)


# ---- Two parts ---------------------------------------------------------------


def test_a_wheel_pushed_1_mm_into_a_chassis_has_the_right_volume() -> None:
    (one,) = found(CHASSIS, WHEEL, at(49.0, 0.0, 10.0))
    assert one["kind"] == "overlap"
    # The ticket asks for 0.1 %; the kernel's surfaces are exact.
    assert one["volume_mm3"] == pytest.approx(cap(30.0, 1.0) * 26.0, rel=1e-6)
    # As long as the wheel is wide, as high as the chord, 1 mm deep.
    assert one["size_mm"] == pytest.approx([26.0, 2 * math.sqrt(30.0**2 - 29.0**2), 1.0], abs=1e-6)
    assert one["deep_mm"] == pytest.approx(1.0, abs=1e-6)
    x, y, z = one["at_mm"]
    assert 19.0 < x < 20.0
    assert (y, z) == pytest.approx((0.0, 23.0))
    assert (one["a"], one["b"], one["a_body"], one["b_body"]) == (None, None, "main", "main")
    assert one["a_faces"] == ["plate.side[e_right]"]
    assert one["b_faces"] == ["wheel.side[rim]", "wheel.end", "wheel.start"]
    # Two printed parts have no fit to give way to.
    assert "past_fit_mm3" not in one


def test_a_wheel_with_0_3_mm_of_air_is_found_at_a_clearance_of_0_5_mm() -> None:
    near = at(50.3, 0.0, 10.0)
    (one,) = found(CHASSIS, WHEEL, near)
    assert one["kind"] == "gap"
    assert one["gap_mm"] == pytest.approx(0.3, abs=1e-9)
    assert one["a_faces"] == ["plate.side[e_right]"]
    assert one["b_faces"] == ["wheel.side[rim]"]
    assert math.dist(one["from_mm"], one["to_mm"]) == pytest.approx(0.3, abs=1e-9)
    assert one["from_mm"][0] == pytest.approx(20.0)
    assert "held" not in one
    # Neither a smaller clearance nor none finds it.
    assert found(CHASSIS, WHEEL, near, clearance_mm=0.25) == []
    assert found(CHASSIS, WHEEL, near, clearance_mm=0.0) == []


@pytest.mark.parametrize("gap", [0.3, 1 / 3, 3.0, 5.0])
@pytest.mark.parametrize("off", [0.0, 6.0])
def test_a_gap_of_exactly_the_clearance_is_as_asked(gap: float, off: float) -> None:
    # The core settles a move to a millionth of a millimetre. The wheel stands
    # beside the chassis's flat side, or beside another wheel, on a slant.
    reach = 60.0 + gap
    slant = at(round(math.sqrt(reach**2 - off**2), 6), off)
    for one, where in ((CHASSIS, at(round(50.0 + gap, 6), off, 10.0)), (WHEEL, slant)):
        assert found(one, WHEEL, where, clearance_mm=gap) == []
        # One that is really smaller is found, however little it lacks.
        (near,) = found(one, WHEEL, where, clearance_mm=gap + 1e-5)
        assert near["gap_mm"] == pytest.approx(gap, abs=1e-6)


@pytest.mark.parametrize("x", [50.0, 50.005, 49.995])
def test_two_parts_that_touch_say_no_more(x: float) -> None:
    # Flat on flat, where a layer of a hundredth is their touching too.
    block = [sketch("outline", rect("s", -30, -10, 30, 10)), extrude("block", "outline", 26.0)]
    touch = [{"a": None, "b": None, "a_body": "main", "b_body": "main",
              "kind": "gap", "gap_mm": 0.0}]
    assert found(CHASSIS, block, at(x)) == touch
    assert found(CHASSIS, block, at(x), clearance_mm=0.0) == touch


def test_a_bulge_that_reaches_a_wall_is_not_passed_over() -> None:
    # The barrel reaches 15 mm from its axis and the wall begins at 14.981 mm:
    # they touch. By the kernel's own box the barrel ends at 14.969 mm.
    block = [sketch("side", rect("e", -30.0, -20.0, -14.981, 20.0)), extrude("wall", "side", 30.0)]
    (one,) = found(barrel()["features"], block, at(), clearance_mm=0.0)
    assert (one["kind"], one["gap_mm"]) == ("gap", 0.0)


def test_two_leaning_lofts_that_share_0_3_mm_in_a_dent_of_the_mesh_overlap() -> None:
    # The second one stands half a turn round the line up its side, so that
    # both have their dent at the same place (ACW-262).
    foot, out, up = in_a_dent()
    half = 2 * np.outer(up, up) - np.eye(3)
    for deep, kind in ((0.3, "overlap"), (-0.3, "gap")):
        there = {"rotation": half.tolist(), "move_mm": (foot - deep * out - half @ foot).tolist()}
        (one,) = found(lofted("two"), lofted("two"), there)
        assert one["kind"] == kind
        assert one["deep_mm" if deep > 0 else "gap_mm"] == pytest.approx(0.3, abs=0.03)


def test_a_part_wholly_inside_another_is_an_overlap() -> None:
    pin = [sketch("ring", [circle("r", 0, 0, 6.0)]), extrude("pin", "ring", 10.0)]
    # Deep inside, where no face is near another, and 0.2 mm under one.
    for z in (20.0, 0.2):
        for (one,), whose in ((found(CHASSIS, pin, at(z=z), 5.0), "b_faces"),
                              (found(pin, CHASSIS, at(z=-z), 5.0), "a_faces")):
            assert one["kind"] == "overlap"
            assert one["volume_mm3"] == pytest.approx(ring(6, 0, 10))
            assert one[whose] == ["pin.side[r]", "pin.end", "pin.start"]
    # In a hollow of it there is air around it.
    hollow = [sketch("walls", [*rect("o", -20, -10, 20, 10), *rect("i", -8, -8, 8, 8)]),
              extrude("tube", "walls", 60.0)]
    assert found(hollow, pin, at(z=20.0), 4.0) == []
    (near,) = found(hollow, pin, at(z=20.0), 5.5)
    assert near["gap_mm"] == pytest.approx(5.0)


def test_a_turned_part_is_compared_where_it_stands() -> None:
    # Upside down, the wheel hangs from z = 86 into the chassis's top.
    (one,) = found(CHASSIS, WHEEL, at(0.0, 0.0, 85.0, turned=True))
    assert one["volume_mm3"] == pytest.approx(40.0 * 20.0 * 1.0)
    assert one["size_mm"] == pytest.approx([40.0, 20.0, 1.0])
    assert one["at_mm"] == pytest.approx([0.0, 0.0, 59.5])
    assert one["b_faces"][0] == "wheel.end"


@pytest.mark.parametrize("too_thick_mm", [0.1, 1.0])
def test_a_shaft_too_thick_for_its_bore_is_as_deep_as_the_tube_they_share(
        too_thick_mm: float) -> None:
    bore = [sketch("walls", [*rect("o", -10, -10, 10, 10), circle("i", 0, 0, 5.0)]),
            extrude("hub", "walls", 20.0)]
    axle = [sketch("ring", [circle("r", 0, 0, 5.0 + 2 * too_thick_mm)]), extrude("axle", "ring", 40.0)]
    (one,) = found(bore, axle, at(z=-10.0))
    assert one["volume_mm3"] == pytest.approx(ring(5.0 + 2 * too_thick_mm, 5.0, 20.0))
    # The box round the tube is as wide as the shaft.
    assert one["size_mm"][2] == pytest.approx(5.0 + 2 * too_thick_mm, abs=1e-6)
    assert one["deep_mm"] == pytest.approx(too_thick_mm, abs=1e-6)


def test_two_feet_that_go_in_are_measured_at_the_one_that_shares_most() -> None:
    # Two feet in one body: one 6 mm wide, one 4 mm, 32 mm apart.
    feet = [sketch("soles", [*rect("p", -18, -3, -12, 3), *rect("q", 14, -3, 18, 3)]),
            extrude("legs", "soles", 10.0),
            sketch("frame", rect("f", -18, -3, 18, 3), offset_mm=10.0),
            extrude("bar", "frame", 4.0, "add")]
    (one,) = found(CHASSIS, feet, at(z=59.0))
    assert one["volume_mm3"] == pytest.approx(6 * 6 * 1.0 + 4 * 6 * 1.0)
    assert one["at_mm"] == pytest.approx([-15.0, 0.0, 59.5])
    assert one["size_mm"] == pytest.approx([6.0, 6.0, 1.0], abs=1e-6)
    assert one["deep_mm"] == pytest.approx(1.0, abs=1e-6)


def test_each_body_of_a_part_is_compared_by_itself() -> None:
    # A rim and a tyre round it, each a body of the wheel, both in the way.
    wheel = [sketch("inner", [circle("rim", 0, 0, 40.0)]), extrude("rim", "inner", 26.0),
             sketch("outer", [circle("o", 0, 0, 60.0), circle("i", 0, 0, 40.0)]),
             extrude("tyre", "outer", 26.0, body="tyre")]
    hits = found(CHASSIS, wheel, at(35.0))
    assert [(one["a_body"], one["b_body"], one["kind"]) for one in hits] == [
        ("main", "main", "overlap"), ("main", "tyre", "overlap")]


def test_comparing_leaves_nothing_behind() -> None:
    # The same pair after others, and by itself in a fresh worker (NF-09).
    many = [(CHASSIS, WHEEL, at(49.0)), (WHEEL, CHASSIS, at(-49.0)), (CHASSIS, WHEEL, at(50.3)),
            (CHASSIS, WHEEL, at(0.0, 0.0, 59.0))]
    warm = [[pair(*one) for one in many] for _ in range(2)][1]
    for one, before in zip(many, warm, strict=True):
        forget()
        assert pair(*one) == before


def test_a_shape_of_the_overlap_is_written(tmp_path: Path) -> None:
    folder = meshes(tmp_path)
    (one,) = found(CHASSIS, WHEEL, at(49.0), folder=folder)
    data = (folder / f"{one['mesh']}.bin").read_bytes()
    assert HEADER.unpack_from(data)[0] == MAGIC
    # It did not take the triangles the search needs.
    assert found(CHASSIS, WHEEL, at(49.0), folder=folder) == [one]


def test_several_pairs_share_their_parts_and_one_that_fails_stops_no_other(
        monkeypatch: pytest.MonkeyPatch) -> None:
    params = {"parts": {"chassis": part(*CHASSIS), "wheel": part(*WHEEL)},
              "pairs": [{"a": "chassis", "b": "wheel", "at": at(x), "clearance_mm": 0.5}
                        for x in (49.0, 50.4, 60.0)] + [{"a": "chassis"}]}
    kinds = [[one["kind"] for one in answer["found"]] for answer in collide(params, None)["pairs"]]
    assert kinds == [["overlap"], ["gap"], [], []]

    def broken(*_: Any) -> None:
        raise QueryError("KERNEL_FAILED", "no common solid")

    monkeypatch.setattr(module, "_overlap", broken)
    first, second, *_ = collide(params, None)["pairs"]
    assert first == {"found": [],
                     "failed": [{"a": None, "b": None, "a_body": "main", "b_body": "main",
                                 "message": "no common solid"}]}
    assert [one["kind"] for one in second["found"]] == ["gap"]


# ---- A ring stretched over what is in it -------------------------------------


def turned(name: str, points: list[tuple[float, float]], deg: float | None = None) -> Features:
    """A body whose half section has these corners, turned round Z."""
    lines = [{"id": f"l{i}", "line": {"from_mm": list(point), "to_mm": list(points[(i + 1) % len(points)])}}
             for i, point in enumerate(points)]
    return [{**sketch(f"{name}_half", lines), "on": {"plane": "XZ"}},
            {"id": name, "type": "revolve", "profile": f"{name}_half", "axis": {"axis": "Z"},
             "angle_deg": 360.0 if deg is None else deg, "operation": "new"}]


def bed(r: float, width: float = 26.0, lip: float = 1.5) -> list[tuple[float, float]]:
    """The line on which a tyre and its rim meet, as the ready-made ones have
    it: a bed with a lip at each end."""
    slope = 2.0 + 1.25 * lip
    return [(r + lip, 0.0), (r + lip, 2.0), (r, slope),
            (r, width - slope), (r + lip, width - 2.0), (r + lip, width)]


def rim(r: float = 28.0) -> Features:
    return turned("rim", [*bed(r), (r - 2.4, 26.0), (r - 2.4, 0.0)])


def tyre(r: float = 28.0, grip: float = 0.5, deg: float | None = None) -> Features:
    return turned("tyre", [*bed(r - grip), (r + 7.5, 26.0), (r + 7.5, 0.0)], deg)


@pytest.mark.parametrize("r", [20.0, 28.0, 55.0])
@pytest.mark.parametrize("grip", [0.5, 1.0])
def test_a_tyre_on_its_rim_is_stretched_over_it(r: float, grip: float) -> None:
    (one,) = found(rim(r), tyre(r, grip), at())
    assert one["kind"] == "overlap"
    stretched = one["stretched"]
    assert stretched == {"of": "b", "round_mm": pytest.approx(2 * (r - grip)),
                         "tight_mm": pytest.approx(grip), "past_mm3": 0.0,
                         "axis_mm": [pytest.approx([0.0, 0.0, z]) for z in (3.875, 22.125)]}
    # Whichever comes first, and however it stands.
    (one,) = found(tyre(r, grip), rim(r), at(z=26.0, turned=True))
    assert one["stretched"] == {**stretched, "of": "a"}


def test_a_tyre_beside_its_rim_is_further_in_than_its_stretch() -> None:
    def past(**where: float) -> float | None:
        (one,) = found(rim(), tyre(), at(**where))
        stretched = one.get("stretched")
        return None if stretched is None else stretched["past_mm3"]

    # The slopes lean by 1.25 mm for each mm, and what is soft gives 0.2 mm.
    assert past(z=0.1) == 0.0
    assert past(z=2.0) == pytest.approx(past(z=-2.0), rel=1e-6)
    assert past(z=2.0) > 100.0
    assert past(z=8.0) > past(z=2.0)
    # A large one that is off its bed altogether, and on the lip alone.
    (one,) = found(rim(55.0), tyre(55.0), at(z=20.0))
    assert one["stretched"]["tight_mm"] == pytest.approx(0.5)
    assert one["stretched"]["past_mm3"] > 100.0
    # To the side the two have no axis in common.
    assert past(x=0.1) is None
    assert past(x=2.0) is None


def test_what_else_a_ring_runs_into_is_not_explained_by_its_stretch() -> None:
    # A knob on the wheel, in the way of the tyre's side.
    knob = [*rim(), {**sketch("foot", rect("k", 26, -2, 33, 2)), "on": {"plane": "XY"}},
            extrude("knob", "foot", 3.0, "add")]
    (one,) = found(knob, tyre(), at())
    # It is 3 mm high, and 3.3 mm of it are deeper than the stretch.
    assert one["stretched"]["past_mm3"] == pytest.approx(3.3 * 4.0 * 3.0, rel=0.05)
    # In a chassis nothing is round.
    (one,) = found(CHASSIS, tyre(), at(50.0))
    assert "stretched" not in one


def test_a_ring_is_held_to_each_bore_it_has() -> None:
    def ring(neck: float) -> Features:
        return turned("ring", [(neck, -6.0), (neck, 0.0), (27.5, 0.0), (27.5, 25.0), (35.0, 25.0),
                               (35.0, -6.0)])

    def core(*bump: tuple[float, float], stub: float = 8.0) -> Features:
        return turned("core", [(0.0, -6.0), (stub, -6.0), (stub, 0.0), (28.0, 0.0), *bump,
                               (28.0, 25.0), (0.0, 25.0)])

    bump = [(28.0, 10.0), (29.5, 10.0), (29.5, 15.0), (28.0, 15.0)]

    def on(ring: Features, core: Features) -> dict[str, Any]:
        (one,) = found(core, ring, at())
        return one["stretched"]

    # The neck has to widen by as much as the bed, which is more of its width.
    sits = on(ring(7.5), core())
    assert (sits["round_mm"], sits["past_mm3"]) == (pytest.approx(15.0), 0.0)
    assert sits["tight_mm"] == pytest.approx(0.5)
    # Nothing hides in the wide bore for it: 0.8 of the 1.5 mm are past it, and
    # the same as in a ring without a neck.
    past = math.pi * (29.5**2 - 28.2**2) * 5.0
    assert on(ring(7.5), core(*bump))["past_mm3"] == pytest.approx(past, rel=0.01)
    assert on(ring(20.0), core(*bump))["past_mm3"] == pytest.approx(past, rel=0.01)
    # And nothing in the neck for the bed.
    assert on(ring(7.5), core(stub=9.5))["past_mm3"] == pytest.approx(
        math.pi * (9.5**2 - 8.2**2) * 6.0, rel=0.01)


def test_what_stands_beside_a_seated_ring_is_not_what_it_is_made_for() -> None:
    # A collar on the rim where the tyre ends, as wide as its bore or a little
    # wider.
    for r in (27.5, 27.7):
        half, collar = turned("collar", [(r, 26.0), (r, 34.0), (25.6, 34.0), (25.6, 26.0)])
        wheel = [*rim(), half, {**collar, "operation": "add"}]
        (one,) = found(wheel, tyre(), at())
        assert one["stretched"]["tight_mm"] == pytest.approx(0.5)
        assert one["stretched"]["past_mm3"] == 0.0
        # Pushed onto it, the tyre is off its bed.
        (one,) = found(wheel, tyre(), at(z=3.0))
        assert one.get("stretched", {"past_mm3": 1e9})["past_mm3"] > 100.0


def test_only_a_whole_ring_that_is_too_small_is_stretched() -> None:
    (one,) = found(rim(), tyre(deg=180.0), at())
    assert one["kind"] == "overlap" and "stretched" not in one
    # One that is wide enough sits beside its rim, and shares nothing with it.
    (one,) = found(rim(), tyre(grip=-0.2), at())
    assert one["kind"] == "gap"
    # A disc for the bed of the rim, without any stretch, that is on its lip.
    (one,) = found(rim(), turned("disc", [(28.0, 5.0), (40.0, 5.0), (40.0, 30.0), (28.0, 30.0)]), at())
    assert "stretched" not in one


# ---- Bought parts ------------------------------------------------------------


# Half the difference of the M3 thread and its core, and of the insert and
# its hole, as the core sends them.
THREAD_MM = 0.307
CUT = {"shank": THREAD_MM}
MELTED = {"outer": 0.3}
PRESSED = {"outer": 0.1, "bore": 0.1}


def test_a_thread_may_cut_into_its_hole_and_no_deeper() -> None:
    def screwed(d_mm: float, depth_mm: float = 6.0) -> list[dict[str, Any]]:
        return inside(*plate(), hole("h", [("a", 0, 0)], d_mm, depth_mm if depth_mm < 6 else None),
                      standard("s", "screw", {**M3, "length_mm": 5.0}, {"hole": "h"}, TOP),
                      fits={"s": CUT})

    # A hole to tap, and one to pass through, which touches nothing.
    (cut,) = screwed(2.5)
    assert (cut["a"], cut["b"]) == (None, "s[a]")
    assert cut["volume_mm3"] == pytest.approx(ring(3.0, 2.5, 5.0))
    assert cut["past_fit_mm3"] == 0.0
    assert [one["kind"] for one in screwed(3.4)] == []
    # A hole of 2 mm has too much in the way.
    (tight,) = screwed(2.0)
    assert tight["past_fit_mm3"] == pytest.approx(ring(3.0 - 2 * THREAD_MM, 2.0, 5.0), rel=1e-6)
    # One 3 mm deep stops the screw at its floor.
    (deep,) = screwed(2.5, 3.0)
    assert deep["past_fit_mm3"] == pytest.approx(ring(3.0 - 2 * THREAD_MM, 0.0, 2.0), rel=1e-6)


def test_a_screw_without_a_hole_lies_in_the_part() -> None:
    (one,) = inside(*plate(), standard("s", "screw", {**M3, "length_mm": 5.0}, [("a", 0, 0)], TOP),
                    fits={"s": CUT})
    assert one["volume_mm3"] == pytest.approx(ring(3, 0, 5))
    assert one["past_fit_mm3"] == pytest.approx(ring(3 - 2 * THREAD_MM, 0, 5), rel=1e-6)
    assert one["b_faces"] == ["s[a].shank", "s[a].bottom"]


def test_an_insert_melts_in_and_a_bearing_is_pressed_in() -> None:
    insert = standard("i", "heat_insert", M3_INSERT, {"hole": "h"}, TOP)
    (one,) = inside(*plate(), hole("h", [("a", 0, 0)], 4.0), insert, fits={"i": MELTED})
    assert one["volume_mm3"] == pytest.approx(ring(4.6, 4.0, 5.7))
    assert one["past_fit_mm3"] == 0.0
    (one,) = inside(*plate(), hole("h", [("a", 0, 0)], 3.4), insert, fits={"i": MELTED})
    assert one["past_fit_mm3"] == pytest.approx(ring(4.0, 3.4, 5.7), rel=1e-6)

    # A 608 in a seat 0.05 mm tight to a side, chamfers and all, with a shaft
    # in it that is as tight.
    tube = [sketch("walls", [circle("o", 0, 0, 30.0), circle("i", 0, 0, 21.9)]),
            extrude("tube", "walls", 7.0)]
    axle = [sketch("ring", [circle("r", 0, 0, 8.1)]), extrude("axle", "ring", 20.0)]
    bearing = standard("b", "bearing", B608, [("a", 0, 0)])
    (seat,) = inside(*tube, bearing, fits={"b": PRESSED})
    assert seat["volume_mm3"] > 0
    assert seat["past_fit_mm3"] == 0.0
    by_name = {(one["a"], one["b"]): one
               for one in found([*tube, bearing], axle, at(z=-5.0), fits={"b": PRESSED})}
    assert set(by_name) == {("b[a]", None)}
    assert by_name["b[a]", None]["past_fit_mm3"] == 0.0
    # Without a depth nothing gives way.
    (seat,) = inside(*tube, bearing)
    assert seat["past_fit_mm3"] == seat["volume_mm3"]


def test_bought_parts_that_belong_together_touch() -> None:
    # A nut on its screw and an insert round one share their surfaces.
    nut = standard("n", "nut", M3_NUT, [("a", 0, 0)], {"plane": "XY", "offset_mm": 0.0},
                   reverse=True)
    insert = standard("i", "heat_insert", M3_INSERT, [("a", 0, 0)], TOP)
    screw = standard("s", "screw", M3, [("a", 0, 0)], TOP)
    through = hole("h", [("a", 0, 0)], 4.6)
    assert inside(*plate(), through, insert, screw, nut) == []
    # Two screws in one place do not.
    twice = standard("t", "screw", M3, [("a", 0, 0)], TOP)
    (one,) = inside(*plate(), through, insert, screw, twice)
    assert (one["a"], one["b"]) == ("s[a]", "t[a]")
    assert "past_fit_mm3" not in one


def test_a_screw_too_long_for_a_motor_is_found() -> None:
    motor = component(MOTOR)
    bore = {**hole("bore", [("a", 0.0, 0.0)], 9.0), "component": "c",
            "points": [{"id": "shaft", "at_mm": [0.0, 0.0]}]}
    under = {"face": "plate.start", "expect": "one"}

    def held_by(length_mm: float) -> list[dict[str, Any]]:
        return inside(*plate(), motor, screws(MOTOR), bore,
                      standard("s", "screw", {**M3, "length_mm": length_mm},
                               {"hole": "screws"}, under), fits={"s": CUT})

    # The plate is 6 mm thick and the motor's holes are 5 mm deep.
    assert held_by(10.0) == []
    long = held_by(12.0)
    assert {(one["a"], one["b"]) for one in long} == {("c", f"s[m{i}]") for i in range(1, 5)}
    for one in long:
        assert one["volume_mm3"] == pytest.approx(ring(3, 0, 1), rel=1e-6)


def test_a_component_gives_way_by_its_slack() -> None:
    box = [sketch("walls", [circle("o", 0, 0, 40.0), circle("i", 0, 0, 27.8)]),
           extrude("plate", "walls", 20.0)]
    motor = component(MOTOR, on={"plane": "XY", "offset_mm": 0.0})
    (snug,) = inside(*box, motor)
    assert snug["volume_mm3"] == pytest.approx(ring(28.0, 27.8, 20.0), rel=1e-6)
    assert snug["past_fit_mm3"] == 0.0
    box[0] = sketch("walls", [circle("o", 0, 0, 40.0), circle("i", 0, 0, 26.0)])
    (tight,) = inside(*box, motor)
    assert tight["past_fit_mm3"] == pytest.approx(ring(27.6, 26.0, 20.0), rel=1e-6)


def test_a_shock_is_one_thing_though_it_has_three_solids() -> None:
    shock = component(SHOCK, on=ON_XY)
    # Its housing, spring and rod touch, and that is how it is made.
    assert inside(shock) == []
    # A wall 4 mm thick across it, from the plane 3 mm under its axis up: one
    # finding, with all the wall shares. First over the housing, which the
    # spring fits round, then past it, where there is air round the rod.

    def over(r: float) -> float:
        """What of a circle of radius `r` lies over that plane."""
        return math.pi * r**2 if r <= 3 else \
            math.pi * r**2 - (r**2 * math.acos(3 / r) - 3 * math.sqrt(r**2 - 9))

    for x, area in ((30, over(8)), (80, over(8) - over(6) + over(2))):
        wall = [sketch("line", rect("e", x, -20, x + 4, 20)), extrude("wall", "line", 30.0)]
        (one,) = inside(*wall, shock)
        assert (one["a"], one["b"]) == (None, "c")
        assert one["volume_mm3"] == pytest.approx(4 * area, rel=1e-6)
        assert 0 < one["past_fit_mm3"] < one["volume_mm3"]
        # It lies, so no side of a body says how much room it has.
        assert "room" not in one
        # The same of a wall that is a part of its own.
        (beside,) = around([*wall], [shock], at(), {})
        assert beside["volume_mm3"] == pytest.approx(4 * area, rel=1e-6)
    near = [sketch("line", rect("e", 105.3, -20, 110, 20)), extrude("wall", "line", 30.0)]
    params = {"parts": {"a": part(*near), "b": part(shock)},
              "pairs": [{"a": "a", "b": "b", "at": at(), "clearance_mm": 0.5}]}
    ((one,),) = [pair["found"] for pair in collide(params, None)["pairs"]]
    assert (one["kind"], one["gap_mm"]) == ("gap", pytest.approx(0.3, abs=1e-6))
    assert one["b_faces"] == ["c.side[m2]"]


# ---- The room a component needs (F-404, F-407) ---------------------------------

# A battery of 140 x 50 x 20 mm on its own, and the zones it keeps free.
BATTERY: dict[str, Any] = {"body": {"size_mm": [140.0, 50.0], "from_mm": 0.0, "to_mm": 20.0}}
PLUG = [{"min_mm": [70.0, -25.0, 0.0], "max_mm": [85.0, 25.0, 20.0]}]
ON_XY = {"plane": "XY", "offset_mm": 0.0}


def around(a: Features, b: Features, where: dict[str, Any],
           keep_out: dict[str, Any]) -> list[dict[str, Any]]:
    """What `a` and `b` at `where` come to when `b` keeps `keep_out` free."""
    params = {"parts": {"a": part(*a), "b": {**part(*b), "keep_out": keep_out}},
              "pairs": [{"a": "a", "b": "b", "at": where, "clearance_mm": 0.0}]}
    assert request(params) is None
    (answer,) = collide(params, None)["pairs"]
    assert "failed" not in answer, answer
    return answer["found"]


def wall(name: str, x: float, thick: float = 4.0) -> Features:
    """An upright wall across X from `x` on, as high as the battery."""
    return [sketch(f"{name}_line", rect("e", x, -30, x + thick, 30)),
            extrude(name, f"{name}_line", 20.0, body=name)]


def test_a_wall_in_the_room_of_a_plug_is_found_though_it_touches_nothing() -> None:
    battery = component(BATTERY, on=ON_XY)
    front = wall("front", 80.0)
    (one,) = around(front, [battery], at(), {"c": [PLUG]})
    assert (one["kind"], one["of"], one["zone"]) == ("keep_out", "b", 0)
    # The wall reaches 4 mm of the plug's 15, over its whole width and height.
    assert one["volume_mm3"] == pytest.approx(4.0 * 50.0 * 20.0)
    assert one["deep_mm"] == pytest.approx(4.0, abs=1e-6)
    assert one["at_mm"] == pytest.approx([82.0, 0.0, 10.0])
    assert one["a_faces"][0].startswith("front.")
    assert (one["b_faces"], one["a_body"], one["b"]) == ([], "front", "c")
    # Past the plug's room there is nothing to find, nor where the zone is
    # another component's own.
    assert around(wall("front", 85.0), [battery], at(), {"c": [PLUG]}) == []
    # The zone goes along with the component.
    (moved,) = around(front, [battery], at(x=5.0), {"c": [PLUG]})
    assert moved["volume_mm3"] == pytest.approx(4.0 * 50.0 * 20.0)
    assert around(front, [battery], at(x=20.0), {"c": [PLUG]})[0]["kind"] == "overlap"


def test_a_hollow_zone_leaves_the_component_itself_out() -> None:
    motor = component(MOTOR, on=ON_XY)
    air = [{"at_mm": [0.0, 0.0], "d_mm": 38.0, "inner_d_mm": 28.0, "from_mm": 0.0, "to_mm": 30.0}]
    rib = [sketch("r", rect("e", 16, -1, 30, 1)), extrude("rib", "r", 30.0)]
    (one,) = around(rib, [motor], at(), {"c": [air]})
    assert one["kind"] == "keep_out"
    assert one["deep_mm"] == pytest.approx(2.0, abs=0.05)
    # A plate it stands on only touches the zone; the shaft goes into it.
    top = main(rebuild_part(part(*plate())))["bbox_mm"]["max"][2]
    assert [f["kind"] for f in around(plate(), [motor], at(z=top), {"c": [air]})] == ["overlap"]


def test_another_component_in_a_zone_is_found() -> None:
    battery = component(BATTERY, on=ON_XY)
    motor = component(MOTOR, on=ON_XY)
    (one,) = around([motor], [battery], at(x=-90.0), {"c": [PLUG]})
    assert (one["kind"], one["a"], one["of"]) == ("keep_out", "c", "b")


@pytest.mark.parametrize(("walls", "free"), [
    # Between two walls 120 mm apart.
    ((-64.0, 60.0), [60.0, 60.0]),
    # Only the front one is in the way.
    ((-90.0, 60.0), [86.0, 60.0]),
    ((None, 60.0), [None, 60.0]),
])
def test_an_overlap_says_how_much_room_the_component_has(
        walls: tuple[float | None, float], free: list[float | None]) -> None:
    back, front = walls
    both = [*wall("front", front), *(wall("back", back) if back is not None else [])]
    # The two walls are bodies of their own, and each is compared by itself.
    found_ = around(both, [component(BATTERY, on=ON_XY)], at(), {})
    room = {one["a_body"]: one["room"] for one in found_ if one["kind"] == "overlap"}
    ahead = room["front"]
    assert ahead["of"] == "b"
    assert ahead["size_mm"] == pytest.approx([140.0, 50.0, 20.0])
    assert ahead["axes"][0] == pytest.approx([1.0, 0.0, 0.0])
    assert ahead["free_mm"][0] == [None, pytest.approx(free[1], abs=1e-6)]
    if back is not None and back > -70.0:
        assert room["back"]["free_mm"][0] == [pytest.approx(free[0], abs=1e-6), None]


def test_a_floor_it_stands_on_takes_none_of_a_component_s_room() -> None:
    floor = [sketch("f", rect("e", -100, -40, 100, 40)), extrude("floor", "f", 4.0, direction="reverse", body="floor")]
    turned = {"rotation": [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
              "move_mm": [0.0, 0.0, -1.0]}
    (one,) = around(floor, [component(BATTERY, on=ON_XY)], turned, {})
    # It is 1 mm deep in the floor, and free to go up.
    assert one["room"]["free_mm"][2] == [pytest.approx(9.0, abs=1e-6), None]
    # Its length runs along the project's Y.
    assert one["room"]["axes"][0] == pytest.approx([0.0, 1.0, 0.0])
    # A round one has its length alone.
    (motor,) = around(floor, [component(MOTOR, on=ON_XY)], at(z=-3.0), {})
    assert motor["room"]["free_mm"][:2] == [None, None]
    assert motor["room"]["free_mm"][2] == [pytest.approx(12.0, abs=1e-6), None]


def test_every_copy_of_a_bought_part_has_its_own_name() -> None:
    row = [*plate(), standard("s", "screw", M3, [("a", -10, 0)], TOP),
           linear("row", ["s"], 3, 10.0)]
    # A bar under the plate, in the way of the last screw alone.
    bar = [sketch("outline", rect("b", 8, -5, 14, 5)), extrude("bar", "outline", 3.0)]
    names = {one["a"]: one for one in found(row, bar, at(z=-3.5), fits={"s": CUT})
             if one["kind"] == "overlap"}
    assert set(names) == {"row[2]/s[a]"}
    assert names["row[2]/s[a]"]["past_fit_mm3"] == pytest.approx(
        ring(3 - 2 * THREAD_MM, 0, 3.0), rel=1e-6)


def test_a_bought_part_in_its_own_hole_is_held_there() -> None:
    def beside(other: Features, where: dict[str, Any], *bought: dict[str, Any],
               clearance_mm: float = 0.5) -> dict[str, dict[str, Any]]:
        holder = [*CHASSIS, *bought]
        return {one["a"]: one for one in found(holder, other, where, clearance_mm)
                if one["a"] is not None}

    # The screw stands 7 mm out of the chassis's foot, in the other plate.
    long = standard("s", "screw", {**M3, "length_mm": 67.0}, [("a", 0, 0)], TOP)
    through = [*plate(), hole("h", [("a", 0, 0)], 3.4)]
    held = beside(through, at(z=-6.1), long)["s[a]"]
    assert held["gap_mm"] == pytest.approx(0.2, abs=1e-6)
    assert held["held"] is True
    # Off the middle too, where one side is nearer.
    held = beside(through, at(0.15, 0.0, -6.1), long)["s[a]"]
    assert held["gap_mm"] == pytest.approx(0.05, abs=1e-6)
    assert held["held"] is True
    # A slot holds it from two sides.
    slot = [sketch("outline", [*rect("e", -20, -10, 20, 10), *rect("i", -10, -1.7, 10, 1.7)]),
            extrude("plate", "outline", 6.0)]
    assert beside(slot, at(z=-6.1), long)["s[a]"]["held"] is True
    # Past the side of a plate it is just near.
    side = [sketch("outline", rect("e", 1.7, -10, 30, 10)), extrude("plate", "outline", 6.0)]
    near = beside(side, at(z=-6.1), long)["s[a]"]
    assert near["gap_mm"] == pytest.approx(0.2, abs=1e-6)
    assert "held" not in near
    # So is one whose end comes near a floor.
    floor = beside(plate(), at(z=-13.3), long)["s[a]"]
    assert floor["gap_mm"] == pytest.approx(0.3, abs=1e-6)
    assert "held" not in floor


def test_a_nut_is_held_by_its_pocket() -> None:
    corners = [(2.85 / math.cos(math.pi / 6) * math.cos(k * math.pi / 3),
                2.85 / math.cos(math.pi / 6) * math.sin(k * math.pi / 3)) for k in range(6)]
    hexagon = [{"id": f"h{k}", "line": {"from_mm": list(corners[k]),
                                        "to_mm": list(corners[(k + 1) % 6])}} for k in range(6)]
    pocket = [sketch("outline", [*rect("e", -20, -10, 20, 10), *hexagon]),
              extrude("plate", "outline", 6.0)]
    holder = [*CHASSIS, standard("n", "nut", M3_NUT, [("a", 0, 0)],
                                 {"plane": "XY", "offset_mm": 0.0}, reverse=True)]
    (one,) = [one for one in found(holder, pocket, at(z=-6.1)) if one["a"] == "n[a]"]
    assert one["gap_mm"] == pytest.approx(0.1, abs=1e-6)
    assert one["held"] is True


# ---- The request -------------------------------------------------------------


@pytest.mark.parametrize(("change", "says"), [
    ({"pairs": None}, "parts and pairs"),
    ({"parts": {"a": {"part": "test"}}}, "a part id and a feature list"),
    ({"parts": {"a": {**part(*plate()), "fits_mm": {"s": {"shank": -0.1}}}}}, "fits_mm"),
    ({"parts": {"a": {**part(*plate()), "fits_mm": {"s": {"head": 0.1}}}}}, "round faces"),
    ({"parts": {"a": {**part(*plate()), "keep_out": {"s": [[{"min_mm": [0, 0, 0]}]]}}}},
     "the blocks of each zone"),
    ({"parts": {"a": {**part(*plate()), "keep_out": {"s": [[
        {"min_mm": [0, 0, 0], "max_mm": [1, 0, 1]}]]}}}}, "the blocks of each zone"),
    ({"parts": {"a": {**part(*plate()), "keep_out": {"s": [[
        {"at_mm": [0, 0], "d_mm": 5, "inner_d_mm": 6, "from_mm": 0, "to_mm": 1}]]}}}},
     "the blocks of each zone"),
    ({"pairs": [{"a": "c"}]}, "names its first part"),
    ({"pairs": [{"a": "a", "clearance_mm": 0.5}]}, "no more than that"),
    ({"pairs": [{"a": "a", "b": "c", "at": at(), "clearance_mm": 0.5}]}, "b, at and clearance_mm"),
    ({"pairs": [{"a": "a", "b": "a", "at": at(), "clearance_mm": -1}]}, "b, at and clearance_mm"),
    ({"pairs": [{"a": "a", "b": "a", "at": at(), "clearance_mm": True}]},
     "b, at and clearance_mm"),
    # A mirrored place is none.
    ({"pairs": [{"a": "a", "b": "a", "clearance_mm": 0.5, "at": {
        "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        "move_mm": [0.0, 0.0, 0.0]}}]}, "b, at and clearance_mm"),
])
def test_a_request_the_method_does_not_take_is_refused(change: dict[str, Any], says: str) -> None:
    fine = {"parts": {"a": part(*plate())}, "pairs": [{"a": "a"}]}
    assert request(fine) is None
    assert says in str(request({**fine, **change}))


def _ask(params: Any) -> dict[str, Any]:
    inp, out = io.BytesIO(), io.BytesIO()
    frame.write(inp, {"jsonrpc": "2.0", "id": 1, "method": "collide", "params": params})
    inp.seek(0)
    kernel = Kernel()
    kernel.start()
    serve(inp, out, kernel)
    out.seek(0)
    body = frame.read_body(out)
    assert body is not None
    answer: dict[str, Any] = json.loads(body)
    return answer


def test_the_server_answers_and_names_why_it_stops(tmp_path: Path) -> None:
    fine = {"parts": {"a": part(*CHASSIS), "b": part(*WHEEL)},
            "pairs": [{"a": "a", "b": "b", "at": at(49.0), "clearance_mm": 0.0}],
            "mesh_dir": str(meshes(tmp_path))}
    (answer,) = _ask(fine)["result"]["pairs"]
    assert answer["found"][0]["kind"] == "overlap"
    assert _ask([])["error"]["code"] == INVALID_PARAMS
    assert _ask({**fine, "pairs": [{"a": "x"}]})["error"]["code"] == INVALID_PARAMS
    assert "mesh_dir" in _ask({**fine, "mesh_dir": "/tmp"})["error"]["message"]
    # A part that does not rebuild says which it is.
    bad = {**fine, "parts": {**fine["parts"], "b": {"part": "wheel", "features": [
        extrude("wheel", "none", 26.0)]}}}
    err = _ask(bad)["error"]
    assert err["code"] == REBUILD_FAILED
    assert (err["data"]["part"], err["data"]["feature"]) == ("wheel", "wheel")
