"""ACW-16: the coupon has exactly the clearance steps it is labelled with."""

from __future__ import annotations

import hashlib
import math
import zipfile
from pathlib import Path

import pytest
from build123d import GeomType, Mesher, Part, Vector
from OCP.BRepAdaptor import BRepAdaptor_Surface

from coupon import (
    DIGIT_W_MM,
    DIGITS,
    HOLE_ROW_Y_MM,
    KEY_W_MM,
    LABEL_DEPTH_MM,
    LABEL_Y_MM,
    PEG_D_MM,
    PITCH_MM,
    PLATE_T_MM,
    PLATE_W_MM,
    SEGMENTS,
    SLOT_L_MM,
    SLOT_ROW_Y_MM,
    STEPS_MM,
    build_plate_layout,
    column_x,
    export,
    label_text,
    pegs,
    plate,
)

P1_PLATE_MM = 256.0
PLATE = plate()
PEGS = pegs()


def cylinders(part: Part) -> list[tuple[float, float, float]]:
    """(x, y, radius) of every cylindrical face along Z."""
    found = []
    for face in part.faces().filter_by(GeomType.CYLINDER):
        cyl = BRepAdaptor_Surface(face.wrapped).Cylinder()
        loc, d = cyl.Axis().Location(), cyl.Axis().Direction()
        assert abs(abs(d.Z()) - 1) < 1e-9
        found.append((loc.X(), loc.Y(), cyl.Radius()))
    return found


def x_walls(part: Part, x_min: float, x_max: float, y: float) -> list[float]:
    """X positions of planar faces facing ±X that cross the line at ``y``."""
    xs = []
    for face in part.faces().filter_by(GeomType.PLANE):
        n = face.normal_at()
        bb = face.bounding_box()
        if abs(abs(n.X) - 1) < 1e-9 and x_min < bb.min.X < x_max and bb.min.Y <= y <= bb.max.Y:
            xs.append(round(bb.min.X, 9))
    return sorted(set(xs))


def y_walls(part: Part, x_min: float, x_max: float) -> list[float]:
    """Y positions of planar faces facing ±Y that lie between x_min and x_max,
    below the plate's top: the ends of a slot."""
    ys = []
    for face in part.faces().filter_by(GeomType.PLANE):
        n = face.normal_at()
        bb = face.bounding_box()
        if abs(abs(n.Y) - 1) < 1e-9 and x_min < bb.min.X and bb.max.X < x_max:
            if bb.min.Y > -PLATE_W_MM / 2 + 1e-9 and bb.max.Y < PLATE_W_MM / 2 - 1e-9:
                if bb.size.Z > PLATE_T_MM - LABEL_DEPTH_MM:  # full-height walls only
                    ys.append(round(bb.min.Y, 9))
    return sorted(set(ys))


def engraved_digit(x_centre: float) -> str | None:
    """Read back the seven-segment digit engraved at ``x_centre``: a segment is
    lit when the plate has no material at its middle, just below the top."""
    z = PLATE_T_MM - LABEL_DEPTH_MM / 2
    lit = "".join(
        seg
        for seg, (cx, cy, _, _) in SEGMENTS.items()
        if not PLATE.is_inside(Vector(x_centre + cx, LABEL_Y_MM + cy, z))
    )
    return next((ch for ch, segs in DIGITS.items() if segs == lit), None)


def test_both_pieces_are_valid_single_solids_that_fit_the_p1() -> None:
    for part in (PLATE, PEGS):
        assert part.is_valid
        assert len(part.solids()) == 1
        size = part.bounding_box().size
        assert size.X <= P1_PLATE_MM and size.Y <= P1_PLATE_MM
    size = PLATE.bounding_box().size
    assert (size.X, size.Y, size.Z) == pytest.approx(
        (len(STEPS_MM) * PITCH_MM, PLATE_W_MM, PLATE_T_MM)
    )


@pytest.mark.parametrize("i", range(len(STEPS_MM)))
def test_each_hole_is_the_peg_plus_its_step(i: int) -> None:
    x = column_x(i)
    holes = [(cy, r) for cx, cy, r in cylinders(PLATE) if abs(cx - x) < 1e-9]
    assert len(holes) == 1
    cy, r = holes[0]
    assert cy == pytest.approx(HOLE_ROW_Y_MM, abs=1e-9)
    assert r == pytest.approx(PEG_D_MM / 2 + STEPS_MM[i], abs=1e-9)


@pytest.mark.parametrize("i", range(len(STEPS_MM)))
def test_each_slot_is_the_key_plus_its_step_on_both_sides(i: int) -> None:
    x = column_x(i)
    walls = x_walls(PLATE, x - PITCH_MM / 2, x + PITCH_MM / 2, SLOT_ROW_Y_MM)
    assert len(walls) == 2
    assert walls[1] - walls[0] == pytest.approx(KEY_W_MM + 2 * STEPS_MM[i], abs=1e-9)
    assert (walls[0] + walls[1]) / 2 == pytest.approx(x, abs=1e-9)
    ends = y_walls(PLATE, x - PITCH_MM / 2, x + PITCH_MM / 2)
    assert ends == pytest.approx(
        [SLOT_ROW_Y_MM - SLOT_L_MM / 2, SLOT_ROW_Y_MM + SLOT_L_MM / 2], abs=1e-9
    )


def test_peg_and_key_are_nominal() -> None:
    assert [r for _, _, r in cylinders(PEGS)] == [pytest.approx(PEG_D_MM / 2)]
    walls = x_walls(PEGS, 0.0, 15.0, 0.0)
    assert walls[-1] - walls[0] == pytest.approx(KEY_W_MM)


@pytest.mark.parametrize("i", range(len(STEPS_MM)))
def test_each_column_is_engraved_with_its_own_step(i: int) -> None:
    # Read the label back from the geometry, so a swapped or missing label fails.
    half = DIGIT_W_MM / 2 + 0.5
    x = column_x(i)
    read = f"{engraved_digit(x - half)}{engraved_digit(x + half)}"
    assert read == label_text(STEPS_MM[i])


def test_labels_name_every_step_and_are_cut() -> None:
    assert [label_text(c) for c in STEPS_MM] == ["00", "05", "10", "15", "20", "25", "30", "40"]
    assert all(set(label_text(c)) <= DIGITS.keys() for c in STEPS_MM)
    # Box minus holes and slots; the engraved labels remove more.
    holes = sum(math.pi * (PEG_D_MM / 2 + c) ** 2 for c in STEPS_MM) * PLATE_T_MM
    slots = sum((KEY_W_MM + 2 * c) * 10.0 for c in STEPS_MM) * PLATE_T_MM
    uncut = len(STEPS_MM) * PITCH_MM * PLATE_W_MM * PLATE_T_MM - holes - slots
    assert 30.0 < uncut - PLATE.volume < 200.0


def test_the_pieces_lie_apart_on_the_build_plate(tmp_path: Path) -> None:
    layout = list(build_plate_layout().values())
    assert (layout[0] & layout[1]).volume == pytest.approx(0.0)
    # The 3MF a slicer loads holds them apart too, and inside the P1's plate.
    path = next(p for p in export(tmp_path) if p.suffix == ".3mf")
    shapes = Mesher().read(str(path))
    assert len(shapes) == 2
    a, b = (s.bounding_box() for s in shapes)
    assert a.max.Y < b.min.Y or b.max.Y < a.min.Y
    xs, ys = (
        [v.X for v in (a.min, a.max, b.min, b.max)],
        [v.Y for v in (a.min, a.max, b.min, b.max)],
    )
    assert max(xs) - min(xs) <= P1_PLATE_MM and max(ys) - min(ys) <= P1_PLATE_MM


def test_export_is_the_same_on_every_run(tmp_path: Path) -> None:
    first = {p.name: p for p in export(tmp_path / "a")}
    second = {p.name: p for p in export(tmp_path / "b")}
    for name in ("fit_coupon_plate.stl", "fit_coupon_pegs.stl"):
        assert first[name].read_bytes() == second[name].read_bytes()

    # A 3MF is a zip: compare its entries, not the archive's time stamps.
    def entries(path: Path) -> dict[str, str]:
        with zipfile.ZipFile(path) as z:
            return {n: hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist()}

    assert entries(first["fit_coupon.3mf"]) == entries(second["fit_coupon.3mf"])
