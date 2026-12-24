"""Bought components (F-404, F-407): the solid against its closed form, where
it stands, its face names, the holes at its mounting points, and how a part
meets it, for Verify."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from test_export import project
from test_holes_patterns import hole
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

from acw_geometry.export import export_part
from acw_geometry.query import QueryError, check, query
from acw_geometry.rebuild import rebuild_part, replay

# A motor: a round can with a boss, a shaft with a flat, and four M3 holes
# 5 mm deep on a circle of 16 mm.
MOTOR: dict[str, Any] = {
    "body": {"d_mm": 28.0, "from_mm": 0.0, "to_mm": 30.0},
    "boss": {"d_mm": 8.0, "x_mm": 0.0, "height_mm": 2.0},
    "shaft": {"d_mm": 4.0, "x_mm": 0.0, "from_mm": 0.0, "to_mm": -14.0,
              "flat": {"across_mm": 3.5, "from_mm": -4.0}},
    "holes": [{"id": f"m{i + 1}", "at_mm": at, "d_mm": 3.0, "from_mm": 0.0, "to_mm": 5.0,
               "floor": True}
              for i, at in enumerate(([8.0, 0.0], [0.0, 8.0], [-8.0, 0.0], [0.0, -8.0]))],
}
# A servo: a box that hangs through the mount by its ears, with a hole in
# each ear and the shaft out of the far end.
SERVO: dict[str, Any] = {
    "body": {"size_mm": [40.0, 20.0], "from_mm": -27.0, "to_mm": 10.0},
    "flange": {"size_mm": [54.0, 18.0], "to_mm": 2.5},
    "shaft": {"d_mm": 6.0, "x_mm": 10.0, "from_mm": 10.0, "to_mm": 14.0},
    "holes": [{"id": "m1", "at_mm": [23.5, 0.0], "d_mm": 4.5, "from_mm": 0.0, "to_mm": 2.5,
               "floor": False},
              {"id": "m2", "at_mm": [-23.5, 0.0], "d_mm": 4.5, "from_mm": 0.0, "to_mm": 2.5,
               "floor": False}],
}
WHEEL: dict[str, Any] = {"body": {"d_mm": 60.0, "from_mm": 0.0, "to_mm": 26.0}, "bore_d_mm": 12.0}


def component(solid: dict[str, Any], fid: str = "c", on: dict[str, Any] | None = None,
              at: tuple[float, float] = (0.0, 0.0), **more: Any) -> dict[str, Any]:
    """A resolved `component` feature, on the plate's top unless `on` says
    otherwise."""
    return {"id": fid, "type": "component", "on": on or {"face": "plate.end"}, "at_mm": list(at),
            "turn_deg": 0.0, "offset_mm": 0.0, "reverse": False, "solid": solid, **more}


def disc(d: float, height: float) -> float:
    return math.pi / 4 * d**2 * height


def segment(d: float, across: float) -> float:
    """The area a flat takes off a circle that is `across` wide there."""
    half = math.acos((across - d / 2) / (d / 2))
    return (d / 2)**2 * (half - math.sin(half) * math.cos(half))


def built(solid: dict[str, Any], **more: Any) -> dict[str, Any]:
    """The component's own measurements, on the XY plane."""
    feature = component(solid, on={"plane": "XY", "offset_mm": 0.0}, **more)
    return rebuild_part(part(feature))["standard_parts"]["c"]


# ---- The solid -------------------------------------------------------------


@pytest.mark.parametrize(("solid", "volume", "low", "high", "names"), [
    (MOTOR,
     disc(28, 30) + disc(8, 2) + disc(4, 12) - segment(4, 3.5) * 10 - 4 * disc(3, 5),
     (-14, -14, -14), (14, 14, 30),
     {"c.seat", "c.top", "c.outer", "c.side[boss]", "c.face[boss]", "c.side[shaft]",
      "c.side[shaft.flat]", "c.face[shaft]",
      *(f"c[m{i}].{face}" for i in range(1, 5) for face in ("wall", "floor"))}),
    (SERVO,
     40 * 20 * 37 + 2 * 7 * 18 * 2.5 + disc(6, 4) - 2 * disc(4.5, 2.5),
     (-27, -10, -27), (27, 10, 14),
     {"c.seat", "c.top", "c.bottom", "c.face[flange]", "c.side[shaft]", "c.face[shaft]",
      "c[m1].wall", "c[m2].wall",
      *(f"c.side[{of}{side}]" for of in ("", "flange.")
        for side in ("east", "north", "west", "south"))}),
    (WHEEL, disc(60, 26) - disc(12, 26), (-30, -30, 0), (30, 30, 26),
     {"c.seat", "c.top", "c.outer", "c.bore"}),
])
def test_a_component_has_the_size_and_the_faces_of_its_spec(
        solid: dict[str, Any], volume: float, low: tuple[float, ...], high: tuple[float, ...],
        names: set[str]) -> None:
    made = built(solid)
    assert made["solids"] == 1
    assert made["volume_mm3"] == pytest.approx(volume, rel=1e-6)
    assert made["bbox_mm"]["min"] == pytest.approx(low, abs=1e-6)
    assert made["bbox_mm"]["max"] == pytest.approx(high, abs=1e-6)
    named = set(made["names"])
    assert named == names


def test_a_component_that_cannot_be_built_is_refused_at_its_feature() -> None:
    err = stops(part(component({"body": {"from_mm": 0.0, "to_mm": 5.0}},
                               on={"plane": "XY", "offset_mm": 0.0})))
    assert (err.code, err.feature) == ("INVALID_INPUT", "c")


# ---- Where it stands -------------------------------------------------------


def test_a_component_stands_on_its_plane_turned_moved_and_reversed() -> None:
    def box(**more: Any) -> tuple[list[float], list[float]]:
        size = rebuild_part(part(*plate(), component(SERVO, **more)))["standard_parts"]["c"]
        return size["bbox_mm"]["min"], size["bbox_mm"]["max"]

    top = rebuild_part(part(*plate()))
    top_z = main(top)["bbox_mm"]["max"][2]
    low, high = box(at=(5.0, 3.0))
    assert low == pytest.approx([5 - 27, 3 - 10, top_z - 27], abs=1e-6)
    assert high == pytest.approx([5 + 27, 3 + 10, top_z + 14], abs=1e-6)
    # A quarter turn counter-clockwise, seen from outside.
    low, high = box(turn_deg=90.0)
    assert (low[0], high[1]) == pytest.approx((-10, 27), abs=1e-6)
    low, high = box(offset_mm=2.0)
    assert (low[2], high[2]) == pytest.approx((top_z - 25, top_z + 16), abs=1e-6)
    low, high = box(reverse=True)
    assert (low[2], high[2]) == pytest.approx((top_z - 14, top_z + 27), abs=1e-6)


def test_a_component_is_no_body_and_is_not_exported(tmp_path: Path) -> None:
    alone = main(rebuild_part(part(*plate())))
    beside = rebuild_part(part(*plate(), component(MOTOR)))
    assert main(beside) == alone
    assert list(beside["bodies"]) == ["main"]
    request = {"format": "3mf", "out_dir": str(project(tmp_path))}
    bare = export_part({**part(*plate()), **request})
    assert export_part({**part(*plate(), component(MOTOR)), **request}) == bare


# ---- Its mounting holes ----------------------------------------------------


def screws(solid: dict[str, Any], d_mm: float = 3.4, face: str = "plate.end", *,
           moved: float = 0.0, only: int | None = None, **more: Any) -> dict[str, Any]:
    """The holes at the component's mounting holes, as the core asks for
    them; `moved` puts each to the side."""
    points = [{"id": h["id"], "at_mm": [h["at_mm"][0] + moved, h["at_mm"][1]]}
              for h in solid["holes"][:only]]
    made = {**hole("screws", [("a", 0.0, 0.0)], d_mm, on=face), **more}
    return {**made, "points": points, "component": "c"}


def test_holes_are_drilled_where_the_component_has_its_own() -> None:
    turned = component(MOTOR, at=(4.0, -3.0), turn_deg=30.0)
    params = part(*plate(), turned, screws(MOTOR))
    state, _ = replay(params)

    def axis(name: str) -> tuple[float, float]:
        (wall,) = state.faces(name, "one", "t")
        centre = BRepAdaptor_Surface(wall).Cylinder().Axis().Location()
        return centre.X(), centre.Y()

    for name in ("m1", "m2", "m3", "m4"):
        assert axis(f"screws[{name}].wall") == pytest.approx(axis(f"c[{name}].wall"), abs=1e-9)
    assert axis("screws[m1].wall") == pytest.approx(
        (4 + 8 * math.cos(math.radians(30)), -3 + 8 * math.sin(math.radians(30))))


def test_the_holes_need_a_face_square_to_the_component() -> None:
    err = stops(part(*plate(), component(MOTOR), screws(MOTOR, face="plate.side[e_front]")))
    assert err.code == "INVALID_INPUT"
    assert "is not mounted square to this face" in str(err)
    lost = stops(part(*plate(), screws(MOTOR)))
    assert "no earlier component" in str(lost)


# ---- How a part meets it ---------------------------------------------------


def meets(solid: dict[str, Any], *features: dict[str, Any], pin: float = 3.0,
          on: list[dict[str, Any]] | None = None, **placed: Any) -> dict[str, Any]:
    """What the kernel finds where the component stands on `on`, the plate by
    default, with its mounting holes by name."""
    pins = {h["id"]: pin for h in solid.get("holes", [])}
    measure = {"what": "mounting", "component": "c", "pins_mm": pins}
    assert check(measure) is None
    params = part(*(on or plate()), component(solid, **placed), *features)
    found = query({**params, "measure": measure})["mounting"]
    return {**found, "holes": {h.pop("id"): h for h in found["holes"]}}


def test_a_mount_drilled_at_the_component_takes_every_screw() -> None:
    bore = {**hole("bore", [("a", 0.0, 0.0)], 9.0, on="plate.end"), "component": "c",
            "points": [{"id": "shaft", "at_mm": [0.0, 0.0]}]}
    found = meets(MOTOR, screws(MOTOR), bore)
    thick = main(rebuild_part(part(*plate())))["bbox_mm"]["size"][2]
    assert found["in_the_way_mm3"] == {}
    for name in ("m1", "m2", "m3", "m4"):
        at = found["holes"][name]
        assert at["wall_mm"] == pytest.approx(thick), name
        assert "open_mm" not in at, name
        assert at["near"]["d_mm"] == pytest.approx(3.4)
        assert at["near"]["off_mm"] == pytest.approx(0.0, abs=1e-6)


def test_a_hole_to_the_side_or_too_narrow_stops_the_screw() -> None:
    aside = meets(MOTOR, screws(MOTOR, moved=0.8))["holes"]["m1"]
    assert aside["open_mm"] == pytest.approx(0.0)
    assert aside["near"]["off_mm"] == pytest.approx(0.8)
    narrow = meets(MOTOR, screws(MOTOR, 2.9))["holes"]["m1"]
    assert narrow["open_mm"] == pytest.approx(0.0)
    assert narrow["near"]["d_mm"] == pytest.approx(2.9)
    # Two holes of four: the others are solid, with none near.
    some = meets(MOTOR, screws(MOTOR, only=2))["holes"]
    assert "open_mm" not in some["m2"]
    assert some["m3"]["open_mm"] == pytest.approx(0.0)
    assert "near" not in some["m3"]
    # A blind one says how deep the screw goes.
    blind = meets(MOTOR, screws(MOTOR, through=False, depth_mm=2.0))["holes"]["m1"]
    assert blind["open_mm"] == pytest.approx(2.0)


def test_what_stands_where_the_shaft_goes_is_measured() -> None:
    found = meets(MOTOR, screws(MOTOR))
    # The boss and the shaft run into the solid plate, each 0.2 mm slimmer to
    # a side than the spec.
    assert set(found["in_the_way_mm3"]) == {"boss", "shaft"}
    assert found["in_the_way_mm3"]["boss"] == pytest.approx(disc(7.6, 2.0), rel=1e-6)
    tray = [sketch("outline", rect("e", -40, -20, 40, 20)), extrude("plate", "outline", 6.0)]
    window = [sketch("w", rect("w", -20.5, -10.5, 20.5, 10.5), face="plate.end"),
              extrude("window", "w", 60.0, "cut", direction="reverse")]
    assert meets(SERVO, *window, on=tray)["in_the_way_mm3"] == {}
    assert set(meets(SERVO, on=tray)["in_the_way_mm3"]) == {"body"}


def test_a_component_beside_the_part_has_no_wall_at_its_holes() -> None:
    found = meets(MOTOR, at=(500.0, 0.0))
    assert all("wall_mm" not in at for at in found["holes"].values())
    assert found["in_the_way_mm3"] == {}


def test_a_mounting_query_names_a_component_of_the_part() -> None:
    measure = {"what": "mounting", "component": "plate", "pins_mm": {}}
    with pytest.raises(QueryError, match="no component 'plate'"):
        query({**part(*plate()), "measure": measure})
    for wrong in ({"component": "c"}, {"component": "c", "pins_mm": {"m1": 0}},
                  {"component": 3, "pins_mm": {}}):
        assert check({"what": "mounting", **wrong}) is not None
