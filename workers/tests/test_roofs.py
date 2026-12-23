"""What of a part hangs over, and what holds it: holes on their side, bridges,
islands, closed hollows and sharp inside corners (F-504)."""

from __future__ import annotations

import math
from typing import Any

import pytest

from acw_geometry.checks import check, check_request
from test_blends import FRONT, chamfer, edge, fillet
from test_checks import HANG, ledge, outline
from test_profiles import Z_AXIS, arc, line, revolve
from test_rebuild import extrude, part, plate, rect, sketch

HOLE, SPAN = {**HANG, "max_d_mm": 6.35}, {**HANG, "max_span_mm": 10.0}
CHECKS = {"overhang": HANG, "horizontal_hole": HOLE, "bridge": SPAN, "island": {"min_gap_mm": 0.08},
          "trapped_volume": {**HOLE, **SPAN}}


def checked(features: list[dict[str, Any]], **orientation: Any) -> dict[str, Any]:
    params = {**part(*features), "checks": CHECKS, **orientation}
    assert check_request(CHECKS) is None
    answer = check(params)
    assert answer.pop("part") == "test"
    assert all(result["unnamed"] == 0 for result in answer.values())
    return answer


def found(answer: dict[str, Any]) -> dict[str, list[str]]:
    """The faces of each check that found any."""
    return {name: result["faces"] for name, result in answer.items() if result["faces"]}


def circle(name: str, x: float, y: float, d: float) -> dict[str, Any]:
    return {"id": name, "circle": {"centre_mm": [x, y], "d_mm": d}}


def block(*features: dict[str, Any]) -> list[dict[str, Any]]:
    """A block 40 mm wide, 20 mm deep along -Y and 30 mm high."""
    return [sketch("s", rect("e", 0, 0, 40, 30), plane="XZ"), extrude("block", "s", 20.0), *features]


def bore(name: str, items: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """`items`, drawn on XZ, cut through the block along Y."""
    return [sketch(f"{name}_s", items, plane="XZ", offset_mm=-50.0),
            extrude(name, f"{name}_s", 100.0, operation="cut")]


def pocket(items: list[dict[str, Any]], offset_mm: float = 0.0) -> list[dict[str, Any]]:
    """A 40 × 40 × 20 mm block with `items` cut 10 mm up into it from
    `offset_mm` over the plate."""
    return [sketch("s", rect("e", 0, 0, 40, 40)), extrude("block", "s", 20.0),
            sketch("p", items, offset_mm=offset_mm), extrude("pocket", "p", 10.0, operation="cut")]


def test_a_plate_hangs_over_nowhere() -> None:
    assert checked(plate()) == {
        "bridge": {"longest_mm": None, "faces": [], "unnamed": 0},
        "horizontal_hole": {"widest_mm": None, "faces": [], "unnamed": 0},
        "island": {"count": 0, "faces": [], "unnamed": 0},
        "overhang": {"angle_deg": 0.0, "faces": [], "unnamed": 0},
        "trapped_volume": {"count": 0, "faces": [], "unnamed": 0},
    }


@pytest.mark.parametrize(("d_mm", "faces"), [(3.4, []), (6.35, []), (6.4, ["bore.side[h]"]), (13.0, ["bore.side[h]"])])
def test_a_hole_on_its_side_counts_by_its_diameter(d_mm: float, faces: list[str]) -> None:
    answer = checked(block(*bore("bore", [circle("h", 20, 15, d_mm)])))
    assert answer["horizontal_hole"]["widest_mm"] == pytest.approx(d_mm)
    assert answer["horizontal_hole"]["faces"] == faces
    # It is no overhang and no bridge as well.
    assert found(answer) == ({"horizontal_hole": faces} if faces else {})
    assert answer["overhang"]["angle_deg"] == 0.0
    assert answer["bridge"]["longest_mm"] is None


def test_an_upright_hole_has_no_top() -> None:
    features = [*plate(), sketch("h", [circle("h", 0, 0, 13)]), extrude("bore", "h", 30.0, operation="cut")]
    assert checked(features)["horizontal_hole"]["widest_mm"] is None
    # The part lies as its orientation says: on its side the hole has one.
    on_its_side = checked(features, orientation={"up": "+Y"})
    assert on_its_side["horizontal_hole"]["widest_mm"] == pytest.approx(13.0)
    assert found(on_its_side) == {"horizontal_hole": ["bore.side[h]"]}


def test_each_hole_is_measured_by_itself() -> None:
    answer = checked(block(*bore("small", [circle("h", 8, 15, 5)]), *bore("wide", [circle("h", 25, 15, 13)])))
    assert answer["horizontal_hole"] == {
        "widest_mm": pytest.approx(13.0), "faces": ["wide.side[h]"], "unnamed": 0}


def test_a_hole_with_a_rounded_mouth_or_one_across_it_is_still_a_hole() -> None:
    rounded = checked(block(*bore("bore", [circle("h", 20, 15, 6)]),
                            fillet("mouth", [edge("m", ["bore.side[h]", "block.start"])], 1.0)))
    assert found(rounded) == {}
    assert rounded["horizontal_hole"]["widest_mm"] == pytest.approx(6.0)
    crossed = checked(block(*bore("bore", [circle("h", 20, 15, 5)]),
                            sketch("v", [circle("v", 20, -10, 5)]), extrude("down", "v", 40.0, operation="cut")))
    assert found(crossed) == {}
    assert crossed["horizontal_hole"]["widest_mm"] == pytest.approx(5.0)


def tunnel(rise: float) -> list[dict[str, Any]]:
    """The block with a tunnel through it, 8 mm wide, whose arched roof rises
    by `rise`."""
    return block(*bore("tunnel", [line("l", [16, 0], [16, 10]), arc("roof", [16, 10], [20, 10 + rise], [24, 10]),
                                  line("r", [24, 10], [24, 0]), line("f", [24, 0], [16, 0])]))


def test_an_arch_counts_as_a_hole_only_where_it_comes_down_on_both_hands() -> None:
    # Half a circle does, as the top of a hole of its diameter.
    assert checked(tunnel(4.0))["horizontal_hole"]["widest_mm"] == pytest.approx(8.0)
    # Such a flat arch is part of a circle 40 mm across, but a bridge of 8.
    flat = checked(tunnel(0.4))
    assert flat["horizontal_hole"]["widest_mm"] is None
    assert flat["bridge"]["longest_mm"] == pytest.approx(8.0)
    assert found(flat) == {}
    # Two arcs that lean on each other are no circle either.
    top = 10 + 10 * math.sin(math.pi / 3)
    pointed = checked(block(*bore("tunnel", [
        line("l", [15, 0], [15, 10]), arc("a", [15, 10], [25 - 10 * math.cos(math.pi / 6), 15], [20, top]),
        arc("b", [20, top], [15 + 10 * math.cos(math.pi / 6), 15], [25, 10]),
        line("r", [25, 10], [25, 0]), line("f", [25, 0], [15, 0])])))
    assert pointed["horizontal_hole"]["widest_mm"] is None
    assert pointed["bridge"]["longest_mm"] == pytest.approx(10 * math.sqrt(2) - 10, abs=1e-3)


def test_a_hole_drawn_as_two_arcs_is_one_hole() -> None:
    halves = [arc("a", [20, 10], [15, 15], [20, 20]), arc("b", [20, 20], [25, 15], [20, 10])]
    answer = checked(block(*bore("bore", halves)))
    assert answer["horizontal_hole"]["widest_mm"] == pytest.approx(10.0)
    assert found(answer) == {"horizontal_hole": ["bore.side[a]"]}


def test_a_groove_round_an_upright_shaft_is_an_overhang() -> None:
    profile = [line("a", [0, 0], [20, 0]), line("b", [20, 0], [20, 10]), arc("g", [20, 10], [15, 15], [20, 20]),
               line("c", [20, 20], [20, 30]), line("d", [20, 30], [0, 30]), line("e", [0, 30], [0, 0])]
    answer = checked([sketch("s", profile, plane="XZ"), revolve("shaft", "s", Z_AXIS)])
    assert answer["horizontal_hole"]["widest_mm"] is None
    assert found(answer) == {"overhang": ["shaft.side[g]"]}


def test_the_round_bottom_of_a_hole_changes_nothing() -> None:
    blind = [*block(), sketch("h", [circle("h", 20, 15, 8)], plane="XZ"),
             extrude("bore", "h", 12.0, operation="cut"),
             fillet("round", [edge("e", ["bore.end", "bore.side[h]"])], 2.0)]
    assert checked(blind)["horizontal_hole"]["widest_mm"] == pytest.approx(8.0)


@pytest.mark.parametrize(("d_mm", "faces"), [(6.0, []), (10.0, ["dome.side[b]"])])
def test_a_round_ceiling_counts_as_a_hole(d_mm: float, faces: list[str]) -> None:
    r = d_mm / 2
    profile = [line("a", [0, 0], [r, 0]), arc("b", [r, 0], [r * math.sqrt(0.5), r * math.sqrt(0.5)], [0, r]),
               line("c", [0, r], [0, 0])]
    answer = checked([sketch("s", rect("e", -10, -10, 10, 10)), extrude("block", "s", 20.0),
                      sketch("d", profile, plane="XZ"), revolve("dome", "d", Z_AXIS, operation="cut")])
    assert answer["horizontal_hole"]["widest_mm"] == pytest.approx(d_mm)
    assert found(answer) == ({"horizontal_hole": faces} if faces else {})


def pointed(tip_mm: float) -> list[dict[str, Any]]:
    """The block with an upright hole 10 mm across from below, whose end is a
    cone `tip_mm` high."""
    profile = [line("a", [0, -1], [5, -1]), line("b", [5, -1], [5, 10]), line("c", [5, 10], [0, 10 + tip_mm]),
               line("d", [0, 10 + tip_mm], [0, -1])]
    return [sketch("s", rect("e", -20, -20, 20, 20)), extrude("block", "s", 20.0), sketch("t", profile, plane="XZ"),
            revolve("drill", "t", Z_AXIS, operation="cut")]


def test_the_tip_of_a_cone_leans_as_the_cone_does() -> None:
    # A 45 degree cone prints by itself, its tip too.
    answer = checked(pointed(5.0))
    assert found(answer) == {}
    assert answer["overhang"]["angle_deg"] == pytest.approx(45.0)
    assert answer["bridge"]["longest_mm"] is None
    # A flatter one is one roof, held all round.
    answer = checked(pointed(3.0))
    assert found(answer) == {}
    assert answer["overhang"]["angle_deg"] == 0.0
    assert answer["bridge"]["longest_mm"] == pytest.approx(10.0, abs=0.05)


def test_the_foot_of_an_arm_rounded_into_its_post_is_no_hole() -> None:
    # The cove curves to one side only, and the arm behind it hangs free.
    answer = checked([*ledge(), fillet("cove", [edge("e", ["slab.start", "plate.side[e_left]"])], 2.0)])
    assert answer["horizontal_hole"]["widest_mm"] is None
    assert found(answer) == {"overhang": ["cove.face", "slab.start"]}


@pytest.mark.parametrize(("wide", "faces"), [(9.0, []), (10.0, []), (10.1, ["tunnel.side[t_back]"])])
def test_a_roof_held_at_both_ends_is_measured_by_its_span(wide: float, faces: list[str]) -> None:
    answer = checked(block(*bore("tunnel", rect("t", 10, -1, 10 + wide, 12))))
    assert answer["bridge"]["longest_mm"] == pytest.approx(wide)
    assert found(answer) == ({"bridge": faces} if faces else {})
    assert answer["overhang"]["angle_deg"] == 0.0


def test_a_bridge_runs_the_way_its_span_is_shortest() -> None:
    # A pocket from below, 9 mm by 25 mm: across, not along.
    assert checked(pocket(rect("t", 5, 5, 14, 30)))["bridge"]["longest_mm"] == pytest.approx(9.0)
    # Turned by 30 degrees it is no longer.
    c, s = math.cos(math.radians(30)), math.sin(math.radians(30))
    turned = [(20 + x * c - y * s, 20 + x * s + y * c)
              for x, y in ((-4.5, -10), (4.5, -10), (4.5, 10), (-4.5, 10))]
    assert checked(pocket(outline("t", turned)))["bridge"]["longest_mm"] == pytest.approx(9.0)
    # An L with 5 mm legs is bridged at 45 degrees, its corner the longest.
    legs = [(5, 5), (35, 5), (35, 10), (10, 10), (10, 35), (5, 35)]
    assert checked(pocket(outline("t", legs)))["bridge"]["longest_mm"] == pytest.approx(5 * math.sqrt(2.0))


def test_a_flat_topped_hexagon_is_a_bridge_as_wide_as_its_flat() -> None:
    hexagon = [(20 + 3 * math.cos(math.radians(a)), 15 + 3 * math.sin(math.radians(a))) for a in range(0, 360, 60)]
    answer = checked(block(*bore("nut", outline("h", hexagon))))
    # Its sides lean 30 degrees and print by themselves.
    assert answer["bridge"]["longest_mm"] == pytest.approx(3.0)
    assert found(answer) == {}


def test_a_slot_in_a_tube_is_a_bridge_though_its_roof_is_curved_at_both_ends() -> None:
    tube = [sketch("s", [circle("o", 0, 0, 40), circle("i", 0, 0, 34)]), extrude("tube", "s", 30.0),
            sketch("c", rect("t", -5, -1, 5, 10), plane="XZ"), extrude("slot", "c", 40.0, operation="cut")]
    answer = checked(tube)
    assert answer["bridge"]["longest_mm"] == pytest.approx(10.0)
    assert found(answer) == {}


def test_a_roof_with_a_free_end_is_an_overhang_however_short() -> None:
    # 10 mm of the slab on either side, held on one side only.
    assert found(checked(ledge())) == {"overhang": ["slab.start"]}
    # A counterbore's roof has the screw hole in it: its lines end in the air.
    bored = [*pocket([circle("head", 20, 20, 6.5)]),
             sketch("q", [circle("thread", 20, 20, 3.4)]), extrude("through", "q", 30.0, operation="cut")]
    answer = checked(bored)
    assert found(answer) == {"overhang": ["pocket.end"]}
    assert answer["overhang"]["angle_deg"] == pytest.approx(90.0)


def hanging_boss(top: float) -> list[dict[str, Any]]:
    """The block with a tunnel through it and a boss that hangs from the
    tunnel's roof at 20 mm down to `top`."""
    return block(*bore("tunnel", rect("t", 16, -1, 25, 20)),
                 sketch("b", [circle("c", 20.5, -10, 4)], offset_mm=top), extrude("boss", "b", 25.0 - top, "add"))


def test_what_starts_in_mid_air_is_an_island() -> None:
    answer = checked(hanging_boss(15.0))
    assert answer["island"] == {"count": 1, "faces": ["boss.start"], "unnamed": 0}
    # Its underside is that island and no overhang as well.
    assert "boss.start" not in answer["overhang"]["faces"]
    # A boss that reaches the plate starts on it.
    assert checked(hanging_boss(0.0))["island"]["count"] == 0


def test_a_point_that_hangs_is_an_island_and_a_dimple_is_none() -> None:
    # A cone's tip points down from the tunnel's roof.
    tip = block(*bore("tunnel", rect("t", 5, -1, 35, 20)),
                sketch("b", outline("c", [(20, 10), (26, 21), (14, 21)]), plane="XZ", offset_mm=5.0),
                extrude("wedge", "b", 10.0, "add"))
    assert checked(tip)["island"]["count"] == 1
    # The roof of a tunnel that dips 0.05 mm in its middle has a low point,
    # but no layer starts there: the layer it lies in reaches the walls.
    dip = [(10, -1), (19, -1), (19, 12), (14.5, 11.95), (10, 12)]
    assert checked(block(*bore("tunnel", outline("t", dip))))["island"]["count"] == 0


def test_a_body_starts_on_the_plate_or_on_another_body() -> None:
    def second(offset_mm: float) -> list[dict[str, Any]]:
        return [*plate(), {**sketch("a", rect("a", -5, -5, 5, 5), offset_mm=offset_mm), "body": "two"},
                {**extrude("cap", "a", 4.0, "new"), "body": "two"}]
    assert checked(second(6.0))["island"]["count"] == 0
    # A gap thinner than a layer closes.
    assert checked(second(6.05))["island"]["count"] == 0
    assert checked(second(7.0))["island"] == {"count": 1, "faces": ["cap.start"], "unnamed": 0}


def test_a_closed_hollow_counts_when_its_roof_needs_support() -> None:
    # 12 mm wide: its roof sags without support, and nothing takes that out.
    closed = checked(pocket(rect("t", 5, 5, 17, 30), offset_mm=5.0))
    assert closed["trapped_volume"] == {"count": 1, "faces": ["pocket.end"], "unnamed": 0}
    assert closed["bridge"]["longest_mm"] == pytest.approx(12.0)
    # 8 mm wide its roof prints by itself, and the hollow stays empty.
    assert checked(pocket(rect("t", 5, 5, 13, 30), offset_mm=5.0))["trapped_volume"]["count"] == 0
    # The same hollow open at the plate lets its support out.
    open_ = checked(pocket(rect("t", 5, 5, 17, 30)))
    assert found(open_) == {"bridge": ["pocket.end"]}


CORNER = {"sharp_corner": {"load": "Z", "max_turn_deg": 45.0}}


def hook() -> list[dict[str, Any]]:
    """A post 5 mm thick with a hook whose underside leans 45 degrees."""
    return [sketch("s", outline("h", [(0, 0), (5, 0), (5, 12), (8, 9), (8, 20), (0, 20)]), plane="XZ"),
            extrude("hook", "s", 20.0)]


def test_a_tip_that_hangs_is_an_island_though_its_faces_lean_little() -> None:
    answer = checked(hook())
    assert found(answer) == {"island": ["hook.side[h2]"]}
    assert answer["overhang"]["angle_deg"] == pytest.approx(45.0)
    # In a closed hollow, nothing takes its support out again.
    profile = [line("a", [0, 5], [5, 5]), line("b", [5, 5], [5, 25]), line("c", [5, 25], [2, 28]),
               line("d", [2, 28], [0, 20]), line("e", [0, 20], [0, 5])]
    hollow = [sketch("s", rect("e", -10, -10, 10, 10)), extrude("block", "s", 40.0),
              sketch("t", profile, plane="XZ"), revolve("hollow", "t", Z_AXIS, operation="cut")]
    assert found(checked(hollow)) == {"island": ["hollow.side[d]"], "trapped_volume": ["hollow.side[d]"]}


def cornered(features: list[dict[str, Any]], load: str = "Z") -> dict[str, Any]:
    params = {**part(*features), "checks": {"sharp_corner": {"load": load, "max_turn_deg": 45.0}}}
    assert check_request(params["checks"]) is None
    result: dict[str, Any] = check(params)["sharp_corner"]
    return result


def post(*features: dict[str, Any]) -> list[dict[str, Any]]:
    """The plate with a 10 × 20 mm post across its middle."""
    return [*plate(), sketch("p", rect("p", -5, -10, 5, 10), offset_mm=6.0), extrude("post", "p", 20.0, "add"),
            *features]


FOOT = [edge("l", ["plate.end", "post.side[p_left]"]), edge("r", ["plate.end", "post.side[p_right]"])]


def test_the_foot_of_a_post_is_a_sharp_corner_until_it_is_rounded() -> None:
    assert cornered(post()) == {
        "count": 2, "faces": ["plate.end", "post.side[p_left]", "post.side[p_right]"], "unnamed": 0}
    assert cornered(post(fillet("round", FOOT, 2.0)))["count"] == 0
    # A 45 degree chamfer turns half as far at each of its edges.
    assert cornered(post(chamfer("bevel", FOOT, 2.0)))["count"] == 0
    # An outside corner is none.
    assert cornered(plate())["count"] == 0
    assert cornered([*plate(), fillet("round", [edge("e", FRONT)], 2.0)])["count"] == 0


def test_a_load_along_an_edge_does_not_turn_there() -> None:
    # The post's foot runs along Y.
    assert cornered(post(), load="Y")["count"] == 0
    assert cornered(post(), load="X")["count"] == 2


def test_the_load_goes_by_the_model_however_the_part_lies() -> None:
    params = {**part(*post()), "checks": CORNER}
    lying = {**params, "orientation": {"face": "plate.side[e_front]"}}
    assert check(lying) == check(params)


def test_a_round_wall_has_sharp_corners_too() -> None:
    # The wall curves out over the floor, a quarter of a circle.
    half = 10 * math.sqrt(0.5)
    profile = [line("a", [0, 0], [40, 0]), line("b", [40, 0], [40, 5]), line("floor", [40, 5], [10, 5]),
               arc("wall", [10, 5], [20 - half, 5 + half], [20, 15]), line("c", [20, 15], [20, 20]),
               line("d", [20, 20], [0, 20]), line("e", [0, 20], [0, 0])]
    features = [sketch("s", profile, plane="XZ"), extrude("body", "s", 20.0)]
    corner = {"count": 1, "faces": ["body.side[floor]", "body.side[wall]"], "unnamed": 0}
    assert cornered(features) == cornered(features, load="X") == corner
    assert cornered(features, load="Y")["count"] == 0


def test_the_corners_of_holes_and_fits_stay_as_they_are() -> None:
    blind = [*plate(), sketch("h", [circle("h", 0, 0, 5)], offset_mm=6.0),
             extrude("bore", "h", 3.0, operation="cut", direction="reverse")]
    assert cornered(blind)["count"] == 0
    # A square pocket is no hole.
    square = [*plate(), sketch("h", rect("h", -3, -3, 3, 3), offset_mm=6.0),
              extrude("slot", "h", 3.0, operation="cut", direction="reverse")]
    assert cornered(square)["count"] == 4


def test_the_answers_are_the_same_each_time() -> None:
    first = checked(hanging_boss(15.0))
    assert all(checked(hanging_boss(15.0)) == first for _ in range(2))
    assert cornered(post()) == cornered(post())
