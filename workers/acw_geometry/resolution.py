"""How closely an export's triangles follow the surfaces (F-702; architecture,
"Worker API", `export`).

The core decides the numbers and sends them as `resolution`; without the field
an export is at its finest. This module needs no kernel, so the message loop
checks a request before the kernel has loaded.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

# The most a request may ask for: a round face of six sides.
MAX_ERROR_MM = 1.0
MAX_TURN_DEG = 60.0


@dataclass(frozen=True)
class Resolution:
    """What a mesh must keep to."""

    # The farthest a triangle may lie from the surface.
    max_error_mm: float
    # What neighbouring facets of a round face may differ by.
    max_turn_deg: float


# The finest one, whose tolerances are fixed (NF-09).
FINEST = Resolution(max_error_mm=0.01, max_turn_deg=5.0)


def resolution_request(value: object) -> Resolution:
    """The checked `resolution` field: `max_error_mm` and `max_turn_deg`, two
    numbers no finer than `FINEST`. Raises `ValueError` with the reason
    otherwise."""
    if not isinstance(value, dict) or set(value) != {"max_error_mm", "max_turn_deg"}:
        raise ValueError("a resolution takes max_error_mm and max_turn_deg")
    return Resolution(
        _within("max_error_mm", value["max_error_mm"], FINEST.max_error_mm, MAX_ERROR_MM),
        _within("max_turn_deg", value["max_turn_deg"], FINEST.max_turn_deg, MAX_TURN_DEG))


def _within(name: str, value: object, low: float, high: float) -> float:
    if (not isinstance(value, (int, float)) or isinstance(value, bool)
            or not math.isfinite(value) or not low <= value <= high):
        raise ValueError(f"{name} of a resolution is a number from {low:g} to {high:g}")
    return float(value)
