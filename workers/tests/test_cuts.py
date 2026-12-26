"""Measurements on a cut through the model (F-109): the line a plane leaves on
a face, and what lies between two of them."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_query import measured, refused
from test_rebuild import extrude, part, plate, rect, sketch
from test_holes_patterns import circle, hole

from acw_geometry.query import check, query

Vec = tuple[float, float, float]


def line(name: str, at: Vec, normal: Vec, **more: Any) -> dict[str, Any]:
    """The line the plane through `at`, square to `normal`, leaves on a face."""
    return {"face": name, **more, "cut": {"at_mm": list(at), "normal_unit": list(normal)}}


X, Y, Z = (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)


def drilled() -> list[dict[str, Any]]:
    """The 40 × 20 × 6 mm plate with a hole 4 mm wide and 5 mm deep at (-10, 0)."""
    return [*plate(), hole("h", [("a", -10.0, 0.0)], 4.0, 5.0)]


def test_a_wall_between_a_hole_and_the_side_is_measured_on_the_cut() -> None:
    # Cut along the plate through the hole: its wall leaves two lines, at
    # x = -12 and x = -8, and each click means the one next to it.
    side = line("plate.side[e_left]", (-20, 0, 3), Y)
    for x, wall in ((-12.01, 8.0), (-8.02, 12.0)):
        answer = measured("distance", side, line("h[a].wall", (x, 0, 3), Y), features=drilled())
        assert answer["distance_mm"] == pytest.approx(wall)
    # The floor under the hole is 1 mm thick, and the hole 5 mm deep.
    floor = line("h[a].floor", (-10, 0, 1), Y)
    assert measured("distance", floor, line("plate.start", (-10, 0, 0), Y), features=drilled()
                    )["distance_mm"] == pytest.approx(1)
    assert measured("length", line("h[a].wall", (-12, 0, 2), Y), features=drilled()
                    )["length_mm"] == pytest.approx(5)


def test_a_cut_beside_the_middle_of_a_hole_gives_the_width_there() -> None:
    # 1 mm off the axis of a hole 2 mm in radius: a chord of 2 √3 mm.
    ends = [line("h[a].wall", (x, 1, 3), Y) for x in (-12, -8)]
    assert measured("distance", *ends, features=drilled())["distance_mm"] \
        == pytest.approx(2 * math.sqrt(3))


def test_a_cut_across_a_hole_is_a_circle_with_its_depth() -> None:
    across = line("h[a].wall", (-8, 0, 3), Z)
    assert measured("radius", across, features=drilled())["radius_mm"] == pytest.approx(2)
    answer = measured("diameter", across, features=drilled())
    assert answer == {"diameter_mm": pytest.approx(4), "depth_mm": pytest.approx(5)}
    # From the middle of the hole to the side of the plate.
    side = line("plate.side[e_left]", (-20, 0, 3), Z)
    assert measured("axis_distance", across, side, features=drilled())["distance_mm"] \
        == pytest.approx(10)
    # Slanted, the cut is an ellipse: as wide as the hole, and no circle.
    slanted = line("h[a].wall", (-10, 0, 3), (0.6, 0.0, 0.8))
    assert refused("radius", slanted, features=drilled()).code == "INVALID_INPUT"
    assert measured("bbox", slanted, features=drilled())["bbox_mm"]["size"] \
        == pytest.approx([4, 4, 3])


def test_the_angle_between_two_lines_of_a_slanted_cut() -> None:
    top, side = line("plate.end", (0, 0, 6), Y), line("plate.side[e_left]", (-20, 0, 3), Y)
    assert measured("angle", top, side)["angle_deg"] == pytest.approx(90)


def test_a_line_and_a_face_that_is_not_cut_can_be_measured_together() -> None:
    wall = line("h[a].wall", (-12, 0, 3), Y)
    assert measured("distance", wall, {"face": "plate.side[e_left]"}, features=drilled()
                    )["distance_mm"] == pytest.approx(8)


def test_a_plane_on_a_face_cuts_the_faces_beside_it() -> None:
    # The view was cut at the plate's own top: its sides end there.
    front = line("plate.side[e_front]", (0, -10, 6), Z)
    assert measured("length", front)["length_mm"] == pytest.approx(40)


def test_a_free_surface_is_cut_in_one_line() -> None:
    # A loft of circles of 20, 30 and 20 mm: its widest cut is round and 30 mm wide.
    belly = [*(sketch(f"s{i}", [circle("c", 0, 0, d)], offset_mm=20.0 * i)
               for i, d in enumerate((20.0, 30.0, 20.0))),
             {"id": "belly", "type": "loft", "profiles": ["s0", "s1", "s2"], "ruled": False,
              "operation": "new", "body": "main"}]
    names = query({**part(*belly), "measure": {"what": "faces"}})["faces"]
    [wall] = [entry["name"] for entry in names if ".side" in entry["name"]]
    middle = line(wall, (15, 0, 20), Z)
    assert measured("length", middle, features=belly)["length_mm"] == pytest.approx(30 * math.pi, 1e-4)
    left, right = (line(wall, (x, 0, 20), Y) for x in (-15, 15))
    assert measured("distance", left, right, features=belly)["distance_mm"] == pytest.approx(20)


def post(*more: dict[str, Any]) -> list[dict[str, Any]]:
    """A round post, 10 mm wide and 8 mm high, on the origin."""
    return [sketch("s", [circle("c", 0, 0, 10.0)]),
            {"id": "post", "type": "extrude", "profile": "s", "distance_mm": 8.0,
             "direction": "normal", "operation": "new", "body": "main"}, *more]


def test_a_line_across_the_seam_of_a_round_face_is_measured_whole() -> None:
    # The kernel gives it in two pieces: the cut leaves the post by its top,
    # and the seam of the wall, at x = 5, lies in the middle of the line.
    slope = 0.3 / 0.954
    way = (0.3, 0.0, 0.954)
    # On the wall at the angle a it is 7.5 - slope * 5 cos a high: below the top, 8 mm.
    ends = math.acos(max(-1.0, -0.5 / (5 * slope)))
    steps = 20_000
    points = [(5 * math.cos(a), 5 * math.sin(a), 7.5 - slope * 5 * math.cos(a))
              for a in (ends * (2 * i / steps - 1) for i in range(steps + 1))]
    whole = sum(math.dist(p, q) for p, q in zip(points, points[1:], strict=False))
    for angle in (-1.0, 0.1, 1.0):
        at = (5 * math.cos(angle), 5 * math.sin(angle), 7.5 - slope * 5 * math.cos(angle))
        length = measured("length", line("post.side[c]", at, way), features=post())["length_mm"]
        assert length == pytest.approx(whole, abs=1e-4)


def test_a_round_line_in_pieces_has_one_radius_and_one_diameter() -> None:
    # A notch takes the side of the post away from the seam, so the level cut
    # is an arc across it, more than half round.
    notched = post(sketch("n", rect("g", -6, -2, -4, 2), face="post.end"),
                   extrude("notch", "n", 8.0, "cut", "reverse"))
    arc = line("post.side[c]", (5, 0.1, 4), Z)
    assert measured("radius", arc, features=notched)["radius_mm"] == pytest.approx(5)
    assert measured("diameter", arc, features=notched) == {
        "diameter_mm": pytest.approx(10), "length_mm": pytest.approx(8)}
    around = 2 * math.pi - 2 * math.asin(2 / 5)
    assert measured("length", arc, features=notched)["length_mm"] == pytest.approx(5 * around)


def test_a_plane_that_lies_on_the_face_does_not_cut_it() -> None:
    on = refused("length", line("plate.end", (0, 0, 6), Z), features=drilled())
    assert (on.code, on.reference) == ("INVALID_INPUT", "plate.end")
    assert "does not cut plate.end" in str(on)


def test_a_plane_that_goes_past_the_face_says_so() -> None:
    past = refused("length", line("h[a].wall", (-10, 5, 3), Y), features=drilled())
    assert (past.code, past.reference) == ("INVALID_INPUT", "h[a].wall")
    assert "does not cut h[a].wall" in str(past)


def test_a_face_in_pieces_is_cut_where_the_click_was() -> None:
    split = [
        *plate(),
        sketch("slot_sketch", rect("g", -2, -10, 2, 10), face="plate.end"),
        extrude("slot", "slot_sketch", 2.0, "cut", "reverse"),
    ]
    one = line("plate.end", (-10, 0, 6), Y, expect="all")
    assert measured("length", one, features=split)["length_mm"] == pytest.approx(18)
    # Both pieces together would have two lines; the slot between them is 4 mm wide.
    other = line("plate.end", (10, 0, 6), Y, expect="all")
    assert measured("distance", one, other, features=split)["distance_mm"] == pytest.approx(4)


def test_a_cut_through_two_placed_parts_is_measured_where_they_stand() -> None:
    # The second plate is turned a quarter round Z and stands 50 mm to the right.
    quarter = {"rotation": [[0, -1, 0], [1, 0, 0], [0, 0, 1]], "move_mm": [50, 0, 0]}
    params = {**part(*plate()), "measure": {
        "what": "distance",
        "refs": [line("plate.side[e_right]", (20, 0, 3), Y),
                 line("plate.side[e_back]", (40, 0, 3), Y)],
        "to": {"at": quarter},
    }}
    assert check(params["measure"]) is None
    # Its back side, y = 10, stands at x = 40.
    assert query(params)["distance_mm"] == pytest.approx(20)


@pytest.mark.parametrize(("cut", "why"), [
    (None, "a cut is a point"),
    ({"at_mm": [0, 0, 0]}, "a cut is a point"),
    ({"at_mm": [0, 0], "normal_unit": [0, 0, 1]}, "a cut is a point"),
    ({"at_mm": [0, 0, math.inf], "normal_unit": [0, 0, 1]}, "a cut is a point"),
    ({"at_mm": [0, 0, True], "normal_unit": [0, 0, 1]}, "a cut is a point"),
    ({"at_mm": [0, 0, 0], "normal_unit": [0, 0, 0]}, "has no direction"),
])
def test_a_cut_that_is_no_plane_is_refused(cut: Any, why: str) -> None:
    said = check({"what": "length", "refs": [{"face": "a", "cut": cut}]})
    assert said is not None and why in said


def test_an_edge_is_not_cut() -> None:
    spec = {"what": "length", "refs": [{"edge": ["a", "b"],
                                        "cut": {"at_mm": [0, 0, 0], "normal_unit": [0, 0, 1]}}]}
    assert check(spec) == "a cut leaves a line on a face, not on an edge"
