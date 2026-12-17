"""ACW-18: two parts follow one shared interface, with no edits to either part."""

from __future__ import annotations

import pytest

from naming import Ref, RefError
from two_parts import (
    BASELINE,
    MOUNT,
    PARTS,
    Project,
    Use,
    affected,
    build,
    changes,
    line_up,
    resolve,
)

CHANGES = {c.key: c for c in changes()}


@pytest.mark.parametrize("key", list(CHANGES))
def test_both_parts_line_up_after_the_change(key: str) -> None:
    c = CHANGES[key]
    plate, mount = build(c.project)
    assert line_up(plate, mount, c.project) == []


@pytest.mark.parametrize("key", ["C1", "C2", "C3", "C4", "C7"])
def test_a_mount_with_copied_numbers_drifts(key: str) -> None:
    # The control: the same check catches a part that does not follow.
    c = CHANGES[key]
    plate, mount = build(c.project, mount=resolve(MOUNT, BASELINE))
    assert line_up(plate, mount, c.project) != []


def test_parts_name_only_their_own_faces_and_shared_elements() -> None:
    for part in PARTS.values():
        own = {f["id"] for f in part}
        for f in part:
            for v in f.values():
                if isinstance(v, Ref):
                    assert v.name.split(".")[0] in own
                if isinstance(v, Use):
                    assert v.source == "skeleton" or v.source in BASELINE.interfaces


def test_the_change_lists_the_parts_it_reaches_before_it_is_applied() -> None:
    assert affected({"motor_mount"}, BASELINE) == {
        "geometry": ["mount", "plate"],
        "placement": ["mount"],
    }
    # Moving the interface on the skeleton rebuilds the plate and only moves the mount.
    assert affected({"skeleton.mount_origin"}, BASELINE) == {
        "geometry": ["plate"],
        "placement": ["mount"],
    }
    assert affected({"skeleton.unused"}, BASELINE) == {"geometry": [], "placement": []}


def test_a_missing_interface_stops_the_part_that_names_it() -> None:
    empty = Project(points_mm=BASELINE.points_mm, planes_mm=BASELINE.planes_mm)
    with pytest.raises(RefError) as err:
        resolve(MOUNT, empty)
    assert (err.value.code, err.value.feature, err.value.ref) == (
        "REF_NOT_FOUND",
        "body",
        "motor_mount.outline",
    )
