"""How far a part reaches over the plate, each way round (F-802).

A long part may fit a plate on the slant that it fits neither along X nor
along Y. Its box says too little about that: the corners of a box that is
turned stick out further than the part does. So the core gets, for each whole
degree, how far the part reaches from the origin in that direction, and works
out the room it takes however it is turned (`acw_print::outline`).
"""

from __future__ import annotations

import math
from collections.abc import Sequence

import numpy as np
from numpy.typing import NDArray

# A way to lie whose sides along the plate are all shorter fits every printer
# straight, so `orient.py` leaves its reach out. The smallest plates are 120 mm
# wide.
LONG_MM = 100.0

# How many digits of a reach are kept, in mm.
DIGITS = 6

Points = NDArray[np.float64]


def reach_of(meshes: Sequence[tuple[Points, float]],
             rows: Sequence[Sequence[float]]) -> list[float]:
    """How far the part reaches from the origin in each whole degree along the
    plate, counter-clockwise from +X. `meshes` are the points of each body, as
    modeled, with how far its surface may lie outside them. The first two of
    `rows` turn a point the way the part lies."""
    far = np.full(360, -math.inf)
    for points, stray in meshes:
        # Written out, so that the sum's order does not depend on the machine.
        x, y = (points[:, 0] * row[0] + points[:, 1] * row[1] + points[:, 2] * row[2]
                for row in rows[:2])
        for deg in range(180):
            cos, sin = _way(deg)
            along = x * cos + y * sin
            far[deg] = max(far[deg], float(along.max()) + stray)
            far[deg + 180] = max(far[deg + 180], -float(along.min()) + stray)
    return [round(float(mm), DIGITS) + 0.0 for mm in far]


def _way(deg: int) -> tuple[float, float]:
    """The cosine and the sine of `deg` degrees: exact along Y."""
    if deg == 90:
        return 0.0, 1.0
    return math.cos(math.radians(deg)), math.sin(math.radians(deg))
