"""`rebuild_part` with cantilever snap fits (F-503): the hook's arm and the
catch's pocket, their names, errors, and their copies in patterns."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from test_holes_patterns import PLATE_MM3, linear, where
from test_rebuild import main, part, plate, stops

from acw_geometry.rebuild import rebuild_part, replay

# A PLA hook 15 mm long with a 1.2 mm undercut, as the core sizes it.
THICK, FILLET, LENGTH, UNDERCUT, LEAD, WIDTH = 1.704, 0.852, 15.0, 1.2, 2.078, 6.0


def hook(fid: str, at: list[tuple[str, float, float]], toward_deg: float = 0.0,
         on: str = "plate.end") -> dict[str, Any]:
    """A hook at listed points (id, u, v), with the numbers the core would
    send."""
    return {"id": fid, "type": "snap_fit", "body": "main", "on": {"face": on, "expect": "one"},
            "end": "hook", "toward_deg": toward_deg, "use": "once", "length_mm": LENGTH,
            "width_mm": WIDTH, "undercut_mm": UNDERCUT, "thickness_mm": THICK,
            "root_fillet_mm": FILLET, "lead_mm": LEAD,
            "points": [{"id": pid, "at_mm": [u, v]} for pid, u, v in at]}


def catch(fid: str, at: list[tuple[str, float, float]], toward_deg: float = 0.0,
          depth_mm: float = 1.6, on: str = "plate.end") -> dict[str, Any]:
    """A catch for that hook with a loose fit of 0.4 mm."""
    return {"id": fid, "type": "snap_fit", "body": "main", "on": {"face": on, "expect": "one"},
            "end": "catch", "toward_deg": toward_deg, "width_mm": 6.8, "length_mm": 2.878,
            "depth_mm": depth_mm,
            "points": [{"id": pid, "at_mm": [u, v]} for pid, u, v in at]}


def hook_mm3() -> float:
    """The arm to its tip, the hook's wedge and the two root fillets, across
    the arm's width."""
    fillets = 2 * FILLET * FILLET * (1 - math.pi / 4)
    return (THICK * (LENGTH + LEAD) + UNDERCUT * LEAD / 2 + fillets) * WIDTH


def surface(params: dict[str, Any], name: str) -> BRepAdaptor_Surface:
    state, _ = replay(params)
    faces = state.bodies["main"].names.faces[name]
    assert len(faces) == 1, name
    return BRepAdaptor_Surface(faces[0])


def test_a_hook_stands_on_its_face_with_its_lead_underside_and_fillets() -> None:
    params = part(*plate(), hook("c", [("a", 0.0, 0.0)]))
    result = rebuild_part(params)
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + hook_mm3())
    assert body["solids"] == 1
    assert body["bbox_mm"]["max"][2] == pytest.approx(6.0 + LENGTH + LEAD)
    assert result["features"][-1] == {"id": "c", "faces_made": [
        "c[a].chamfer", "c[a].face[back]", "c[a].face[front]", "c[a].side[back]",
        "c[a].side[front]", "c[a].side[left]", "c[a].side[right]", "c[a].top", "c[a].under"]}
    # The hook points along the face's x axis, its square underside 15 mm up.
    assert where(params, "c[a].under") == pytest.approx(
        (THICK / 2 + UNDERCUT / 2, 0.0, 6.0 + LENGTH))
    # Left and right as seen looking the way the hook points.
    assert where(params, "c[a].side[left]")[1] == pytest.approx(WIDTH / 2)
    assert where(params, "c[a].side[right]")[1] == pytest.approx(-WIDTH / 2)
    assert surface(params, "c[a].under").GetType() == GeomAbs_Plane
    fillet = surface(params, "c[a].face[front]")
    assert fillet.GetType() == GeomAbs_Cylinder
    assert fillet.Cylinder().Radius() == pytest.approx(FILLET)


def test_a_hook_points_the_way_toward_turns_it() -> None:
    params = part(*plate(), hook("c", [("a", 0.0, 0.0)], toward_deg=90.0))
    under = where(params, "c[a].under")
    assert under == pytest.approx((0.0, THICK / 2 + UNDERCUT / 2, 6.0 + LENGTH))
    assert where(params, "c[a].side[left]")[0] == pytest.approx(-WIDTH / 2)


def test_a_catch_is_a_pocket_centred_on_its_point() -> None:
    params = part(*plate(), catch("k", [("a", 5.0, 0.0)]))
    result = rebuild_part(params)
    assert main(result)["volume_mm3"] == pytest.approx(PLATE_MM3 - 2.878 * 6.8 * 1.6)
    assert result["features"][-1] == {"id": "k", "faces_made": [
        "k[a].floor", "k[a].side[back]", "k[a].side[front]", "k[a].side[left]",
        "k[a].side[right]"]}
    # The hook holds on the back side, the one it comes in over.
    assert where(params, "k[a].side[back]") == pytest.approx((5.0 - 2.878 / 2, 0.0, 6.0 - 0.8))
    assert where(params, "k[a].floor") == pytest.approx((5.0, 0.0, 6.0 - 1.6))


def test_a_catch_through_a_thin_wall_is_a_window() -> None:
    params = part(*plate(), catch("k", [("a", 0.0, 0.0)], depth_mm=8.0))
    result = rebuild_part(params)
    assert main(result)["volume_mm3"] == pytest.approx(PLATE_MM3 - 2.878 * 6.8 * 6.0)
    assert "k[a].floor" not in result["features"][-1]["faces_made"]


def test_a_pattern_copies_a_hook() -> None:
    params = part(*plate(), hook("c", [("a", -10.0, 0.0)]), linear("row", ["c"], 2, 10.0))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(PLATE_MM3 + 2 * hook_mm3())


def test_a_snap_fit_off_its_face_or_of_no_end_is_refused() -> None:
    off = stops(part(*plate(), hook("c", [("a", 30.0, 0.0)])))
    assert off.code == "INVALID_INPUT"
    assert "lies off the face the arm stands on" in off.detail
    bad = hook("c", [("a", 0.0, 0.0)])
    bad["end"] = "clip"
    err = stops(part(*plate(), bad))
    assert "a snap fit's end is one of hook, catch" in err.detail
    bad = hook("c", [("a", 0.0, 0.0)])
    bad["toward_deg"] = "up"
    assert "toward_deg must be an angle" in stops(part(*plate(), bad)).detail
