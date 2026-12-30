"""A sketch on a tilted plane (F-101): the core works out where it lies, and
the worker draws it there. Its sections make a bend without a helper block."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.gp import gp_Pnt

from acw_geometry.checks import check
from acw_geometry.rebuild import rebuild_part, replay

from test_holes_patterns import hole
from test_profiles import circle, line, loft, revolve
from test_rebuild import extrude, main, part, rect, sketch


def leaning(degrees: float, hinge: float = 0.0, up: float = 0.0) -> dict[str, Any]:
    """The plane XY at the height `up`, turned about the line along Y at X =
    `hinge`, as the core sends it."""
    sin, cos = math.sin(math.radians(degrees)), math.cos(math.radians(degrees))
    return {"frame": {"origin_mm": [hinge - hinge * cos, 0.0, up + hinge * sin],
                      "x": [cos, 0.0, -sin], "normal": [sin, 0.0, cos]}}


def on(plane: dict[str, Any], fid: str, entities: list[dict[str, Any]]) -> dict[str, Any]:
    return {**sketch(fid, entities), "on": plane}


def bend(degrees: list[float], radius: float, d: float) -> list[dict[str, Any]]:
    """The sections of a tube that bends about the line X = `radius`, Z = 20:
    each is the same circle, and only its angle differs."""
    return [on(leaning(deg, radius, 20.0), f"s{i}", [circle("skin", [0.0, 0.0], d)])
            for i, deg in enumerate(degrees)]


def test_a_block_stands_square_on_its_tilted_plane() -> None:
    plane = leaning(30.0, hinge=10.0, up=5.0)
    result = main(rebuild_part(part(on(plane, "s", rect("e", 10, -4, 30, 4)),
                                    extrude("block", "s", 6.0))))
    assert result["volume_mm3"] == pytest.approx(20 * 8 * 6, rel=1e-9)
    # The side on the hinge stays there. The rest of the plane sinks beyond it,
    # and the block leans toward +X.
    sin, cos = math.sin(math.radians(30)), math.cos(math.radians(30))
    assert result["bbox_mm"]["min"] == pytest.approx([10, -4, 5 - 20 * sin], abs=1e-6)
    assert result["bbox_mm"]["max"] == pytest.approx([10 + 20 * cos + 6 * sin, 4, 5 + 6 * cos],
                                                     abs=1e-6)


def test_a_tube_bends_through_five_tilted_sections() -> None:
    sections = bend([0.0, 22.5, 45.0, 67.5, 90.0], 40.0, 10.0)
    built = part(*sections, loft("tube", [s["id"] for s in sections]))
    result = main(rebuild_part(built))
    assert result["names"] == {"tube.start": 1, "tube.end": 1, "tube.side[skin]": 1}
    # A quarter of a ring, to the little that five sections leave between them.
    assert result["volume_mm3"] == pytest.approx(math.pi * 25 * 40 * math.pi / 2, rel=1e-3)
    # Half way between two sections the skin lies as far from the middle line
    # as at one.
    body = replay(built)[0].bodies["main"]
    [skin] = body.names.faces["tube.side[skin]"]
    for degrees in (11.25, 33.75, 56.25, 78.75):
        a = math.radians(degrees)
        middle = gp_Pnt(40 - 40 * math.cos(a), 0.0, 20 + 40 * math.sin(a))
        away = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(middle).Vertex(), skin)
        assert away.Value() == pytest.approx(5.0, abs=0.02)


def test_a_loft_goes_on_from_a_tilted_section_as_any_other() -> None:
    sections = bend([0.0, 45.0, 90.0], 40.0, 16.0)
    inner = [{**s, "id": f"i{n}", "entities": [circle("bore", [0.0, 0.0], 12.0)]}
             for n, s in enumerate(sections)]
    built = part(*sections, loft("tube", ["s0", "s1", "s2"]),
                 *inner, loft("way", ["i0", "i1", "i2"], operation="cut"))
    result = main(rebuild_part(built))
    assert {"tube.side[skin]", "way.side[bore]", "tube.end"} <= result["names"].keys()
    assert result["solids"] == 1


@pytest.mark.parametrize("degrees", [45.0, 50.0])
def test_the_open_end_of_a_bend_is_no_thin_wall(degrees: float) -> None:
    # A duct with a 2 mm wall that narrows on the way. Its end looks up at a
    # slant: there its skin and the end's face both lean, square to each other.
    angles = [0.0, degrees / 2, degrees]
    skin, bore = ([{**s, "id": f"{name}{n}", "entities": [circle(name, [0.0, 0.0], 30.0 - 3.0 * n - less)]}
                   for n, s in enumerate(bend(angles, 40.0, 1.0))]
                  for name, less in (("skin", 0.0), ("bore", 4.0)))
    built = part(*skin, loft("duct", [s["id"] for s in skin]),
                 *bore, loft("way", [s["id"] for s in bore], operation="cut"))
    built["checks"] = {"min_wall": {"min_mm": 0.84, "max_lean_deg": 45.0}}
    answer = check(built)["min_wall"]
    assert answer["thinnest_mm"] == pytest.approx(2.0, abs=0.06)
    assert answer["faces"] == []


def test_a_hole_and_a_turned_body_take_a_tilted_sketch() -> None:
    plane = leaning(40.0, up=8.0)
    block = [on(plane, "s", rect("e", -15, -10, 15, 10)), extrude("block", "s", 8.0)]
    # The second sketch lies in the plane of the block's far end.
    sin, cos = math.sin(math.radians(40)), math.cos(math.radians(40))
    far = {"frame": {**plane["frame"], "origin_mm": [8 * sin, 0.0, 8 + 8 * cos]}}
    places = on(far, "p", [{"id": "a", "point": {"at_mm": [5.0, 0.0]}}])
    drilled = main(rebuild_part(part(*block, places, hole("h", "p", 4.0, on="block.end"))))
    assert drilled["volume_mm3"] == pytest.approx(30 * 20 * 8 - math.pi * 4 * 8, rel=1e-9)

    turned = main(rebuild_part(part(
        on(plane, "r", rect("e", 5, 0, 8, 4)),
        on(plane, "l", [line("axis", [0.0, 0.0], [0.0, 9.0])]),
        revolve("ring", "r", {"sketch_line": "l.axis", "reverse": False}))))
    assert turned["volume_mm3"] == pytest.approx(math.pi * (64 - 25) * 4, rel=1e-9)
