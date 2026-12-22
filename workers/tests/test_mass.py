"""What each body's rebuild result holds for the mass estimate (F-600):
the centre and inertia of its volume and of its surface, for a density of
1, which the core weighs with the material, the walls and the infill."""

from __future__ import annotations

from typing import Any

import pytest

from acw_geometry.rebuild import rebuild_part

from test_rebuild import extrude, main, part, rect, sketch


def box(x0: float, y0: float, x1: float, y1: float, height: float) -> list[dict[str, Any]]:
    return [sketch("outline", rect("e", x0, y0, x1, y1)), extrude("block", "outline", height)]


def test_a_box_has_its_centre_in_the_middle_and_the_textbook_inertia() -> None:
    # 40 × 20 × 6 mm, from (10, -5, 0): centre (30, 5, 3).
    body = main(rebuild_part(part(*box(10, -5, 50, 15, 6))))
    assert body["centre_mm"] == pytest.approx([30.0, 5.0, 3.0])
    a, b, c = 40.0, 20.0, 6.0
    v = a * b * c
    # Solid box about its centre: V/12 (b² + c²) and so on, no products.
    assert body["inertia_mm5"] == pytest.approx(
        [v * (b * b + c * c) / 12, v * (a * a + c * c) / 12, v * (a * a + b * b) / 12, 0, 0, 0],
        abs=1e-6 * v * a * a)
    # The surface's centre is the box's too, and its inertia that of the six
    # faces, each a thin plate.
    assert body["area_centre_mm"] == pytest.approx([30.0, 5.0, 3.0])
    ixx = (2 * a * b * (b * b / 12 + c * c / 4)      # top and bottom
           + 2 * a * c * (c * c / 12 + b * b / 4)    # front and back
           + 2 * b * c * (b * b + c * c) / 12)       # the two ends
    assert body["area_inertia_mm4"][0] == pytest.approx(ixx)
    assert body["area_inertia_mm4"][3:] == pytest.approx([0, 0, 0], abs=1e-6 * ixx)


def test_an_l_shape_has_products_of_inertia_with_the_tensors_sign() -> None:
    # Two 1 mm thick plates make an L: [0,20]×[0,10] and [0,10]×[10,30].
    result = rebuild_part(part(
        sketch("outline", [
            {"id": "a", "line": {"from_mm": [0.0, 0.0], "to_mm": [20.0, 0.0]}},
            {"id": "b", "line": {"from_mm": [20.0, 0.0], "to_mm": [20.0, 10.0]}},
            {"id": "c", "line": {"from_mm": [20.0, 10.0], "to_mm": [10.0, 10.0]}},
            {"id": "d", "line": {"from_mm": [10.0, 10.0], "to_mm": [10.0, 30.0]}},
            {"id": "e", "line": {"from_mm": [10.0, 30.0], "to_mm": [0.0, 30.0]}},
            {"id": "f", "line": {"from_mm": [0.0, 30.0], "to_mm": [0.0, 0.0]}},
        ]),
        extrude("block", "outline", 1.0),
    ))
    body = main(result)
    # Each plate is 200 mm³; their centres are (10, 5) and (5, 20).
    assert body["centre_mm"] == pytest.approx([7.5, 12.5, 0.5])
    # ∫(x - 7.5)(y - 12.5) dV over both plates, from their own centres:
    # 200 · (2.5 · -7.5) + 200 · (-2.5 · 7.5) = -7500. The tensor holds -∫xy.
    assert body["inertia_mm5"][3] == pytest.approx(7500.0)
    assert body["inertia_mm5"][4:] == pytest.approx([0.0, 0.0], abs=1e-6)


def test_every_body_carries_them() -> None:
    result = rebuild_part(part(
        *box(-20, -10, 20, 10, 6),
        sketch("other", rect("o", 30, 0, 40, 10)),
        extrude("tool", "other", 5.0, body="cutter"),
    ))
    for body in result["bodies"].values():
        for key, size in (("centre_mm", 3), ("inertia_mm5", 6), ("area_centre_mm", 3),
                          ("area_inertia_mm4", 6)):
            assert len(body[key]) == size, key
    assert result["bodies"]["cutter"]["centre_mm"] == pytest.approx([35.0, 5.0, 2.5])
