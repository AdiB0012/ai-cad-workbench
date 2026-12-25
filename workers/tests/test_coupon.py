"""The calibration wizard's fit-test coupon (F-501): the request the app
makes (`golden/fit-coupon/requests/fit_coupon.json`, kept up to date by
`crates/acw-app/tests/coupon.rs`) rebuilds to holes, slots, a peg and a
key of exactly the sizes the coupon's steps name. The peg goes into every
hole and the key into every slot, held as the wizard shows it. The coupon
passes the print checks and exports as one 3MF with a closed object for
each piece."""

from __future__ import annotations

import io
import json
import math
import time
import zipfile
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.TopoDS import TopoDS_Shape

from acw_geometry import cache
from acw_geometry.checks import check
from acw_geometry.export import export_part
from acw_geometry.rebuild import Replay, measure, replay

REQUEST = Path(__file__).resolve().parents[2] / "golden" / "fit-coupon" / "requests" / "fit_coupon.json"
# The R0 coupon's design (spike/fit-coupon/coupon.py); the rules engine's
# test `crates/acw-rules/tests/r0_coupon.rs` holds the app to it.
STEPS_MM = (0.00, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40)
PEG_D_MM = 6.0
PLATE_T_MM = 4.0
PEG_H_MM = 8.0
# How far a tip is out below the plate when a piece is tried.
TIP_OUT_MM = 1.0
# The coupon must not slow the wizard down: one rebuild of the coupon.
REBUILD_BUDGET_S = 10.0


def label(step: float) -> str:
    return f"{round(step * 100):02d}"


@pytest.fixture(scope="module")
def request_() -> dict[str, Any]:
    return json.loads(REQUEST.read_text())


@pytest.fixture(scope="module")
def built(request_: dict[str, Any]) -> Replay:
    started = time.perf_counter()
    state, _ = replay(request_)
    took = time.perf_counter() - started
    print(f"the coupon rebuilt in {took:.3f} s")
    assert took < REBUILD_BUDGET_S
    return state


def face(state: Replay, name: str) -> Any:
    (found,) = state.faces(name, "one", "test")
    return found


def centre(state: Replay, name: str) -> gp_Pnt:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face(state, name), props)
    return props.CentreOfMass()


def centre_x(state: Replay, name: str) -> float:
    return centre(state, name).X()


def radius(state: Replay, name: str) -> float:
    return BRepAdaptor_Surface(face(state, name)).Cylinder().Radius()


def test_every_hole_is_the_peg_plus_twice_its_step(built: Replay) -> None:
    for step in STEPS_MM:
        assert radius(built, f"hole_{label(step)}[h].wall") == pytest.approx(
            PEG_D_MM / 2 + step, abs=1e-9)


def test_every_slot_is_the_key_plus_twice_its_step(built: Replay) -> None:
    for step in STEPS_MM:
        tag = label(step)
        width = (centre_x(built, f"slot_cut.side[s{tag}_right]")
                 - centre_x(built, f"slot_cut.side[s{tag}_left]"))
        assert width == pytest.approx(PEG_D_MM + 2 * step, abs=1e-9)


def test_the_peg_and_the_key_are_the_nominal_size(built: Replay) -> None:
    assert radius(built, "peg.side[c]") == pytest.approx(PEG_D_MM / 2, abs=1e-9)
    width = centre_x(built, "key.side[k_right]") - centre_x(built, "key.side[k_left]")
    assert width == pytest.approx(PEG_D_MM, abs=1e-9)


def apart(a: TopoDS_Shape, b: TopoDS_Shape) -> float:
    return BRepExtrema_DistShapeShape(a, b).Value()


def shared_mm3(a: TopoDS_Shape, b: TopoDS_Shape) -> float:
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(BRepAlgoAPI_Common(a, b).Shape(), props)
    return props.Mass()


def places() -> list[tuple[str, str, float]]:
    """Each hole with the peg and each slot with the key: the piece, a face
    whose centre is the middle of the opening, and the step."""
    return [("peg", f"hole_{label(step)}[h].wall", step) for step in STEPS_MM] + [
        ("key", f"slot_cut.side[s{label(step)}_", step) for step in STEPS_MM]


@pytest.mark.parametrize(("piece", "opening", "step"), places())
def test_a_piece_goes_through_its_opening_and_nothing_else_meets_the_plate(
        built: Replay, piece: str, opening: str, step: float) -> None:
    """ACW-225: held by its grip and turned over, the piece goes into the
    opening from the top until its tip is out below the plate."""
    if piece == "peg":
        middle = centre(built, opening)
    else:
        left, right = centre(built, f"{opening}left]"), centre(built, f"{opening}right]")
        middle = gp_Pnt((left.X() + right.X()) / 2, (left.Y() + right.Y()) / 2, 0)
    tip = centre(built, f"{piece}.end")
    over = gp_Trsf()
    over.SetRotation(gp_Ax1(tip, gp_Dir(0, 1, 0)), math.pi)
    down = gp_Trsf()
    down.SetTranslation(gp_Vec(tip, gp_Pnt(middle.X(), middle.Y(), -TIP_OUT_MM)))
    move = down.Multiplied(over)

    def held(shape: TopoDS_Shape) -> TopoDS_Shape:
        return BRepBuilderAPI_Transform(shape, move, True).Shape()

    plate = built.bodies["plate"].shape
    # The shank has the step's clearance on every side, and is no deeper in
    # the plate where the step is 0: there the two only touch.
    whole = held(built.bodies[piece].shape)
    assert apart(whole, plate) == pytest.approx(step, abs=1e-6)
    assert shared_mm3(whole, plate) == pytest.approx(0.0, abs=1e-6)
    # Every face of the grip stays above the plate.
    grip = [f for name in built.bodies[piece].names.counts()
            if name.startswith(f"{piece}_grip.") for f in built.faces(name, "one", "test")]
    assert len(grip) >= 3
    for found in grip:
        assert apart(held(found), plate) >= PEG_H_MM - PLATE_T_MM - TIP_OUT_MM - 1e-6


def test_each_piece_is_one_solid_and_every_step_has_its_label(
        built: Replay, request_: dict[str, Any]) -> None:
    assert sorted(built.bodies) == ["key", "peg", "plate"]
    for name, body in built.bodies.items():
        assert measure(body.shape)["solids"] == 1, name
    labels = {f["id"]: f for f in request_["features"] if f["type"] == "text"}
    assert ["".join(letter["char"] for letter in labels[f"label_{label(step)}"]["letters"])
            for step in STEPS_MM] == [label(step) for step in STEPS_MM]
    for step in STEPS_MM:
        # Each label stands in its hole's column.
        assert labels[f"label_{label(step)}"]["at_mm"][0] == pytest.approx(
            centre_x(built, f"hole_{label(step)}[h].wall"), abs=1e-6)


def test_the_coupon_passes_the_print_checks(request_: dict[str, Any]) -> None:
    """With the limits of PLA on a P1S with its 0.4 mm nozzle (F-504)."""
    hang = {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08}
    wall = {"max_lean_deg": 45.0}
    found = check({**request_, "checks": {
        "overhang": hang,
        "horizontal_hole": {**hang, "max_d_mm": 6.35},
        "bridge": {**hang, "max_span_mm": 10.0},
        "island": {"min_gap_mm": 0.08},
        "trapped_volume": {**hang, "max_d_mm": 6.35, "max_span_mm": 10.0},
        "min_wall": {**wall, "min_mm": 0.84},
        "smallest_feature": {**wall, "min_mm": 0.4},
    }})
    for name, answer in found.items():
        if name != "part":
            assert answer["faces"] == [] and answer["unnamed"] == 0, (name, answer)


def test_the_coupon_exports_as_one_3mf_with_every_piece(request_: dict[str, Any],
                                                        tmp_path: Path) -> None:
    cache.set_app_cache(str(tmp_path))
    try:
        folder = tmp_path / ".cache" / "export"
        result = export_part({**request_, "format": "3mf", "out_dir": str(folder)})
    finally:
        cache.set_app_cache(None)
    data = (folder / result["file"]).read_bytes()
    model = zipfile.ZipFile(io.BytesIO(data)).read("3D/3dmodel.model").decode()
    for name in ("plate", "peg", "key"):
        assert f'name="{name}"' in model
    assert set(result["bodies"]) == {"plate", "peg", "key"}
