"""How far a part reaches over the plate, each way round (F-802)."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import pytest

from acw_geometry import mesh, rebuild
from acw_geometry.rebuild import rebuild_part
from test_checks import outline
from test_orient import lying
from test_rebuild import extrude, part, rect, sketch


def bar(x: float, y: float) -> list[dict[str, Any]]:
    """A block of these sides, 6 mm high, with a corner at the origin."""
    return [sketch("s", rect("e", 0.0, 0.0, x, y)), extrude("bar", "s", 6.0)]


def room(reach: list[float], turn: int) -> tuple[float, float]:
    """The sides of the box round the part, turned by `turn` degrees."""
    return (reach[(0 - turn) % 360] + reach[(180 - turn) % 360],
            reach[(90 - turn) % 360] + reach[(270 - turn) % 360])


def test_a_long_part_says_how_far_it_reaches_each_way_round() -> None:
    # ACW-281: 277 mm along X, and about 252.6 mm each way at 45 degrees.
    reach = rebuild_part(part(*bar(277.0, 80.2)))["reach_mm"]
    assert len(reach) == 360
    # A flat part has no surface outside its mesh, but the worker cannot know:
    # it adds as much as its mesh may stray.
    stray = mesh.LINEAR_SHARE * math.hypot(277.0, 80.2, 6.0)
    assert room(reach, 0) == pytest.approx((277.0 + 2 * stray, 80.2 + 2 * stray), abs=1e-4)
    side = (277.0 + 80.2) / math.sqrt(2)
    assert room(reach, 45) == pytest.approx((side + 2 * stray, side + 2 * stray), abs=1e-4)
    assert room(reach, 45)[0] < 256.0


def test_a_round_part_never_reaches_further_than_it_says() -> None:
    features = [sketch("s", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 240.0}}]), extrude("disc", "s", 4.0)]
    reach = rebuild_part(part(*features))["reach_mm"]
    assert min(reach) >= 120.0
    assert max(reach) <= 120.0 + 2 * mesh.LINEAR_SHARE * math.hypot(240.0, 240.0, 4.0)


def test_the_reach_is_that_of_the_part_as_it_lies() -> None:
    # A wedge 200 mm high, whose foot is away from the origin.
    wedge = [sketch("s", outline("e", [(10.0, 0.0), (40.0, 0.0), (10.0, 200.0)])),
             extrude("wedge", "s", 12.0)]
    modeled = rebuild_part(part(*wedge))
    laid = rebuild_part(lying(wedge, up="+X"))
    for result, box in ((modeled, modeled["bodies"]["main"]["bbox_mm"]),
                        (laid, laid["orientation"]["bbox_mm"])):
        for deg, side in ((0, box["max"][0]), (90, box["max"][1]),
                          (180, -box["min"][0]), (270, -box["min"][1])):
            assert result["reach_mm"][deg] == pytest.approx(side, abs=0.25)
            assert result["reach_mm"][deg] >= side


def test_a_small_part_has_one_too() -> None:
    # The user may turn it on its plate by any angle. An L of 90 x 90 mm with
    # arms of 20 mm: turned by 45 degrees its corner points down, and nothing
    # is where its box has the corner at the top.
    corners = [(0.0, 0.0), (90.0, 0.0), (90.0, 20.0), (20.0, 20.0), (20.0, 90.0), (0.0, 90.0)]
    reach = rebuild_part(part(sketch("s", outline("e", corners)), extrude("elbow", "s", 6.0)))["reach_mm"]
    assert reach[45] == pytest.approx(110.0 / math.sqrt(2), abs=0.15)
    assert reach[225] == pytest.approx(0.0, abs=0.15)


def test_a_part_that_cannot_lie_as_it_was_laid_has_no_place_on_a_plate() -> None:
    lost = rebuild_part(lying(bar(150.0, 20.0), face="nothing.end"))
    assert "lost" in lost["orientation"] and "reach_mm" not in lost


def test_the_mesh_of_the_view_does_for_it_too(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    (tmp_path / "project.toml").write_text("")
    folder = tmp_path / ".cache" / "mesh"
    plain = rebuild_part(part(*bar(150.0, 20.0)))
    made = []
    tessellate = rebuild.tessellate
    monkeypatch.setattr(rebuild, "tessellate", lambda shape: made.append(1) or tessellate(shape))
    shown = rebuild_part({**part(*bar(150.0, 20.0)), "mesh_dir": str(folder)})
    assert shown["reach_mm"] == plain["reach_mm"]
    assert len(made) == 1


def test_a_part_that_does_not_mesh_goes_without(monkeypatch: pytest.MonkeyPatch) -> None:
    def broken(_: object) -> None:
        raise RuntimeError("no mesh")

    monkeypatch.setattr(rebuild, "tessellate", broken)
    result = rebuild_part(part(*bar(150.0, 20.0)))
    assert "reach_mm" not in result and result["bodies"]["main"]["volume_mm3"] > 0
