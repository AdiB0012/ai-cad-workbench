"""How a part lies on the plate, and the ways to lay it down (F-506)."""

from __future__ import annotations

import json
import math
import struct
from pathlib import Path
from typing import Any

import pytest

from acw_geometry import cache
from acw_geometry.checks import check
from acw_geometry.export import export_part
from acw_geometry.facets import triangles
from acw_geometry.orient import AXES, laid, orientation_request, orientations_request
from acw_geometry.query import QueryError, query
from acw_geometry.rebuild import rebuild_part, replay
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, export, printability, rebuild
from test_checks import HANG, ledge, outline, widening
from test_rebuild import extrude, part, plate, rect, sketch
from test_roofs import hook

# What a query for the ways to lay a part down asks.
WAYS = {"what": "orientations", **HANG, "max_d_mm": 6.35, "max_span_mm": 10.0}

LIMITS = {"overhang": HANG, "min_wall": {"min_mm": 0.8, "max_lean_deg": 45.0}}


def lying(features: list[dict[str, Any]], **orientation: str) -> dict[str, Any]:
    return {**part(*features), "orientation": orientation}


def ways(features: list[dict[str, Any]], **face: str) -> dict[str, Any]:
    params = part(*features)
    params["measure"] = {**WAYS, **face}
    return query(params)


def way(answer: dict[str, Any], up: str) -> dict[str, Any]:
    found: dict[str, Any] = next(w for w in answer["orientations"] if w.get("axis") == up)
    return found


def wing() -> list[dict[str, Any]]:
    """A cambered wing section 40 mm deep, extruded 120 mm along -Y."""
    n = 12
    upper = [(20.0 * (1 - math.cos(math.pi * i / n)), 5.0 * math.sin(math.pi * i / n)) for i in range(n + 1)]
    lower = [(x, z / 5.0) for x, z in reversed(upper[1:-1])]
    return [sketch("s", outline("e", [*upper, *lower]), plane="XZ"),
            extrude("wing", "s", 120.0)]


def box_of(features: list[dict[str, Any]], **orientation: str) -> dict[str, Any]:
    result: dict[str, Any] = rebuild_part(lying(features, **orientation))["orientation"]
    return result


def test_a_face_or_an_axis_says_how_the_part_lies() -> None:
    plain = rebuild_part(part(*plate()))
    assert "orientation" not in plain
    # The 40 × 20 × 6 mm plate on its left side stands 40 mm high.
    side = rebuild_part(lying(plate(), face="plate.side[e_left]"))
    assert side["orientation"]["up"] == [1.0, 0.0, 0.0]
    assert side["orientation"]["bbox_mm"]["size"] == pytest.approx([6.0, 20.0, 40.0])
    # The model never turns: its bodies are described as modeled.
    assert side["bodies"] == plain["bodies"]
    assert box_of(plate(), up="+X") == side["orientation"]
    assert box_of(plate(), up="-Z")["up"] == [0.0, 0.0, -1.0]
    assert box_of(plate(), up="-Z")["bbox_mm"]["size"] == pytest.approx([40.0, 20.0, 6.0])


@pytest.mark.parametrize("up", list(AXES))
def test_every_axis_turns_the_part_as_one_with_its_names(up: str) -> None:
    state, _ = replay(part(*ledge()))
    before = state.bodies["main"]
    after = laid(state, {"up": up})["main"]
    assert after.names.counts() == before.names.counts()
    points, tris = triangles(after.shape)
    assert len(tris) > 0
    # The direction that was `up` now points along +Z: the box's height is
    # the part's size along it.
    size = {"X": 60.0, "Y": 20.0, "Z": 10.0}[up[1]]
    assert max(p[2] for p in points) - min(p[2] for p in points) == pytest.approx(size)


def test_a_leaning_face_lies_flat_on_the_plate() -> None:
    features = widening(30.0)
    got = box_of(features, face="bar.side[e1]")
    assert got["up"] == pytest.approx([-math.cos(math.radians(30)), 0.0, math.sin(math.radians(30))])
    params = lying(features, face="bar.side[e1]")
    params["checks"] = {"overhang": {**HANG, "max_deg": 25.0}}
    # The face that lay at 30 degrees is on the plate, so it overhangs no more.
    assert "bar.side[e1]" not in check(params)["overhang"]["faces"]


def test_a_check_measures_the_part_as_it_lies() -> None:
    # As modeled the slab juts out 10 mm over nothing; upside down it lies
    # on the plate.
    params = part(*ledge())
    params["checks"] = LIMITS
    assert check(params)["overhang"]["faces"] == ["slab.start"]
    down = lying(ledge(), face="slab.end")
    down["checks"] = LIMITS
    answer = check(down)
    assert answer["overhang"] == {"angle_deg": 0.0, "faces": [], "unnamed": 0}
    # On its long side, the 4 mm slab is a wall, and names stay names.
    side = lying(ledge(), up="+Y")
    side["checks"] = {"min_wall": {"min_mm": 5.0, "max_lean_deg": 45.0}}
    thin = check(side)["min_wall"]
    assert thin["thinnest_mm"] == pytest.approx(4.0)
    assert thin["faces"] == ["slab.end", "slab.start"]


def test_a_wing_section_stands_on_its_end_without_an_overhang() -> None:
    lying_down = part(*wing())
    lying_down["checks"] = {"overhang": HANG}
    assert check(lying_down)["overhang"]["angle_deg"] > 80.0
    standing = lying(wing(), face="wing.end")
    standing["checks"] = LIMITS
    assert check(standing)["overhang"] == {"angle_deg": 0.0, "faces": [], "unnamed": 0}
    found = ways(wing())
    end = way(found, "+Y")
    assert end["face"] == "wing.end"
    assert end["support_mm3"] == 0.0
    assert end["overhang_deg"] == 0.0
    assert end["rough_share"] == 0.0
    assert end["size_mm"][2] == pytest.approx(120.0)
    flat = way(found, "+Z")
    assert flat["support_mm3"] > 0.0
    assert flat["rough_share"] > 0.5
    assert flat["contact_mm2"] == 0.0


def test_an_export_holds_the_part_as_it_lies(tmp_path: Path) -> None:
    cache.set_app_cache(str(tmp_path))
    out = tmp_path / ".cache" / "export"
    params = lying(plate(), face="plate.side[e_left]")
    params |= {"format": "stl", "out_dir": str(out)}
    turned = export_part(params)
    data = (out / turned["file"]).read_bytes()
    triangle = [data[84 + 50 * i:134 + 50 * i] for i in range(turned["triangles"])]
    heights = [struct.unpack("<12f", t[:48])[k] for t in triangle for k in (5, 8, 11)]
    assert max(heights) - min(heights) == pytest.approx(40.0)
    plain = export_part({**part(*plate()), "format": "stl", "out_dir": str(out)})
    assert plain["file"] != turned["file"]
    # Turning a part changes none of its measures.
    assert plain["bodies"]["main"] == turned["bodies"]["main"]


@pytest.mark.parametrize(("features", "face", "code", "why"), [
    (plate(), "plate.top", "REF_NOT_FOUND", "no feature made a face with this name"),
    ([sketch("s", [{"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 10}}]), extrude("rod", "s", 20.0)], "rod.side[c]",
     "INVALID_INPUT", "it is not flat"),
    (ledge(), "plate.side[e_left]", "INVALID_INPUT", "the part reaches 10.00 mm past it"),
])
def test_a_part_that_cannot_lie_on_its_face_says_why(
        features: list[dict[str, Any]], face: str, code: str, why: str) -> None:
    lost = box_of(features, face=face)["lost"]
    assert lost["code"] == code
    assert lost["reference"] == face
    assert why in lost["message"]
    # A check and an export of it stop with the same reason.
    params = lying(features, face=face)
    params["checks"] = LIMITS
    with pytest.raises(QueryError) as stopped:
        check(params)
    assert (stopped.value.code, stopped.value.reference) == (code, face)


def test_a_face_an_edit_took_away_is_lost_and_named() -> None:
    # A cut over the whole left end takes its face away.
    cut = [*plate(), sketch("c", rect("c", -30, -20, -10, 20), offset_mm=6.0),
           extrude("cut", "c", 6.0, operation="cut", direction="reverse")]
    lost = box_of(cut, face="plate.side[e_left]")["lost"]
    assert lost["code"] == "REF_NOT_FOUND"
    assert "removed by feature 'cut'" in lost["message"]


def test_a_part_without_a_body_has_no_box_and_cannot_be_laid_down() -> None:
    alone = rebuild_part(lying([sketch("s", rect("e", 0, 0, 5, 5))], up="+X"))
    assert alone["orientation"] == {"up": [1.0, 0.0, 0.0]}
    params = part(sketch("s", rect("e", 0, 0, 5, 5)))
    params["measure"] = WAYS
    with pytest.raises(QueryError, match="no body to lay down"):
        query(params)


def test_the_ways_are_the_six_axes_and_the_faces_that_can_carry_the_part() -> None:
    answer = ways(widening(30.0))
    assert [w.get("axis") for w in answer["orientations"][:6]] == list(AXES)
    # The leaning side is the only other one.
    assert [w["face"] for w in answer["orientations"][6:]] == ["bar.side[e1]"]
    assert answer["volume_mm3"] == pytest.approx(4.0 * (100.0 + 50.0 * math.tan(math.radians(30))))
    # A face the part reaches past is no way to lay it down.
    assert all(w.get("face") != "plate.side[e_left]" for w in ways(ledge())["orientations"])
    # What a way measures is what the part does when it lies that way.
    for w in ways(ledge())["orientations"]:
        params = lying(ledge(), up=w["axis"])
        params["checks"] = {"overhang": HANG}
        assert w["overhang_deg"] == pytest.approx(check(params)["overhang"]["angle_deg"], abs=1e-5)
        assert w["size_mm"] == pytest.approx(box_of(ledge(), up=w["axis"])["bbox_mm"]["size"])


def test_a_long_way_says_how_far_the_part_reaches() -> None:
    # ACW-281: 120 mm long, 20 mm wide and 10 mm high, so it is short on its end.
    bar = [sketch("s", rect("e", 0, 0, 120, 20)), extrude("bar", "s", 10.0)]
    found = {w["axis"]: w for w in ways(bar)["orientations"] if "axis" in w}
    assert {axis for axis, w in found.items() if "reach_mm" in w} == {"+Y", "-Y", "+Z", "-Z"}
    # It is what the part says of itself once it lies like that.
    for axis in ("+Y", "-Z"):
        assert found[axis]["reach_mm"] == pytest.approx(rebuild_part(lying(bar, up=axis))["reach_mm"], abs=1e-4)


def test_support_is_the_volume_under_what_overhangs() -> None:
    answer = ways(ledge())
    # As modeled: 10 × 20 × 6 mm under the slab on either side.
    up = way(answer, "+Z")
    assert up["support_mm3"] == pytest.approx(2400.0, rel=0.005)
    assert up["contact_mm2"] == pytest.approx(800.0)
    assert up["face"] == "plate.start"
    # Two of the part's 3760 mm² of surface print on supports.
    assert up["rough_share"] == pytest.approx(400.0 / 3760.0, abs=1e-5)
    # On its end the slab carries the plate: from the plate's end down to
    # the printer's plate, 10 mm by its 6 × 20 mm.
    assert way(answer, "+X")["support_mm3"] == pytest.approx(1200.0, rel=0.005)
    assert way(answer, "-Z")["support_mm3"] == 0.0


def test_the_foot_is_as_wide_as_the_contact_at_its_narrowest() -> None:
    # The 40 × 20 mm base, and on its end the slab's 20 × 4 mm.
    answer = ways(ledge())
    assert way(answer, "+Z")["foot_mm"] == pytest.approx(20.0)
    assert way(answer, "+X")["contact_mm2"] == pytest.approx(80.0)
    assert way(answer, "+X")["foot_mm"] == pytest.approx(4.0)
    # A disc tips as a square a little narrower does: the roots of 12 and 16.
    disc = [sketch("s", [{"id": "c", "circle": {"centre_mm": [7, 3], "d_mm": 10}}]),
            extrude("disc", "s", 4.0)]
    assert way(ways(disc), "+Z")["foot_mm"] == pytest.approx(10.0 * math.sqrt(12.0 / 16.0))
    # Two feet of 5 × 20 mm, 30 mm apart between them: their narrow side is
    # the 20 mm along both, not the 5 mm of one.
    bridge = [sketch("s", rect("e", 0, 0, 40, 20)), extrude("block", "s", 20.0),
              sketch("g", rect("g", 5, -5, 35, 10), plane="XZ", offset_mm=-25.0),
              extrude("gap", "g", 30.0, operation="cut")]
    feet = way(ways(bridge), "+Z")
    assert feet["contact_mm2"] == pytest.approx(200.0)
    assert feet["foot_mm"] == pytest.approx(20.0)


def test_a_foot_that_lies_across_the_axes_is_as_wide() -> None:
    # A side that leans 30 degrees, 4 mm deep and 10 / cos 30 long.
    leaning = [w for w in ways(widening(30.0))["orientations"] if "axis" not in w]
    assert any(w["foot_mm"] == pytest.approx(4.0) and
               w["contact_mm2"] == pytest.approx(40.0 / math.cos(math.radians(30)))
               for w in leaning)


def tunnel(wide: float) -> list[dict[str, Any]]:
    """A 20 mm cube with a hole `wide` across and 10 mm high through it along
    X, its floor 5 mm up."""
    return [sketch("s", rect("e", 0, 0, 20, 20)), extrude("cube", "s", 20.0),
            sketch("h", rect("w", 10 - wide / 2, 5, 10 + wide / 2, 15), plane="YZ"),
            extrude("hole", "h", 20.0, operation="cut")]


def test_support_inside_the_part_ends_on_the_part() -> None:
    # The support fills the hole, not the 5 mm under it.
    assert way(ways(tunnel(12)), "+Z")["support_mm3"] == pytest.approx(2400.0, rel=0.01)


def test_what_prints_by_itself_takes_no_support() -> None:
    # A roof bridged over 10 mm, and one over 12 mm that is not.
    bridged, long = (way(ways(tunnel(wide)), "+Z") for wide in (10, 12))
    assert (bridged["support_mm3"], bridged["overhang_deg"]) == (0.0, 0.0)
    # Its lines sag a little all the same: it counts as rough, 200 of the
    # part's 3000 mm².
    assert bridged["rough_share"] == pytest.approx(200.0 / 3000.0, abs=1e-5)
    assert long["overhang_deg"] == pytest.approx(90.0)
    # A 6 mm hole on its side, and one of 13 mm.
    small, wide = (way(ways([*plate(), sketch("b", rect("b", -20, -10, 20, 10), offset_mm=6.0),
                             extrude("block", "b", 20.0, operation="add"),
                             sketch("h", [{"id": "h", "circle": {"centre_mm": [0, 15], "d_mm": d}}],
                                    plane="XZ", offset_mm=-50.0),
                             extrude("bore", "h", 100.0, operation="cut")]), "+Z") for d in (6, 13))
    assert (small["support_mm3"], small["overhang_deg"]) == (0.0, 0.0)
    assert wide["support_mm3"] > 100.0
    assert wide["overhang_deg"] == pytest.approx(90.0, abs=1e-5)


def test_the_steps_of_a_leaning_side_count_by_how_far_it_leans() -> None:
    # The side leans 30 degrees from the vertical: its steps are half a
    # layer high, so half its area counts.
    side = way(ways(widening(30.0)), "+Z")
    area = 2 * (100.0 + 50.0 * math.tan(math.radians(30))) + 4.0 * (
        10.0 + 10.0 + 10.0 / math.cos(math.radians(30)) + 10.0 + 10.0 * math.tan(math.radians(30)))
    assert side["rough_share"] == pytest.approx(
        0.5 * 4.0 * 10.0 / math.cos(math.radians(30)) / area, abs=1e-6)


def test_a_face_that_is_not_among_the_largest_is_measured_when_asked() -> None:
    # A bar with 30 equal sides has more faces than the answer lists.
    sides = 30
    rim = [(20.0 * math.cos(2 * math.pi * i / sides), 20.0 * math.sin(2 * math.pi * i / sides))
           for i in range(sides)]
    prism = [sketch("s", outline("e", rim)), extrude("bar", "s", 40.0)]
    names = [face["name"] for face in query({**part(*prism), "measure": {"what": "faces"}})["faces"]]
    listed = {way.get("face") for way in ways(prism)["orientations"]}
    left_out = [name for name in names if name not in listed]
    assert left_out
    [on_it] = ways(prism, face=left_out[0])["orientations"]
    assert on_it["face"] == left_out[0]
    # It is the way the part lies in when it is laid on that face.
    lies = box_of(prism, face=left_out[0])
    assert on_it["up"] == pytest.approx(lies["up"], abs=1e-6)
    assert on_it["size_mm"] == pytest.approx(lies["bbox_mm"]["size"], abs=1e-5)


def test_one_way_is_measured_as_it_is_among_all() -> None:
    for features in (wing(), ledge()):
        for among in ways(features)["orientations"]:
            if "face" in among:
                assert ways(features, face=among["face"])["orientations"] == [among]


def test_a_way_on_a_face_that_cannot_carry_the_part_says_why() -> None:
    with pytest.raises(QueryError) as stopped:
        ways(ledge(), face="plate.side[e_left]")
    assert (stopped.value.code, stopped.value.reference) == ("INVALID_INPUT", "plate.side[e_left]")


def test_the_answer_is_the_same_each_time() -> None:
    first = json.dumps(ways(wing()), sort_keys=True)
    assert all(json.dumps(ways(wing()), sort_keys=True) == first for _ in range(2))


@pytest.mark.parametrize("spec", [
    {}, {"face": 3}, {"up": "Z"}, {"face": "a", "up": "+X"}, "face", {"up": None}, {"up": []}, {"up": {}}])
def test_an_orientation_that_is_none_is_refused(spec: Any) -> None:
    assert "orientation is" in (orientation_request(spec) or "")
    kernel = Kernel()
    kernel._load()  # noqa: SLF001 - as the server does at its start
    params = {**part(*plate()), "orientation": spec}
    assert rebuild(1, params, kernel)["error"]["code"] == INVALID_PARAMS
    assert printability(1, {**params, "checks": LIMITS}, kernel)["error"]["code"] == INVALID_PARAMS


def test_the_server_says_why_a_part_cannot_be_exported_as_it_lies(tmp_path: Path) -> None:
    cache.set_app_cache(str(tmp_path))
    kernel = Kernel()
    kernel._load()  # noqa: SLF001 - as the server does at its start
    params = {**lying(plate(), face="plate.top"), "format": "step",
              "out_dir": str(tmp_path / ".cache" / "export")}
    reply = export(1, params, kernel)
    assert reply["error"]["code"] == REBUILD_FAILED
    assert reply["error"]["data"] == {
        "code": "REF_NOT_FOUND", "feature": None, "reference": "plate.top",
        "message": "no feature made a face with this name"}


@pytest.mark.parametrize("spec", [
    {"what": "orientations"}, {"what": "orientations", "max_deg": 45}, {**WAYS, "max_deg": 0},
    {**WAYS, "max_deg": 90}, {**WAYS, "max_deg": True}, {**WAYS, "max_span_mm": -1},
    {**WAYS, "refs": []}, {**WAYS, "face": 3}, {"what": "orientations", "face": "a.b"}])
def test_a_query_for_ways_takes_only_its_limits(spec: dict[str, Any]) -> None:
    assert orientations_request(spec) is not None


def test_a_hook_takes_support_where_it_starts() -> None:
    # Its underside leans 45 degrees, but its tip starts in mid-air (F-504).
    answer = ways(hook())
    # Under the 3 mm the hook sticks out, up to 9 to 12 mm, 20 mm deep.
    assert way(answer, "+Z")["support_mm3"] == pytest.approx(3 * 20 * 10.5, rel=0.01)
    assert way(answer, "+Z")["overhang_deg"] == pytest.approx(45.0)
    assert way(answer, "-Z")["support_mm3"] == 0.0
