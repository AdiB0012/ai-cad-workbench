"""ACW-17: references inside one part survive upstream changes, or fail loudly.

The variants and the oracle live in ``one_part.py``. These tests pin the
outcome table that ``one_part.py`` prints.
"""

from __future__ import annotations

import math
from functools import cache

import pytest
from build123d import Face, Vector
from OCP.BRepAdaptor import BRepAdaptor_Surface

from features import HistoryResolver, rebuild
from naming import Ref
from one_part import BASELINE, V7_ALL, VARIANTS, Outcome, Variant, features, name_map, run_all


@cache
def outcomes() -> list[Outcome]:
    # Built on first use, not at import, so a failing variant fails its tests
    # instead of breaking the collection of every test.
    return run_all()


def outcome(variant: str, strategy: str) -> Outcome:
    return next(o for o in outcomes() if o.variant.key == variant and o.strategy == strategy)


@pytest.mark.parametrize("variant", ["V0", "V1", "V2", "V3", "V4", "V5", "V7b"])
def test_history_names_land_on_the_intended_faces(variant: str) -> None:
    o = outcome(variant, "history")
    assert o.wrong == []
    assert o.result.error is None
    assert o.result.valid
    assert o.result.solid is not None
    assert o.result.names.unnamed(o.result.solid) == []


def test_history_never_picks_a_wrong_face_silently() -> None:
    assert [o.variant.key for o in outcomes() if o.strategy == "history" and o.wrong] == []


def test_redrawn_edge_stops_the_rebuild_with_ref_not_found() -> None:
    err = outcome("V6", "history").result.error
    assert err is not None
    assert (err.code, err.feature, err.ref) == ("REF_NOT_FOUND", "h_front", "base.side[e_front]")


def test_split_face_stops_a_single_face_reference_with_ref_ambiguous() -> None:
    err = outcome("V7", "history").result.error
    assert err is not None
    assert (err.code, err.feature, err.ref) == ("REF_AMBIGUOUS", "h_top", "base.top")
    # A reference that accepts all fragments resolves both.
    resolved = next(r for r in outcome("V7b", "history").result.resolutions if r.feature == "h_top")
    assert len(resolved.shapes) == 2


def test_index_references_break_when_only_the_drawing_order_changes() -> None:
    # Same geometry, other drawing order: the front hole goes to the wrong face first.
    assert outcome("V4", "index").wrong[0] == ("h_front", "base.side[e_front]")
    assert outcome("V3", "index").wrong != []


def test_signature_references_pick_the_notch_floor_after_a_split_edge() -> None:
    assert outcome("V5", "signature").wrong[0] == ("h_front", "base.side[e_front]")


def test_names_do_not_depend_on_kernel_or_drawing_order() -> None:
    v0 = rebuild(features(BASELINE), HistoryResolver())
    again = rebuild(features(BASELINE), HistoryResolver())
    v4 = rebuild(features(next(v for v in VARIANTS if v.key == "V4")), HistoryResolver())
    assert name_map(v0) == name_map(again) == name_map(v4)


def test_names_survive_with_and_without_unify() -> None:
    for v in [*VARIANTS[:6], V7_ALL]:
        plain = rebuild(features(v), HistoryResolver(), unify=False)
        assert plain.error is None
        assert plain.solid is not None
        assert plain.names.unnamed(plain.solid) == []


def test_the_table_says_silently_only_when_the_rebuild_went_on() -> None:
    assert outcome("V3", "index").verdict.startswith("WRONG face, silently")
    v5 = outcome("V5", "index")
    assert v5.result.error is not None and "silently" not in v5.verdict
    assert v5.verdict.endswith("then KERNEL_FAILED in boss")
    # The signature's pick on the split face is now stopped by the placement check.
    assert outcome("V7", "signature").verdict.endswith("then INVALID_INPUT in h_top")


def test_a_hole_pattern_on_a_side_face_stays_in_its_plane() -> None:
    fs = features(BASELINE)[:2] + [
        {
            "id": "side_ring",
            "type": "hole_pattern",
            "on": Ref("base.side[e_right]"),
            "at": "mid",
            "radius_mm": 2.0,
            "count": 3,
            "d_mm": 1.0,
            "depth_mm": 2.0,
        }
    ]
    result = rebuild(fs, HistoryResolver())
    assert result.error is None and result.valid
    centre = Vector(30, 0, BASELINE.height_mm / 2)  # the middle of the right side
    for i in range(3):
        (floor,) = result.names.resolve(Ref(f"side_ring[{i}].floor"), "check")
        assert Face(floor).center().X == pytest.approx(30 - 2.0)  # 2 mm deep, into +X
        (wall,) = result.names.resolve(Ref(f"side_ring[{i}].wall"), "check")
        axis = BRepAdaptor_Surface(wall).Cylinder().Axis()
        loc = axis.Location()
        assert abs(axis.Direction().X()) == pytest.approx(1.0)
        assert math.hypot(loc.Y() - centre.Y, loc.Z() - centre.Z) == pytest.approx(2.0)


def test_a_position_off_the_resolved_face_stops_the_rebuild() -> None:
    # Into the slot: the right face (both fragments of base.top), the wrong place.
    fs = features(V7_ALL) + [
        {
            "id": "late",
            "type": "hole",
            "on": Ref("base.top", "all"),
            "at": (-10.0, 0.0),
            "d_mm": 2.0,
            "depth_mm": 3.0,
        }
    ]
    err = rebuild(fs, HistoryResolver()).error
    assert err is not None and (err.code, err.feature) == ("INVALID_INPUT", "late")
    # Into an earlier hole: "mid" of the front face is where h_front already is.
    second = dict(features(BASELINE)[3], id="h_front_2")
    err = rebuild(features(BASELINE) + [second], HistoryResolver()).error
    assert err is not None and (err.code, err.feature) == ("INVALID_INPUT", "h_front_2")


def test_a_kernel_failure_is_reported_not_raised() -> None:
    # A notch as wide as the plate makes a sketch edge of zero length.
    v = Variant("Vx", "notch at the corner", notch_mm=(30.0, 4.0))
    err = rebuild(features(v), HistoryResolver()).error
    assert err is not None and (err.code, err.feature) == ("KERNEL_FAILED", "base")
