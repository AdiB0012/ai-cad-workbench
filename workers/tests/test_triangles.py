"""3MF and OBJ files as reference bodies (F-700): their size, their unit, the
objects a 3MF file is made of, and what is refused."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from test_imported import ask, box, faces, feature, keep, near, plate_as, project  # noqa: F401
from test_rebuild import part

from acw_geometry import triangles
from acw_geometry.rebuild import rebuild_part
from acw_geometry.stl import StlError

RELS = ('<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="r" Target="/3D/3dmodel.model" Type="http://schemas.microsoft.com/'
        '3dmanufacturing/2013/01/3dmodel"/></Relationships>')
# A corner of a cube of 1: four points and four triangles.
MESH = ('<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>'
        '<vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices><triangles>'
        '<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>'
        '<triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/></triangles></mesh>')


def model(body: str, unit: str = "millimeter", head: str = "") -> str:
    return (f'<model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"'
            ' xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06">'
            f"{head}{body}</model>")


def package(text: str, **more: str) -> bytes:
    made = io.BytesIO()
    with zipfile.ZipFile(made, "w", zipfile.ZIP_DEFLATED) as files:
        files.writestr("_rels/.rels", RELS)
        files.writestr("3D/3dmodel.model", text)
        for name, part_ in more.items():
            files.writestr(f"3D/Objects/{name}.model", part_)
    return made.getvalue()


ONE = model(f'<resources><object id="1">{MESH}</object></resources>'
            '<build><item objectid="1"/></build>')


def size(data: bytes) -> list[float]:
    points = triangles.three_mf(data).reshape(-1, 3)
    return [*points.min(axis=0).tolist(), *points.max(axis=0).tolist()]


# ---- A part's own files -----------------------------------------------------------


@pytest.mark.parametrize("kind", ["3mf", "obj"])
def test_a_file_has_the_size_and_the_faces_of_the_part_it_came_from(
        project: Path, kind: str) -> None:  # noqa: F811
    if kind == "3mf":
        data = plate_as(project, "3mf")
    else:
        corners = triangles.three_mf(plate_as(project, "3mf"))
        data = "".join(f"v {x} {y} {z}\n" for x, y, z in corners.reshape(-1, 3))
        data = (data + "".join(f"f {3 * n + 1}//1 {3 * n + 2}//1 {3 * n + 3}//1\n"
                               for n in range(len(corners)))).encode()
    params = part(feature(keep(project, data, kind)))
    low, high = box(rebuild_part(params))
    assert (low, high) == (near(-20, -10, 0), near(20, 10, 6))
    round_ = [face["name"] for face in faces(params) if face["kind"] == "cylinder"]
    assert len(round_) == 1
    assert ask(params, "radius", {"face": round_[0]})["radius_mm"] == pytest.approx(2.5, abs=0.005)


# ---- 3MF ---------------------------------------------------------------------------


@pytest.mark.parametrize(("unit", "mm"), [("millimeter", 1), ("inch", 25.4), ("meter", 1000),
                                          ("micron", 0.001)])
def test_a_3mf_file_is_as_large_as_its_unit_says(unit: str, mm: float) -> None:
    assert size(package(ONE.replace("millimeter", unit)))[3:] == pytest.approx([mm] * 3)


def test_an_object_stands_where_it_is_built() -> None:
    placed = ONE.replace('<item objectid="1"/>',
                         '<item objectid="1" transform="0 2 0 -2 0 0 0 0 2 10 20 30"/>')
    # Turned by 90 degrees, twice as large and moved.
    assert size(package(placed)) == pytest.approx([8, 20, 30, 10, 22, 32])


def test_objects_made_of_objects_of_another_part() -> None:
    """As in the projects of Bambu Studio."""
    text = model('<resources><object id="7"><components><component p:path="/3D/Objects/a.model" '
                 'objectid="1" transform="1 0 0 0 1 0 0 0 1 5 0 0"/></components></object>'
                 '<object id="8" type="support">' + MESH + "</object></resources>"
                 '<build><item objectid="7"/><item objectid="7" transform="1 0 0 0 1 0 0 0 1 0 9 0"/>'
                 '<item objectid="8"/></build>')
    found = package(text, a=model(f'<resources><object id="1">{MESH}</object></resources>'))
    assert len(triangles.three_mf(found)) == 8
    assert size(found) == pytest.approx([5, 0, 0, 6, 10, 1])


def test_a_mirrored_copy_is_not_inside_out() -> None:
    def volume(data: bytes) -> float:
        p = triangles.three_mf(data)
        return float(np.einsum("ij,ij->i", p[:, 0], np.cross(p[:, 1], p[:, 2])).sum() / 6)

    mirrored = ONE.replace('<item objectid="1"/>',
                           '<item objectid="1" transform="-1 0 0 0 1 0 0 0 1 0 0 0"/>')
    assert volume(package(ONE)) == pytest.approx(1 / 6)
    assert volume(package(mirrored)) == pytest.approx(1 / 6)


def broken_3mf() -> list[tuple[Any, str]]:
    itself = model('<resources><object id="1"><components><component objectid="1"/></components>'
                   '</object></resources><build><item objectid="1"/></build>')
    doubled = model(f'<resources><object id="0">{MESH}</object>' + "".join(
        f'<object id="{n + 1}"><components>' + f'<component objectid="{n}"/>' * 10
        + "</components></object>" for n in range(9)) + '</resources><build><item objectid="9"/>'
        "</build>")
    return [(b"PK nothing", "broken"), (package("<model"), "broken"),
            (package(ONE.replace("</vertices>", "").replace("<triangle v1", "<triangle")), "broken"),
            (package(ONE.replace('v3="3"', 'v3="9"')), "broken"),
            (package(ONE.replace('x="1"', 'x="wide"')), "broken"),
            (package(ONE.replace("millimeter", "mile")), "broken"),
            (package('<!DOCTYPE m [<!ENTITY a "x">]>' + ONE), "broken"),
            (package(model("<build/>")), "empty"), (package(itself), "large"),
            (package(doubled), "large")]


@pytest.mark.parametrize(("data", "why"), broken_3mf())
def test_a_3mf_file_that_cannot_be_used_is_refused(data: bytes, why: str) -> None:
    with pytest.raises(StlError) as stop:
        triangles.three_mf(data)
    assert stop.value.why == why


def test_a_3mf_file_cannot_unpack_without_end(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(triangles, "MAX_UNPACKED", 100_000)
    data = package(ONE + " " * 1_000_000)
    assert len(data) < 5_000
    with pytest.raises(StlError) as stop:
        triangles.three_mf(data)
    assert stop.value.why == "large"


# ---- OBJ ---------------------------------------------------------------------------


def test_the_faces_of_an_obj_file_name_their_corners_in_three_ways() -> None:
    points = b"v 0 0 0\nv 1 0 0 1.0\nv 0 1 0\n"
    expected = [[[0, 0, 0], [1, 0, 0], [0, 1, 0]]]
    for face in (b"f 1 2 3", b"f 1/4/9 2//2 3/7", b"f -3 -2 -1", b"f 1 2 \\\n 3"):
        assert triangles.obj(points + b"# a comment\nusemtl x\n" + face).tolist() == expected


def test_a_face_with_many_corners_is_cut_without_an_overlap() -> None:
    # An arrow, whose third corner turns in, and an L.
    for corners, area in (([(0, 0), (4, 4), (0, 2), (-4, 4)], 8.0),
                          ([(0, 0), (4, 0), (4, 1), (1, 1), (1, 4), (0, 4)], 7.0),
                          ([(1, 1), (1, 4), (0, 4), (0, 0), (4, 0), (4, 1)], 7.0)):
        text = "".join(f"v {x} {y} 0\n" for x, y in corners) + "f " + " ".join(
            str(n + 1) for n in range(len(corners)))
        found = triangles.obj(text.encode())
        cross = np.cross(found[:, 1] - found[:, 0], found[:, 2] - found[:, 0])[:, 2] / 2
        assert len(found) == len(corners) - 2
        assert (cross > 0).all()
        assert cross.sum() == pytest.approx(area)


@pytest.mark.parametrize(("data", "why"), [
    (b"", "empty"), (b"v 0 0 0\n", "empty"), (b"v 0 0\nf 1 1 1", "broken"),
    (b"v 0 0 0\nf 1 2 3", "broken"), (b"v 0 0 0\nf 1 a b", "broken"),
    (b"v 0 0 0\nf 0 1 1", "broken"), (b"v 0 0 nan\nf 1 1 1", "broken"),
])
def test_an_obj_file_that_cannot_be_used_is_refused(data: bytes, why: str) -> None:
    with pytest.raises(StlError) as stop:
        triangles.obj(data)
    assert stop.value.why == why


def test_too_many_triangles_are_refused(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(triangles, "MAX_TRIANGLES", 3)
    for reader, data in ((triangles.three_mf, package(ONE)),
                         (triangles.obj, b"v 0 0 0\nv 1 0 0\nv 0 1 0\n" + b"f 1 2 3\n" * 4)):
        with pytest.raises(StlError) as stop:
            reader(data)
        assert stop.value.why == "large"
