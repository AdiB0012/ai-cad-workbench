"""`rebuild_part` with holes, booleans, patterns and mirrors: shapes, names, errors."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_rebuild import centre, extrude, main, part, plate, rect, sketch, stops

from acw_geometry.rebuild import rebuild_part, replay

PLATE_MM3 = 40 * 20 * 6


def hole(fid: str, at: list[tuple[str, float, float]] | str, d_mm: float,
         depth_mm: float | None = None, on: str = "plate.end",
         expect: str = "one") -> dict[str, Any]:
    """A plain hole at listed points (id, u, v), or at a sketch's points."""
    out: dict[str, Any] = {"id": fid, "type": "hole", "body": "main",
                           "on": {"face": on, "expect": expect}, "kind": "plain",
                           "diameter_mm": d_mm, "through": depth_mm is None}
    if isinstance(at, str):
        out["sketch"] = at
    else:
        out["points"] = [{"id": pid, "at_mm": [u, v]} for pid, u, v in at]
    if depth_mm is not None:
        out["depth_mm"] = depth_mm
    return out


def linear(fid: str, features: list[str], count: int, spacing_mm: float,
           direction: dict[str, Any] | None = None) -> dict[str, Any]:
    return {"id": fid, "type": "pattern", "body": "main", "features": features,
            "linear": {"direction": direction or {"axis": "X", "reverse": False},
                       "count": count, "spacing_mm": spacing_mm}}


def polar(fid: str, features: list[str], count: int, step_deg: float,
          around: dict[str, Any] | None = None) -> dict[str, Any]:
    return {"id": fid, "type": "pattern", "body": "main", "features": features,
            "polar": {"axis": around or {"axis": "Z", "reverse": False}, "count": count,
                      "angle_deg": 360.0, "step_deg": step_deg}}


def mirror(fid: str, features: list[str], plane: dict[str, Any]) -> dict[str, Any]:
    return {"id": fid, "type": "mirror", "body": "main", "features": features, "plane": plane}


def point(pid: str, u: float, v: float) -> dict[str, Any]:
    return {"id": pid, "point": {"at_mm": [u, v]}}


def circle(cid: str, u: float, v: float, d_mm: float) -> dict[str, Any]:
    return {"id": cid, "circle": {"centre_mm": [u, v], "d_mm": d_mm}}


def where(params: dict[str, Any], name: str) -> tuple[float, float, float]:
    """The centre of the one face named `name` in the main body."""
    state, _ = replay(params)
    faces = state.bodies["main"].names.faces[name]
    assert len(faces) == 1, name
    return centre(faces[0])


def drilled(r_mm: float, depth_mm: float) -> float:
    return math.pi * r_mm * r_mm * depth_mm


# ---- Holes ---------------------------------------------------------------


def test_a_through_hole_names_its_wall_after_its_point() -> None:
    result = rebuild_part(part(*plate(), hole("h", [("a", -10.0, 0.0)], 4.0)))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - drilled(2, 6))
    assert body["faces"] == 7
    assert body["names"]["h[a].wall"] == 1
    assert "h[a].floor" not in body["names"]
    assert result["features"][-1] == {"id": "h", "faces_made": ["h[a].wall"]}


def test_a_blind_hole_has_a_floor_at_its_depth() -> None:
    params = part(*plate(), hole("h", [("a", -10.0, 0.0), ("b", 10.0, 0.0)], 4.0, 2.0))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - 2 * drilled(2, 2))
    assert body["faces"] == 10
    for pid in ("a", "b"):
        assert body["names"][f"h[{pid}].wall"] == 1
        assert body["names"][f"h[{pid}].floor"] == 1
    # The face frame on the top puts u along X and v along Y.
    assert where(params, "h[b].floor") == pytest.approx((10.0, 0.0, 4.0))


@pytest.mark.parametrize("depth_mm", [6.0, 10.0])
def test_a_blind_hole_that_runs_out_of_the_part_is_refused(depth_mm: float) -> None:
    stopped = stops(part(*plate(), hole("h", [("a", -10.0, 0.0)], 4.0, depth_mm)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "h"
    assert "hole h[a] runs out of the part, so it has no floor" in stopped.detail


def test_a_sketch_on_the_face_plane_places_holes_at_its_points() -> None:
    params = part(*plate(),
                  sketch("pts", [point("p", 5.0, 2.0), point("q", -5.0, -2.0),
                                 circle("c", 0.0, 0.0, 1.0)], face="plate.end"),
                  hole("h", "pts", 2.0, 1.0))
    body = main(rebuild_part(params))
    assert {n for n in body["names"] if n.startswith("h[")} == {
        "h[p].wall", "h[p].floor", "h[q].wall", "h[q].floor"}
    assert where(params, "h[q].floor") == pytest.approx((-5.0, -2.0, 5.0))
    # A base-plane sketch at the face's height gives the same points.
    on_xy = part(*plate(), sketch("pts", [point("p", 5.0, 2.0)], offset_mm=6.0),
                 hole("h", "pts", 2.0, 1.0))
    assert where(on_xy, "h[p].floor") == pytest.approx((5.0, 2.0, 5.0))


def test_a_sketch_off_the_face_plane_places_no_holes() -> None:
    stopped = stops(part(*plate(), sketch("pts", [point("p", 5.0, 2.0)], offset_mm=3.0),
                         hole("h", "pts", 2.0)))
    assert stopped.code == "INVALID_INPUT"
    assert "point 'p' of sketch 'pts' lies 3 mm off the face's plane" in stopped.detail


@pytest.mark.parametrize(("u", "v"), [(25.0, 0.0), (20.0, 0.0), (0.0, 10.0)])
def test_a_hole_centre_off_its_face_stops_the_rebuild(u: float, v: float) -> None:
    stopped = stops(part(*plate(), hole("h", [("a", u, v)], 2.0)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "h"
    assert "point 'a'" in stopped.detail
    assert "lies off the face it is drilled into" in stopped.detail


def test_a_hole_in_an_earlier_hole_is_off_the_face() -> None:
    stopped = stops(part(*plate(), hole("h", [("a", 0.0, 0.0)], 6.0),
                         hole("h2", [("a", 1.0, 0.0)], 2.0)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "h2"


# ---- Holes by kind (F-503) ----------------------------------------------
# The core sends each kind's finished numbers (AD-04). Those below are the
# ones it sends for a P1S's default PLA table: hole shrink 0.186 mm, loose
# 0.40 mm and press 0.10 mm per side.


def sized(kind: str, fid: str, at: list[tuple[str, float, float]], d_mm: float,
          depth_mm: float | None = None, on: str = "plate.end",
          **more: float) -> dict[str, Any]:
    """A hole of `kind` with the numbers the core resolved."""
    out = hole(fid, at, d_mm, depth_mm, on)
    out["kind"] = kind
    out.update(more)
    return out


def hexagon_mm2(flats_mm: float) -> float:
    return math.sqrt(3) / 2 * flats_mm * flats_mm


def faces_named(params: dict[str, Any], name: str) -> list[Any]:
    state, _ = replay(params)
    return list(state.bodies["main"].names.faces[name])


def box_of(faces: list[Any]) -> tuple[float, float, float, float, float, float]:
    from OCP.Bnd import Bnd_Box
    from OCP.BRepBndLib import BRepBndLib

    box = Bnd_Box()
    for face in faces:
        BRepBndLib.Add_s(face, box, False)
    lo, hi = box.CornerMin(), box.CornerMax()
    return (lo.X(), lo.Y(), lo.Z(), hi.X(), hi.Y(), hi.Z())


def test_a_heat_insert_hole_is_blind_at_the_depth_sent() -> None:
    # An M3x3 insert: a 4.0 mm hole 4.0 mm deep, plus the hole shrink.
    params = part(*plate(), sized("heat_insert", "h", [("a", -10.0, 0.0)], 4.372, 4.0))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - drilled(4.372 / 2, 4.0))
    assert body["names"]["h[a].wall"] == 1
    assert body["names"]["h[a].floor"] == 1
    assert where(params, "h[a].floor") == pytest.approx((-10.0, 0.0, 2.0))


@pytest.mark.parametrize(("kind", "what"), [
    ("heat_insert", "the insert's hole"),
    ("tapped", "the screw's thread"),
])
def test_a_hole_whose_depth_the_rules_decide_says_the_part_is_too_thin(kind: str,
                                                                       what: str) -> None:
    # An M3x5.7 insert needs 6.7 mm, and an M3 thread 6 mm and more; the
    # plate is 6 mm thick.
    stopped = stops(part(*plate(), sized(kind, "h", [("a", -10.0, 0.0)], 4.0, 6.7)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "h"
    assert "hole h[a] runs out of the part: the part is thinner there than" in stopped.detail
    assert what in stopped.detail
    assert "make the part thicker there, or choose another kind or size" in stopped.detail


def test_a_clearance_hole_runs_through_like_a_plain_one() -> None:
    result = rebuild_part(part(*plate(), sized("clearance", "h", [("a", -10.0, 0.0)], 3.8)))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - drilled(1.9, 6))
    assert result["features"][-1] == {"id": "h", "faces_made": ["h[a].wall"]}


def captive(depth_mm: float = 2.4, at: tuple[float, float] = (-10.0, 0.0)) -> dict[str, Any]:
    """An M3 captive nut: a 3.8 mm screw hole through, and a pocket 5.872 mm
    across flats."""
    return sized("captive_nut", "h", [("a", *at)], 3.8, None, nut_flats_mm=5.872,
                 nut_depth_mm=depth_mm)


def test_a_captive_nut_has_a_hexagon_pocket_around_its_screw_hole() -> None:
    params = part(*plate(), captive())
    result = rebuild_part(params)
    body = main(result)
    pocket = hexagon_mm2(5.872) * 2.4
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - pocket - drilled(1.9, 6 - 2.4))
    # Six sides and the floor the nut sits on.
    assert body["names"]["h[a].nut"] == 7
    assert body["names"]["h[a].wall"] == 1
    assert "h[a].floor" not in body["names"]
    assert result["features"][-1] == {"id": "h", "faces_made": ["h[a].nut", "h[a].wall"]}
    # Two corners lie on the face frame's first axis, X on the top, as a
    # standard nut's do: the pocket is wider along X than across its flats.
    corner = 5.872 / math.sqrt(3)
    assert box_of(faces_named(params, "h[a].nut")) == pytest.approx(
        (-10.0 - corner, -2.936, 3.6, -10.0 + corner, 2.936, 6.0), abs=1e-3)


def test_a_nut_pocket_deeper_than_the_part_is_refused() -> None:
    stopped = stops(part(*plate(), captive(depth_mm=7.0)))
    assert stopped.code == "INVALID_INPUT"
    assert "hole h[a] runs out of the part: the part is thinner there than the nut's pocket" \
        in stopped.detail


def test_a_nut_pocket_must_be_wider_than_its_screw_hole() -> None:
    bad = captive()
    bad["nut_flats_mm"] = 3.0
    stopped = stops(part(*plate(), bad))
    assert "the nut pocket must be wider than the screw hole" in stopped.detail


def block() -> list[dict[str, Any]]:
    """A 40 x 40 x 10 mm block on XY."""
    return [sketch("outline", rect("e", -20, -20, 20, 20)), extrude("plate", "outline", 10.0)]


def seat(depth_mm: float = 7.0) -> dict[str, Any]:
    """A 608 bearing seat: 22.076 mm wide and 7 mm deep, with a 19.776 mm
    opening through its shoulder."""
    return sized("bearing_seat", "b", [("a", 0.0, 0.0)], 22.076, depth_mm, opening_d_mm=19.776)


def test_a_bearing_seat_has_a_shoulder_and_an_opening_through_it() -> None:
    params = part(*block(), seat())
    result = rebuild_part(params)
    body = main(result)
    expected = 40 * 40 * 10 - drilled(11.038, 7) - drilled(19.776 / 2, 3)
    assert body["volume_mm3"] == pytest.approx(expected)
    assert body["names"]["b[a].wall"] == 1
    assert body["names"]["b[a].seat"] == 1
    assert body["names"]["b[a].opening"] == 1
    assert "b[a].floor" not in body["names"]
    assert result["features"][-1] == {
        "id": "b", "faces_made": ["b[a].opening", "b[a].seat", "b[a].wall"]}
    # The bearing sits 7 mm down, on a ring between the opening and the seat.
    assert box_of(faces_named(params, "b[a].seat")) == pytest.approx(
        (-11.038, -11.038, 3.0, 11.038, 11.038, 3.0), abs=1e-3)


def test_a_bearing_seat_deeper_than_the_part_is_refused() -> None:
    stopped = stops(part(*plate(), seat()))
    assert stopped.code == "INVALID_INPUT"
    assert "the part is thinner there than the bearing's seat" in stopped.detail


def hub() -> list[dict[str, Any]]:
    """A 40 x 40 x 20 mm block on XY, thick enough for a 608 seat on each
    side."""
    return [sketch("outline", rect("e", -20, -20, 20, 20)), extrude("plate", "outline", 20.0)]


def two_seats_mm3() -> float:
    """The hub less a 608 seat on each side and the opening between them."""
    return 40 * 40 * 20 - 2 * drilled(11.038, 7) - drilled(19.776 / 2, 6)


def test_a_second_seat_on_the_far_side_covers_the_first_one_s_opening() -> None:
    # A hub with two bearings: the first seat's opening runs through, and
    # the second seat starts round it on the bottom, so a shoulder stays.
    second = seat()
    second["id"] = "b2"
    second["on"] = {"face": "plate.start", "expect": "one"}
    params = part(*hub(), seat(), second)
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(two_seats_mm3())
    assert body["names"]["b[a].seat"] == 1
    assert body["names"]["b2[a].seat"] == 1
    assert body["names"]["b2[a].wall"] == 1
    assert box_of(faces_named(params, "b2[a].seat")) == pytest.approx(
        (-11.038, -11.038, 7.0, 11.038, 11.038, 7.0), abs=1e-3)
    # Both openings are the one wall between the shoulders.
    state, _ = replay(params)
    named = state.bodies["main"].names.faces
    assert len(named["b[a].opening"]) == len(named["b2[a].opening"]) == 1
    assert named["b[a].opening"][0].IsSame(named["b2[a].opening"][0])


def test_a_mirrored_seat_covers_the_opening_of_the_one_it_copies() -> None:
    params = part(*hub(), seat(), mirror("flip", ["b"], {"plane": "XY", "offset_mm": 10.0}))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(two_seats_mm3())
    assert body["names"]["flip[1]/b[a].seat"] == 1
    assert box_of(faces_named(params, "flip[1]/b[a].seat")) == pytest.approx(
        (-11.038, -11.038, 7.0, 11.038, 11.038, 7.0), abs=1e-3)


def test_a_seat_may_start_round_a_narrower_screw_hole() -> None:
    params = part(*block(), hole("screw", [("a", 0.0, 0.0)], 3.8), seat())
    body = main(rebuild_part(params))
    expected = 40 * 40 * 10 - drilled(11.038, 7) - drilled(19.776 / 2, 3)
    assert body["volume_mm3"] == pytest.approx(expected)


def test_a_seat_over_a_wider_hole_is_refused() -> None:
    # A 688 seat, 16.112 mm wide, cannot start over a 608's 19.776 mm opening:
    # nothing would be left for its bearing to sit on.
    small = sized("bearing_seat", "small", [("a", 0.0, 0.0)], 16.112, 5.0,
                  on="plate.start", opening_d_mm=14.638)
    stopped = stops(part(*hub(), seat(), small))
    assert stopped.code == "INVALID_INPUT"
    assert "lies off the face it is drilled into" in stopped.detail


def test_a_seat_opening_must_leave_a_shoulder() -> None:
    bad = seat()
    bad["opening_d_mm"] = 22.076
    stopped = stops(part(*block(), bad))
    assert "the opening must be narrower than the seat" in stopped.detail


def test_a_pattern_copies_both_cuts_of_a_captive_nut() -> None:
    params = part(*plate(), captive(at=(-12.0, 0.0)), linear("row", ["h"], 2, 24.0))
    body = main(rebuild_part(params))
    pocket = hexagon_mm2(5.872) * 2.4
    assert body["volume_mm3"] == pytest.approx(
        PLATE_MM3 - 2 * (pocket + drilled(1.9, 6 - 2.4)))
    assert body["names"]["row[1]/h[a].nut"] == 7
    assert body["names"]["row[1]/h[a].wall"] == 1


def test_a_hole_of_an_unknown_kind_is_refused() -> None:
    bad = hole("h", [("a", 0.0, 0.0)], 2.0)
    bad["kind"] = "rivet"
    stopped = stops(part(*plate(), bad))
    assert stopped.code == "INVALID_INPUT"
    assert "a hole is one of plain, clearance" in stopped.detail


def test_a_hole_records_where_it_drilled() -> None:
    state, _ = replay(part(*plate(), captive()))
    points, normal = state.holes["h"]
    assert [pid for pid, _ in points] == ["a"]
    assert (points[0][1].X(), points[0][1].Y(), points[0][1].Z()) == pytest.approx(
        (-10.0, 0.0, 6.0))
    assert (normal.X(), normal.Y(), normal.Z()) == pytest.approx((0.0, 0.0, 1.0))


# ---- Booleans ------------------------------------------------------------


def cutter(operation: str) -> list[dict[str, Any]]:
    """A 10 x 10 x 10 mm block as body `tool`, then a boolean of it into main."""
    return [sketch("c", rect("c", -5, -5, 5, 5), offset_mm=-2.0),
            extrude("cutter", "c", 10.0, body="tool"),
            {"id": "join", "type": "boolean", "body": "main", "operation": operation,
             "tool": "tool"}]


@pytest.mark.parametrize(("operation", "volume", "pieces"), [
    ("cut", PLATE_MM3 - 10 * 10 * 6, 1),
    # The plate splits the tool's side in two: below it and above it.
    ("add", PLATE_MM3 + 10 * 10 * 4, 2),
    ("intersect", 10 * 10 * 6, 1),
])
def test_a_boolean_uses_up_its_tool_body(operation: str, volume: float, pieces: int) -> None:
    result = rebuild_part(part(*plate(), *cutter(operation)))
    assert list(result["bodies"]) == ["main"]
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(volume)
    assert result["features"][-1] == {"id": "join", "faces_made": []}
    # The body answers to the names of both bodies.
    assert body["names"]["cutter.side[c_front]"] == pieces


def test_a_boolean_tool_must_exist_and_differ_from_its_body() -> None:
    join = {"id": "join", "type": "boolean", "body": "main", "operation": "cut", "tool": "tool"}
    stopped = stops(part(*plate(), join))
    assert stopped.code == "INVALID_INPUT"
    assert "body 'tool' does not exist yet" in stopped.detail
    stopped = stops(part(*plate(), {**join, "tool": "main"}))
    assert "the tool is another body" in stopped.detail


# ---- Patterns ------------------------------------------------------------


def test_a_linear_pattern_names_each_copy_by_its_step() -> None:
    params = part(*plate(), hole("h", [("a", -15.0, 0.0)], 2.0), linear("row", ["h"], 4, 10.0))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - 4 * drilled(1, 6))
    assert body["faces"] == 10
    assert result["features"][-1] == {
        "id": "row", "faces_made": ["row[1]/h[a].wall", "row[2]/h[a].wall", "row[3]/h[a].wall"]}
    # The original keeps its name.
    assert body["names"]["h[a].wall"] == 1
    assert where(params, "row[3]/h[a].wall")[:2] == pytest.approx((15.0, 0.0))


def test_a_linear_pattern_follows_an_edge_with_its_sense() -> None:
    along_front = {"edge": ["plate.end", "plate.side[e_front]"], "expect": "one",
                   "reverse": True}
    params = part(*plate(), hole("h", [("a", 15.0, 0.0)], 2.0),
                  linear("row", ["h"], 2, 10.0, along_front))
    # The front edge runs along +X (top normal x front normal); reversed, -X.
    assert where(params, "row[1]/h[a].wall")[:2] == pytest.approx((5.0, 0.0))


def test_a_copy_off_every_face_stops_the_rebuild() -> None:
    stopped = stops(part(*plate(), hole("h", [("a", -15.0, 0.0)], 2.0),
                         linear("row", ["h"], 5, 10.0)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "row"
    assert "copy row[4]/h[a] lands at (25, 0, 6) mm" in stopped.detail


def square() -> list[dict[str, Any]]:
    """A 40 x 40 x 6 mm plate on XY."""
    return [sketch("outline", rect("e", -20, -20, 20, 20)), extrude("plate", "outline", 6.0)]


def test_a_polar_pattern_turns_each_copy_by_its_step() -> None:
    params = part(*square(), hole("h", [("a", 10.0, 0.0)], 2.0), polar("ring", ["h"], 4, 90.0))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(40 * 40 * 6 - 4 * drilled(1, 6))
    for copy, (x, y) in [(1, (0.0, 10.0)), (2, (-10.0, 0.0)), (3, (0.0, -10.0))]:
        assert where(params, f"ring[{copy}]/h[a].wall")[:2] == pytest.approx((x, y), abs=1e-9)
    part_turn = part(*square(), hole("h", [("a", 10.0, 0.0)], 2.0), polar("ring", ["h"], 3, 45.0))
    s = 10 / math.sqrt(2)
    assert where(part_turn, "ring[1]/h[a].wall")[:2] == pytest.approx((s, s))


@pytest.mark.parametrize(("reverse", "x", "y"), [(False, 0.0, 10.0), (True, 0.0, -10.0)])
def test_a_polar_pattern_turns_with_the_sense_of_its_axis(reverse: bool, x: float,
                                                          y: float) -> None:
    around = {"axis": "Z", "reverse": reverse}
    params = part(*square(), hole("h", [("a", 10.0, 0.0)], 2.0),
                  polar("ring", ["h"], 4, 90.0, around))
    assert where(params, "ring[1]/h[a].wall")[:2] == pytest.approx((x, y), abs=1e-9)


@pytest.mark.parametrize(("reverse", "x", "y"), [
    # The edge runs along +Z (front normal x right normal), about the
    # corner at (20, -20). Turned +30 deg, the hole moves from 135 deg to
    # 165 deg round the corner; reversed, to 105 deg.
    (False, 20 - 200 ** 0.5 * math.cos(math.radians(15)),
     -20 + 200 ** 0.5 * math.sin(math.radians(15))),
    (True, 20 - 200 ** 0.5 * math.sin(math.radians(15)),
     -20 + 200 ** 0.5 * math.cos(math.radians(15))),
])
def test_a_polar_pattern_turns_about_an_edge(reverse: bool, x: float, y: float) -> None:
    corner = {"edge": ["plate.side[e_front]", "plate.side[e_right]"], "expect": "one",
              "reverse": reverse}
    params = part(*square(), hole("h", [("a", 10.0, -10.0)], 2.0),
                  polar("ring", ["h"], 2, 30.0, corner))
    assert where(params, "ring[1]/h[a].wall")[:2] == pytest.approx((x, y))


def test_a_pattern_copies_a_boss_with_every_name() -> None:
    params = part(*plate(),
                  sketch("b", [circle("c", -15.0, 0.0, 4.0)], face="plate.end"),
                  extrude("boss", "b", 2.0, "add"),
                  linear("row", ["boss"], 3, 15.0))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 3 * drilled(2, 2))
    for copy in (1, 2):
        for role in ("side[c]", "end"):
            assert body["names"][f"row[{copy}]/boss.{role}"] == 1
    assert where(params, "row[2]/boss.end") == pytest.approx((15.0, 0.0, 8.0))


def boss_at(u: float) -> list[dict[str, Any]]:
    """A boss of 4 mm diameter and 2 mm height on top of the plate."""
    return [sketch("b", [circle("c", u, 0.0, 4.0)], face="plate.end"),
            extrude("boss", "b", 2.0, "add")]


def pocket_at(u: float) -> list[dict[str, Any]]:
    """A pocket of 4 mm diameter and 2 mm depth in the top of the plate."""
    return [sketch("p", [circle("c", u, 0.0, 4.0)], face="plate.end"),
            extrude("pocket", "p", 2.0, "cut", "reverse")]


@pytest.mark.parametrize("copies", [
    linear("row", ["boss"], 5, 15.0),
    mirror("flip", ["boss"], {"plane": "YZ", "offset_mm": 100.0}),
])
def test_a_copy_that_adds_apart_from_the_body_is_refused(copies: dict[str, Any]) -> None:
    stopped = stops(part(*plate(), *boss_at(-15.0), copies))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == copies["id"]
    assert "of 'boss' lies apart from body 'main'" in stopped.detail


def test_a_copy_that_cuts_nothing_is_refused() -> None:
    stopped = stops(part(*plate(), *pocket_at(-15.0), linear("row", ["pocket"], 5, 15.0)))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "row"
    assert "copy row[3] of 'pocket' cuts nothing from body 'main'" in stopped.detail
    # A copy that cuts part of the edge away is a cut all the same.
    kept = rebuild_part(part(*plate(), *pocket_at(-15.0), linear("row", ["pocket"], 3, 17.0)))
    assert main(kept)["solids"] == 1


def test_a_copied_blind_hole_must_keep_its_floor() -> None:
    # A recess under the right half leaves 2 mm below the top there.
    step = [sketch("s", rect("t", 0, -10, 20, 10)), extrude("thin", "s", 4.0, "cut")]
    stopped = stops(part(*plate(), *step, hole("h", [("a", -10.0, 0.0)], 2.0, 3.0),
                         mirror("flip", ["h"], {"plane": "YZ", "offset_mm": 0.0})))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "flip"
    assert "hole flip[1]/h[a] runs out of the part" in stopped.detail


def test_a_pattern_of_a_feature_that_copies_nothing_is_refused() -> None:
    sketch_only = linear("row", ["outline"], 2, 10.0)
    stopped = stops(part(*plate(), sketch_only))
    assert stopped.code == "INVALID_INPUT"
    assert "feature 'outline' left nothing to copy" in stopped.detail


# ---- Mirrors -------------------------------------------------------------


def test_a_mirror_copies_features_and_their_patterns() -> None:
    params = part(*plate(), hole("h", [("a", -17.0, 0.0)], 2.0),
                  linear("row", ["h"], 3, 4.0),
                  mirror("flip", ["h", "row"], {"plane": "YZ", "offset_mm": 0.0}))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - 6 * drilled(1, 6))
    assert result["features"][-1]["faces_made"] == [
        "flip[1]/h[a].wall", "flip[1]/row[1]/h[a].wall", "flip[1]/row[2]/h[a].wall"]
    assert where(params, "flip[1]/h[a].wall")[:2] == pytest.approx((17.0, 0.0))
    assert where(params, "flip[1]/row[2]/h[a].wall")[:2] == pytest.approx((9.0, 0.0))


def test_a_mirror_keeps_a_copied_boss_solid() -> None:
    params = part(*plate(),
                  sketch("b", [circle("c", -12.0, 4.0, 4.0)], face="plate.end"),
                  extrude("boss", "b", 3.0, "add"),
                  mirror("flip", ["boss"], {"plane": "XZ", "offset_mm": 0.0}))
    body = main(rebuild_part(params))
    # A mirror image keeps the volume and faces outward.
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 2 * drilled(2, 3))
    assert where(params, "flip[1]/boss.end") == pytest.approx((-12.0, -4.0, 9.0))


def test_a_mirror_across_a_face_uses_the_face_plane() -> None:
    # A slot across the top: its left wall lies on x = -5, and splits the top.
    params = part(*plate(),
                  sketch("s", rect("s", -5, -12, 5, 12), face="plate.end"),
                  extrude("slot", "s", 3.0, "cut", "reverse"),
                  hole("h", [("a", -17.0, 0.0)], 2.0, on="plate.end", expect="all"),
                  mirror("flip", ["h"], {"face": "slot.side[s_left]", "expect": "one"}))
    body = main(rebuild_part(params))
    assert body["names"]["flip[1]/h[a].wall"] == 1
    assert where(params, "flip[1]/h[a].wall")[:2] == pytest.approx((7.0, 0.0))


def test_a_mirrored_copy_into_an_earlier_hole_is_refused() -> None:
    stopped = stops(part(*plate(), hole("h", [("a", -15.0, 0.0)], 2.0),
                         hole("g", [("a", 15.0, 0.0)], 4.0),
                         mirror("flip", ["h"], {"plane": "YZ", "offset_mm": 0.0})))
    assert stopped.code == "INVALID_INPUT"
    assert "copy flip[1]/h[a] lands at (15, 0, 6) mm" in stopped.detail


def test_a_mirrored_face_faces_outward_for_sketches_and_holes() -> None:
    # A mirror leaves a left-handed plane under the copied faces; it still
    # faces out of the part, so work on it goes the right way.
    boss = [sketch("b", [circle("c", -12.0, 4.0, 4.0)], face="plate.end"),
            extrude("boss", "b", 3.0, "add"),
            mirror("flip", ["boss"], {"plane": "XZ", "offset_mm": 0.0})]
    on_top = part(*plate(), *boss,
                  sketch("cap", [circle("k", -12.0, -4.0, 2.0)], face="flip[1]/boss.end"),
                  extrude("knob", "cap", 1.0, "add"))
    body = main(rebuild_part(on_top))
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 2 * drilled(2, 3) + drilled(1, 1))
    assert body["bbox_mm"]["max"][2] == pytest.approx(10.0)
    drilled_in = part(*plate(), *boss,
                      hole("h", [("a", -12.0, -4.0)], 2.0, 1.0, on="flip[1]/boss.end"))
    assert where(drilled_in, "h[a].floor") == pytest.approx((-12.0, -4.0, 8.0))


def test_a_pattern_of_one_instance_makes_no_copies() -> None:
    result = rebuild_part(part(*plate(), hole("h", [("a", -15.0, 0.0)], 2.0),
                               linear("row", ["h"], 1, 10.0)))
    assert main(result)["volume_mm3"] == pytest.approx(PLATE_MM3 - drilled(1, 6))
    assert result["features"][-1] == {"id": "row", "faces_made": []}


def test_the_copies_of_a_cut_through_run_through_too() -> None:
    # Appendix B, 4.3: the slit runs through the plate's width of 20 mm, and
    # its copy, a quarter turn on, through the length of 40 mm.
    slit = {"id": "slit", "type": "extrude", "body": "main", "profile": "slit_sketch",
            "through": True, "direction": "symmetric", "operation": "cut"}
    result = rebuild_part(part(
        *plate(),
        sketch("slit_sketch", rect("s", -1, 4, 1, 8), plane="XZ"),
        slit,
        polar("both", ["slit"], 2, 90.0),
    ))
    # Two slits, 2 mm wide and 2 mm deep, that share their crossing.
    assert main(result)["volume_mm3"] == pytest.approx(40 * 20 * 6 - 2 * 2 * (40 + 20 - 2))
