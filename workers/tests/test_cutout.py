"""The block cut out of a part round one hole or joint, to print it first
(F-513): the same walls, the same sizes and the same way up as in the part."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from test_checks import HANG
from test_export import boxes, model_root, on_a_plate, pieces, project, ready_kernel
from test_gear import gear
from test_holes_patterns import hole, sized
from test_joints import dovetail, pin
from test_orient import lying
from test_rebuild import extrude, main, part, rect, sketch
from test_snap_fits import LEAD, LENGTH, hook
from test_split_joints import box, joint

from acw_geometry import server
from acw_geometry.checks import check
from acw_geometry.cutout import cut_out
from acw_geometry.errors import RebuildError
from acw_geometry.export import export_plate
from acw_geometry.rebuild import rebuild_part, replay

NUMBERS = {"side_mm": 5.0, "under_mm": 3.0, "most_mm": 20.0}


def cut(params: dict[str, Any], feature: str, **more: Any) -> dict[str, Any]:
    return {**params, "cut": {"feature": feature, **NUMBERS, **more}}


def size(params: dict[str, Any]) -> list[float]:
    found: list[float] = main(rebuild_part(params))["bbox_mm"]["size"]
    return found


def slab(x: float, y: float, z: float, *features: dict[str, Any]) -> dict[str, Any]:
    """A block with its middle over the origin, standing on XY."""
    return part(sketch("outline", rect("e", -x / 2, -y / 2, x / 2, y / 2)),
                extrude("plate", "outline", z), *features)


def seat(u: float = 0.0, v: float = 0.0, on: str = "plate.end") -> dict[str, Any]:
    """A 608 seat, 22.076 mm wide and 7 mm deep."""
    return sized("bearing_seat", "b", [("a", u, v)], 22.076, 7.0, on, opening_d_mm=19.776)


def cylinder(params: dict[str, Any], name: str) -> Any:
    """The cylinder the face `name` of the block lies on."""
    state, _ = replay(params)
    (face,) = cut_out(state, params)["main"].names.faces[name]
    return BRepAdaptor_Surface(face).Cylinder()


def test_a_block_round_a_seat_has_its_wall_and_a_floor_under_it() -> None:
    whole = slab(200, 120, 30, seat(40.0, 10.0))
    block = cut(whole, "b")
    made = main(rebuild_part(block))
    wide = 22.076 + 2 * 5
    assert made["bbox_mm"]["size"] == pytest.approx([wide, wide, 7 + 3], abs=1e-3)
    # It is what the part has there: the same faces, at the same place.
    assert made["bbox_mm"]["max"] == pytest.approx([40 + wide / 2, 10 + wide / 2, 30], abs=1e-3)
    assert {"b[a].wall", "b[a].seat", "b[a].opening"} <= set(made["names"])
    assert cylinder(block, "b[a].wall").Radius() == pytest.approx(11.038)
    bored = math.pi * (11.038 ** 2 * 7 + 9.888 ** 2 * 3)
    assert made["volume_mm3"] == pytest.approx(wide * wide * 10 - bored, rel=1e-6)
    assert made["solids"] == 1


def test_a_thin_wall_is_as_thin_in_the_block() -> None:
    # The seat's wall stands 2 mm from the side of the part.
    whole = slab(100, 100, 30, seat(50 - 2 - 11.038, 0.0))
    assert size(cut(whole, "b")) == pytest.approx([22.076 + 5 + 2, 32.076, 10], abs=1e-3)
    # And a part that ends under the seat gives no more floor than it has.
    assert size(cut(slab(100, 100, 9, seat()), "b"))[2] == pytest.approx(9)


def test_a_block_stands_the_way_the_part_prints() -> None:
    features = slab(100, 100, 30, seat())["features"]
    block = {**lying(features, up="+X"), "cut": {"feature": "b", **NUMBERS}}
    axis = cylinder(block, "b[a].wall").Axis().Direction()
    assert abs(axis.Z()) < 1e-12
    # Its axis lies level: the wall it goes into is upright, with 5 mm behind
    # the seat, 5 mm over it and 3 mm under it.
    found = sorted(size(block)[:2])
    assert found == pytest.approx([7 + 5, 22.076 + 10], abs=1e-3)
    assert size(block)[2] == pytest.approx(3 + 22.076 + 5, abs=1e-3)


def normal(shape: Any) -> tuple[float, float, float]:
    """The way the flat face `shape` looks, up to its sign."""
    way = BRepAdaptor_Surface(shape).Plane().Axis().Direction()
    return way.X(), way.Y(), way.Z()


def test_a_hole_that_looks_aslant_lies_as_in_the_part() -> None:
    # A square turned by 30 degrees, with a hole in one of its sides.
    c, s = math.cos(math.radians(30)), math.sin(math.radians(30))
    corners = [(x * c - y * s, x * s + y * c) for x, y in ((-30, -30), (30, -30), (30, 30), (-30, 30))]
    lines = [{"id": f"e{i}", "line": {"from_mm": list(corners[i]), "to_mm": list(corners[(i + 1) % 4])}}
             for i in range(4)]
    whole = part(sketch("outline", lines), extrude("plate", "outline", 40.0),
                 hole("h", [("a", 0.0, -20.0)], 6.0, 12.0, on="plate.side[e1]"))
    for point in ({}, {"point": "a"}):
        block = cut(whole, "h", **point)
        # The block lies along the hole, 17 mm by 16 mm, and looks the way
        # the hole does in the part.
        long, across = 12 + 5, 6 + 10
        assert size(block) == pytest.approx(
            [long * c + across * s, long * s + across * c, 3 + 6 + 5], abs=1e-3)
        axis = cylinder(block, "h[a].wall").Axis().Direction()
        assert (abs(axis.X()), abs(axis.Y()), abs(axis.Z())) == pytest.approx((c, s, 0), abs=1e-9)
        volume = main(rebuild_part(block))["volume_mm3"]
        assert volume == pytest.approx(
            long * across * 14 - math.pi * 9 * 12, rel=1e-6)


def test_a_nut_s_flats_look_the_way_they_do_in_the_part() -> None:
    whole = slab(60, 60, 20, sized("captive_nut", "n", [("a", 0.0, 0.0)], 3.4, None,
                                   nut_flats_mm=5.7, nut_depth_mm=2.6))
    state, _ = replay(whole)
    block = cut_out(state, cut(whole, "n"))["main"]
    drawn, there = ([normal(face) for face in body.names.faces["n[a].nut"]]
                    for body in (state.bodies["main"], block))
    assert len(drawn) == len(there) == 7, "six sides and the floor"
    for way in drawn:
        assert any(way == pytest.approx(other, abs=1e-9) for other in there), way


def test_a_long_pin_keeps_the_foot_it_stands_on() -> None:
    whole = slab(60, 60, 10, pin("p", "pin", [("a", 0.0, 0.0)], 4.0, 30.0))
    made = main(rebuild_part(cut(whole, "p")))
    assert made["bbox_mm"]["size"] == pytest.approx([14, 14, 30 + 3], abs=1e-3)
    assert made["bbox_mm"]["max"][2] == pytest.approx(40)


def test_a_deep_hole_is_cut_from_its_mouth_and_a_joint_round_its_middle() -> None:
    deep = slab(60, 60, 80, hole("h", [("a", 0.0, 0.0)], 5.0, 60.0))
    made = main(rebuild_part(cut(deep, "h")))
    assert made["bbox_mm"]["size"] == pytest.approx([15, 15, 20], abs=1e-3)
    assert made["bbox_mm"]["max"][2] == pytest.approx(80)
    slot = slab(120, 40, 12, dovetail("d", "slot", (-50.0, 0.0), (30.0, 0.0), 8.2, 12.2, 4.0))
    made = main(rebuild_part(cut(slot, "d")))
    assert made["bbox_mm"]["size"] == pytest.approx([20, 12.2 + 10, 4 + 3], abs=1e-3)
    assert made["bbox_mm"]["min"][0] == pytest.approx(-20)
    # Whole, without a limit.
    assert size(cut(slot, "d", most_mm=200.0))[0] == pytest.approx(80 + 10, abs=1e-3)


def test_both_sides_of_a_joint_are_cut_alike() -> None:
    tail = slab(120, 40, 12, dovetail("d", "tail", (-50.0, 0.0), (50.0, 0.0), 8.0, 12.0, 4.0))
    # The rail stands on a base as thick as the floor under a slot.
    assert size(cut(tail, "d")) == pytest.approx([20, 12 + 10, 4 + 3], abs=1e-3)
    tongue = slab(120, 30, 20, joint("plug", "plate.side[e_right]", [("p", 0.0, 10.0, 0.0)],
                                     box(3.0, 4.0, "top"), 28.0))
    groove = slab(120, 30, 20, joint("socket", "plate.side[e_right]", [("p", 0.0, 10.0, 0.0)],
                                     box(3.1, 4.2, "floor"), 28.0, extend=0.2))
    # Along the face of the cut 20 mm of the run, or the 28 of it that lie the
    # other way, and out of the face the joint with 5 mm behind it.
    for whole, deep in ((tongue, 4.0), (groove, 4.2)):
        found = size(cut(whole, "j", most_mm=10.0))
        assert found[0] == pytest.approx(deep + 5, abs=1e-3)
        assert 10.0 in [pytest.approx(length, abs=1e-3) for length in found[1:]]


def test_a_snap_fit_keeps_its_whole_arm() -> None:
    whole = slab(60, 60, 20, hook("s", [("a", 0.0, 0.0), ("z", 20.0, 0.0)]))
    numbers = {"feature": "s", "side_mm": 5.0, "under_mm": 3.0}
    found = size({**whole, "cut": numbers})
    assert found[2] == pytest.approx(LENGTH + LEAD + 3, abs=1e-3)
    # One hook of the two, each by its point.
    assert "s[a].top" in main(rebuild_part({**whole, "cut": numbers}))["names"]
    other = main(rebuild_part({**whole, "cut": {**numbers, "point": "z"}}))
    assert "s[z].top" in other["names"] and "s[a].top" not in other["names"]


def test_a_nut_s_pocket_leaves_most_of_its_screw_hole_out() -> None:
    nut = sized("captive_nut", "n", [("a", 0.0, 0.0)], 3.8, None, nut_flats_mm=5.872,
                nut_depth_mm=2.4)
    found = sorted(size(cut(slab(60, 60, 40, nut), "n")))
    assert found == pytest.approx([2.4 + 3, 5.872 + 10, 5.872 / math.sqrt(3) * 2 + 10], abs=1e-3)


def test_what_a_gap_keeps_apart_is_left_out() -> None:
    # A slot 2 mm wide runs through the part, 3 mm beside the hole: the other
    # side of it lies in the box, and is no part of the block.
    apart = [sketch("cut_line", rect("c", 5.5, -15, 7.5, 40), face="plate.end"),
             extrude("gap", "cut_line", 20.0, "cut", "reverse")]
    whole = slab(60, 60, 20, *apart, hole("h", [("a", 0.0, 0.0)], 5.0, 8.0))
    made = main(rebuild_part(cut(whole, "h")))
    assert made["solids"] == 1
    assert made["bbox_mm"]["max"][0] == pytest.approx(5.5)


def test_a_gear_s_bore_is_tried_with_the_teeth_round_it() -> None:
    wheel = gear(bore={"diameter_mm": 5.05})
    made = main(rebuild_part(cut(part(wheel), "g")))
    assert made["bbox_mm"]["size"] == pytest.approx([15.05, 15.05, 6.0], abs=1e-3)


def test_a_pin_s_hole_is_tried_as_any_hole() -> None:
    whole = slab(60, 60, 20, pin("p", "hole", [("a", 5.0, 5.0)], 4.1, 8.0))
    assert size(cut(whole, "p")) == pytest.approx([14.1, 14.1, 11], abs=1e-3)


def test_a_pin_s_hole_at_an_interface_is_tried_where_it_lies() -> None:
    # The interface's own place in the part, a quarter turn about its middle.
    seat = {"origin_mm": [5.0, 3.0, 25.0], "x": [0.0, 1.0, 0.0], "normal": [0.0, 0.0, 1.0]}
    holes = pin("p", "hole", [("a", 0.0, 0.0), ("b", 12.0, 0.0)], 4.1, 8.0)
    whole = slab(60, 60, 20, {**holes, "seat": seat})
    for point, y in (("a", 3.0), ("b", 15.0)):
        box = main(rebuild_part(cut(whole, "p", point=point)))["bbox_mm"]
        assert box["size"] == pytest.approx([14.1, 14.1, 11], abs=1e-3)
        assert (box["min"][1] + box["max"][1]) / 2 == pytest.approx(y, abs=1e-3)


def test_the_checks_look_at_the_block_alone() -> None:
    # The seat stands under a roof that needs support; the block round it
    # does not.
    roof = [sketch("top", rect("t", -50, -50, 50, 50), offset_mm=60.0), extrude("lid", "top", 5.0, "add"),
            sketch("post", rect("q", -50, -50, -40, 50), offset_mm=30.0), extrude("stand", "post", 30.0, "add")]
    whole = slab(100, 100, 30, roof[2], roof[3], roof[0], roof[1], seat())
    checks = {"checks": {"overhang": HANG}}
    assert check({**whole, **checks})["overhang"]["faces"] == ["lid.start"]
    assert check({**cut(whole, "b"), **checks})["overhang"]["faces"] == []


def test_the_blocks_of_one_plate_lie_where_the_core_says(tmp_path: Path) -> None:
    whole = slab(200, 120, 30, seat(40.0, 10.0), hole("h", [("a", -40.0, 0.0)], 5.0, 8.0))
    folder = project(tmp_path)
    params = on_a_plate(folder,
                        {**cut(whole, "b"), "name": "Seat", "pieces": pieces((50.0, 60.0, 0))},
                        {**cut(whole, "h"), "name": "Hole", "pieces": pieces((90.0, 60.0, 90))})
    result = export_plate(params)
    root = model_root((folder / result["file"]).read_bytes())
    found = {name: (low, high) for name, low, high in boxes(root)}
    assert found["Seat"][0] == pytest.approx([50 - 16.038, 60 - 16.038, 0], abs=1e-3)
    assert found["Hole"][1] == pytest.approx([97.5, 67.5, 11], abs=1e-3)
    assert result["volume_mm3"] == pytest.approx(sum(
        main(rebuild_part(cut(whole, f)))["volume_mm3"] for f in ("b", "h")))
    assert export_plate(params) == result


@pytest.mark.parametrize(("feature", "more", "says"), [
    ("nothing", {}, "there is no feature 'nothing'"),
    ("outline", {}, "nothing of it is left"),
    ("b", {"point": "z"}, "it has no point 'z'"),
])
def test_a_block_of_nothing_is_refused(feature: str, more: dict[str, Any], says: str) -> None:
    with pytest.raises(RebuildError, match=says):
        rebuild_part(cut(slab(60, 60, 20, seat()), feature, **more))


@pytest.mark.parametrize("bad", [
    None, "b", {"feature": "b"}, {"feature": 1, **NUMBERS}, {"feature": "b", **NUMBERS, "side_mm": -1.0},
    {"feature": "b", **NUMBERS, "under_mm": math.inf}, {"feature": "b", **NUMBERS, "most_mm": 0.5},
    {"feature": "b", **NUMBERS, "point": 3}, {"feature": "b", **NUMBERS, "deep_mm": 3.0},
])
def test_the_server_refuses_a_malformed_cut(tmp_path: Path, bad: object) -> None:
    params = {**slab(60, 60, 20, seat()), "cut": bad}
    kernel = ready_kernel()
    checks = {"checks": {"overhang": HANG}}
    entry = {**params, "name": "Seat", "pieces": pieces((50.0, 60.0, 0))}
    for reply in (server.rebuild(1, params, kernel), server.printability(1, {**params, **checks}, kernel),
                  server.export_plate(1, on_a_plate(project(tmp_path), entry), kernel)):
        assert reply["error"]["code"] == server.INVALID_PARAMS

