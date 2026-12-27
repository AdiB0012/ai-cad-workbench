"""The `foot` and `corners` queries: where a part takes a bevel or a rounding
when it is optimized for printing (F-505)."""

from __future__ import annotations

import math
from typing import Any

import pytest
from test_blends import chamfer, edge, fillet
from test_gear import gear
from test_holes_patterns import hole
from test_printable_holes import roofed
from test_rebuild import extrude, main, part, plate, rect, sketch

from acw_geometry.query import QueryError, check, query
from acw_geometry.rebuild import rebuild_part

FOOT = {"what": "foot", "max_lean_deg": 20.0, "distance_mm": 0.4}
CORNERS = {"what": "corners", "load": "Z", "max_turn_deg": 45.0, "max_deg": 45.0}
SIDES = ["plate.side[e_back]", "plate.side[e_front]", "plate.side[e_left]", "plate.side[e_right]"]


def asked(features: list[dict[str, Any]], measure: dict[str, Any],
          orientation: dict[str, Any] | None = None) -> dict[str, Any]:
    params = part(*features)
    params["measure"] = measure
    if orientation is not None:
        params["orientation"] = orientation
    assert check(measure) is None
    answer: dict[str, Any] = query(params)[measure["what"]]
    return answer


def foot(features: list[dict[str, Any]], orientation: dict[str, Any] | None = None) -> list[list[str]]:
    answer = asked(features, FOOT, orientation)
    assert answer["kept"] == []
    assert all(line["body"] == "main" for line in answer["edges"])
    return [line["faces"] for line in answer["edges"]]


def bevelled(features: list[dict[str, Any]], answer: dict[str, Any], distance: float) -> dict[str, Any]:
    """The part with the chamfer the core would add for `answer`."""
    edges = [edge(f"e{i}", line["faces"], "all" if line["several"] else "one")
             for i, line in enumerate(answer["edges"])]
    return main(rebuild_part(part(*features, chamfer("foot", edges, distance))))


def bore(d_mm: float) -> list[dict[str, Any]]:
    return [sketch("round", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": d_mm}}]),
            extrude("bore", "round", 6.0, "cut")]


def bracket(foot_mm: float = 4.0, upright_mm: float = 5.0) -> list[dict[str, Any]]:
    """An L: a foot of 40 × 30 mm, and an upright along its back edge."""
    return [sketch("base", rect("b", -20, 0, 20, 30)), extrude("foot", "base", foot_mm),
            sketch("wall", rect("w", -20, 30 - upright_mm, 20, 30), offset_mm=foot_mm),
            extrude("upright", "wall", 30.0, "add")]


# ---- The foot --------------------------------------------------------------


def test_a_plate_stands_on_its_four_lower_edges() -> None:
    answer = asked(plate(), FOOT)
    assert [line["faces"] for line in answer["edges"]] == [[side, "plate.start"] for side in SIDES]
    assert [line["length_mm"] for line in answer["edges"]] == pytest.approx([40, 40, 20, 20])
    assert answer["contact_mm2"] == pytest.approx(800)
    body = bevelled(plate(), answer, 0.4)
    assert body["faces"] == 10
    assert body["volume_mm3"] < 4800


def test_rounded_corners_make_one_line_of_the_rim() -> None:
    corners = [edge("a", ["plate.side[e_front]", "plate.side[e_right]"]),
               edge("b", ["plate.side[e_right]", "plate.side[e_back]"]),
               edge("c", ["plate.side[e_back]", "plate.side[e_left]"]),
               edge("d", ["plate.side[e_left]", "plate.side[e_front]"])]
    rounded = [*plate(), fillet("corners", corners, 3.0)]
    answer = asked(rounded, FOOT)
    # The kernel refuses a second reference to one line.
    [line] = answer["edges"]
    assert line["length_mm"] == pytest.approx(120 - 4 * 6 + 6 * math.pi)
    assert bevelled(rounded, answer, 0.4)["faces"] == 10 + 8


def test_a_hole_that_opens_on_the_plate_stays() -> None:
    assert foot([*plate(), *bore(8.0)]) == [[side, "plate.start"] for side in SIDES]


def test_an_edge_that_is_bevelled_gets_no_second_bevel() -> None:
    front = ["plate.side[e_front]", "plate.start"]
    made = [*plate(), chamfer("bevel", [edge("f", front)], 1.0)]
    assert foot(made) == [[side, "plate.start"] for side in SIDES if side != front[0]]


def test_an_edge_the_kernel_cannot_bevel_is_left_out() -> None:
    """A bevel along either side would have to end on the fillet, which runs
    on smoothly. The one at the back has no such end."""
    front = ["plate.side[e_front]", "plate.start"]
    made = [*plate(), fillet("round", [edge("f", front)], 1.0)]
    assert foot(made) == [["plate.side[e_back]", "plate.start"]]


def test_the_foot_is_what_lies_on_the_plate_now() -> None:
    on_front = foot(plate(), {"face": "plate.side[e_front]"})
    assert on_front == [[name, "plate.side[e_front]"] for name in
                        ("plate.end", "plate.side[e_left]", "plate.side[e_right]", "plate.start")]


def test_a_face_above_the_plate_is_no_foot() -> None:
    """A step under the part is not on the plate."""
    raised = [*plate(), sketch("arm", rect("a", 20, -10, 40, 10), offset_mm=3.0),
              extrude("ledge", "arm", 3.0, "add")]
    lines = foot(raised)
    assert len(lines) == 4 and all(pair[1] == "plate.start" for pair in lines)


def test_teeth_and_fits_keep_their_edge() -> None:
    """A bevel would take teeth and a pin off what they mesh with or go into."""
    teeth = asked([gear()], FOOT)
    assert (teeth["edges"], teeth["kept"]) == ([], ["g"])
    pin = {"id": "peg", "type": "pin", "on": {"face": "plate.end", "expect": "one"},
           "points": [{"id": "p", "at_mm": [0.0, 0.0]}], "end": "pin", "diameter_mm": 6.0,
           "length_mm": 5.0,
           "body": "main"}
    tip = asked([*plate(), pin], FOOT, {"face": "peg[p].top"})
    assert (tip["edges"], tip["kept"]) == ([], ["peg"])
    assert tip["contact_mm2"] == pytest.approx(9 * math.pi)


def test_a_chamfer_that_does_not_fit_is_left_out() -> None:
    """A slot leaves a rib 0.5 mm wide on the plate: no room for a bevel of
    0.4 mm on each side of it. The other edges get theirs."""
    ribbed = [*plate(), sketch("slot", rect("s", 5, -10, 19.5, 10)), extrude("cut", "slot", 3.0, "cut")]
    answer = asked(ribbed, FOOT)
    body = bevelled(ribbed, answer, 0.4)
    assert body["volume_mm3"] > 0
    assert ["plate.side[e_left]", "plate.start"] in [line["faces"] for line in answer["edges"]]


# ---- Inside corners --------------------------------------------------------


def test_a_corner_comes_with_the_thinner_wall() -> None:
    answer = asked(bracket(), CORNERS)
    [corner] = answer["corners"]
    assert answer["kept"] == []
    assert corner["faces"] == ["foot.end", "upright.side[w_front]"] or \
        corner["faces"] == ["upright.side[w_front]", "foot.end"]
    assert corner["wall_mm"] == pytest.approx(4.0)
    assert corner["holes"] == [] and corner["under"] is False and corner["several"] is False
    [corner] = asked(bracket(6.0, 3.0), CORNERS)["corners"]
    assert corner["wall_mm"] == pytest.approx(3.0)


def test_a_corner_along_the_load_is_none() -> None:
    assert asked(bracket(), {**CORNERS, "load": "X"})["corners"] == []


def test_the_holes_beside_a_corner_say_how_much_room_there_is() -> None:
    holed = [*bracket(), sketch("round", [{"id": "c", "circle": {"centre_mm": [0.0, 18.0], "d_mm": 4.0}}]),
             extrude("screw", "round", 4.0, "cut")]
    [corner] = asked(holed, CORNERS)["corners"]
    # The corner runs along y = 25, the rim comes up to y = 20.
    [hole] = corner["holes"]
    assert hole["face"] == "screw.side[c]"
    assert (hole["d_mm"], hole["gap_mm"]) == (pytest.approx(4.0), pytest.approx(5.0))
    assert corner["wall_mm"] == pytest.approx(4.0)


@pytest.mark.parametrize("flat", [False, True])
def test_a_hole_with_a_roof_keeps_its_room_beside_a_corner(flat: bool) -> None:
    """A screw goes through a teardrop hole as through a round one."""
    face = "upright.side[w_front]"
    bore = hole("bolt", [("a", 0.0, 10.0)], 8.0, on=face)
    [corner] = asked([*bracket(), bore], CORNERS)["corners"]
    [plain] = corner["holes"]
    [corner] = asked([*bracket(), roofed(bore, flat)], CORNERS)["corners"]
    [topped] = corner["holes"]
    assert plain["face"] == topped["face"] == "bolt[a].wall"
    assert plain["d_mm"] == topped["d_mm"] == pytest.approx(8.0)
    assert topped["gap_mm"] == plain["gap_mm"] == pytest.approx(2.0)
    # Turned over, the top is what comes nearest.
    [corner] = asked([*bracket(), roofed(bore, flat, -90.0)], CORNERS)["corners"]
    [under] = corner["holes"]
    assert under["d_mm"] == pytest.approx(8.0)
    assert under["gap_mm"] == pytest.approx(2.0 if flat else 6.0 - 4.0 * math.sqrt(2))


def test_a_pocket_with_rounded_corners_is_no_round_hole() -> None:
    pocket = [sketch("well", rect("p", -8, 8, 8, 18), offset_mm=2.0), extrude("pocket", "well", 2.0, "cut")]
    corners = [edge(name, [f"pocket.side[p_{a}]", f"pocket.side[p_{b}]"])
               for name, a, b in (("a", "front", "left"), ("b", "front", "right"),
                                  ("c", "back", "left"), ("d", "back", "right"))]
    for made in ([*bracket(), *pocket], [*bracket(), *pocket, fillet("round", corners, 2.0)]):
        [root] = [corner for corner in asked(made, CORNERS)["corners"]
                  if set(corner["faces"]) == {"foot.end", "upright.side[w_front]"}]
        assert root["holes"] == []


def test_a_corner_under_an_arm_hangs_over() -> None:
    [corner] = asked(bracket(), CORNERS, {"up": "-Z"})["corners"]
    assert corner["under"] is True
    [corner] = asked(bracket(), CORNERS, {"up": "+X"})["corners"]
    assert corner["under"] is False


def test_a_rounded_corner_is_gone_and_the_reference_makes_the_fillet() -> None:
    [corner] = asked(bracket(), CORNERS)["corners"]
    rounded = [*bracket(), fillet("root", [edge("a", corner["faces"])], 2.0)]
    assert asked(rounded, CORNERS)["corners"] == []


# ---- Requests --------------------------------------------------------------


@pytest.mark.parametrize(("measure", "says"), [
    ({**FOOT, "face": "plate.end"}, "foot takes max_lean_deg, distance_mm"),
    ({**FOOT, "max_lean_deg": True}, "max_lean_deg is a finite number"),
    ({**FOOT, "distance_mm": 0.0}, "distance_mm is above 0"),
    ({**CORNERS, "load": "+Z"}, "load is one of X, Y, Z"),
    ({"what": "corners", "load": "Z"}, "corners takes max_turn_deg, max_deg and load"),
])
def test_a_request_that_does_not_read_is_refused(measure: dict[str, Any], says: str) -> None:
    assert says in (check(measure) or "")


def test_a_part_that_lost_its_face_has_no_foot() -> None:
    with pytest.raises(QueryError) as stopped:
        asked(plate(), FOOT, {"face": "plate.side[gone]"})
    assert stopped.value.reference == "plate.side[gone]"
