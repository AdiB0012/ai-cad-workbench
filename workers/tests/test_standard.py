"""Standard parts (F-401): each generator's shape against its closed form,
where a part stands, its face names, and that it stays out of the bodies."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.gp import gp_Vec
from test_export import project
from test_holes_patterns import hole, linear, mirror, point, polar
from test_query import face, measured, refused
from test_rebuild import centre, extrude, main, part, plate, rect, sketch
from test_rebuild import stops as stops_with

from acw_geometry.errors import RebuildError
from acw_geometry.export import export_part
from acw_geometry.query import check, query
from acw_geometry.rebuild import measure, rebuild_part, replay
from acw_geometry.standard import generate

M3 = {"d_mm": 3.0, "length_mm": 10.0, "head_d_mm": 5.5, "head_h_mm": 3.0, "hex_mm": 2.5,
      "hex_depth_mm": 1.3}
M3_BUTTON = {**M3, "head_d_mm": 5.7, "head_h_mm": 1.65, "hex_mm": 2.0, "hex_depth_mm": 1.04}
M3_COUNTERSUNK = {**M3, "head_d_mm": 6.72, "head_h_mm": 1.86, "hex_mm": 2.0, "hex_depth_mm": 1.1}
M3_NUT = {"d_mm": 3.0, "flats_mm": 5.5, "height_mm": 2.4}
M3_INSERT = {"d_mm": 3.0, "outer_d_mm": 4.6, "length_mm": 5.7}
B608 = {"bore_d_mm": 8.0, "outer_d_mm": 22.0, "width_mm": 7.0, "chamfer_mm": 0.3}

HEAD = {"top": 1, "socket": 7, "head": 1, "under": 1, "shank": 1, "bottom": 1}

Point = tuple[str, float, float]


def standard(fid: str, kind: str, nominal: dict[str, float], at: list[Point] | dict[str, str],
             on: dict[str, Any] | None = None, **more: Any) -> dict[str, Any]:
    """A resolved `standard_part` feature, at points (id, u, v) or at a
    `{"sketch"}` or a `{"hole"}`."""
    where = at if isinstance(at, dict) else {
        "points": [{"id": pid, "at_mm": [u, v]} for pid, u, v in at]}
    return {"id": fid, "type": "standard_part", "kind": kind,
            **({"style": "socket_head"} if kind == "screw" else {}),
            "on": on or {"plane": "XY", "offset_mm": 0.0}, "offset_mm": 0.0, "reverse": False,
            "nominal": nominal, **where, **more}


def stops(*features: dict[str, Any]) -> RebuildError:
    return stops_with(part(*features))


def ring(outer_d: float, inner_d: float, height: float) -> float:
    return math.pi / 4 * (outer_d**2 - inner_d**2) * height


def socket(n: dict[str, float]) -> float:
    return math.sqrt(3) / 2 * n["hex_mm"]**2 * n["hex_depth_mm"]


def zone(r1: float, r2: float, height: float) -> float:
    """The volume between two parallel cuts of a sphere, of radii r1 and r2."""
    return math.pi * height / 6 * (3 * r1**2 + 3 * r2**2 + height**2)


def cone(r1: float, r2: float, height: float) -> float:
    return math.pi * height / 3 * (r1**2 + r1 * r2 + r2**2)


# ---- Each generator --------------------------------------------------------


@pytest.mark.parametrize(("kind", "style", "nominal", "volume", "low", "high", "roles"), [
    ("screw", "socket_head", M3, ring(3, 0, 10) + ring(5.5, 0, 3) - socket(M3),
     (-2.75, -2.75, -10), (2.75, 2.75, 3), HEAD),
    ("screw", "button_head", M3_BUTTON,
     ring(3, 0, 10) + zone(2.85, 1.5, 1.65) - socket(M3_BUTTON),
     (-2.85, -2.85, -10), (2.85, 2.85, 1.65), HEAD),
    ("screw", "countersunk", M3_COUNTERSUNK,
     ring(3, 0, 10 - 1.86) + cone(3.36, 1.5, 1.86) - socket(M3_COUNTERSUNK),
     (-3.36, -3.36, -10), (3.36, 3.36, 0), {k: v for k, v in HEAD.items() if k != "under"}),
    ("nut", None, M3_NUT, math.sqrt(3) / 2 * 5.5**2 * 2.4 - ring(3, 0, 2.4),
     (-5.5 / math.sqrt(3), -2.75, 0), (5.5 / math.sqrt(3), 2.75, 2.4),
     {"top": 1, "bottom": 1, "flats": 6, "bore": 1}),
    ("heat_insert", None, M3_INSERT, ring(4.6, 3, 5.7), (-2.3, -2.3, -5.7), (2.3, 2.3, 0),
     {"top": 1, "bottom": 1, "outer": 1, "bore": 1}),
    # Pappus: a corner triangle's area times the way of its centroid.
    ("bearing", None, B608,
     ring(22, 8, 7) - 2 * 0.045 * 2 * math.pi * ((11 - 0.1) + (4 + 0.1)),
     (-11, -11, 0), (11, 11, 7), {"top": 1, "bottom": 1, "outer": 1, "bore": 1, "chamfer": 4}),
    ("shaft", None, {"d_mm": 8.0, "length_mm": 41.5}, ring(8, 0, 41.5), (-4, -4, -41.5), (4, 4, 0),
     {"top": 1, "bottom": 1, "outer": 1}),
])
def test_a_part_has_its_nominal_size_and_names_every_face(
        kind: str, style: str | None, nominal: dict[str, float], volume: float,
        low: tuple[float, ...], high: tuple[float, ...], roles: dict[str, int]) -> None:
    built = generate({"id": "p", "kind": kind, "nominal": nominal,
                      **({"style": style} if style else {})})
    size = measure(built.shape)
    assert size["volume_mm3"] == pytest.approx(volume, rel=1e-9)
    assert size["bbox_mm"]["min"] == pytest.approx(low, abs=1e-9)
    assert size["bbox_mm"]["max"] == pytest.approx(high, abs=1e-9)
    assert size["solids"] == 1
    assert built.roles.counts() == dict(sorted(roles.items()))
    # Every face has one role.
    assert size["faces"] == sum(roles.values())


def test_numbers_no_part_can_have_are_refused() -> None:
    for f, says in [
        (standard("p", "bearing", {**B608, "width_mm": 0.0}, [("a", 0, 0)]), "width_mm"),
        (standard("p", "washer", {"d_mm": 3.0}, [("a", 0, 0)]), "unknown standard part"),
        (standard("p", "screw", M3, [("a", 0, 0)], style="pan_head"), "pan_head"),
        (standard("p", "nut", {"d_mm": 3.0, "flats_mm": 5.5}, [("a", 0, 0)]), "height_mm"),
    ]:
        err = stops(f)
        assert (err.code, err.feature) == ("INVALID_INPUT", "p")
        assert says in err.detail


# ---- Where a part stands ---------------------------------------------------


def named_centre(params: dict[str, Any], feature: str, name: str) -> tuple[float, float, float]:
    state, _ = replay(params)
    faces = state.standard[feature].names.faces[name]
    assert len(faces) == 1, name
    return centre(faces[0])


def axis_of(params: dict[str, Any], feature: str, name: str) -> tuple[float, float, float]:
    """The outward normal of a planar face."""
    state, _ = replay(params)
    (found,) = state.standard[feature].names.faces[name]
    plane = BRepAdaptor_Surface(found).Plane()
    n = gp_Vec(plane.Axis().Direction())
    if found.Orientation().name.endswith("REVERSED") == plane.Direct():
        n.Reverse()
    return (n.X() + 0.0, n.Y() + 0.0, n.Z() + 0.0)


def test_a_part_stands_on_a_face_or_a_plane_along_its_outward_normal() -> None:
    top = {"face": "plate.end", "expect": "one"}
    # The plate is 6 mm thick. The head rests on the top, its shank goes in.
    screw = part(*plate(), standard("s", "screw", M3, [("a", -10, 5)], top))
    assert named_centre(screw, "s", "s[a].under") == pytest.approx((-10, 5, 6))
    assert named_centre(screw, "s", "s[a].bottom") == pytest.approx((-10, 5, -4))
    assert axis_of(screw, "s", "s[a].top") == pytest.approx((0, 0, 1))
    # On a side face the part lies along that face's normal, which is -Y.
    side = part(*plate(), standard("s", "bearing", B608, [("a", 0, 3)],
                                   {"face": "plate.side[e_front]", "expect": "one"}))
    assert named_centre(side, "s", "s[a].top") == pytest.approx((0, -17, 3))
    # XZ faces -Y (Appendix B, 4.2); its offset moves it that way.
    base = part(standard("s", "nut", M3_NUT, [("a", 1, 2)], {"plane": "XZ", "offset_mm": 4.0}))
    assert named_centre(base, "s", "s[a].bottom") == pytest.approx((1, -4, 2))
    assert named_centre(base, "s", "s[a].top") == pytest.approx((1, -6.4, 2))


def test_offset_moves_a_part_out_and_reverse_turns_it_round() -> None:
    top = {"face": "plate.end", "expect": "one"}
    sunk = part(*plate(), standard("b", "bearing", B608, [("a", 0, 0)], top, offset_mm=-7.0))
    assert named_centre(sunk, "b", "b[a].top") == pytest.approx((0, 0, 6))
    # Turned round, a nut hangs from the plane, and `top` stays its own top.
    turned = part(*plate(), standard("n", "nut", M3_NUT, [("a", 2, 0)], top, reverse=True,
                                     offset_mm=1.0))
    assert named_centre(turned, "n", "n[a].bottom") == pytest.approx((2, 0, 7))
    assert named_centre(turned, "n", "n[a].top") == pytest.approx((2, 0, 4.6))
    assert axis_of(turned, "n", "n[a].top") == pytest.approx((0, 0, -1))
    # Its corners stay on the frame's first axis.
    box = rebuild_part(turned)["standard_parts"]["n"]["bbox_mm"]["size"]
    assert box == pytest.approx([2 * 5.5 / math.sqrt(3), 5.5, 2.4])


def test_a_sketchs_points_and_earlier_holes_place_parts_under_their_ids() -> None:
    top = {"face": "plate.end", "expect": "one"}
    bolts = sketch("bolts", [point("left", -12, 4), point("right", 12, 4)], face="plate.end")
    by_sketch = part(*plate(), bolts, standard("s", "screw", M3, {"sketch": "bolts"}, top))
    assert named_centre(by_sketch, "s", "s[right].under") == pytest.approx((12, 4, 6))
    # Holes drilled from the top hold inserts at the bottom, along the holes.
    drilled = [*plate(), hole("h", [("a", -10, 5), ("b", 10, 5)], 4.0)]
    under = {"face": "plate.start", "expect": "one"}
    by_hole = part(*drilled, standard("i", "heat_insert", M3_INSERT, {"hole": "h"}, under))
    assert named_centre(by_hole, "i", "i[a].top") == pytest.approx((-10, 5, 0))
    assert named_centre(by_hole, "i", "i[b].bottom") == pytest.approx((10, 5, 5.7))
    result = rebuild_part(by_hole)
    assert result["features"][-1]["faces_made"] == sorted(
        f"i[{p}].{role}" for p in "ab" for role in ("top", "bottom", "outer", "bore"))


def test_a_place_that_does_not_fit_names_the_feature() -> None:
    side = {"face": "plate.side[e_front]", "expect": "one"}
    drilled = [*plate(), hole("h", [("a", -10, 5)], 4.0)]
    err = stops(*drilled, standard("s", "screw", M3, {"hole": "h"}, side))
    assert (err.code, err.feature, err.reference) == ("INVALID_INPUT", "s", side["face"])
    assert "square to the plane" in err.detail
    err = stops(*plate(), sketch("low", [point("p", 0, 0)]),
                standard("s", "screw", M3, {"sketch": "low"}, {"face": "plate.end"}))
    assert err.feature == "s" and "6 mm off the face's plane" in err.detail
    err = stops(sketch("low", [point("p", 0, 0)]),
                standard("s", "screw", M3, {"sketch": "low"}, {"plane": "XY", "offset_mm": 2.0}))
    assert err.feature == "s" and "2 mm off the plane" in err.detail
    err = stops(standard("s", "screw", M3, {"hole": "h"}))
    assert "no earlier hole feature 'h'" in err.detail
    # A curved face has no plane to stand on.
    err = stops(*drilled, standard("s", "nut", M3_NUT, [("a", 0, 0)], {"face": "h[a].wall"}))
    assert (err.code, err.reference) == ("INVALID_INPUT", "h[a].wall")


# ---- Beside the bodies -----------------------------------------------------


def fastened() -> list[dict[str, Any]]:
    """The plate with a 3.4 mm hole at (-10, 5) and an M3 screw in it."""
    return [*plate(), hole("h", [("a", -10, 5)], 3.4),
            standard("s", "screw", M3, {"hole": "h"}, {"face": "plate.end", "expect": "one"})]


def test_a_part_leaves_the_bodies_and_the_whole_parts_numbers_alone() -> None:
    bare = rebuild_part(part(*fastened()[:-1]))
    with_screw = rebuild_part(part(*fastened()))
    assert with_screw["bodies"] == bare["bodies"]
    assert "standard_parts" not in bare
    assert set(with_screw["standard_parts"]) == {"s"}
    # The screw is 13 mm long over all, and the plate 6 mm.
    for what in ("bbox", "area", "thickness"):
        assert measured(what, features=fastened()) == measured(what, features=fastened()[:-1])


def test_a_clearance_is_the_distance_to_a_standard_parts_face() -> None:
    gap = measured("distance", face("s[a].shank"), face("h[a].wall"), features=fastened())
    assert gap["distance_mm"] == pytest.approx(0.2)
    seat = measured("distance", face("s[a].under"), face("plate.end"), features=fastened())
    assert seat["distance_mm"] == pytest.approx(0, abs=1e-9)
    assert measured("radius", face("s[a].head"), features=fastened())["radius_mm"] == 2.75
    # From under the head up to its top: the head's height.
    head = measured("thickness", face("s[a].under"), features=fastened())
    assert head["thickness_mm"] == pytest.approx(3)
    assert refused("bbox", face("s[b].top"), features=fastened()).code == "REF_NOT_FOUND"


def test_a_part_of_standard_parts_only_measures_by_name() -> None:
    alone = [standard("b", "bearing", B608, [("a", 0, 0)])]
    assert rebuild_part(part(*alone))["bodies"] == {}
    size = measured("bbox", face("b[a].outer"), features=alone)["bbox_mm"]["size"]
    assert size == pytest.approx([22, 22, 6.4])
    err = refused("bbox", features=alone)
    assert "no body" in str(err)


def test_the_face_list_marks_standard_parts() -> None:
    params = part(*fastened())
    params["measure"] = {"what": "faces"}
    marked = {f["name"] for f in query(params)["faces"] if f.get("standard_part")}
    assert marked == {f"s[a].{role}" for role in HEAD}


def test_an_export_holds_the_bodies_only(tmp_path: Path) -> None:
    folder = str(project(tmp_path))
    request = {"format": "3mf", "out_dir": folder}
    bare = export_part({**part(*fastened()[:-1]), **request})
    assert export_part({**part(*fastened()), **request}) == bare


def test_a_sketch_and_a_mirror_may_use_a_standard_parts_plane() -> None:
    # A cap on top of a bearing that stands on the base plane.
    capped = part(standard("b", "bearing", B608, [("a", 0, 0)]),
                  sketch("cap", rect("k", -5, -5, 5, 5), face="b[a].top"),
                  extrude("lid", "cap", 2.0))
    box = main(rebuild_part(capped))["bbox_mm"]
    assert (box["min"][2], box["max"][2]) == pytest.approx((7, 9))
    twin = part(standard("b", "bearing", B608, [("a", 0, 0)]),
                sketch("cap", rect("k", -5, -5, 5, 5), face="b[a].top"),
                extrude("lid", "cap", 2.0),
                mirror("m", ["b"], {"face": "b[a].top", "expect": "one"}))
    assert named_centre(twin, "m", "m[1]/b[a].bottom") == pytest.approx((0, 0, 14))


def test_patterns_and_mirrors_copy_standard_parts_with_their_hole() -> None:
    features = [*fastened(), linear("row", ["h", "s"], 3, 8.0)]
    result = rebuild_part(part(*features))
    assert main(result)["names"]["row[2]/h[a].wall"] == 1
    placed = result["standard_parts"]
    assert set(placed) == {"s", "row"}
    assert placed["row"]["solids"] == 2
    assert placed["row"]["volume_mm3"] == pytest.approx(2 * placed["s"]["volume_mm3"])
    assert placed["row"]["names"]["row[2]/s[a].socket"] == 7
    copy = measured("distance", face("row[2]/s[a].shank"), face("row[2]/h[a].wall"),
                    features=features)
    assert copy["distance_mm"] == pytest.approx(0.2)
    # A copy of a copy, and a mirror, whose copy stays a right-way-out solid.
    image = [*features, mirror("twin", ["row"], {"plane": "XZ", "offset_mm": 0.0})]
    mirrored = rebuild_part(part(*image))["standard_parts"]["twin"]
    assert mirrored["volume_mm3"] == pytest.approx(placed["row"]["volume_mm3"])
    assert mirrored["names"]["twin[1]/row[1]/s[a].under"] == 1
    # A copy may stand off the body: a reference joins nothing.
    away = [*fastened(), polar("round", ["s"], 2, 180.0,
                               {"axis": "Z", "reverse": False}), linear("far", ["s"], 2, 100.0)]
    assert set(rebuild_part(part(*away))["standard_parts"]) == {"s", "round", "far"}


def test_a_standard_part_has_a_mesh_with_its_names(tmp_path: Path) -> None:
    project(tmp_path)
    folder = tmp_path / "plate" / ".cache" / "mesh"
    result = rebuild_part({**part(*fastened()), "mesh_dir": str(folder)})
    mesh = result["standard_parts"]["s"]["mesh"]
    assert (folder / f"{mesh['handle']}.bin").is_file()
    assert sorted(n for names in mesh["faces"] for n in names) == sorted(
        f"s[a].{role}" for role, count in HEAD.items() for _ in range(count))


def test_the_boxes_of_the_part_and_of_what_was_bought() -> None:
    """The screw's head stands 3 mm out of the plate (F-411)."""
    alone = measured("bbox", features=fastened())["bbox_mm"]
    assert alone["max"][2] == pytest.approx(6)
    params = part(*fastened())
    quarter = {"rotation": [[1, 0, 0], [0, 0, -1], [0, 1, 0]], "move_mm": [0, 0, 0]}
    params["measure"] = {"what": "bbox", "bought": True, "at": quarter}
    assert check(params["measure"]) is None
    boxes = query(params)
    assert set(boxes) == {"bodies", "standard_parts"}
    (body,), screw = boxes["bodies"].values(), boxes["standard_parts"]["s"]
    assert body["bbox_mm"]["min"][1] == pytest.approx(-6)
    assert screw["bbox_mm"]["min"][1] == pytest.approx(-9)
    for wrong in ({"what": "bbox", "bought": 1}, {"what": "area", "bought": True},
                  {"what": "bbox", "bought": True, "refs": [face("plate.end")]}):
        assert check(wrong) == "bought is true, for the bbox of a whole part"
