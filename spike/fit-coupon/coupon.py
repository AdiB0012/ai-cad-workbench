"""Fit-test coupon for the R0 spike (ACW-16).

Two printed pieces:

- A plate with a row of round holes and a row of slots. Each column is one
  clearance step, engraved next to it in hundredths of a millimetre per side
  ("05" means 0.05 mm per side).
- A peg piece with one round peg and one rectangular key, both at the nominal
  size.

Push the peg into each hole and the key into each slot, from the top of the
plate. Note the smallest step that gives a press fit, a sliding fit and a
loose fit. The README says how to record the result.

The clearance steps are the test's design, not fit data. Measuring the fit is
what the coupon is for.

Run from the repository root:

    uv run --frozen --project spike/fit-coupon python spike/fit-coupon/coupon.py

R0 spike code: never shipped.
"""

from __future__ import annotations

import sys
import uuid
from pathlib import Path

from build123d import (
    Axis,
    Box,
    Cylinder,
    Mesher,
    Part,
    Pos,
    Unit,
    export_step,
    export_stl,
)

OUT = Path(__file__).resolve().parent / "out"

# Clearance per side, in mm, one step per column.
STEPS_MM = (0.00, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40)
PEG_D_MM = 6.0  # round peg and the nominal hole
KEY_W_MM = 6.0  # rectangular key and the nominal slot width
SLOT_L_MM = 10.0  # slot length; the key is shorter, so only the width is tested
KEY_L_MM = 9.0
PITCH_MM = 13.0  # distance between columns
PLATE_T_MM = 4.0
PLATE_W_MM = 40.0
HOLE_ROW_Y_MM = 13.0
LABEL_Y_MM = 3.5
SLOT_ROW_Y_MM = -10.0
LABEL_DEPTH_MM = 0.6
PEG_H_MM = 8.0
PEG_BASE_MM = (30.0, 14.0, 3.0)
PEG_TIP_CHAMFER_MM = 0.5  # eases insertion; the shank below it is what is tested
PLATE_GAP_MM = 10.0  # space between the two pieces on the build plate

# Seven-segment digits, so labels need no system font and always rebuild the same.
DIGIT_W_MM, DIGIT_H_MM, STROKE_MM = 3.6, 6.0, 0.8  # stroke: two 0.4 mm lines
SEGMENTS = {
    "a": (0.0, DIGIT_H_MM / 2 - STROKE_MM / 2, DIGIT_W_MM, STROKE_MM),
    "b": (DIGIT_W_MM / 2 - STROKE_MM / 2, DIGIT_H_MM / 4, STROKE_MM, DIGIT_H_MM / 2),
    "c": (DIGIT_W_MM / 2 - STROKE_MM / 2, -DIGIT_H_MM / 4, STROKE_MM, DIGIT_H_MM / 2),
    "d": (0.0, -DIGIT_H_MM / 2 + STROKE_MM / 2, DIGIT_W_MM, STROKE_MM),
    "e": (-DIGIT_W_MM / 2 + STROKE_MM / 2, -DIGIT_H_MM / 4, STROKE_MM, DIGIT_H_MM / 2),
    "f": (-DIGIT_W_MM / 2 + STROKE_MM / 2, DIGIT_H_MM / 4, STROKE_MM, DIGIT_H_MM / 2),
    "g": (0.0, 0.0, DIGIT_W_MM, STROKE_MM),
}
DIGITS = {
    "0": "abcdef",
    "1": "bc",
    "2": "abdeg",
    "3": "abcdg",
    "4": "bcfg",
    "5": "acdfg",
    "6": "acdefg",
    "7": "abc",
    "8": "abcdefg",
    "9": "abcdfg",
}


def column_x(i: int) -> float:
    return (i - (len(STEPS_MM) - 1) / 2) * PITCH_MM


def label_text(clearance_mm: float) -> str:
    return f"{round(clearance_mm * 100):02d}"


def digit(ch: str, x: float, y: float, z_top: float) -> Part:
    """One engraving tool for a seven-segment digit centred at (x, y)."""
    tool = Part()
    for seg in DIGITS[ch]:
        cx, cy, w, h = SEGMENTS[seg]
        tool += Pos(x + cx, y + cy, z_top) * Box(w, h, 2 * LABEL_DEPTH_MM)
    return tool


def plate() -> Part:
    length = len(STEPS_MM) * PITCH_MM
    body = Pos(0, 0, PLATE_T_MM / 2) * Box(length, PLATE_W_MM, PLATE_T_MM)
    for i, c in enumerate(STEPS_MM):
        x = column_x(i)
        body -= Pos(x, HOLE_ROW_Y_MM, PLATE_T_MM / 2) * Cylinder(PEG_D_MM / 2 + c, PLATE_T_MM * 2)
        body -= Pos(x, SLOT_ROW_Y_MM, PLATE_T_MM / 2) * Box(
            KEY_W_MM + 2 * c, SLOT_L_MM, PLATE_T_MM * 2
        )
        text = label_text(c)
        half = DIGIT_W_MM / 2 + 0.5
        for j, ch in enumerate(text):
            dx = -half if j == 0 else half
            body -= digit(ch, x + dx, LABEL_Y_MM, PLATE_T_MM)
    return body


def pegs() -> Part:
    bx, by, bz = PEG_BASE_MM
    body = Pos(0, 0, bz / 2) * Box(bx, by, bz)
    peg = Pos(-7.0, 0, bz + PEG_H_MM / 2) * Cylinder(PEG_D_MM / 2, PEG_H_MM)
    key = Pos(7.0, 0, bz + PEG_H_MM / 2) * Box(KEY_W_MM, KEY_L_MM, PEG_H_MM)
    body = body + peg + key
    tip_edges = body.edges().filter_by_position(Axis.Z, bz + PEG_H_MM, bz + PEG_H_MM)
    return body.chamfer(PEG_TIP_CHAMFER_MM, PEG_TIP_CHAMFER_MM, tip_edges)


def build_plate_layout() -> dict[str, Part]:
    """Both pieces as they sit on the build plate: the peg piece in front of
    the plate, with a gap, so a slicer loads them apart."""
    peg_y = -(PLATE_W_MM / 2 + PLATE_GAP_MM + PEG_BASE_MM[1] / 2)
    return {"fit_coupon_plate": plate(), "fit_coupon_pegs": Pos(0, peg_y, 0) * pegs()}


def export(out: Path = OUT) -> list[Path]:
    """Write STL and STEP for each piece, and one 3MF with both, laid out apart."""
    out.mkdir(parents=True, exist_ok=True)
    written: list[Path] = []
    mesher = Mesher(unit=Unit.MM)
    for name, part in build_plate_layout().items():
        for suffix, writer in ((".stl", export_stl), (".step", export_step)):
            path = out / f"{name}{suffix}"
            writer(part, path)
            written.append(path)
        # A fixed id per piece keeps the 3MF the same on every run.
        mesher.add_shape(part, part_number=name, uuid_value=uuid.uuid5(uuid.NAMESPACE_URL, name))
    _fixed_uuids(mesher)
    path = out / "fit_coupon.3mf"
    mesher.write(str(path))
    written.append(path)
    return written


def _fixed_uuids(mesher: Mesher) -> None:
    """Give every object, component and build item a fixed UUID.

    build123d's Mesher wraps each mesh in a components object, and lib3mf gives
    the wrappers and build items random UUIDs. Fixed ones make the 3MF the same
    on every run.
    """
    model = mesher.model
    objects = model.GetObjects()
    i = 0
    while objects.MoveNext():
        obj = objects.GetCurrentObject()
        obj.SetUUID(str(uuid.uuid5(uuid.NAMESPACE_URL, f"acw-fit-coupon/object/{i}")))
        if obj.IsComponentsObject():
            components = model.GetComponentsObjectByID(obj.GetResourceID())
            for j in range(components.GetComponentCount()):
                components.GetComponent(j).SetUUID(
                    str(uuid.uuid5(uuid.NAMESPACE_URL, f"acw-fit-coupon/object/{i}/component/{j}"))
                )
        i += 1
    model.SetBuildUUID(str(uuid.uuid5(uuid.NAMESPACE_URL, "acw-fit-coupon/build")))
    items = model.GetBuildItems()
    k = 0
    while items.MoveNext():
        items.GetCurrent().SetUUID(str(uuid.uuid5(uuid.NAMESPACE_URL, f"acw-fit-coupon/item/{k}")))
        k += 1


def main() -> int:
    for path in export():
        print(f"wrote {path.relative_to(Path.cwd()) if path.is_relative_to(Path.cwd()) else path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
