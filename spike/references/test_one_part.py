"""ACW-17: references inside one part survive upstream changes, or fail loudly.

The variants and the oracle live in ``one_part.py``. These tests pin the
outcome table that ``one_part.py`` prints.
"""

from __future__ import annotations

import pytest

from features import HistoryResolver, rebuild
from one_part import BASELINE, V7_ALL, VARIANTS, Outcome, features, name_map, run_all

OUTCOMES = run_all()


def outcome(variant: str, strategy: str) -> Outcome:
    return next(o for o in OUTCOMES if o.variant.key == variant and o.strategy == strategy)


@pytest.mark.parametrize("variant", ["V0", "V1", "V2", "V3", "V4", "V5", "V7b"])
def test_history_names_land_on_the_intended_faces(variant: str) -> None:
    o = outcome(variant, "history")
    assert o.wrong == []
    assert o.result.error is None
    assert o.result.valid
    assert o.result.solid is not None
    assert o.result.names.unnamed(o.result.solid) == []


def test_history_never_picks_a_wrong_face_silently() -> None:
    assert [o.variant.key for o in OUTCOMES if o.strategy == "history" and o.wrong] == []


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
