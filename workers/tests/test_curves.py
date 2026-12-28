"""Smooth curves in a sketch (F-101): the control points the core works out
become one edge, the sides swept from it are smooth, keep its name and hold
what they should, and the features that follow take them."""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GeomAbs import GeomAbs_BSplineSurface
from OCP.gp import gp_Pnt

from acw_geometry.export import export_part
from acw_geometry.freeform import rough_volume_of, volume_of
from acw_geometry.rebuild import rebuild_part, replay

from test_export import project
from test_profiles import Z_AXIS, arc, line, loft, revolve, sweep
from test_rebuild import extrude, main, part, sketch, stops

GOLDEN = Path(__file__).resolve().parents[2] / "golden" / "curves" / "requests"


def golden(name: str) -> dict[str, Any]:
    return json.loads((GOLDEN / f"{name}.json").read_text(encoding="utf-8"))


def bow(eid: str, a: list[float], b: list[float], c: list[float], d: list[float]) -> dict[str, Any]:
    """One stretch from `a` to `d`, drawn toward `b` and `c`."""
    return {"id": eid, "spline": {"knots": [0.0, 1.0], "poles_mm": [a, b, c, d], "closed": False}}


def ring(eid: str, poles: list[list[float]]) -> dict[str, Any]:
    """A closed curve with its control points evenly spaced."""
    return {"id": eid, "spline": {"knots": [float(k) for k in range(len(poles) + 1)],
                                  "poles_mm": poles, "closed": True}}


def under(entity: dict[str, Any]) -> float:
    """The area between a curve and the first axis, by its formula: exact, as
    each stretch is a cubic."""
    spline = entity["spline"]
    poles = np.array(spline["poles_mm"])
    if not spline["closed"]:
        stretches = [poles]
    else:
        # The stretches of an even spline as Bezier curves.
        p = [np.roll(poles, -i, axis=0) for i in range(4)]
        ends = np.stack([(p[0] + 4 * p[1] + p[2]) / 6, (2 * p[1] + p[2]) / 3,
                         (p[1] + 2 * p[2]) / 3, (p[1] + 4 * p[2] + p[3]) / 6])
        stretches = list(ends.transpose(1, 0, 2))
    # The integral of y dx over a cubic Bezier curve.
    weights = np.array([[-10, 6, 3, 1], [-6, 0, 3, 3], [-3, -3, 0, 6], [-1, -3, -6, 10]]) / 20
    return sum(float(s[:, 1] @ weights @ s[:, 0]) for s in stretches)


HUMP = bow("hump", [40.0, 0.0], [40.0, 20.0], [10.0, 30.0], [0.0, 0.0])
FLOOR = line("floor", [0.0, 0.0], [40.0, 0.0])
EGG = ring("egg", [[20.0, 0.0], [8.0, 16.0], [-14.0, 12.0], [-22.0, 0.0], [-14.0, -12.0], [8.0, -16.0]])


@pytest.mark.parametrize(("entities", "names"), [
    ([FLOOR, HUMP], {"floor", "hump"}),
    ([EGG], {"egg"}),
])
def test_a_smooth_profile_holds_what_its_formula_says(
        entities: list[dict[str, Any]], names: set[str]) -> None:
    held = abs(sum(under(e) for e in entities if "spline" in e)) * 7.0
    result = rebuild_part(part(sketch("s", entities), extrude("body", "s", 7.0)))
    body = main(result)
    # The kernel's quick sum is off by up to 0.5 % here.
    assert body["volume_mm3"] == pytest.approx(held, rel=1e-6)
    sides = {f"body.side[{name}]": 1 for name in names}
    assert body["names"] == {"body.start": 1, "body.end": 1, **sides}


def test_the_quick_sum_speaks_only_where_it_is_near() -> None:
    def solid(*more: dict[str, Any]) -> Any:
        return replay(part(sketch("s", [EGG]), extrude("body", "s", 30.0), *more))[0].bodies[
            "main"].shape

    whole = solid()
    assert rough_volume_of(whole) == pytest.approx(volume_of(whole).Mass(), rel=1e-2)
    # The two sides of a thin wall nearly cancel each other in the sum.
    thin = solid({"id": "h", "type": "shell", "body": "main", "thickness_mm": 0.3,
                  "direction": "inward", "open": [{"face": "body.end", "expect": "one"}]})
    assert rough_volume_of(thin) is None
    assert 0 < volume_of(thin).Mass() < volume_of(whole).Mass() / 10


def test_a_smooth_profile_turns_about_an_axis() -> None:
    # A dome: the curve starts and ends square to the axis and the floor.
    dome = bow("dome", [0.0, 20.0], [9.0, 20.0], [16.0, 12.0], [16.0, 0.0])
    profile = [dome, line("floor", [16.0, 0.0], [0.0, 0.0]), line("axis", [0.0, 0.0], [0.0, 20.0])]
    body = main(rebuild_part(part(sketch("s", profile, plane="XZ"), revolve("body", "s", Z_AXIS))))
    # Discs of the curve's radius, added up along it.
    t = np.linspace(0.0, 1.0, 20001)
    r, z = (sum(math.comb(3, i) * t**i * (1 - t) ** (3 - i) * pole[axis]
                for i, pole in enumerate(dome["spline"]["poles_mm"])) for axis in (0, 1))
    assert body["volume_mm3"] == pytest.approx(abs(np.trapezoid(math.pi * r**2, z)), rel=1e-6)
    assert body["names"] == {"body.side[dome]": 1, "body.side[floor]": 1}


def test_a_curve_that_crosses_another_loop_is_refused() -> None:
    crossing = ring("other", [[x + 25.0, y] for x, y in EGG["spline"]["poles_mm"]])
    err = stops(part(sketch("s", [EGG, crossing]), extrude("body", "s", 7.0)))
    assert (err.code, err.feature) == ("INVALID_INPUT", "body")
    assert "egg" in str(err) and "other" in str(err)


def test_the_edges_of_smooth_sides_take_a_round_and_a_hollow() -> None:
    body = [sketch("s", [EGG]), extrude("body", "s", 12.0)]
    whole = main(rebuild_part(part(*body)))
    edge = {"id": "rim", "edge": ["body.end", "body.side[egg]"], "expect": "one"}
    fillet = {"id": "soft", "type": "fillet", "body": "main", "radius_mm": 2.0, "edges": [edge]}
    round_ = main(rebuild_part(part(*body, fillet)))
    assert 0.97 < round_["volume_mm3"] / whole["volume_mm3"] < 1.0
    assert round_["names"]["soft.face[rim]"] == 1

    hollow = {"id": "hollow", "type": "shell", "body": "main", "thickness_mm": 1.2,
              "direction": "inward", "open": [{"face": "body.end", "expect": "one"}]}
    shell = main(rebuild_part(part(*body, hollow)))
    # The wall and the floor, a little less than their outsides times 1.2.
    outside = whole["area_mm2"] - whole["volume_mm3"] / 12.0
    assert 0.9 < shell["volume_mm3"] / (outside * 1.2) < 1.0
    assert shell["names"]["hollow.inner[body.side[egg]]"] == 1


def test_a_wing_follows_a_path_that_bends() -> None:
    """The kernel rounds the sides of this sweep, and once left them a hair
    off their edges, which made the solid invalid."""
    wing = golden("front_wing")["features"][0]["entities"]
    way = [line("out", [0.0, 0.0], [60.0, 0.0]),
           arc("up", [60.0, 0.0], [81.213, 8.787], [90.0, 30.0])]
    body = main(rebuild_part(part(sketch("w", wing, plane="YZ"), sketch("p", way, plane="XZ"),
                                  sweep("body", "w", "p"))))
    assert body["names"]["body.side[main.upper]"] == 2


def test_wings_of_two_sizes_loft_into_one_that_tapers() -> None:
    root = golden("front_wing")["features"][0]["entities"]

    def smaller(entity: dict[str, Any]) -> dict[str, Any]:
        text = json.dumps(entity)
        small = json.loads(text, parse_float=lambda n: float(n) * 0.6)
        if "spline" in small:
            small["spline"]["knots"] = entity["spline"]["knots"]
        return small

    tip = [smaller(entity) for entity in root]
    body = main(rebuild_part(part(sketch("a", root, plane="YZ"),
                                  sketch("b", tip, plane="YZ", offset_mm=100.0),
                                  loft("body", ["a", "b"]))))
    # A frustum: its ends are 1 and 0.36 of the root's area.
    area = main(rebuild_part(golden("front_wing")))["volume_mm3"] / 230.0
    assert body["volume_mm3"] == pytest.approx(area * 100.0 * (1 + 0.6 + 0.36) / 3, rel=1e-4)
    assert set(body["names"]) == {"body.start", "body.end", "body.side[main.upper]",
                                  "body.side[main.lower]", "body.side[main.trailing]"}


# ---- The golden parts, by the published numbers --------------------------

CHORD, SPAN, TAIL = 45.0, 230.0, 0.84
# NACA 6412: the middle line rises by 6 % of the chord at 40 % of it, and the
# profile is 12 % thick (NACA Report 824).
RISE, RISE_AT, THICK = 0.06, 0.4, 0.12


def half_thickness(x: np.ndarray) -> np.ndarray:
    """Half the published thickness at `x`, in chords, with the tail as thick
    as the golden wing's."""
    last = -0.1015 + (TAIL / CHORD / 2 / (5 * THICK) - 0.0021)
    return 5 * THICK * (0.2969 * np.sqrt(x) - 0.1260 * x - 0.3516 * x**2 + 0.2843 * x**3
                        + last * x**4)


def test_the_golden_wing_has_the_published_area() -> None:
    x = np.linspace(0.0, 1.0, 200001) ** 2
    slope = np.where(x < RISE_AT, 2 * RISE / RISE_AT**2 * (RISE_AT - x),
                     2 * RISE / (1 - RISE_AT) ** 2 * (RISE_AT - x))
    area = np.trapezoid(2 * half_thickness(x) * np.hypot(1.0, slope), x) * CHORD**2
    assert main(rebuild_part(golden("front_wing")))["volume_mm3"] == pytest.approx(
        area * SPAN, rel=2e-4)


def test_the_golden_wing_has_the_published_thickness() -> None:
    """The published table gives 12 % of the chord as the thickness at 30 %
    of it, and 11.606 % at 40 %, where the middle line is highest."""
    replayed, _ = replay(golden("front_wing"))
    body = replayed.bodies["main"]
    turn = math.radians(8.0)
    for x, half in ((0.3, 0.06002), (0.4, 0.05803)):
        rise = RISE / RISE_AT**2 * (2 * RISE_AT * x - x * x)
        lean = math.atan(2 * RISE / RISE_AT**2 * (RISE_AT - x))
        for name, side in (("wing.side[main.upper]", 1), ("wing.side[main.lower]", -1)):
            # The profile lies upside down, and turned by 8 degrees.
            along = CHORD * (x - side * half * math.sin(lean))
            up = -CHORD * (rise + side * half * math.cos(lean))
            point = gp_Pnt(0.0, along * math.cos(turn) - up * math.sin(turn),
                           along * math.sin(turn) + up * math.cos(turn))
            [face] = body.names.faces[name]
            off = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(point).Vertex(), face)
            assert off.Value() < 0.012, (x, name)


def test_a_smooth_side_is_one_smooth_surface_in_the_step_file(tmp_path: Path) -> None:
    from build123d import import_step  # noqa: PLC0415 - after the kernel

    folder = project(tmp_path)
    for name, faces in (("front_wing", 5), ("nose", 5)):
        made = export_part({**golden(name), "format": "step", "out_dir": str(folder)})
        [body] = import_step(str(folder / made["file"])).solids()
        held = made["bodies"]["main"]["volume_mm3"]
        assert volume_of(body.wrapped).Mass() == pytest.approx(held, rel=1e-6)
        assert len(body.faces()) == faces
        surfaces = [BRepAdaptor_Surface(face.wrapped) for face in body.faces()]
        smooth = [s for s in surfaces if s.GetType() == GeomAbs_BSplineSurface]
        assert len(smooth) == 2
        # No kink and no jump in how it bends, so the light runs over it evenly.
        for surface in smooth:
            runs = {surface.UContinuity().name, surface.VContinuity().name}
            assert runs <= {"GeomAbs_C2", "GeomAbs_C3", "GeomAbs_CN"}, (name, runs)


def test_the_golden_nose_has_no_twist() -> None:
    """Its sections are the same left and right, so a loft that turned between
    them would not be."""
    request = golden("nose")
    body = main(rebuild_part({**request, "features": request["features"][:-1]}))
    size = body["bbox_mm"]
    assert size["max"][1] == pytest.approx(-size["min"][1], abs=1e-6)
    assert body["centre_mm"][1] == pytest.approx(0.0, abs=1e-6)
    turned = [body["inertia_mm5"][3], body["inertia_mm5"][5]]
    assert turned == pytest.approx([0.0, 0.0], abs=1e-6 * max(body["inertia_mm5"]))
