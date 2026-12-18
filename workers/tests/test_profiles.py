"""`rebuild_part` with revolves, lofts and sweeps: shapes, names, axes and errors."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

from acw_geometry.rebuild import rebuild_part


def revolve(fid: str, profile: str, axis: dict[str, Any], angle_deg: float = 360.0,
            operation: str = "new", body: str = "main") -> dict[str, Any]:
    return {"id": fid, "type": "revolve", "profile": profile, "axis": axis,
            "angle_deg": angle_deg, "operation": operation, "body": body}


def loft(fid: str, profiles: list[str], ruled: bool = False,
         operation: str = "new") -> dict[str, Any]:
    return {"id": fid, "type": "loft", "profiles": profiles, "ruled": ruled,
            "operation": operation, "body": "main"}


def sweep(fid: str, profile: str, path: str, operation: str = "new") -> dict[str, Any]:
    return {"id": fid, "type": "sweep", "profile": profile, "path": path,
            "operation": operation, "body": "main"}


def line(eid: str, a: list[float], b: list[float]) -> dict[str, Any]:
    return {"id": eid, "line": {"from_mm": a, "to_mm": b}}


def arc(eid: str, a: list[float], m: list[float], b: list[float]) -> dict[str, Any]:
    return {"id": eid, "arc": {"from_mm": a, "through_mm": m, "to_mm": b}}


def circle(eid: str, centre: list[float], d: float) -> dict[str, Any]:
    return {"id": eid, "circle": {"centre_mm": centre, "d_mm": d}}


Z_AXIS = {"axis": "Z", "reverse": False}


# ---- Revolve -------------------------------------------------------------


def test_a_full_revolve_names_its_sides_and_has_no_caps() -> None:
    result = rebuild_part(part(
        sketch("ring_sketch", rect("e", 10, 0, 20, 5), plane="XZ"),
        revolve("ring", "ring_sketch", Z_AXIS),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(math.pi * (20**2 - 10**2) * 5)
    assert body["faces"] == 4
    assert sorted(body["names"]) == [
        "ring.side[e_back]", "ring.side[e_front]", "ring.side[e_left]", "ring.side[e_right]",
    ]


@pytest.mark.parametrize(("reverse", "y_min", "y_max"), [(False, 0.0, 20.0), (True, -20.0, 0.0)])
def test_a_part_revolve_has_caps_and_turns_with_the_axis(
        reverse: bool, y_min: float, y_max: float) -> None:
    result = rebuild_part(part(
        sketch("s", rect("e", 10, 0, 20, 5), plane="XZ"),
        revolve("quarter", "s", {"axis": "Z", "reverse": reverse}, 90.0),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(math.pi * (20**2 - 10**2) * 5 / 4)
    assert body["bbox_mm"]["min"][1] == pytest.approx(y_min, abs=1e-6)
    assert body["bbox_mm"]["max"][1] == pytest.approx(y_max, abs=1e-6)
    assert {"quarter.start", "quarter.end"} <= set(body["names"])


def test_a_sketch_line_gives_the_axis_and_a_curve_on_it_makes_no_face() -> None:
    result = rebuild_part(part(
        sketch("axis_sketch", [line("up", [0, 0], [0, 1])], plane="XZ"),
        sketch("s", rect("e", 0, 0, 10, 5), plane="XZ"),
        revolve("disc", "s", {"sketch_line": "axis_sketch.up", "reverse": False}),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(math.pi * 10**2 * 5)
    assert body["faces"] == 3
    # e_left lies on the axis and sweeps no face, so it has no name.
    assert "disc.side[e_left]" not in body["names"]
    assert body["names"]["disc.side[e_right]"] == 1


@pytest.mark.parametrize(("reverse", "y_min", "y_max"), [(False, -12.0, -10.0),
                                                         (True, -10.0, -8.0)])
def test_an_edge_axis_points_along_the_first_normal_crossed_with_the_second(
        reverse: bool, y_min: float, y_max: float) -> None:
    # The edge between the plate's top (+Z) and its front (-Y) runs along
    # Z x -Y = +X, at y = -10, z = 6. The profile stands on it, above.
    result = rebuild_part(part(
        *plate(),
        sketch("s", rect("r", 0, 6, 4, 8), plane="XZ", offset_mm=10.0),
        revolve("lip", "s", {"edge": ["plate.end", "plate.side[e_front]"], "reverse": reverse},
                90.0, body="cutter"),
    ))
    cutter = result["bodies"]["cutter"]
    assert cutter["volume_mm3"] == pytest.approx(math.pi * 4 * 4 / 4)
    assert cutter["bbox_mm"]["min"][1] == pytest.approx(y_min, abs=1e-6)
    assert cutter["bbox_mm"]["max"][1] == pytest.approx(y_max, abs=1e-6)


def test_a_revolve_cuts_around_an_edge() -> None:
    result = rebuild_part(part(
        *plate(),
        sketch("s", rect("r", 0, 6, 4, 8), plane="XZ", offset_mm=10.0),
        revolve("groove", "s", {"edge": ["plate.end", "plate.side[e_front]"]},
                operation="cut"),
    ))
    body = main(result)
    # A quarter of the cylinder lies inside the plate.
    assert body["volume_mm3"] == pytest.approx(40 * 20 * 6 - math.pi * 2**2 * 4 / 4)
    # r_front lies on the axis and sweeps no face; the others bound the groove.
    assert "groove.side[r_front]" not in body["names"]
    assert {"groove.side[r_back]", "groove.side[r_left]", "groove.side[r_right]"} \
        <= set(body["names"])


@pytest.mark.parametrize(("edge", "code", "says"), [
    (["plate.end", "plate.start"], "REF_NOT_FOUND", "share no edge"),
    (["plate.end", "pocket.side[c]"], "INVALID_INPUT", "straight edge"),
    (["plate.end", "ghost.end"], "REF_NOT_FOUND", "no feature made"),
])
def test_an_edge_axis_that_does_not_resolve_stops(edge: list[str], code: str, says: str) -> None:
    err = stops(part(
        *plate(),
        sketch("ps", [circle("c", [0, 0], 4)], face="plate.end"),
        extrude("pocket", "ps", 2.0, "cut", "reverse"),
        sketch("s", rect("r", 30, 0, 34, 2), plane="XZ"),
        revolve("r", "s", {"edge": edge}, 90.0, body="cutter"),
    ))
    assert (err.code, err.feature) == (code, "r")
    assert says in err.detail


@pytest.mark.parametrize(("spec", "says"), [
    ({"sketch_line": "s.e_left"}, None),
    ({"sketch_line": "s.nope"}, "no line 'nope'"),
    ({"sketch_line": "ghost.e"}, "no earlier sketch 'ghost'"),
    ({"axis": "W"}, "unknown axis"),
    ({}, "base axis, a sketch line or an edge"),
])
def test_axes_from_sketches_and_names(spec: dict[str, Any], says: str | None) -> None:
    features = part(sketch("s", rect("e", 0, 0, 10, 5), plane="XZ"), revolve("r", "s", spec))
    if says is None:
        assert main(rebuild_part(features))["volume_mm3"] == pytest.approx(math.pi * 100 * 5)
        return
    err = stops(features)
    assert (err.code, err.feature) == ("INVALID_INPUT", "r")
    assert says in err.detail


@pytest.mark.parametrize("angle", [0.0, -10.0, 361.0])
def test_a_revolve_angle_lies_in_its_range(angle: float) -> None:
    err = stops(part(sketch("s", rect("e", 10, 0, 20, 5), plane="XZ"),
                     revolve("r", "s", Z_AXIS, angle)))
    assert (err.code, err.feature) == ("INVALID_INPUT", "r")


def test_a_profile_across_the_axis_is_refused_by_name() -> None:
    err = stops(part(sketch("s", rect("e", -5, 0, 10, 5), plane="XZ"),
                     revolve("r", "s", Z_AXIS)))
    assert (err.code, err.feature) == ("INVALID_INPUT", "r")
    assert "profile 's' lies on both sides of the axis" in err.detail
    # An arc bulging across the axis counts, though its ends do not cross.
    err = stops(part(sketch("s", [line("a", [1, 0], [1, 10]), arc("b", [1, 10], [-2, 5], [1, 0])],
                            plane="XZ"),
                     revolve("r", "s", Z_AXIS)))
    assert "both sides of the axis" in err.detail


# ---- Loft ----------------------------------------------------------------


def test_a_ruled_loft_between_two_squares_is_a_frustum() -> None:
    result = rebuild_part(part(
        sketch("low", rect("e", -10, -10, 10, 10)),
        sketch("high", rect("h", -5, -5, 5, 5), offset_mm=20.0),
        loft("nose", ["low", "high"], ruled=True),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(20 / 3 * (400 + 100 + math.sqrt(400 * 100)))
    assert body["faces"] == 6
    assert sorted(body["names"]) == [
        "nose.end", "nose.side[e_back]", "nose.side[e_front]", "nose.side[e_left]",
        "nose.side[e_right]", "nose.start",
    ]
    assert body["bbox_mm"]["size"] == pytest.approx([20, 20, 20])


def test_a_smooth_loft_through_three_profiles_names_its_sides_after_the_first() -> None:
    result = rebuild_part(part(
        sketch("a", [circle("c", [0, 0], 20)]),
        sketch("b", rect("m", -6, -6, 6, 6), offset_mm=15.0),
        sketch("c", [circle("t", [0, 0], 8)], offset_mm=30.0),
        loft("blend", ["a", "b", "c"]),
    ))
    body = main(result)
    assert body["solids"] == 1
    assert body["bbox_mm"]["size"][2] == pytest.approx(30)
    assert {"blend.start", "blend.end", "blend.side[c]"} <= set(body["names"])
    assert not any("[m_" in n or "[t]" in n for n in body["names"])


@pytest.mark.parametrize(("profiles", "says"), [
    (["low"], "at least two profiles"),
    (["low", "holed"], "one loop without holes"),
    (["low", "ghost"], "no earlier sketch 'ghost'"),
])
def test_loft_profiles_are_checked(profiles: list[str], says: str) -> None:
    err = stops(part(
        sketch("low", rect("e", -10, -10, 10, 10)),
        sketch("holed", [*rect("o", -5, -5, 5, 5), circle("i", [0, 0], 2)], offset_mm=10.0),
        loft("x", profiles),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "x")
    assert says in err.detail


def test_profiles_on_one_plane_span_no_volume() -> None:
    err = stops(part(
        sketch("l1", [circle("c1", [0, 0], 8)]),
        sketch("l2", [circle("c2", [0, 0], 4)]),
        loft("n", ["l1", "l2"]),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "n")
    assert "span no volume" in err.detail


# ---- Sweep ---------------------------------------------------------------


def test_a_sweep_along_a_line_and_an_arc_is_a_bent_rod() -> None:
    result = rebuild_part(part(
        sketch("section", [circle("c", [0, 0], 4)]),
        sketch("route", [
            line("rise", [0, 0], [0, 20]),
            arc("bend", [0, 20], [10 - 10 * math.cos(math.pi / 4), 20 + 10 * math.sin(math.pi / 4)],
                [10, 30]),
        ], plane="XZ"),
        sweep("rod", "section", "route"),
    ))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(math.pi * 2**2 * (20 + math.pi * 10 / 2), rel=1e-6)
    assert sorted(body["names"]) == ["rod.end", "rod.side[c]", "rod.start"]
    assert body["bbox_mm"]["max"][0] == pytest.approx(10, abs=1e-6)
    assert body["bbox_mm"]["max"][2] == pytest.approx(32, abs=1e-6)


def test_a_path_runs_from_the_free_end_of_its_first_curve() -> None:
    # The first curve is listed tip first: the chain starts at its free end,
    # which is the end at the profile, so the result is the same rod.
    result = rebuild_part(part(
        sketch("section", [circle("c", [0, 0], 4)]),
        sketch("route", [line("rise", [0, 20], [0, 0]), line("on", [0, 20], [0, 30])],
               plane="XZ"),
        sweep("rod", "section", "route"),
    ))
    assert main(result)["volume_mm3"] == pytest.approx(math.pi * 4 * 30)


@pytest.mark.parametrize(("path", "says"), [
    ([line("a", [0, 0], [0, 10]), line("b", [0, 10], [5, 10]), line("c", [0, 10], [-5, 10])],
     "branches"),
    (rect("r", 0, 0, 5, 5), "is closed"),
    ([line("mid", [0, 10], [0, 20]), line("a", [0, 0], [0, 10]), line("b", [0, 20], [0, 30])],
     "not at one end"),
    ([line("a", [0, 0], [0, 10]), line("b", [5, 0], [5, 10])], "do not all join"),
    ([circle("c", [0, 0], 4)], "a path is open"),
])
def test_a_path_is_one_open_chain(path: list[dict[str, Any]], says: str) -> None:
    err = stops(part(
        sketch("section", [circle("c", [0, 0], 2)]),
        sketch("route", path, plane="XZ"),
        sweep("rod", "section", "route"),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "rod")
    assert says in err.detail


def test_a_sweep_needs_a_path_other_than_its_profile() -> None:
    err = stops(part(sketch("s", [circle("c", [0, 0], 4)]), sweep("rod", "s", "s")))
    assert (err.code, err.feature) == ("INVALID_INPUT", "rod")


def test_a_swept_side_carries_its_name_into_a_later_sketch() -> None:
    result = rebuild_part(part(
        sketch("section", rect("e", -2, -2, 2, 2)),
        sketch("route", [line("rise", [0, 0], [0, 20])], plane="XZ"),
        sweep("bar", "section", "route"),
        sketch("hole_sketch", [circle("h", [0, 10], 1.5)], face="bar.side[e_front]"),
        extrude("hole", "hole_sketch", 4.0, "cut", "reverse"),
    ))
    body = main(result)
    # A 1.5 mm hole, 4 mm through the bar.
    assert body["volume_mm3"] == pytest.approx(4 * 4 * 20 - math.pi * 0.75**2 * 4)
    assert body["names"]["hole.side[h]"] == 1


def test_a_profile_along_its_path_sweeps_no_volume() -> None:
    err = stops(part(
        sketch("p", [circle("a", [0, 5], 2)]),
        sketch("route", [line("run", [0, 0], [30, 0])]),
        sweep("pipe", "p", "route"),
    ))
    assert (err.code, err.feature) == ("INVALID_INPUT", "pipe")
    assert "lies along the path" in err.detail


def test_a_profile_is_swept_from_where_it_lies() -> None:
    # The circle lies 50 mm off the path's start; it keeps that distance.
    body = main(rebuild_part(part(
        sketch("p", [circle("a", [50, 0], 2)], plane="YZ"),
        sketch("route", [line("run", [0, 0], [30, 0])]),
        sweep("pipe", "p", "route"),
    )))
    assert body["volume_mm3"] == pytest.approx(math.pi * 1**2 * 30)
    assert body["bbox_mm"]["min"] == pytest.approx([0.0, 49.0, -1.0])
    assert body["bbox_mm"]["max"] == pytest.approx([30.0, 51.0, 1.0])
