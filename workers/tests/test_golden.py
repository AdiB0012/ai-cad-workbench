"""Geometry golden tests: the golden projects rebuild to the recorded solids (NF-09).

`golden/<name>/requests/<part>.json` holds the `rebuild_part` request the
core makes from the project in `golden/<name>/project/`. The Rust test
`crates/acw-store/tests/golden.rs` keeps it equal to what the core makes.
This test rebuilds each request and compares the result with
`golden/<name>/expected/<part>.json`:

- volume, area and size within 0.01%, and the box corners within 0.01% of
  the box's largest size (.claude/rules/testing.md);
- solids, faces and edges exactly;
- every face name and its number of pieces exactly, and the names each
  feature made;
- the same of the standard parts, which stand beside the bodies (F-401), and
  of imported files, without what is not worked out for them (F-700);
- the reference report: each reference in the order the rebuild met it,
  with its number of faces and their kind exactly, and the way a planar
  one faces within 1e-9.

Run with `ACW_UPDATE_GOLDEN=1` to write the expected files, then check the
diff: a changed number is a changed solid.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

import pytest

from acw_geometry.rebuild import rebuild_part

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
REQUESTS = sorted(GOLDEN.glob("*/requests/*.json"))
TOLERANCE = 1e-4
UPDATE = os.environ.get("ACW_UPDATE_GOLDEN") == "1"


def rounded(value: Any) -> Any:
    """Floats to 6 decimals, so an expected file changes only with the solid."""
    if isinstance(value, float):
        return round(value, 6) + 0.0
    if isinstance(value, dict):
        return {k: rounded(v) for k, v in value.items()}
    if isinstance(value, list):
        return [rounded(v) for v in value]
    return value


def without_frames(result: dict[str, Any]) -> dict[str, Any]:
    """The result without the planes and axes of its named faces: they follow
    from the solid and the names, and `test_placing.py` checks them."""
    for group in ("bodies", "standard_parts"):
        for solid in result.get(group, {}).values():
            solid.pop("frames")
    return result


def expected_path(request: Path) -> Path:
    return request.parent.parent / "expected" / request.name


def test_there_are_golden_requests() -> None:
    assert REQUESTS, f"no requests under {GOLDEN}"


def test_every_expected_file_has_its_request() -> None:
    expected = sorted(GOLDEN.glob("*/expected/*.json"))
    assert [p.name for p in expected] == [p.name for p in REQUESTS]


def assert_same_references(got: list[dict[str, Any]], want: list[dict[str, Any]]) -> None:
    def plain(r: dict[str, Any]) -> dict[str, Any]:
        return {k: v for k, v in r.items() if k != "facing"}

    assert [plain(r) for r in got] == [plain(r) for r in want]
    for g, w in zip(got, want, strict=True):
        assert ("facing" in g) == ("facing" in w), g
        if "facing" in w:
            assert g["facing"] == pytest.approx(w["facing"], abs=1e-9), g


def assert_same_shapes(got: dict[str, Any], want: dict[str, Any], where: str) -> None:
    assert sorted(got) == sorted(want), where
    for name, w in want.items():
        g = got[name]
        # An import is described by what the file holds: no edges are counted
        # and nothing is weighed (F-700).
        imported = w.get("imported", False)
        assert g.get("imported", False) == imported, f"{where} {name}: imported"
        for key in ("solids", "faces", "names") if imported else ("solids", "faces", "edges", "names"):
            assert g[key] == w[key], f"{where} {name}: {key}"
        for key in () if imported else ("volume_mm3", "area_mm2"):
            assert g[key] == pytest.approx(w[key], rel=TOLERANCE), f"{where} {name}: {key}"
        assert g["bbox_mm"]["size"] == pytest.approx(w["bbox_mm"]["size"], rel=TOLERANCE), \
            f"{where} {name}: size"
        reach = TOLERANCE * max(w["bbox_mm"]["size"])
        for corner in ("min", "max"):
            assert g["bbox_mm"][corner] == pytest.approx(w["bbox_mm"][corner], abs=reach), \
                f"{where} {name}: box {corner}"


@pytest.mark.parametrize("request_path", REQUESTS,
                         ids=[f"{p.parent.parent.name}/{p.stem}" for p in REQUESTS])
def test_a_golden_part_rebuilds_to_its_recorded_solid(request_path: Path) -> None:
    params = json.loads(request_path.read_text(encoding="utf-8"))
    result = without_frames(rounded(rebuild_part(params)))
    path = expected_path(request_path)
    if UPDATE:
        path.parent.mkdir(exist_ok=True)
        path.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        return
    expected = json.loads(path.read_text(encoding="utf-8"))

    assert result["part"] == expected["part"]
    assert result["features"] == expected["features"]
    assert_same_references(result["references"], expected["references"])
    # Standard parts (F-401) are listed apart from the bodies, when there are any.
    assert ("standard_parts" in result) == ("standard_parts" in expected)
    for group in ("bodies", "standard_parts"):
        assert_same_shapes(result.get(group, {}), expected.get(group, {}),
                           f"{request_path.parent.parent.name}/{params['part']}, {group}")
