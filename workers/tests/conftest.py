"""What every test of the worker starts with."""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

import pytest

from acw_geometry import cache
from acw_geometry.kept import KEPT

IMPORTS = Path(__file__).resolve().parents[2] / "golden" / "imports" / "project" / "references"


@pytest.fixture(autouse=True)
def nothing_kept() -> Iterator[None]:
    """No test finds the solids of another one, and none leaves a folder for
    them open."""
    KEPT.forget()
    yield
    KEPT.forget()


@pytest.fixture(autouse=True)
def golden_files() -> Iterator[None]:
    """The files of the golden project `imports` are found, as the core names
    their folder with each request (F-700)."""
    cache.set_files([str(IMPORTS)])
    yield
    cache.set_files(None)
