"""`rebuild_part` with fillets, chamfers and shells: shapes, names and errors."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from test_rebuild import extrude, main, part, plate, sketch, stops

from acw_geometry.rebuild import rebuild_part, replay

FRONT = ["plate.end", "plate.side[e_front]"]
BACK = ["plate.end", "plate.side[e_back]"]


def edge(eid: str, faces: list[str], expect: str = "one") -> dict[str, Any]:
    return {"id": eid, "edge": faces, "expect": expect}


def fillet(fid: str, edges: list[dict[str, Any]], radius_mm: float) -> dict[str, Any]:
    return {"id": fid, "type": "fillet", "body": "main", "edges": edges, "radius_mm": radius_mm}


def chamfer(fid: str, edges: list[dict[str, Any]], distance_mm: float,
            distance2_mm: float | None = None) -> dict[str, Any]:
    out = {"id": fid, "type": "chamfer", "body": "main", "edges": edges,
           "distance_mm": distance_mm}
    if distance2_mm is not None:
        out["distance2_mm"] = distance2_mm
    return out


def shell(fid: str, open_faces: list[str], thickness_mm: float,
          direction: str = "inward") -> dict[str, Any]:
    return {"id": fid, "type": "shell", "body": "main", "thickness_mm": thickness_mm,
            "open": [{"face": f, "expect": "one"} for f in open_faces], "direction": direction}


def area(params: dict[str, Any], name: str) -> float:
    """The area of the faces named `name` in the main body."""
    state, _ = replay(params)
    total = 0.0
    for face in state.bodies["main"].names.faces[name]:
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(face, props)
        total += props.Mass()
    return total


# ---- Fillet --------------------------------------------------------------


def test_a_fillet_names_its_face_after_the_edge_reference() -> None:
    result = rebuild_part(part(*plate(), fillet("round", [edge("e", FRONT)], 2.0)))
    body = main(result)
    # A quarter round of radius 2 along the 40 mm edge.
    assert body["volume_mm3"] == pytest.approx(4800 - (4 - math.pi) * 40)
    assert body["faces"] == 7
    assert body["names"]["round.face[e]"] == 1
    assert body["names"]["round.face"] == 1
    # The trimmed faces keep their names.
    assert body["names"]["plate.end"] == 1
    assert body["names"]["plate.side[e_front]"] == 1
    assert result["features"][-1] == {"id": "round", "faces_made": ["round.face", "round.face[e]"]}


def test_each_edge_reference_names_its_own_faces() -> None:
    body = main(rebuild_part(part(
        *plate(), fillet("round", [edge("front", FRONT), edge("back", BACK)], 1.0))))
    assert body["names"]["round.face"] == 2
    assert body["names"]["round.face[front]"] == 1
    assert body["names"]["round.face[back]"] == 1


def test_expect_all_takes_every_piece_of_an_edge() -> None:
    # A slot across the top splits the front edge in two.
    stopped = stops(part(*plate(), *_cut_slot(), fillet("round", [edge("e", FRONT)], 1.0)))
    assert (stopped.code, stopped.reference) == ("REF_AMBIGUOUS", "edge(plate.end, plate.side[e_front])")
    body = main(rebuild_part(part(
        *plate(), *_cut_slot(), fillet("round", [edge("e", FRONT, "all")], 1.0))))
    assert body["names"]["round.face[e]"] == 2


def _cut_slot() -> list[dict[str, Any]]:
    """A 4 mm slot across the plate, 3 mm deep from the top."""
    return [
        sketch("slot_sketch", [
            {"id": f"s_{n}", "line": {"from_mm": a, "to_mm": b}} for n, a, b in [
                ("front", [-2, -12], [2, -12]), ("right", [2, -12], [2, 12]),
                ("back", [2, 12], [-2, 12]), ("left", [-2, 12], [-2, -12])]
        ], offset_mm=3.0),
        extrude("slot", "slot_sketch", 3.0, "cut"),
    ]


def test_a_sketch_on_a_filleted_face_still_finds_it() -> None:
    body = main(rebuild_part(part(
        *plate(), fillet("round", [edge("e", FRONT)], 2.0),
        sketch("mark", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 4.0}}],
               face="plate.end"),
        extrude("dimple", "mark", 1.0, "cut", "reverse"),
    )))
    assert body["names"]["dimple.side[c]"] == 1


def rounded() -> list[dict[str, Any]]:
    """The plate with its four upright edges rounded, so its top edges form one
    tangent chain."""
    sides = ["e_front", "e_right", "e_back", "e_left"]
    return [*plate(), fillet("corners", [
        edge(f"c{i}", [f"plate.side[{a}]", f"plate.side[{b}]"])
        for i, (a, b) in enumerate(zip(sides, sides[1:] + sides[:1], strict=True))
    ], 3.0)]


@pytest.mark.parametrize("kind", ["fillet", "chamfer"])
def test_a_blend_follows_the_tangent_chain_and_names_all_of_it(kind: str) -> None:
    blend = (fillet("lip", [edge("top", FRONT)], 0.5) if kind == "fillet"
             else chamfer("lip", [edge("top", FRONT)], 0.5))
    body = main(rebuild_part(part(*rounded(), blend)))
    # One named edge blends all eight edges around the top.
    assert body["names"]["lip.face[top]"] == 8
    assert body["names"]["lip.face"] == 8
    assert body["faces"] == 18


def test_two_references_on_one_tangent_chain_are_refused() -> None:
    stopped = stops(part(*rounded(), fillet("lip", [
        edge("a", FRONT), edge("b", ["plate.end", "plate.side[e_back]"])], 0.5)))
    assert stopped.code == "INVALID_INPUT"
    assert "'a' and 'b' lie on one tangent chain" in stopped.detail


# ---- Chamfer -------------------------------------------------------------


def test_a_chamfer_with_one_distance_is_even() -> None:
    body = main(rebuild_part(part(*plate(), chamfer("bevel", [edge("e", FRONT)], 1.0))))
    assert body["volume_mm3"] == pytest.approx(4800 - 0.5 * 40)
    assert body["names"]["bevel.face[e]"] == 1


def test_the_second_distance_lies_on_the_second_face() -> None:
    params = part(*plate(), chamfer("bevel", [edge("e", FRONT)], 1.0, 3.0))
    body = main(rebuild_part(params))
    assert body["volume_mm3"] == pytest.approx(4800 - 1.0 * 3.0 / 2 * 40)
    # 1 mm comes off the top (the first face), 3 mm off the front.
    assert area(params, "plate.end") == pytest.approx(40 * 20 - 40 * 1.0)
    assert area(params, "plate.side[e_front]") == pytest.approx(40 * 6 - 40 * 3.0)


# ---- Errors --------------------------------------------------------------


def test_two_references_to_one_edge_are_refused() -> None:
    stopped = stops(part(*plate(), fillet("round", [edge("a", FRONT), edge("b", FRONT)], 1.0)))
    assert stopped.code == "INVALID_INPUT"
    assert "'a' and 'b' name the same edge" in stopped.detail


def test_faces_that_share_no_edge_are_not_an_edge() -> None:
    stopped = stops(part(*plate(), fillet("round", [edge("e", ["plate.end", "plate.start"])], 1.0)))
    assert (stopped.code, stopped.reference) == ("REF_NOT_FOUND", "edge(plate.end, plate.start)")


def test_a_fillet_too_large_for_its_faces_fails_in_the_kernel() -> None:
    stopped = stops(part(*plate(), fillet("round", [edge("e", FRONT)], 25.0)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "round")


# ---- Shell ---------------------------------------------------------------


def test_a_shell_names_inner_faces_after_the_outer_ones() -> None:
    result = rebuild_part(part(*plate(), shell("hollow", ["plate.end"], 1.0)))
    body = main(result)
    assert body["volume_mm3"] == pytest.approx(4800 - 38 * 18 * 5)
    assert body["faces"] == 11
    inner = sorted(n for n in body["names"] if n.startswith("hollow.inner["))
    assert inner == [
        "hollow.inner[plate.side[e_back]]", "hollow.inner[plate.side[e_front]]",
        "hollow.inner[plate.side[e_left]]", "hollow.inner[plate.side[e_right]]",
        "hollow.inner[plate.start]",
    ]
    # The opened face becomes the rim and keeps its name.
    assert body["names"]["plate.end"] == 1
    assert result["features"][-1]["faces_made"] == inner


def test_the_rim_and_an_inner_face_carry_later_features() -> None:
    params = part(
        *plate(), shell("hollow", ["plate.end"], 1.0),
        sketch("post", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 3.0}}],
               face="hollow.inner[plate.start]"),
        extrude("boss", "post", 2.0, "add"),
    )
    body = main(rebuild_part(params))
    assert body["names"]["boss.side[c]"] == 1
    assert area(params, "plate.end") == pytest.approx(40 * 20 - 38 * 18)


def test_an_outward_shell_keeps_the_names_on_the_outside() -> None:
    params = part(*plate(), shell("hollow", ["plate.end"], 1.0, "outward"))
    result = rebuild_part(params)
    body = main(result)
    # The wall grows outside the plate, whose solid becomes the cavity.
    assert body["volume_mm3"] == pytest.approx(42 * 22 * 7 - 40 * 20 * 6)
    assert body["bbox_mm"]["size"] == pytest.approx([42.0, 22.0, 7.0])
    assert body["faces"] == 11
    # Each name moves to the outer face; the original face is now inner.
    assert area(params, "plate.side[e_front]") == pytest.approx(42 * 7)
    assert area(params, "hollow.inner[plate.side[e_front]]") == pytest.approx(40 * 6)
    assert area(params, "plate.start") == pytest.approx(42 * 22)
    assert area(params, "hollow.inner[plate.start]") == pytest.approx(40 * 20)
    # The opened face is the rim and keeps its name.
    assert area(params, "plate.end") == pytest.approx(42 * 22 - 40 * 20)
    assert "hollow.inner[plate.end]" not in body["names"]
    assert result["features"][-1]["faces_made"] == sorted(
        n for n in body["names"] if n.startswith("hollow."))


def test_shell_inputs_that_cannot_be_rebuilt_stop_the_rebuild() -> None:
    stopped = stops(part(*plate(), shell("hollow", ["plate.end"], 1.0, "sideways")))
    assert stopped.code == "INVALID_INPUT"
    stopped = stops(part(*plate(), shell("hollow", [], 1.0)))
    assert "opens one or more faces" in stopped.detail
    stopped = stops(part(*plate(), shell("hollow", ["plate.wall"], 1.0)))
    assert (stopped.code, stopped.reference) == ("REF_NOT_FOUND", "plate.wall")


@pytest.mark.parametrize("thickness_mm", [9.0, 12.0])
def test_a_wall_too_thick_for_the_body_fails_in_the_kernel(thickness_mm: float) -> None:
    # At 12 mm the kernel hands the plate back unchanged and reports success.
    stopped = stops(part(*plate(), shell("hollow", ["plate.end"], thickness_mm)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "hollow")
    assert "a thinner wall may fit" in stopped.detail


def test_one_edge_reference_id_twice_is_refused() -> None:
    stopped = stops(part(*plate(), fillet("round", [edge("e", FRONT), edge("e", BACK)], 1.0)))
    assert stopped.code == "INVALID_INPUT"
    assert "edge reference id 'e' is used twice" in stopped.detail


def test_a_shell_cannot_open_a_face_with_a_rounded_rim() -> None:
    # The kernel's offset cannot open a face that runs smoothly into a face
    # it keeps; the error says so instead of asking for a thinner wall.
    stopped = stops(part(*plate(), fillet("round", [edge("e", FRONT)], 2.0),
                         shell("hollow", ["plate.end"], 1.0)))
    assert stopped.code == "KERNEL_FAILED"
    assert stopped.feature == "hollow"
    assert "cannot open 'plate.end': it meets 'round.face, round.face[e]' smoothly" in stopped.detail
    assert "round that edge after the shell" in stopped.detail
    # Rounding the rim after the shell works.
    body = main(rebuild_part(part(*plate(), shell("hollow", ["plate.end"], 2.0),
                                  fillet("round", [edge("e", FRONT)], 0.5))))
    assert body["names"]["round.face[e]"] == 1
