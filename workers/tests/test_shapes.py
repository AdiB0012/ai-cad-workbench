"""Shapes drawn by their sizes: rectangles, slots and polygons (F-101, ACW-93).

The core sends a shape as its lines and arcs, each under `<shape>.<side>`
(Appendix B, 4.2), so the worker builds and names them like any other curve.
`golden/shapes/` holds what the core sends:

- a rounded plate, and the same plate with a larger corner radius;
- a plate with two slots, and the same plate with longer slots;
- a bar with the largest corner radius that fits, turned, with a hexagon and
  a triangle on it;
- a knob, turned about the inner side of its section.

The areas are worked out by hand from the sizes in the project's
`params.toml`, not read from the lines and arcs.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import pytest

from acw_geometry.errors import RebuildError
from acw_geometry.rebuild import rebuild_part

GOLDEN = Path(__file__).resolve().parents[2] / "golden" / "shapes" / "requests"
# Of the ticket: the areas hold within 0.01%.
AREA = 1e-4
PLATE_L, PLATE_W, PLATE_T = 60.0, 40.0, 6.0


def request(part: str, without: tuple[str, ...] = ()) -> dict[str, Any]:
    made = json.loads((GOLDEN / f"{part}.json").read_text(encoding="utf-8"))
    made["features"] = [f for f in made["features"] if f["id"] not in without]
    return made


def body(part: str, without: tuple[str, ...] = ()) -> dict[str, Any]:
    return rebuild_part(request(part, without))["bodies"]["main"]


def rounded_area(length: float, width: float, radius: float) -> float:
    """A rectangle less what its four round corners take off."""
    return length * width - (4.0 - math.pi) * radius**2


def slot_area(between: float, width: float) -> float:
    return between * width + math.pi * width**2 / 4.0


@pytest.mark.parametrize(("part", "radius"), [("rounded_plate", 5.0), ("rounded_plate_wider", 12.0)])
def test_a_rounded_plate_has_the_area_of_its_sizes(part: str, radius: float) -> None:
    plate = body(part, without=("stop", "rim"))
    want = rounded_area(PLATE_L, PLATE_W, radius)
    assert plate["volume_mm3"] / PLATE_T == pytest.approx(want, rel=AREA)
    assert plate["bbox_mm"]["size"] == pytest.approx([PLATE_L, PLATE_W, PLATE_T])


@pytest.mark.parametrize(("part", "between"), [("slotted_plate", 10.0), ("slotted_plate_longer", 16.0)])
def test_a_slotted_plate_has_the_area_of_its_sizes(part: str, between: float) -> None:
    plate = body(part, without=("mouth",))
    want = PLATE_L * PLATE_W - 2.0 * slot_area(between, 3.4)
    assert plate["volume_mm3"] / PLATE_T == pytest.approx(want, rel=AREA)


def test_turned_shapes_have_the_area_of_their_sizes() -> None:
    bar = body("turned_shapes", without=("nut", "boss", "pocket", "mark"))
    assert bar["volume_mm3"] / PLATE_T == pytest.approx(slot_area(40.0, 20.0), rel=AREA)
    # A hexagon 10 mm across its flats, 4 mm high.
    with_boss = body("turned_shapes", without=("pocket", "mark"))
    hexagon = 6.0 * 5.0**2 * math.tan(math.pi / 6.0)
    grown = with_boss["volume_mm3"] - bar["volume_mm3"]
    assert grown / 4.0 == pytest.approx(hexagon, rel=AREA)
    # A triangle with corners on a circle of 2.4 mm, 0.6 mm deep.
    triangle = 3.0 * math.sqrt(3.0) / 4.0 * 1.2**2
    cut = with_boss["volume_mm3"] - body("turned_shapes")["volume_mm3"]
    assert cut / 0.6 == pytest.approx(triangle, rel=AREA)


def test_a_knob_turned_about_a_side_of_its_section() -> None:
    knob = body("knob", without=("grip", "groove"))
    assert knob["volume_mm3"] == pytest.approx(math.pi * 12.0**2 * 4.0, rel=AREA)
    # The side on the axis makes no face.
    assert "knob.side[disc.west]" not in knob["names"]
    # Half of the slot lies inside the rim: 0.5 mm of its straight run of
    # 2 mm, and a quarter of a disc of 0.5 mm at each end (Pappus).
    straight = 0.5 * 2.0 * 11.75
    ends = math.pi * 0.5**2 / 2.0 * (12.0 - 4.0 * 0.5 / (3.0 * math.pi))
    cut = knob["volume_mm3"] - body("knob")["volume_mm3"]
    assert cut == pytest.approx(2.0 * math.pi * (straight + ends), rel=AREA)


@pytest.mark.parametrize(
    ("part", "changed", "fillet", "pieces"),
    [
        ("rounded_plate", "rounded_plate_wider", "rim", 8),
        ("slotted_plate", "slotted_plate_longer", "mouth", 8),
    ],
)
def test_a_fillet_beside_a_shape_stays_when_its_size_changes(
    part: str, changed: str, fillet: str, pieces: int
) -> None:
    """The names of a shape's sides do not follow its sizes (F-106)."""
    before, after = rebuild_part(request(part)), rebuild_part(request(changed))
    # The same names on as many faces, and every reference as it was.
    names = before["bodies"]["main"]["names"]
    assert after["bodies"]["main"]["names"] == names
    assert names[f"{fillet}.face"] == pieces
    assert after["references"] == before["references"]
    # The fillet takes material off both, so it did not come out empty.
    for name in (part, changed):
        assert body(name)["volume_mm3"] < body(name, without=(fillet,))["volume_mm3"] - 1.0


def test_a_side_the_largest_radius_takes_up_has_no_face() -> None:
    """Half the shorter side as the corner radius leaves out the two short
    sides, and nothing takes their place (F-106)."""
    made = request("turned_shapes", without=("nut", "boss", "pocket", "mark"))
    names = rebuild_part(made)["bodies"]["main"]["names"]
    assert "base.side[bar.south]" in names and "base.side[bar.east]" not in names
    sketch = {"id": "on_the_end", "type": "sketch", "body": "main", "hash": "0" * 64,
              "on": {"face": "base.side[bar.east]", "expect": "one"},
              "entities": [{"id": "p", "point": {"at_mm": [0.0, 0.0]}}]}
    made["features"].append(sketch)
    with pytest.raises(RebuildError) as stopped:
        rebuild_part(made)
    assert stopped.value.code == "REF_NOT_FOUND"
