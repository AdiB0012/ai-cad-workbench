"""`rebuild_part` and `check` with text on a face (ACW-99).

The core sends each letter as outlines round the text's point, drawn by the
rules engine. These tests send plain letters of their own, whose volumes are
known: an L, an O whose middle stays, and an i of two pieces.
"""

from __future__ import annotations

import json
import math
from collections.abc import Sequence
from operator import mul
from pathlib import Path
from typing import Any

import pytest
from test_checks import walls
from test_export import CORE, mesh_volume, no_app_cache, objects, project
from test_holes_patterns import linear, mirror, polar
from test_rebuild import centre, extrude, main, part, plate, rect, sketch, stops

from acw_geometry.checks import check
from acw_geometry.export import export_part
from acw_geometry.query import query
from acw_geometry.rebuild import _upright, planar_frame, rebuild_part, replay
from acw_geometry.sketch import Frame

__all__ = ["no_app_cache"]

# The letters are 5 mm high with strokes 1 mm wide, as an L of 3 mm by 5 mm.
L_MM2 = 3.0 * 1.0 + 1.0 * 4.0
O_MM2 = math.pi * (2.5**2 - 1.5**2)
I_MM2 = 3.0 + math.pi * 0.6**2
PLATE_MM3 = 40.0 * 20.0 * 6.0


def loop(*points: list[float]) -> dict[str, Any]:
    """An outline from its first point through the rest and back: a point is
    a line's end, four numbers an arc's middle and end."""
    first = points[0]
    return {"from_mm": first, "curves": [*points[1:], first]}


def ring(x: float, y: float, r: float, sense: int = 1) -> dict[str, Any]:
    return {"from_mm": [x - r, y],
            "curves": [[x, y - sense * r, x + r, y], [x, y + sense * r, x - r, y]]}


def letter_l(x: float) -> dict[str, Any]:
    outline = loop([x, -2.5], [x + 3, -2.5], [x + 3, -1.5], [x + 1, -1.5], [x + 1, 2.5], [x, 2.5])
    return {"char": "L", "pieces": [{"outline": outline, "holes": []}]}


def letter_o(x: float) -> dict[str, Any]:
    return {"char": "O", "pieces": [{"outline": ring(x + 2.5, 0, 2.5), "holes": [ring(x + 2.5, 0, 1.5, -1)]}]}


def letter_i(x: float) -> dict[str, Any]:
    stem = loop([x, -2.5], [x + 1, -2.5], [x + 1, 0.5], [x, 0.5])
    return {"char": "i", "pieces": [{"outline": stem, "holes": []},
                                    {"outline": ring(x + 0.5, 1.6, 0.6), "holes": []}]}


def text(letters: list[dict[str, Any]], style: str = "engraved", depth: float = 0.6,
         at: tuple[float, float] = (0.0, 0.0), face: str = "plate.end", fid: str = "label",
         expect: str = "one", angle: float = 0.0) -> dict[str, Any]:
    return {"id": fid, "type": "text", "body": "main", "on": {"face": face, "expect": expect},
            "style": style, "depth_mm": depth, "at_mm": list(at), "angle_deg": angle,
            "letters": letters}


WORD = [letter_l(-5.0), letter_o(-1.0), letter_i(5.0)]
WORD_MM2 = L_MM2 + O_MM2 + I_MM2


def test_engraved_letters_are_cut_as_deep_as_the_text_says() -> None:
    result = rebuild_part(part(*plate(), text(WORD)))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 - WORD_MM2 * 0.6)
    assert body["bbox_mm"]["size"] == pytest.approx([40, 20, 6])
    # 6 sides of the L, 1 or 2 of each ring, 4 of the stem; a floor for each
    # piece. What stands in the O is a second piece of the top.
    assert body["names"]["label.floor"] == 4
    assert body["names"]["plate.end"] == 2
    assert result["features"][-1]["faces_made"] == ["label.floor", "label.wall"]


def test_raised_letters_stand_out_of_the_face() -> None:
    result = rebuild_part(part(*plate(), text(WORD, "raised", 0.8)))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + WORD_MM2 * 0.8)
    assert body["bbox_mm"]["size"] == pytest.approx([40, 20, 6.8])
    assert body["solids"] == 1
    assert body["names"]["label.top"] == 4
    assert result["features"][-1]["faces_made"] == ["label.outer", "label.top"]


def floors(params: dict[str, Any], name: str = "label.floor") -> list[tuple[float, float, float]]:
    state, _ = replay(params)
    return sorted(centre(face) for face in state.bodies["main"].names.resolve(name, "all", "t"))


def test_a_text_stands_round_its_point_and_upright_on_every_wall() -> None:
    # The dot of the i lies above its stem on each side of the plate, and to
    # the right of the L as a reader in front of that side sees it.
    word = [letter_l(-3.0), letter_i(1.0)]
    small = [{**w, "pieces": [scaled(p, 0.5) for p in w["pieces"]]} for w in word]
    for side, at, right in [("front", (4.0, 3.0), (1, 0, 0)), ("back", (4.0, -3.0), (-1, 0, 0)),
                            ("right", (4.0, 3.0), (0, 1, 0)), ("left", (4.0, -3.0), (0, -1, 0))]:
        label = text(small, face=f"plate.side[e_{side}]", at=at)
        l, stem, dot = sorted(floors(part(*plate(), label)),
                              key=lambda c: sum(a * b for a, b in zip(c, right, strict=True)) * 10 + c[2])
        along = [sum(a * b for a, b in zip(c, right, strict=True)) for c in (l, stem, dot)]
        assert along[0] < along[1] == pytest.approx(along[2]), side
        assert stem[2] < dot[2], side
    # On the top, up is the second axis.
    _, stem, dot = sorted(floors(part(*plate(), text(word, at=(5.0, 1.0)))))
    assert stem == pytest.approx((6.5, 0.0, 5.4)) and dot == pytest.approx((6.5, 2.6, 5.4))


def leaning(side: str, lean_deg: float, turned: bool) -> dict[str, Any]:
    """A block 40 mm across and 20 mm high. A chamfer 10 mm high along the top
    of its `side`, or along the bottom, leans in or out by `lean_deg`: the
    face `slope.face[a]`. Turned, the block faces between the axes."""
    outline = rect("e", -20, -20, 20, 20)
    if turned:
        for line in outline:
            line["line"] = {end: [(x - y) * math.sqrt(0.5), (x + y) * math.sqrt(0.5)]
                            for end, (x, y) in line["line"].items()}
    cap = "block.end" if lean_deg > 0 else "block.start"
    wall = f"block.side[e_{side}]"
    slope = {"id": "slope", "type": "chamfer", "body": "main", "distance_mm": 10.0,
             "distance2_mm": 10.0 * math.tan(math.radians(abs(lean_deg))),
             "edges": [{"id": "a", "edge": [wall, cap], "expect": "one"}]}
    return part(sketch("s", outline), extrude("block", "s", 20.0), slope)


@pytest.mark.parametrize("turned", [False, True])
@pytest.mark.parametrize("lean_deg", [-45.0, -20.0, 0.06, 11.0, 45.0])
def test_a_text_stands_upright_on_a_wall_that_leans(lean_deg: float, turned: bool) -> None:
    word = [letter_l(-3.0), letter_i(1.0)]
    small = [{**w, "pieces": [scaled(p, 0.5) for p in w["pieces"]]} for w in word]
    lean = math.radians(lean_deg)
    for i, side in enumerate(("front", "right", "back", "left")):
        block = leaning(side, lean_deg, turned)
        state, _ = replay(block)
        walls = state.bodies["main"].names.resolve("slope.face[a]", "one", "t")
        frame, middle = planar_frame(walls, "t", "slope.face[a]"), centre(walls[0])
        off = [m - o for m, o in zip(middle, frame.origin, strict=True)]
        at = (dot(off, frame.x), dot(off, frame.y))
        # Along the wall as a reader in front of it sees it, and up it.
        way = math.radians(90 * i + 45 * turned)
        along = (math.cos(way), math.sin(way), 0.0)
        up = (-math.sin(way) * math.sin(lean), math.cos(way) * math.sin(lean), math.cos(lean))
        label = text(small, face="slope.face[a]", at=at)
        spots = floors({**block, "features": [*block["features"], label]})
        seen = sorted((dot(spot, along) - dot(middle, along), dot(spot, up) - dot(middle, up))
                      for spot in spots)
        # The L lies left of the i, whose dot stands above its stem.
        assert seen[0] == pytest.approx((-7.25 / 7, -2 / 7), abs=2e-3), (side, seen)
        stem, point = sorted(seen[1:], key=lambda p: p[1])
        assert stem == pytest.approx((0.75, -0.5), abs=2e-3), (side, seen)
        assert point == pytest.approx((0.75, 0.8), abs=2e-3), (side, seen)


def dot(a: Sequence[float], b: Sequence[float]) -> float:
    return sum(map(mul, a, b))


def test_a_text_on_a_top_that_slopes_a_little_reads_as_on_a_level_one() -> None:
    # A top that slopes by 3 degrees toward any side is no wall: the text runs
    # along X on it, as it does before somebody tilts the top.
    for slope in ((0.0, 0.0), (3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)):
        a, b = (math.tan(math.radians(s)) for s in slope)
        n = [v / math.sqrt(1 + a * a + b * b) for v in (a, b, 1.0)]
        x = [v / math.hypot(1.0, a) for v in (1.0, 0.0, -a)]
        y = [n[1] * x[2] - n[2] * x[1], n[2] * x[0] - n[0] * x[2], n[0] * x[1] - n[1] * x[0]]
        frame = Frame((0.0, 0.0, 5.0), tuple(x), tuple(y), tuple(n))  # type: ignore[arg-type]
        drawn = _upright(frame, [0.0, 0.0])
        assert (drawn.x, drawn.y, drawn.normal) == (frame.x, frame.y, frame.normal), slope


def scaled(piece: dict[str, Any], by: float) -> dict[str, Any]:
    def one(outline: dict[str, Any]) -> dict[str, Any]:
        return {"from_mm": [v * by for v in outline["from_mm"]],
                "curves": [[v * by for v in curve] for curve in outline["curves"]]}

    return {"outline": one(piece["outline"]), "holes": [one(h) for h in piece["holes"]]}


def test_text_longer_than_its_face_says_how_long_both_are() -> None:
    word = [letter_l(-24.0), letter_o(-3.0), letter_o(19.0)]
    stopped = stops(part(*plate(), text(word)))
    assert (stopped.code, stopped.feature, stopped.reference) == ("INVALID_INPUT", "label", "plate.end")
    assert "the text 'label' is 48 mm wide and 5 mm high, and its face only 40 mm by 20 mm" in stopped.detail
    assert "make the text smaller or shorter, or turn it" in stopped.detail
    # A quarter turn is measured along the text.
    high = [{**letter_o(-2.5), "pieces": [scaled(letter_o(-2.5)["pieces"][0], 4.4)]}]
    turned = stops(part(*plate(), text(high, angle=90.0)))
    assert "its face only 20 mm by 40 mm along it" in turned.detail


def test_a_letter_past_an_edge_or_over_a_hole_is_named() -> None:
    past = stops(part(*plate(), text(WORD, at=(14.0, 0.0))))
    assert past.code == "INVALID_INPUT"
    assert "its letter 'i' reaches past the edge of its face or over a hole in it" in past.detail
    drilled = [sketch("s", [{"id": "c", "circle": {"centre_mm": [-1.5, -1.5], "d_mm": 4.0}}],
                      face="plate.end"), extrude("bore", "s", 6.0, "cut", "reverse")]
    for style in ("engraved", "raised"):
        over = stops(part(*plate(), *drilled, text(WORD, style)))
        assert "its letters 'L', 'O' reach past the edge" in over.detail


def test_a_text_deeper_than_the_part_is_refused() -> None:
    for depth in (6.0, 7.5):
        stopped = stops(part(*plate(), text(WORD, depth=depth)))
        assert (stopped.code, stopped.feature) == ("INVALID_INPUT", "label")
        assert "the part is thinner there than the text is deep" in stopped.detail
    # Raised text may be as high as anyone likes.
    assert main(rebuild_part(part(*plate(), text(WORD, "raised", 7.5))))["solids"] == 1


def test_a_pattern_copies_text_with_its_names() -> None:
    l_only = text([letter_l(-1.5)], at=(-15.0, 0.0))
    params = part(*plate(), l_only, linear("row", ["label"], 3, 10.0))
    result = rebuild_part(params)
    assert main(result)["volume_mm3"] == pytest.approx(PLATE_MM3 - 3 * L_MM2 * 0.6)
    assert main(result)["names"]["row[2]/label.floor"] == 1
    # A copy of a copy, and a copy that is turned.
    twice = part(*plate(), l_only, linear("row", ["label"], 2, 8.0),
                 linear("grid", ["row"], 2, 16.0, {"axis": "X"}))
    assert main(rebuild_part(twice))["names"]["grid[1]/row[1]/label.wall"] == 6
    round_z = part(*plate(), l_only, polar("round", ["label"], 2, 180.0))
    assert main(rebuild_part(round_z))["volume_mm3"] == pytest.approx(PLATE_MM3 - 2 * L_MM2 * 0.6)


@pytest.mark.parametrize("style", ["engraved", "raised"])
def test_a_copy_of_a_text_must_lie_on_the_part_like_the_text(style: str) -> None:
    label = text([letter_l(-1.5)], style, at=(-15.0, 0.0))
    # The second copy hangs over the plate's edge.
    past = stops(part(*plate(), label, linear("row", ["label"], 3, 17.0)))
    assert (past.code, past.feature) == ("INVALID_INPUT", "row")
    assert "copy row[2] of the text 'label'" in past.detail
    assert "past the edge of its face or over a hole in it" in past.detail
    # No face of the plate looks that way there.
    off = stops(part(*plate(), label, linear("row", ["label"], 2, 3.0, {"axis": "Z"})))
    assert "copy row[1] of the text 'label' lands outside every face of body 'main'" in off.detail


def test_a_mirror_image_of_a_text_is_refused() -> None:
    label = text([letter_l(-1.5)], at=(-15.0, 0.0))
    for of in ("label", "row"):
        stopped = stops(part(*plate(), label, linear("row", ["label"], 2, 5.0),
                             mirror("m", [of], {"plane": "YZ"})))
        assert (stopped.code, stopped.feature) == ("INVALID_INPUT", "m")
        assert "nobody could read the mirror image of the text 'label'" in stopped.detail


def test_a_text_the_core_would_not_send_is_refused() -> None:
    assert "a text is engraved or raised, not 'printed'" in stops(
        part(*plate(), text(WORD, "printed"))).detail
    assert "the text has no letters" in stops(part(*plate(), text([]))).detail


def test_text_on_a_split_face_takes_its_pieces_together() -> None:
    slit = [sketch("s", rect("w", -1, -10, 1, 10), face="plate.end"),
            extrude("slit", "s", 2.0, "cut", "reverse")]
    label = text([letter_l(-1.5)], at=(-10.0, 0.0))
    assert stops(part(*plate(), *slit, label)).code == "REF_AMBIGUOUS"
    both = text([letter_l(-1.5)], at=(-10.0, 0.0), expect="all")
    assert main(rebuild_part(part(*plate(), *slit, both)))["names"]["label.floor"] == 1
    across = stops(part(*plate(), *slit, text([letter_l(-1.5)], expect="all")))
    assert "its letter 'L' reaches" in across.detail


# ---- Checks ----------------------------------------------------------------


def test_a_stroke_or_a_gap_between_letters_is_no_wall() -> None:
    # Strokes of 0.5 mm, 0.5 mm apart: the text's own check measures them.
    fine = [{"char": "l", "pieces": [{"outline": loop([x, -2.5], [x + 0.5, -2.5], [x + 0.5, 2.5],
                                                      [x, 2.5]), "holes": []}]} for x in (0.0, 1.0)]
    for style in ("engraved", "raised"):
        answer = walls([*plate(), text(fine, style)])
        assert answer["min_wall"]["faces"] == [], style
        copied = walls([*plate(), text(fine, style, at=(-10.0, 0.0)), linear("row", ["label"], 2, 10.0)])
        assert copied["min_wall"]["faces"] == [], style
    # What is left between a letter and the plate's edge is a wall.
    near = walls([*plate(), text(fine, at=(18.0, 0.0))])
    assert near["min_wall"]["thinnest_mm"] == pytest.approx(0.5)
    assert near["min_wall"]["faces"] == ["label.wall", "plate.side[e_right]"]


def test_what_is_left_behind_an_engraved_wall_is_a_wall() -> None:
    thin = [sketch("s", rect("e", -20, -0.6, 20, 0.6)), extrude("plate", "s", 20.0)]
    answer = walls([*thin, text([letter_l(-1.5)], face="plate.side[e_front]", at=(0.0, 10.0))])
    assert answer["min_wall"]["thinnest_mm"] == pytest.approx(0.6)
    assert answer["min_wall"]["faces"] == ["label.floor", "plate.side[e_back]"]


HANG = {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08}


@pytest.mark.parametrize("style", ["engraved", "raised"])
@pytest.mark.parametrize(("side", "at"), [("e_front", (0.0, 3.0)), ("e_back", (0.0, -3.0))])
def test_text_on_a_wall_prints_without_support(style: str, side: str, at: tuple[float, float]) -> None:
    small = [{**w, "pieces": [scaled(p, 0.8) for p in w["pieces"]]} for w in WORD]
    params = part(*plate(), text(small, style, face=f"plate.side[{side}]", at=at))
    params["checks"] = {
        "overhang": HANG, "bridge": {**HANG, "max_span_mm": 10.0}, "island": {"min_gap_mm": 0.08},
        "horizontal_hole": {**HANG, "max_d_mm": 6.35}, "sharp_corner": {"load": "Z", "max_turn_deg": 45.0},
    }
    answer = check(params)
    assert {name: answer[name]["faces"] for name in params["checks"]} == dict.fromkeys(params["checks"], [])
    assert answer["island"]["count"] == answer["sharp_corner"]["count"] == 0
    # Letters deeper than two lines hang over like anything else, turned or
    # not.
    deep = part(*plate(), text(small, style, 1.0, face=f"plate.side[{side}]", at=at))
    deep["checks"] = {"overhang": HANG}
    assert check(deep)["overhang"]["angle_deg"] == pytest.approx(90.0)
    assert check(deep)["overhang"]["faces"] == [f"label.{'wall' if style == 'engraved' else 'outer'}"]


def test_text_on_top_prints_without_support_when_the_part_stands_on_its_side() -> None:
    params = part(*plate(), text(WORD, at=(0.0, 0.0)))
    params["orientation"] = {"up": "+Y"}
    params["checks"] = {"overhang": HANG}
    assert check(params)["overhang"]["faces"] == []
    # The same limits decide how much support each way of lying takes.
    limits = {"what": "orientations", **HANG, "max_d_mm": 6.35, "max_span_mm": 10.0}
    for depth, needed in [(0.6, False), (1.0, True)]:
        ways = query({**part(*plate(), text(WORD, "raised", depth)), "measure": limits})
        upright = next(w for w in ways["orientations"] if w.get("axis") == "+Y")
        assert (upright["support_mm3"] > 0.0) is needed, depth


def test_the_letters_that_tell_mirrored_parts_apart_are_in_the_3mf(tmp_path: Path) -> None:
    # The golden skids are mirror images but for the L and the R, 0.6 mm deep
    # in letters of 6 mm.
    golden = Path(__file__).resolve().parents[2] / "golden" / "text" / "requests"
    folder = project(tmp_path)
    floors = {}
    for side in ("left", "right"):
        request = json.loads((golden / f"skid_{side}.json").read_text(encoding="utf-8"))
        file = export_part({**request, "format": "3mf", "out_dir": str(folder)})
        (body,) = objects((folder / file["file"]).read_bytes())
        # A closed body: its triangles enclose the volume without the letter.
        blank = {**request, "features": request["features"][:-1]}
        want = main(rebuild_part(blank))["volume_mm3"] - file["bodies"]["main"]["volume_mm3"]
        assert want > 1.0
        assert mesh_volume(body) == pytest.approx(file["bodies"]["main"]["volume_mm3"], rel=1e-4)
        # Its floor lies 0.6 mm under the top of the 5 mm plate.
        at = [v for v in body.iter(f"{CORE}vertex") if float(v.get("z") or 0) == pytest.approx(4.4)]
        long = [float(v.get("x") or 0) for v in at]
        high = [float(v.get("y") or 0) for v in at]
        # The R's round bowl rises a little above a capital's flat top.
        assert max(high) - min(high) == pytest.approx(6.0, abs=0.1)
        middle = (max(long) + min(long)) / 2, (max(high) + min(high)) / 2
        assert middle == pytest.approx((20.0, 15.0 if side == "left" else -15.0), abs=0.1)
        floors[side] = len(at)
    # An R has curves and a closed bowl, and an L neither.
    assert floors["right"] > 2 * floors["left"]
