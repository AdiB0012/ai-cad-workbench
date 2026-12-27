"""The copies of a pattern or a mirror go into the part in as few operations
of the kernel as they can (NF-03; architecture, "Rebuild pipeline").

What comes out is what the copies make one after the other: the same faces
under the same names, the same measures and the same errors. A copy that
touches another one waits for it, and whatever is not plain goes one by one.
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.collections import List_TopoDS_Shape
from test_holes_patterns import (
    boss_at,
    circle,
    hole,
    linear,
    mirror,
    pocket_at,
    polar,
    square,
)
from test_naming import named_faces
from test_rebuild import extrude, main, part, plate, sketch, stops

from acw_geometry import rebuild
from acw_geometry.kept import KEPT
from acw_geometry.naming import listed
from acw_geometry.rebuild import rebuild_part

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
YZ = {"plane": "YZ", "offset_mm": 0.0}


def has_copies(path: Path) -> bool:
    features = json.loads(path.read_text(encoding="utf-8"))["features"]
    return any(feature["type"] in ("pattern", "mirror") for feature in features)


WITH_COPIES = [path for path in sorted(GOLDEN.glob("*/requests/*.json")) if has_copies(path)]


def one_by_one(patch: pytest.MonkeyPatch) -> None:
    patch.setattr(rebuild, "_placed_together", lambda *_: False)


@pytest.fixture
def operations(monkeypatch: pytest.MonkeyPatch) -> Iterator[list[int]]:
    """How many tools each operation of the kernel took."""
    took: list[int] = []
    original = rebuild._boolean

    def counting(body: Any, feature: str, operation: str, tools: Any, names: Any) -> Any:
        took.append(len(tools))
        return original(body, feature, operation, tools, names)

    monkeypatch.setattr(rebuild, "_boolean", counting)
    yield took


def same_either_way(params: dict[str, Any], patch: pytest.MonkeyPatch) -> None:
    """The part has the same faces under the same names, and its answer the
    same names and measures, when its copies go in one after the other."""
    together = named_faces(params)
    KEPT.forget()
    answer = rebuild_part(params)
    with patch.context() as turn:
        one_by_one(turn)
        assert named_faces(params) == together
        KEPT.forget()
        expected = rebuild_part(params)
    assert answer["features"] == expected["features"]
    assert answer["references"] == expected["references"]
    assert answer["bodies"].keys() == expected["bodies"].keys()
    for name, body in answer["bodies"].items():
        other = expected["bodies"][name]
        for key in ("names", "faces", "solids"):
            assert body[key] == other[key], key
        assert body["volume_mm3"] == pytest.approx(other["volume_mm3"], rel=1e-9)


def test_golden_parts_have_copies() -> None:
    assert len(WITH_COPIES) >= 5


@pytest.mark.parametrize("path", WITH_COPIES,
                         ids=[f"{p.parent.parent.name}/{p.stem}" for p in WITH_COPIES])
def test_a_golden_part_is_the_same_either_way(path: Path,
                                              monkeypatch: pytest.MonkeyPatch) -> None:
    same_either_way(json.loads(path.read_text(encoding="utf-8")), monkeypatch)


def test_copies_that_keep_clear_go_in_at_once(operations: list[int],
                                              monkeypatch: pytest.MonkeyPatch) -> None:
    params = part(*plate(), hole("h", [("a", -17.0, 0.0)], 2.0), linear("row", ["h"], 9, 4.0))
    body = main(rebuild_part(params))
    assert body["names"]["row[8]/h[a].wall"] == 1
    assert operations == [1, 8]
    same_either_way(params, monkeypatch)


def test_a_hole_in_each_copied_boss_goes_in_after_the_bosses(
    operations: list[int], monkeypatch: pytest.MonkeyPatch,
) -> None:
    params = part(*plate(), *boss_at(-15.0), hole("h", [("a", -15.0, 0.0)], 2.0, 1.0, on="boss.end"),
                  linear("row", ["boss", "h"], 4, 10.0))
    body = main(rebuild_part(params))
    assert body["names"]["row[3]/h[a].floor"] == 1
    assert operations == [1, 1, 3, 3]
    same_either_way(params, monkeypatch)


def test_copies_that_touch_go_in_one_after_the_other(operations: list[int],
                                                     monkeypatch: pytest.MonkeyPatch) -> None:
    # Pockets of 4 mm every 3 mm: each one runs into the next.
    params = part(*plate(), *pocket_at(-15.0), linear("row", ["pocket"], 7, 3.0))
    rebuild_part(params)
    assert operations == [1] * 7
    same_either_way(params, monkeypatch)


def test_a_ring_and_its_mirror_image_are_the_same_either_way(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ring = polar("ring", ["boss", "h"], 6, 60.0)
    same_either_way(part(*square(), sketch("b", [circle("c", 7.0, 3.0, 3.0)], face="plate.end"),
                         extrude("boss", "b", 2.0, "add"),
                         hole("h", [("a", 7.0, 3.0)], 1.5, on="boss.end"), ring), monkeypatch)
    same_either_way(part(*plate(), hole("h", [("a", -17.0, 6.0), ("b", -17.0, -6.0)], 2.0, 3.0),
                         linear("row", ["h"], 3, 4.0), mirror("flip", ["h", "row"], YZ)),
                    monkeypatch)


@pytest.mark.parametrize(("features", "said"), [
    ([hole("h", [("a", -15.0, 0.0)], 2.0), linear("row", ["h"], 5, 10.0)],
     "copy row[4]/h[a] lands at (25, 0, 6) mm"),
    ([*boss_at(-15.0), linear("row", ["boss"], 5, 15.0)], "copy row[3] of 'boss' lies apart"),
    ([*pocket_at(-15.0), linear("row", ["pocket"], 5, 15.0)],
     "copy row[3] of 'pocket' cuts nothing"),
])
def test_the_first_copy_that_does_not_land_is_named(
    features: list[dict[str, Any]], said: str, operations: list[int],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    stopped = stops(part(*plate(), *features))
    assert stopped.code == "INVALID_INPUT"
    assert stopped.feature == "row"
    assert said in stopped.detail
    KEPT.forget()
    one_by_one(monkeypatch)
    assert stops(part(*plate(), *features)).detail == stopped.detail


@pytest.mark.parametrize("count", range(5))
def test_a_list_of_the_kernel_has_all_its_members_in_order(count: int) -> None:
    shapes = [BRepPrimAPI_MakeBox(1.0, 1.0, 1.0).Shape() for _ in range(count)]
    kernels = List_TopoDS_Shape()
    for shape in shapes:
        kernels.Append(shape)
    members = listed(kernels)
    assert len(members) == count
    assert all(one.IsSame(other) for one, other in zip(members, shapes, strict=True))
