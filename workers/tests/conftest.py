"""What every test of the worker starts with."""

from __future__ import annotations

from collections.abc import Iterator

import pytest

from acw_geometry.kept import KEPT


@pytest.fixture(autouse=True)
def nothing_kept() -> Iterator[None]:
    """No test finds the solids of another one, and none leaves a folder for
    them open."""
    KEPT.forget()
    yield
    KEPT.forget()
