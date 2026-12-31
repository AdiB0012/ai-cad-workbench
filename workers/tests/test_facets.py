"""The export mesh of rounded free-form bodies (F-101, F-702, ACW-196): the
kernel can call a fillet valid that has no closed mesh. Such a fillet stops
the rebuild, and every other one can be exported."""

from __future__ import annotations

from typing import Any

import pytest
from OCP.TopoDS import TopoDS_Shape
from test_blends import FRONT, chamfer, edge, fillet
from test_loft import built, through
from test_profiles import arc, circle, line
from test_rebuild import extrude, main, part, plate, rect, sketch, stops

from acw_geometry import facets, rebuild
from acw_geometry.errors import RebuildError
from acw_geometry.export import model_bytes
from acw_geometry.facets import open_faces, triangles
from acw_geometry.rebuild import measure, rebuild_part, replay


def square(side: float) -> list[dict[str, Any]]:
    h = side / 2
    return rect("e", -h, -h, h, h)


def neck(*blends: dict[str, Any]) -> list[dict[str, Any]]:
    """Square, round, square, round: the loft of ACW-196."""
    ring = [circle("c", [0, 0], 20)]
    return [*through([square(20), ring, square(12), ring], 20.0), *blends]


def mesh_volume(shape: TopoDS_Shape) -> float:
    """The volume the export mesh encloses."""
    points, tris = triangles(shape)
    total = 0.0
    for a, b, c in tris:
        (ax, ay, az), (bx, by, bz), (cx, cy, cz) = points[a], points[b], points[c]
        total += (ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx))
    return total / 6


def exports(features: list[dict[str, Any]]) -> TopoDS_Shape:
    """The part rebuilds, and its 3MF needs no repair (AC-04): `model_bytes`
    refuses a mesh that is not closed."""
    rebuild_part(part(*features))
    shape = built(features).shape
    model_bytes("test", {"main": shape}, "3mf")
    # The mesher follows a face no closer than the kernel's own tolerance for
    # its edges, which beside some fillets is 0.05 mm.
    assert mesh_volume(shape) == pytest.approx(measure(shape)["volume_mm3"], rel=2e-3)
    return shape


# ---- What is refused -----------------------------------------------------


def test_a_fillet_without_a_mesh_stops_the_rebuild_and_names_its_edge() -> None:
    # The kernel calls all three done and valid; the export could not mesh
    # their corners.
    for radius_mm in (0.5, 1.0, 2.0):
        stopped = stops(part(*neck(fillet(
            "rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], radius_mm))))
        assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "rim")
        assert "a face beside 'top' that cannot be meshed" in stopped.detail
        assert "another radius may fit" in stopped.detail


BIG_SLOT = [line("s", [-8, -8], [8, -8]), arc("e", [8, -8], [16, 0], [8, 8]),
            line("n", [8, 8], [-8, 8]), arc("w", [-8, 8], [-16, 0], [-8, -8])]
CORNER = [edge("top", ["l.end", "l.side[e_front]"], "all"),
          edge("up", ["l.side[e_front]", "l.side[e_right]"], "all")]


@pytest.mark.parametrize(("features", "size"), [
    # The mesh of one corner has a hole.
    ([*through([square(30), [circle("c", [0, 0], 12)]], 10.0, ruled=True),
      fillet("r", CORNER, 1.0)], "radius"),
    # The mesher would refine this corner for minutes: the kernel's own
    # tolerance for it is 3.8 mm.
    ([*through([square(30), square(25), [circle("c", [0, 0], 28)], square(25),
                [line("s", [-4, -8], [4, -8]), arc("e", [4, -8], [12, 0], [4, 8]),
                 line("n", [4, 8], [-4, 8]), arc("w", [-4, 8], [-12, 0], [-4, -8])]]),
      fillet("r", [edge("low", ["l.start", "l.side[e_left]"], "all"),
                   edge("top", ["l.end", "l.side[e_left]"], "all"),
                   edge("up", ["l.side[e_front]", "l.side[e_left]"], "all")], 1.5)], "radius"),
    # Every face has its mesh, but two that share an edge do not meet there.
    ([*through([BIG_SLOT, BIG_SLOT, square(25)], 20.0, ruled=True),
      chamfer("r", [edge("up", ["l.side[s]", "l.side[e]"], "all")], 1.0)], "distance"),
])
def test_a_blend_whose_mesh_would_not_close_stops_the_rebuild(
        features: list[dict[str, Any]], size: str) -> None:
    built(features)  # The kernel finds nothing wrong with it.
    stopped = stops(part(*features))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "r")
    assert f"another {size} may fit" in stopped.detail


def test_a_corner_that_lies_over_itself_only_when_refined_stops_the_rebuild(
        monkeypatch: pytest.MonkeyPatch) -> None:
    features = [*through([square(16), [circle("c", [0, 0], 12)], square(20)], 10.0),
                fillet("r", [edge("up", ["l.side[e_back]", "l.side[e_left]"], "all"),
                             edge("front", ["l.end", "l.side[e_front]"], "all"),
                             edge("left", ["l.end", "l.side[e_left]"], "all")], 2.0)]
    shape = built(features).shape
    with pytest.raises(RebuildError, match="does not mesh to a closed surface"):
        model_bytes("test", {"main": shape}, "3mf")
    assert open_faces(shape) == []  # The outlines are sound.
    assert open_faces(shape, facets.faces_of(shape))
    stopped = stops(part(*features))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "r")
    # Only the whole mesh decides: what looks doubled may be a neighbour's flap.
    monkeypatch.setattr(facets, "_mesh", lambda shape: ([], [], []))
    assert open_faces(shape, facets.faces_of(shape)) == []


def right_of(x_mm: float) -> list[dict[str, Any]]:
    """A cut that takes everything right of `x_mm`."""
    return [sketch("k", rect("k", x_mm, -60, 60, 60), offset_mm=-1.0),
            extrude("cut", "k", 100.0, "cut")]


@pytest.mark.parametrize(("features", "cut", "piece"), [
    # The cut leaves 0.01 mm of the fillet's end.
    ([*through([square(16), [circle("c", [0, 0], 28)]], 10.0),
      fillet("r", [edge("front", ["l.end", "l.side[e_front]"], "all"),
                   edge("left", ["l.end", "l.side[e_left]"], "all"),
                   edge("up", ["l.side[e_front]", "l.side[e_right]"], "all")], 0.3)],
     [sketch("k", square(80), offset_mm=9.99), extrude("cut", "k", 100.0, "cut")],
     "fillet beside 'front', 'left'"),
    # It trims a corner between the edges, which has no name.
    ([*through([square(20), [circle("c", [0, 0], 12)]], 20.0),
      chamfer("r", [edge("up", ["l.side[e_front]", "l.side[e_right]"], "all")], 2.0)],
     right_of(3), "chamfer beside 'up'"),
])
def test_a_blend_that_a_later_cut_leaves_without_a_mesh_is_named(
        features: list[dict[str, Any]], cut: list[dict[str, Any]], piece: str) -> None:
    exports(features)
    stopped = stops(part(*features, *cut))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "r")
    assert f"a later feature leaves a piece of the {piece} that cannot" in stopped.detail


def test_an_open_corner_that_a_later_cut_trims_is_still_the_fillets() -> None:
    features = [*through([square(20), square(25), square(25), [circle("c", [0, 0], 28)]]),
                fillet("r", [edge("up", ["l.side[e_front]", "l.side[e_right]"], "all"),
                             edge("top", ["l.end", "l.side[e_left]"], "all")], 1.0)]
    for later in ([], right_of(0)):
        stopped = stops(part(*features, *later))
        assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "r")
        assert "the fillet leaves a face beside 'top' that cannot be meshed" in stopped.detail


def test_the_first_blend_with_an_open_face_is_named() -> None:
    good = fillet("foot", [edge("low", ["l.start", "l.side[e_front]"], "all")], 1.0)
    bad = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    assert stops(part(*neck(good, bad))).feature == "rim"
    assert stops(part(*neck(bad, good))).feature == "rim"


def test_a_blend_of_a_helper_body_is_checked_after_the_body_is_used_up() -> None:
    def helper(*blends: dict[str, Any]) -> list[dict[str, Any]]:
        return [{**f, "body": "tool"} if f["type"] == "loft" else f for f in neck(*blends)]

    # The neck stands on a plate, whose top is at 0.
    base = [sketch("p", square(60), offset_mm=-5.0), extrude("base", "p", 5.0)]
    join = {"id": "join", "type": "boolean", "body": "main", "operation": "add", "tool": "tool"}
    rebuild_part(part(*helper(), *base, join))
    bad = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    bad["body"] = "tool"
    stopped = stops(part(*helper(bad), *base, join))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "rim")


# ---- What is not ---------------------------------------------------------


RIM = [edge(side, ["l.end", f"l.side[e_{side}]"], "all")
       for side in ("front", "right", "back", "left")]


@pytest.mark.parametrize("radius_mm", [0.5, 1.0, 2.0])
def test_the_same_fillet_where_it_meshes_is_built(radius_mm: float) -> None:
    # At the other end of the same side, and all the way round the round one.
    exports(neck(fillet("foot", [edge("low", ["l.start", "l.side[e_front]"], "all")], radius_mm)))
    exports(neck(fillet("rim", RIM, radius_mm)))


def test_the_round_rim_of_a_loft_takes_a_chamfer() -> None:
    # The kernel failed at the seam while that was a corner of the loft.
    exports(neck(chamfer("rim", RIM, 1.0)))


def test_a_corner_with_a_gap_is_refused_only_if_the_export_would_fail() -> None:
    # The triangles of one corner miss a sliver of its outline. Whether its
    # ends weld to one point hangs on the kernel's last digits, which differ
    # between Windows and Linux. So the test asks for the export's own answer.
    features = [*through([square(20), square(25), [circle("c", [0, 0], 28)], square(16)], 10.0),
                fillet("r", [edge("top", ["l.end", "l.side[e_left]"], "all"),
                             edge("up", ["l.side[e_back]", "l.side[e_left]"], "all")], 1.0),
                sketch("rib", rect("k", -3, -30, 3, 30), offset_mm=4.0),
                extrude("add", "rib", 12.0, "add")]
    refused = failed = None
    try:
        rebuild_part(part(*features))
    except RebuildError as error:
        refused = error.detail
    try:
        model_bytes("test", {"main": built(features).shape}, "3mf")
    except RebuildError as error:
        failed = error.detail
    assert (refused is None) == (failed is None), (refused, failed)


def test_a_corner_that_a_later_cut_removes_does_no_harm() -> None:
    rim = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    exports(neck(rim, sketch("top", square(40), offset_mm=55.0), extrude("cut", "top", 10.0, "cut")))


def test_an_open_face_of_another_kind_is_not_blamed_on_a_blend(
        monkeypatch: pytest.MonkeyPatch) -> None:
    # The top of the neck is cut away with the open corner of its fillet. A
    # face of a plate beside it is open, and only its own export suffers.
    rim = fillet("rim", [edge("top", ["l.end", "l.side[e_front]"], "all")], 1.0)
    features = [*neck(rim), sketch("top", square(40), offset_mm=55.0),
                extrude("cut", "top", 10.0, "cut"),
                sketch("beside", rect("p", 100, 0, 120, 20)),
                {**extrude("slab", "beside", 5.0), "body": "slab"}]
    asked = open_faces

    def also_the_slab(shape: TopoDS_Shape, refined: Any = ()) -> list[Any]:
        return [*asked(shape, refined),
                *(face for face in facets.faces_of(shape) if measure(face)["bbox_mm"]["min"][0] > 119)]

    monkeypatch.setattr(rebuild, "open_faces", also_the_slab)
    assert also_the_slab(replay(part(*features))[0].bodies["slab"].shape)
    assert set(rebuild_part(part(*features))["bodies"]) == {"main", "slab"}


def test_a_part_without_free_form_faces_costs_no_mesh(monkeypatch: pytest.MonkeyPatch) -> None:
    # NF-02: most parts are planes and cylinders.
    def meshed(*_: Any) -> None:
        raise AssertionError("the part was meshed")

    shape = built([*plate(), fillet("round", [edge("e", FRONT)], 2.0)]).shape
    refined = facets.faces_of(shape)
    monkeypatch.setattr(facets, "BRepMesh_IncrementalMesh", meshed)
    assert open_faces(shape, refined) == []


# ---- Flaps ---------------------------------------------------------------


def test_triangles_that_lie_flat_on_each_other_are_left_out() -> None:
    solid = [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)]
    flap = [(1, 4, 2), (4, 1, 2)]
    assert facets._flaps(solid) == set()
    assert facets._flaps([*solid[:2], flap[0], *solid[2:], flap[1]]) == {2, 5}
    # The same triangle twice is no flap, and a third one stays.
    assert facets._flaps([(0, 1, 2), (1, 2, 0)]) == set()
    assert facets._flaps([(0, 1, 2), (0, 2, 1), (1, 2, 0)]) == {0, 1}


def test_a_fillet_that_runs_out_into_a_point_can_be_exported(
        monkeypatch: pytest.MonkeyPatch) -> None:
    slot = [line("s", [-4, -5], [4, -5]), arc("e", [4, -5], [9, 0], [4, 5]),
            line("n", [4, 5], [-4, 5]), arc("w", [-4, 5], [-9, 0], [-4, -5])]
    features = [*through([slot, [circle("c", [0, 0], 28)], square(12)], 10.0, ruled=True),
                fillet("r", [edge("up", ["l.side[s]", "l.side[w]"], "all")], 1.0)]
    shape = exports(features)
    # The flaps are what kept it from closing.
    monkeypatch.setattr(facets, "_flaps", lambda tris: set())
    with pytest.raises(RebuildError, match="does not mesh to a closed surface"):
        model_bytes("test", {"main": shape}, "3mf")
