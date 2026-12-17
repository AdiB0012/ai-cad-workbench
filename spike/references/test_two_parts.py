"""ACW-18: two parts follow one shared interface, with no edits to either part."""

from __future__ import annotations

from dataclasses import replace

import pytest

from features import InputError
from naming import Ref, RefError
from two_parts import (
    BASELINE,
    MOUNT,
    PARTS,
    PLATE,
    Project,
    Use,
    affected,
    build,
    changes,
    line_up,
    resolve,
    with_interface,
)

CHANGES = {c.key: c for c in changes()}


@pytest.mark.parametrize("key", list(CHANGES))
def test_both_parts_line_up_after_the_change(key: str) -> None:
    c = CHANGES[key]
    plate, mount = build(c.project)
    assert line_up(plate, mount, c.project) == []


@pytest.mark.parametrize("key", ["C1", "C2", "C3", "C4", "C7", "C9"])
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


def test_a_table_change_lists_only_the_side_that_reads_the_row() -> None:
    # targets.lock rows are dependencies too (AD-13).
    assert affected({"targets.fit.slide.radial"}, BASELINE) == {
        "geometry": ["plate"],
        "placement": [],
    }
    assert affected({"targets.hole.M3.heat_insert"}, BASELINE) == {
        "geometry": ["mount"],
        "placement": [],
    }


@pytest.mark.parametrize(
    ("project", "part", "feature", "ref"),
    [
        (replace(BASELINE, points_mm={}), PLATE, "screws", "motor_mount.hole_points"),
        (with_interface(BASELINE, screw="M5"), PLATE, "screws", "motor_mount.hole_d"),
        (with_interface(BASELINE, fit="press"), PLATE, "socket", "motor_mount.locator_d"),
        (with_interface(BASELINE, fit="press"), MOUNT, "spigot", "motor_mount.spigot_height"),
    ],
    ids=["no skeleton point", "no M5 in the hole table", "no press fit", "no press fit, mount"],
)
def test_missing_project_data_is_ref_not_found_at_the_feature(
    project: Project, part: list, feature: str, ref: str
) -> None:
    with pytest.raises(RefError) as err:
        resolve(part, project)
    assert (err.value.code, err.value.feature, err.value.ref) == ("REF_NOT_FOUND", feature, ref)


def test_the_mount_does_not_need_to_know_where_it_sits() -> None:
    # Only its placement reads the skeleton point, so its geometry resolves without it.
    assert resolve(MOUNT, replace(BASELINE, points_mm={}))


def test_a_square_layout_with_another_hole_count_is_invalid() -> None:
    with pytest.raises(InputError) as err:
        resolve(PLATE, with_interface(BASELINE, hole_count=6))
    assert (err.value.code, err.value.feature) == ("INVALID_INPUT", "screws")


def test_holes_on_the_mounts_corners_are_refused() -> None:
    # Pitch 40 on a 40 mm outline: the insert holes are centred on the corners.
    with pytest.raises(InputError) as err:
        build(with_interface(BASELINE, hole_pitch_mm=40.0))
    assert (err.value.code, err.value.feature) == ("INVALID_INPUT", "inserts")


def test_holes_that_break_out_of_the_mount_do_not_line_up() -> None:
    # Pitch 37: the centres are on the mount, but the 4 mm insert holes cut its sides.
    project = with_interface(BASELINE, hole_pitch_mm=37.0)
    problems = line_up(*build(project), project)
    assert sum("inserts[" in p and "breaks out" in p for p in problems) == 4
