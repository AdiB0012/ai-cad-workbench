"""The calibration wizard's fit-test coupon (F-501): the request the app
makes (`golden/fit-coupon/requests/fit_coupon.json`, kept up to date by
`crates/acw-app/tests/coupon.rs`) rebuilds to holes, slots, a peg and a
key of exactly the sizes the coupon's steps name, and exports as one 3MF
with a closed object for each piece."""

from __future__ import annotations

import io
import json
import time
import zipfile
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps

from acw_geometry import cache
from acw_geometry.export import export_part
from acw_geometry.rebuild import Replay, replay

REQUEST = Path(__file__).resolve().parents[2] / "golden" / "fit-coupon" / "requests" / "fit_coupon.json"
# The R0 coupon's design (spike/fit-coupon/coupon.py); the rules engine's
# test `crates/acw-rules/tests/r0_coupon.rs` holds the app to it.
STEPS_MM = (0.00, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40)
PEG_D_MM = 6.0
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


def centre_x(state: Replay, name: str) -> float:
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face(state, name), props)
    return props.CentreOfMass().X()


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


def test_each_piece_is_one_solid_and_every_label_is_engraved(built: Replay) -> None:
    assert sorted(built.bodies) == ["pegs", "plate"]
    counts = built.bodies["plate"].names.counts()
    sides = [n for n, c in counts.items() if n.startswith("label_cut.side[") and c]
    # 80 segments of four sides each: "00" to "40".
    assert len(sides) == 320


def test_the_coupon_exports_as_one_3mf_with_both_pieces(request_: dict[str, Any],
                                                        tmp_path: Path) -> None:
    cache.set_app_cache(str(tmp_path))
    try:
        folder = tmp_path / ".cache" / "export"
        result = export_part({**request_, "format": "3mf", "out_dir": str(folder)})
    finally:
        cache.set_app_cache(None)
    data = (folder / result["file"]).read_bytes()
    model = zipfile.ZipFile(io.BytesIO(data)).read("3D/3dmodel.model").decode()
    assert 'name="plate"' in model and 'name="pegs"' in model
    assert set(result["bodies"]) == {"plate", "pegs"}
