"""Two sides of a body that meet only along an edge (F-101, ACW-197): the
kernel calls the body valid, and it can be neither made nor exported. The
feature that left it so stops the rebuild, and every other part still builds."""

from __future__ import annotations

import random
from typing import Any

import pytest
from test_holes_patterns import linear
from test_profiles import circle
from test_rebuild import extrude, part, rect, sketch, stops

from acw_geometry.errors import RebuildError
from acw_geometry.export import model_bytes
from acw_geometry.kept import KEPT
from acw_geometry.rebuild import rebuild_part, replay
from acw_geometry.touch import touching

Features = list[dict[str, Any]]


def block(fid: str, low: tuple[float, float], high: tuple[float, float], operation: str = "add",
          *, z_mm: float = 0.0, height_mm: float = 10.0, body: str = "main") -> Features:
    """A box between two corners, whose sides are named after it."""
    return [sketch(f"{fid}_s", rect(fid, *low, *high), offset_mm=z_mm),
            extrude(fid, f"{fid}_s", height_mm, operation, body=body)]


def rod(fid: str, x_mm: float, y_mm: float, d_mm: float, operation: str) -> Features:
    return [sketch(f"{fid}_s", [circle("c", [x_mm, y_mm], d_mm)]),
            extrude(fid, f"{fid}_s", 10.0, operation)]


CUBE = block("a", (0, 0), (10, 10), "new")
PLATE = block("a", (0, 0), (20, 20), "new")
BESIDE = block("b", (10, 10), (20, 20))
# Two blocks as one cutter, for the plate: they share an edge above it.
CUTTER = [*block("t", (5, 5), (10, 10), "new", z_mm=5, height_mm=20, body="tool"),
          *block("u", (10, 10), (15, 15), z_mm=10, height_mm=15, body="tool")]


def exports(features: Features) -> bool:
    """Whether the part's 3MF would need no repair (AC-04)."""
    state, _ = replay(part(*features))
    try:
        model_bytes("test", {name: body.shape for name, body in state.bodies.items()}, "3mf")
    except RebuildError:
        return False
    return True


# ---- What is refused -----------------------------------------------------


@pytest.mark.parametrize(("features", "feature", "reference", "where"), [
    # The three of the ticket: a block diagonally beside another one, a plate
    # without two opposite quarters, and two pockets that meet at a corner.
    ([*CUBE, *BESIDE], "b", "edge(b.side[b_front], a.side[a_back])",
     "from (10, 10, 0) to (10, 10, 10) mm"),
    ([*PLATE, *block("p", (-1, -1), (10, 10), "cut"), *block("q", (10, 10), (21, 21), "cut")],
     "q", "edge(q.side[q_front], p.side[p_back])", "from (10, 10, 0) to (10, 10, 10) mm"),
    ([*PLATE, *block("p", (2, 2), (10, 10), "cut", z_mm=5),
      *block("q", (10, 10), (18, 18), "cut", z_mm=5)],
     "q", "edge(q.side[q_front], p.side[p_back])", "from (10, 10, 5) to (10, 10, 10) mm"),
    # A block one step up and one step back. A side names the edge before a cap.
    ([*CUBE, *block("b", (0, 10), (10, 20), z_mm=10)], "b",
     "edge(b.side[b_front], a.side[a_back])", "from (0, 10, 10) to (10, 10, 10) mm"),
    # A hole whose wall just reaches the outside, and two holes side by side.
    ([*PLATE, *rod("h", 5, 10, 10, "cut")], "h", "edge(h.side[c], a.side[a_left])",
     "from (0, 10, 0) to (0, 10, 10) mm"),
    ([*PLATE, *rod("h", 7, 10, 6, "cut"), *rod("i", 13, 10, 6, "cut")], "i",
     "edge(i.side[c], h.side[c])", "from (10, 10, 0) to (10, 10, 10) mm"),
    # A bar that lies on the plate: its line is inside the plate's top.
    ([*PLATE, sketch("bar_s", [circle("c", [10, 15], 10)], plane="XZ"),
      extrude("bar", "bar_s", 5.0, "add", "reverse")], "bar", "edge(bar.side[c], a.end)",
     "from (10, 0, 10) to (10, 5, 10) mm"),
])
def test_a_feature_that_leaves_two_sides_with_an_edge_in_common_is_refused(
        features: Features, feature: str, reference: str, where: str) -> None:
    # The kernel finds nothing wrong with it, and only the export would.
    assert not exports(features)
    stopped = stops(part(*features))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", feature)
    assert stopped.reference == reference
    assert f"two sides of the part meet only along an edge, {where}" in stopped.detail


def test_a_round_edge_is_given_by_the_point_in_its_middle() -> None:
    # A tube on a disc as wide as its hole.
    features = [*rod("disc", 0, 0, 10, "new"),
                sketch("tube_s", [circle("o", [0, 0], 16), circle("i", [0, 0], 10)],
                       offset_mm=10.0), extrude("tube", "tube_s", 5.0, "add")]
    assert not exports(features)
    stopped = stops(part(*features))
    assert (stopped.feature, stopped.reference) == ("tube", "edge(tube.side[i], disc.side[c])")
    assert "along an edge, through (-5, 0, 10) mm" in stopped.detail


def test_the_edges_of_one_feature_are_counted() -> None:
    # The block fills the gap between two others, but for their corners.
    features = [*CUBE, *block("far", (20, 0), (30, 10)), *block("b", (10, 10), (20, 20))]
    stopped = stops(part(*features))
    assert stopped.feature == "b"
    assert "only along 2 edges, one of them from (" in stopped.detail


def test_a_pattern_of_pockets_that_meet_at_their_corners_is_refused() -> None:
    # A chessboard of 6 x 6 fields. The first pocket of the second pattern
    # meets one of the first pattern at each of its corners.
    def fields(fid: str, x_mm: float) -> Features:
        return [*block(fid, (x_mm, x_mm), (x_mm + 5, x_mm + 5), "cut", z_mm=5),
                linear(f"{fid}_row", [fid], 3, 10.0),
                linear(f"{fid}_all", [fid, f"{fid}_row"], 3, 10.0,
                       {"axis": "Y", "reverse": False})]

    stopped = stops(part(*block("a", (0, 0), (30, 30), "new"), *fields("p", 0),
                         *fields("q", 5)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "q")
    assert "only along 4 edges" in stopped.detail


# ---- Two loops of one sketch ---------------------------------------------


def shape(sid: str, low: tuple[float, float], high: tuple[float, float]) -> Features:
    """A rectangle as the core draws the shape `rect`: its sides by the map."""
    (x0, y0), (x1, y1) = low, high
    corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
    return [{"id": f"{sid}.{side}", "line": {"from_mm": list(a), "to_mm": list(b)}}
            for side, a, b in zip(("south", "east", "north", "west"), corners, corners[1:],
                                  strict=False)]


@pytest.mark.parametrize(("entities", "reference", "says"), [
    # Two pockets that meet at a corner, as shapes and as lines (ACW-218).
    ([*shape("p", (2, 2), (10, 10)), *shape("q", (10, 10), (18, 18))],
     "edge(b.side[q.south], b.side[p.east])", "'p' and 'q' touch at (10, 10, 0) mm"),
    ([*rect("p", 2, 2, 10, 10), *rect("q", 10, 10, 18, 18)],
     "edge(b.side[q_front], b.side[p_back])",
     "'p_front' and 'q_front' touch at (10, 10, 0) mm"),
    # Two that share a side, or a piece of one.
    ([*shape("p", (2, 2), (10, 10)), *shape("q", (10, 2), (18, 10))],
     "edge(b.side[q.west], b.side[p.east])",
     "'p' and 'q' touch from (10, 2, 0) to (10, 10, 0) mm"),
    ([*rect("p", 2, 2, 10, 10), *rect("q", 10, 2, 18, 10)],
     "edge(b.side[q_left], b.side[p_right])",
     "'p_front' and 'q_front' touch from (10, 2, 0) to (10, 10, 0) mm"),
    ([*shape("p", (2, 2), (10, 10)), *shape("q", (10, 5), (18, 13))],
     "edge(b.side[q.west], b.side[p.east])",
     "'p' and 'q' touch from (10, 5, 0) to (10, 10, 0) mm"),
    # Two round holes, and a round one at a straight side.
    ([circle("p", [6, 10], 6), circle("q", [12, 10], 6)],
     "edge(b.side[q], b.side[p])", "'p' and 'q' touch at (9, 10, 0) mm"),
    ([*shape("p", (2, 2), (10, 10)), circle("q", [13, 6], 6)],
     "edge(b.side[q], b.side[p.east])", "'p' and 'q' touch at (10, 6, 0) mm"),
    # A window that reaches the frame's side.
    ([*shape("o", (2, 2), (18, 18)), *shape("i", (5, 2), (10, 10))],
     "edge(b.side[i.south], b.side[o.south])",
     "'o' and 'i' touch from (5, 2, 0) to (10, 2, 0) mm"),
    ([circle("o", [10, 10], 16), circle("i", [6, 10], 8)],
     "edge(b.side[i], b.side[o])", "'o' and 'i' touch at (2, 10, 0) mm"),
])
@pytest.mark.parametrize("operation", ["cut", "add"])
def test_two_loops_of_a_sketch_that_touch_are_refused_like_two_features(
        entities: Features, reference: str, says: str, operation: str) -> None:
    stopped = stops(part(*PLATE, sketch("b_s", entities), extrude("b", "b_s", 12.0, operation)))
    assert (stopped.code, stopped.feature, stopped.reference) == ("KERNEL_FAILED", "b", reference)
    assert f"the loops through {says}, so nothing would be left between them" in stopped.detail


def test_shapes_that_share_a_corner_with_a_chain_of_lines_are_loops_of_their_own() -> None:
    # The lines still have to close by themselves.
    entities = [*shape("p", (2, 2), (10, 10)), *rect("q", 10, 10, 18, 18)]
    stopped = stops(part(sketch("s", entities), extrude("b", "s", 5.0)))
    assert (stopped.code, stopped.reference) == ("KERNEL_FAILED",
                                                 "edge(b.side[q_front], b.side[p.east])")
    stopped = stops(part(sketch("s", entities[:-1]), extrude("b", "s", 5.0)))
    assert (stopped.code, stopped.reference) == ("INVALID_INPUT", None)
    assert "2 entities" not in stopped.detail and "1 entities meet" in stopped.detail


def test_three_loops_of_lines_at_one_point_are_three() -> None:
    def triangle(eid: str, *corners: tuple[float, float]) -> Features:
        points = [(0.0, 0.0), *corners, (0.0, 0.0)]
        return [{"id": f"{eid}{i}", "line": {"from_mm": list(a), "to_mm": list(b)}}
                for i, (a, b) in enumerate(zip(points, points[1:], strict=False))]

    entities = [*triangle("a", (5, 1), (5, -1)), *triangle("b", (-5, 1), (-5, -1)),
                *triangle("c", (1, 5), (-1, 5))]
    stopped = stops(part(sketch("s", entities), extrude("x", "s", 5.0)))
    assert stopped.code == "KERNEL_FAILED"
    assert "the loops through 'a0' and 'b0' touch at (0, 0, 0) mm" in stopped.detail


# ---- Which feature is named ----------------------------------------------


@pytest.mark.parametrize("later", [
    # A later feature that has nothing to do with it, two that make the edge
    # four times as long, and one that cuts a piece of it away.
    block("top", (2, 2), (5, 5), z_mm=10),
    [*block("a2", (0, 0), (10, 10), z_mm=10, height_mm=30),
     *block("b2", (10, 10), (20, 20), z_mm=10, height_mm=30)],
    block("low", (-1, -1), (21, 21), "cut", height_mm=4),
])
def test_the_first_feature_that_left_the_edge_is_named(later: Features) -> None:
    stopped = stops(part(*CUBE, *BESIDE, *later))
    assert (stopped.feature, stopped.reference) == ("b", "edge(b.side[b_front], a.side[a_back])")


def test_sides_that_touch_again_are_the_later_feature_s() -> None:
    joined = [*CUBE, *BESIDE, *block("post", (8, 8), (12, 12))]
    rebuild_part(part(*joined))
    corners = [*block("one", (10, 8), (12, 10), "cut"), *block("two", (8, 10), (10, 12), "cut")]
    stopped = stops(part(*joined, *corners))
    assert stopped.feature == "two"
    assert stopped.reference == "edge(two.side[two_front], a.side[a_right])"


def test_the_error_does_not_depend_on_what_was_kept(monkeypatch: pytest.MonkeyPatch) -> None:
    features = [*CUBE, *BESIDE, *block("top", (2, 2), (5, 5), z_mm=10)]
    warm = stops(part(*features))
    monkeypatch.setattr(KEPT, "get", lambda key: None)
    assert stops(part(*features)).data() == warm.data()


# ---- What still builds ---------------------------------------------------


@pytest.mark.parametrize("features", [
    # Sides that touch for a moment: a later feature joins them, or cuts one
    # of them away.
    [*CUBE, *BESIDE, *block("c", (10, 0), (20, 10))],
    [*CUBE, *BESIDE, *block("c", (9, 9), (30, 30), "cut")],
    # Blocks that share a face, a corner point or nothing.
    [*CUBE, *block("b", (10, 5), (20, 15))],
    [*CUBE, *block("b", (10, 10), (20, 20), z_mm=10)],
    [*CUBE, *block("b", (10.01, 10.01), (20, 20))],
    # Pockets with a wall between them, and pockets that run into each other.
    [*PLATE, *block("p", (2, 2), (9.6, 9.6), "cut"), *block("q", (10, 10), (18, 18), "cut")],
    [*PLATE, *block("p", (2, 2), (10.4, 10.4), "cut"), *block("q", (10, 10), (18, 18), "cut")],
    # Two bodies are two things to print, also where they touch.
    [*CUBE, *block("b", (10, 10), (20, 20), "new", body="other")],
    # A cutter of two blocks that share an edge above the plate.
    [*PLATE, *CUTTER, {"id": "away", "type": "boolean", "operation": "cut", "tool": "tool",
                       "body": "main"}],
])
def test_a_part_that_can_be_exported_still_builds(features: Features) -> None:
    rebuild_part(part(*features))
    assert exports(features)


def test_a_helper_body_may_touch_itself_until_it_is_part_of_the_part() -> None:
    # The cutter alone is no part yet. Deeper, it leaves its edge in the plate.
    rebuild_part(part(*PLATE, *CUTTER))
    deeper = [*block("t", (5, 5), (10, 10), "new", z_mm=5, body="tool"),
              *block("u", (10, 10), (15, 15), z_mm=5, body="tool")]
    rebuild_part(part(*PLATE, *deeper))
    away = {"id": "away", "type": "boolean", "operation": "cut", "tool": "tool", "body": "main"}
    stopped = stops(part(*PLATE, *deeper, away))
    assert (stopped.feature, stopped.reference) == ("u", "edge(u.side[u_front], t.side[t_back])")


def test_the_verdict_is_the_export_s_on_random_parts() -> None:
    # Boxes and rods on a coarse grid, where sides meet by chance all the time.
    refused = 0
    for seed in range(120):
        chance = random.Random(seed)
        features = list(PLATE)
        for i in range(chance.choice([1, 2, 3])):
            x, y = chance.randrange(-5, 25, 5), chance.randrange(-5, 25, 5)
            operation = chance.choice(["add", "cut"])
            if chance.random() < 0.3:
                features += rod(f"f{i}", x, y, 10, operation)
            else:
                features += block(f"f{i}", (x, y), (x + chance.choice([5, 10]), y + 10), operation,
                                  z_mm=chance.choice([-5, 0, 5]))
        try:
            state, _ = replay(part(*features))
        except RebuildError:  # Nothing is left of the plate.
            continue
        touches = bool(touching(state.bodies["main"].shape))
        assert touches != exports(features), seed
        refused += touches
    assert refused > 10
