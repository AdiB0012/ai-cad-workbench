"""The rebuild is fast and repeats itself exactly (NF-02, NF-09; F-104).

NF-02: a part with up to 50 features rebuilds in under 2 s. The worst case
is an edit to the first feature, which replays all of them (architecture,
"Performance budgets"). `golden/fifty` is such a part: pockets, bosses,
holes, a fillet, a chamfer, a pattern and a mirror. The test replays all 50
features and prints the time, so every CI run records it.

NF-09: the same request gives the same result, to the last digit, however
often it is rebuilt.
"""

from __future__ import annotations

import json
import statistics
import time
from pathlib import Path
from typing import Any

import pytest

from acw_geometry import rebuild
from acw_geometry.rebuild import rebuild_part

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
FIFTY = GOLDEN / "fifty" / "requests" / "deck.json"
BUDGET_S = 2.0
RUNS = 3


def load(path: Path) -> dict[str, Any]:
    data: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    return data


def test_fifty_features_rebuild_within_the_budget(capsys: pytest.CaptureFixture[str]) -> None:
    request = load(FIFTY)
    assert len(request["features"]) == 50
    times = []
    for _ in range(RUNS):
        start = time.perf_counter()
        rebuild_part(request)
        times.append(time.perf_counter() - start)
    median = statistics.median(times)
    with capsys.disabled():
        print(f"\nNF-02: 50 features rebuilt in {median:.3f} s "
              f"(median of {RUNS}: {', '.join(f'{t:.3f}' for t in times)}; budget {BUDGET_S} s)")
    assert median < BUDGET_S


def test_a_body_is_checked_once_for_each_shape_it_takes(monkeypatch: pytest.MonkeyPatch) -> None:
    """The kernel's check takes a large share of a rebuild, and a feature
    that leaves the body alone, such as a sketch, needs none (NF-02)."""
    request = load(FIFTY)
    checked: list[tuple[str, Any]] = []
    check = rebuild._check

    def noted(shape: Any, feature: str) -> None:
        checked.append((feature, shape))
        check(shape, feature)

    monkeypatch.setattr(rebuild, "_check", noted)
    state, _ = rebuild.replay(request)
    # Once after each feature that changes the body, and after no sketch.
    assert [feature for feature, _ in checked] == [
        f["id"] for f in request["features"] if f["type"] != "sketch"]
    assert checked[-1][1] is state.bodies["main"].shape


@pytest.mark.parametrize("path", sorted(GOLDEN.glob("*/requests/*.json")),
                         ids=lambda p: f"{p.parent.parent.name}/{p.stem}")
def test_a_rebuild_repeats_itself_exactly(path: Path) -> None:
    request = load(path)
    first = rebuild_part(request)
    assert rebuild_part(request) == first
    # A request that went through JSON once more is the same request.
    assert rebuild_part(json.loads(json.dumps(request))) == first
