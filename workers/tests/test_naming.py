"""Naming internals: shape identity and the shortcut for faces an operation
left alone (F-106, NF-02).

`Names.carry` keeps a name on a face that is still in the result without
asking the history. These tests show that the shortcut gives every name
the same faces as asking the history about each face, over every golden
part, and that shapes are told apart the way `IsSame` does it.
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.gp import gp_Trsf, gp_Vec
from OCP.GProp import GProp_GProps
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Face

from acw_geometry import naming
from acw_geometry.kept import KEPT
from acw_geometry.naming import FaceIndex, Names, ShapeSet, bound, faces_of
from acw_geometry.rebuild import replay

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
REQUESTS = sorted(GOLDEN.glob("*/requests/*.json"))


def box_faces() -> list[TopoDS_Face]:
    return faces_of(BRepPrimAPI_MakeBox(10.0, 20.0, 30.0).Shape())


def moved(face: TopoDS_Face) -> TopoDS_Face:
    shift = gp_Trsf()
    shift.SetTranslation(gp_Vec(0.0, 0.0, 5.0))
    return face.Moved(TopLoc_Location(shift))  # type: ignore[return-value]


def test_a_reversed_face_is_the_same_face() -> None:
    faces = box_faces()
    assert len(faces) == 6
    found = ShapeSet(faces)
    reversed_face = faces[2].Reversed()
    assert found.find(reversed_face) is faces[2]
    assert not found.add(reversed_face)
    assert len(found.items) == 6


def test_a_face_moved_elsewhere_is_another_face() -> None:
    faces = box_faces()
    found = ShapeSet(faces)
    elsewhere = moved(faces[0])
    assert found.find(elsewhere) is None
    assert found.add(elsewhere)
    assert found.items[-1] is elsewhere


def test_members_keep_the_order_they_were_added_in() -> None:
    faces = box_faces()
    order = [faces[4], faces[1], faces[5], faces[0], faces[3], faces[2]]
    found = ShapeSet([*order, *reversed(order)])
    assert found.items == order


def test_the_index_answers_with_the_result_s_own_copy() -> None:
    faces = box_faces()
    index = FaceIndex(BRepPrimAPI_MakeBox(10.0, 20.0, 30.0).Shape())
    # Each call makes a new box, so the index holds other faces.
    assert index.find(faces[0]) is None
    shape = BRepPrimAPI_MakeBox(10.0, 20.0, 30.0).Shape()
    own = faces_of(shape)
    index = FaceIndex(shape)
    copy = index.find(own[3].Reversed())
    assert copy is not None
    assert copy.IsSame(own[3])
    assert copy.Orientation() == own[3].Orientation()
    kept = bound([own[1].Reversed(), own[1], moved(own[2])], index)
    assert len(kept) == 1
    assert kept[0].Orientation() == own[1].Orientation()


class Forgetful:
    """A history that does not say whether it may skip faces."""

    def __init__(self) -> None:
        self.asked = 0

    def modified(self, shape: Any) -> list[Any]:
        self.asked += 1
        return []

    def removed(self, shape: Any) -> bool:
        return False


def test_a_history_that_does_not_say_is_asked_about_every_face() -> None:
    shape = BRepPrimAPI_MakeBox(10.0, 20.0, 30.0).Shape()
    names = Names()
    for i, face in enumerate(faces_of(shape)):
        names.add(f"box.f{i}", [face])
    history = Forgetful()
    names.carry(history, shape, "next")  # type: ignore[arg-type]
    assert history.asked == 6
    assert names.counts() == {f"box.f{i}": 1 for i in range(6)}


Signature = tuple[str, float, float, float, float]


def signature(face: TopoDS_Face) -> Signature:
    """What a face is, as two separate rebuilds can compare it."""
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    centre = props.CentreOfMass()
    kind = str(BRepAdaptor_Surface(face).GetType())
    return (kind, *(round(v, 6) + 0.0 for v in
                    (props.Mass(), centre.X(), centre.Y(), centre.Z())))


def named_faces(params: dict[str, Any]) -> dict[str, dict[str, list[Signature]]]:
    """Each body's names, with what each name's faces are, in a full rebuild."""
    KEPT.forget()
    state, _ = replay(params)
    return {
        body_id: {name: sorted(signature(f) for f in faces)
                  for name, faces in sorted(body.names.faces.items())}
        for body_id, body in sorted(state.bodies.items())
    }


@pytest.fixture
def counted(monkeypatch: pytest.MonkeyPatch) -> Iterator[list[int]]:
    """How often the kernel's history is asked about a face."""
    calls = [0]
    for kind in (naming.BuilderHistory, naming.ToolsHistory):
        original = kind.modified

        def counting(self: Any, shape: Any, original: Any = original) -> list[Any]:
            calls[0] += 1
            return original(self, shape)

        monkeypatch.setattr(kind, "modified", counting)
    yield calls


@pytest.mark.parametrize("request_path", REQUESTS,
                         ids=[f"{p.parent.parent.name}/{p.stem}" for p in REQUESTS])
def test_the_shortcut_names_the_same_faces_as_the_history(
    request_path: Path, counted: list[int], monkeypatch: pytest.MonkeyPatch,
) -> None:
    params = json.loads(request_path.read_text(encoding="utf-8"))
    quick = named_faces(params)
    asked_quick = counted[0]
    counted[0] = 0
    for kind in (naming.BuilderHistory, naming.ToolsHistory):
        monkeypatch.setattr(kind, "keeps_present", False)
    full = named_faces(params)
    assert quick == full
    # Where names were carried, the shortcut was taken: the history was
    # asked about fewer faces. A part of one loft carries none.
    assert asked_quick < counted[0] or counted[0] == asked_quick == 0
