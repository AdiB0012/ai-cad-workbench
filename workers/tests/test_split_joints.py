"""`rebuild_part` with joints between the pieces of a split part (F-507), and
the two queries that look at a face for one: `outline` and `inside`.

Two blocks meet on the plane x = 0: the left one ends there, the right one
starts there. The core sends each end's outline as finished numbers; these
tests send outlines of their own.
"""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.TopAbs import TopAbs_REVERSED
from test_holes_patterns import mirror
from test_rebuild import centre, extrude, main, part, rect, sketch, stops

from acw_geometry.query import check, query
from acw_geometry.rebuild import _volume, rebuild_part, replay

LONG, WIDE, THICK = 40.0, 60.0, 6.0
BLOCK_MM3 = LONG * WIDE * THICK
# The faces that meet. On the left one a point's place is (y, z), on the
# right one, which faces the other way, (y, -z).
LEFT, RIGHT = "block.side[e_right]", "block.side[e_left]"


def block(x0: float, *features: dict[str, Any]) -> dict[str, Any]:
    return part(sketch("s", rect("e", x0, -WIDE / 2, x0 + LONG, WIDE / 2)),
                extrude("block", "s", THICK), *features)


def left(*features: dict[str, Any]) -> dict[str, Any]:
    return block(-LONG, *features)


def right(*features: dict[str, Any]) -> dict[str, Any]:
    return block(0.0, *features)


def corner(a: float, h: float, role: str | None = None,
           via: tuple[float, float] | None = None) -> dict[str, Any]:
    out: dict[str, Any] = {"at_mm": [a, h]}
    if role is not None:
        out["role"] = role
    if via is not None:
        out["via_mm"] = list(via)
    return out


def box(half: float, h: float, far: str) -> list[dict[str, Any]]:
    """A tongue's or a finger's outline, or its socket's."""
    return [corner(-half, 0.0), corner(half, 0.0, "side[front]"), corner(half, h, far),
            corner(-half, h, "side[back]")]


def joint(end: str, on: str, points: list[tuple[str, float, float, float]],
          outline: list[dict[str, Any]], length: float, extend: float = 0.0,
          trim: bool = False) -> dict[str, Any]:
    return {"id": "j", "type": "split_joint", "body": "main", "end": end,
            "on": {"face": on, "expect": "one"}, "length_mm": length, "extend_mm": extend,
            "trim": trim, "outline": outline,
            "points": [{"id": pid, "at_mm": [u, v], "toward_deg": toward}
                       for pid, u, v, toward in points]}


def solid(params: dict[str, Any]) -> Any:
    state, _ = replay(params)
    return state.bodies["main"].shape


def clash_mm3(a: dict[str, Any], b: dict[str, Any]) -> float:
    """How much of the two pieces lies in the same place, put together."""
    return abs(_volume(BRepAlgoAPI_Common(solid(a), solid(b)).Shape()))


def named(params: dict[str, Any], name: str) -> list[Any]:
    state, _ = replay(params)
    return state.bodies["main"].names.faces[name]


def test_a_tongue_and_its_groove_fit_with_the_gap_all_round() -> None:
    # 2 mm thick, 3 mm out of the face, 40 mm along the seam: it points
    # along z, so its run is along y.
    tongue = left(joint("plug", LEFT, [("a", 0.0, 3.0, 90.0)], box(1.0, 3.0, "top"), 40.0))
    groove = right(joint("socket", RIGHT, [("a", 0.0, -3.0, 270.0)], box(1.2, 3.2, "floor"),
                         40.0, extend=0.2))
    result = rebuild_part(tongue)
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + 2.0 * 3.0 * 40.0)
    assert main(result)["bbox_mm"]["max"][0] == pytest.approx(3.0)
    assert result["features"][-1] == {"id": "j", "faces_made": [
        "j[a].end", "j[a].side[back]", "j[a].side[front]", "j[a].start", "j[a].top"]}
    cut = rebuild_part(groove)
    assert main(cut)["volume_mm3"] == pytest.approx(BLOCK_MM3 - 2.4 * 3.2 * 40.4)
    assert cut["features"][-1] == {"id": "j", "faces_made": [
        "j[a].end", "j[a].floor", "j[a].side[back]", "j[a].side[front]", "j[a].start"]}
    assert clash_mm3(tongue, groove) == pytest.approx(0.0, abs=1e-6)
    # Front is the way the point points: up on the left piece, and up on the
    # right one too, whose frame is turned over.
    assert centre(named(tongue, "j[a].side[front]")[0])[2] == pytest.approx(4.0)
    assert centre(named(groove, "j[a].side[front]")[0])[2] == pytest.approx(4.2)
    for role in ("side[front]", "side[back]"):
        apart = BRepExtrema_DistShapeShape(named(tongue, f"j[a].{role}")[0],
                                           named(groove, f"j[a].{role}")[0])
        assert apart.Value() == pytest.approx(0.2)


def test_fingers_are_trimmed_to_the_face_and_their_slots_run_through() -> None:
    at = [("a", -15.0, 3.0, 0.0), ("b", 15.0, 3.0, 0.0)]
    fingers = left(joint("plug", LEFT, at, box(3.0, 6.0, "top"), THICK, 1.0, trim=True))
    slots = right(joint("socket", RIGHT, [(p, u, -v, t) for p, u, v, t in at],
                        box(3.2, 6.2, "floor"), THICK, 1.0))
    result = rebuild_part(fingers)
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + 2 * 6.0 * 6.0 * THICK)
    # Trimmed: no thicker than the plate, and its sides go on in the plate's.
    assert main(result)["bbox_mm"]["size"][2] == pytest.approx(THICK)
    names = main(result)["names"]
    assert names["j[a].outer"] == 2
    assert names["block.end"] == 1
    assert "j[a].start" not in names
    cut = rebuild_part(slots)
    assert main(cut)["volume_mm3"] == pytest.approx(BLOCK_MM3 - 2 * 6.4 * 6.2 * THICK)
    assert clash_mm3(fingers, slots) == pytest.approx(0.0, abs=1e-6)


def test_a_plug_on_a_round_section_keeps_to_its_outline() -> None:
    # A bar whose end is a disc 20 mm across: a lap over its upper half is
    # half a disc.
    bar = part(sketch("s", [{"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 20.0}}],
                      plane="YZ"), extrude("bar", "s", 30.0))
    half = [corner(0.0, 0.0), corner(11.0, 0.0), corner(11.0, 12.0, "top"),
            corner(0.0, 12.0, "side[back]")]
    bar["features"].append(joint("plug", "bar.end", [("a", 0.0, 0.0, 90.0)], half, 20.0, 1.0,
                                 trim=True))
    body = main(rebuild_part(bar))
    disc = math.pi * 100.0
    assert body["volume_mm3"] == pytest.approx(disc * 30.0 + disc / 2 * 12.0, rel=1e-6)
    assert body["bbox_mm"]["size"] == pytest.approx([42.0, 20.0, 20.0], abs=1e-6)
    assert body["names"]["j[a].outer"] == 1


def test_arcs_make_a_head_that_locks() -> None:
    # A head 6 mm wide on a neck 4 mm wide, by one arc.
    head = [corner(-2.0, 0.0), corner(2.0, 0.0, "side[front]"),
            corner(2.0, 3.0, "top", via=(0.0, 3.0 + math.sqrt(5.0) + 3.0)),
            corner(-2.0, 3.0, "side[back]")]
    result = rebuild_part(left(joint("plug", LEFT, [("a", 0.0, 3.0, 0.0)], head, THICK, 1.0,
                                     trim=True)))
    middle = 3.0 + math.sqrt(5.0)
    # The arc runs round the far side of a circle of radius 3.
    lens = math.pi * 9.0 - (9.0 * math.asin(2.0 / 3.0) - 2.0 * math.sqrt(5.0))
    area = 4.0 * 3.0 + lens
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + area * THICK, rel=1e-6)
    assert main(result)["bbox_mm"]["max"][0] == pytest.approx(middle + 3.0, abs=1e-6)


def test_a_cone_is_turned_about_its_point_and_centres_in_its_hole() -> None:
    # Half a section from the axis outward: 6 mm wide at the face, 2 mm high
    # and 2 mm wide at the tip. The hole keeps 0.2 mm all round.
    def turned(end: str, on: str, v: float, half: list[dict[str, Any]]) -> dict[str, Any]:
        feature = joint(end, on, [("a", -20.0, v, 0.0), ("b", 20.0, v, 90.0)], half, 0.0)
        del feature["length_mm"], feature["extend_mm"]
        return {**feature, "turned": True}

    gap = 0.2
    wider = gap * math.sqrt(2.0)
    cones = left(turned("plug", LEFT, 3.0, [
        corner(0.0, 0.0), corner(3.0, 0.0, "outer"), corner(1.0, 2.0, "top"), corner(0.0, 2.0)]))
    holes = right(turned("socket", RIGHT, -3.0, [
        corner(0.0, 0.0), corner(3.0 + wider, 0.0, "wall"),
        corner(1.0 + wider - gap, 2.0 + gap, "floor"), corner(0.0, 2.0 + gap)]))
    a, b = main(rebuild_part(cones)), main(rebuild_part(holes))
    frustum = math.pi * 2.0 / 3.0 * (9.0 + 3.0 + 1.0)
    assert a["volume_mm3"] == pytest.approx(BLOCK_MM3 + 2 * frustum, rel=1e-6)
    assert a["bbox_mm"]["max"][0] == pytest.approx(2.0, abs=1e-6)
    for names, faces in [(a["names"], ("outer", "top")), (b["names"], ("wall", "floor"))]:
        for face in faces:
            assert (names[f"j[a].{face}"], names[f"j[b].{face}"]) == (1, 1), face
    assert clash_mm3(cones, holes) == pytest.approx(0.0, abs=1e-6)
    flank, wall = named(cones, "j[a].outer")[0], named(holes, "j[a].wall")[0]
    apart = BRepExtrema_DistShapeShape(flank, wall).Value()
    assert apart == pytest.approx(gap, abs=1e-6)


def test_a_tab_stands_off_the_other_wall_and_behind_its_own() -> None:
    # On the top edge of the plate: 1 mm inside it, 0.2 mm off, 2 mm thick.
    strip = [corner(0.0, -10.0), corner(0.0, 0.0), corner(1.2, 0.0, "side[back]"),
             corner(1.2, 10.0, "top"), corner(3.2, 10.0, "side[front]"),
             corner(3.2, -10.0, "bottom")]
    tab = left(joint("plug", LEFT, [("a", 0.0, 5.0, 90.0)], strip, 16.0))
    result = rebuild_part(tab)
    # Behind the seam it fills from the plate's top, over it only the strip.
    assert main(result)["volume_mm3"] == pytest.approx(
        BLOCK_MM3 + 16.0 * (2.2 * 10.0 + 2.0 * 10.0))
    assert main(result)["solids"] == 1
    assert clash_mm3(tab, right()) == pytest.approx(0.0, abs=1e-6)
    apart = BRepExtrema_DistShapeShape(named(tab, "j[a].side[back]")[0], solid(right()))
    assert apart.Value() == pytest.approx(0.2)


def sloped(feature: dict[str, Any], end: str, extend: float,
           *planes: tuple[float, float, float]) -> dict[str, Any]:
    """`feature` with the end `end` of every point leaning at the planes
    (past the flat end, and how fast it falls ahead and out)."""
    return {**feature,
            "points": [{**point, "sloped": end} for point in feature["points"]],
            "slope": {"extend_mm": extend,
                      "planes": [{"past_mm": past, "falls": [ahead, out]}
                                 for past, ahead, out in planes]}}


def lean(params: dict[str, Any], name: str) -> list[float]:
    """How far down each face named `name` looks, in degrees from level."""
    out = []
    for face in named(params, name):
        surface = BRepAdaptor_Surface(face)
        z = surface.Plane().Axis().Direction().Z()
        if (face.Orientation() == TopAbs_REVERSED) == surface.Plane().Direct():
            z = -z
        out.append(math.degrees(math.asin(max(-1.0, min(1.0, z)))))
    return sorted(out)


def test_the_end_of_a_lug_leans_into_its_wall() -> None:
    # On the side of the plate at y = 30, whose run goes up: 1 mm inside it,
    # 2 mm out and 2 mm long, 4 mm thick. The lower end leans at 45 degrees and
    # reaches 1.415 mm further down at the wall.
    block_ = [corner(0.0, -4.0), corner(0.0, 0.0, "top"), corner(3.0, 0.0, "side[front]"),
              corner(3.0, -4.0, "bottom")]
    flat = joint("plug", LEFT, [("a", 29.0, 3.0, 0.0)], block_, 2.0)
    lug = left(sloped(flat, "start", 1.415, (2.415, 1.0, 0.0)))
    result = rebuild_part(lug)
    section = 2.0 * 2.0 + 2.0 * 1.415 - 2.0
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + 4.0 * section)
    assert main(result)["solids"] == 1
    assert result["features"][-1]["faces_made"] == [
        "j[a].bottom", "j[a].end", "j[a].side[front]", "j[a].start", "j[a].top"]
    assert lean(lug, "j[a].start") == pytest.approx([-45.0])
    assert lean(lug, "j[a].end") == pytest.approx([90.0])
    assert centre(named(lug, "j[a].start")[0])[1] == pytest.approx(31.0)
    # The other end is the upper one of the same lug, turned over.
    turned = left(sloped(flat, "end", 1.415, (2.415, 1.0, 0.0)))
    assert main(rebuild_part(turned))["volume_mm3"] == pytest.approx(BLOCK_MM3 + 4.0 * section)
    assert lean(turned, "j[a].end") == pytest.approx([45.0])


def test_the_end_of_a_tab_leans_to_the_cut_and_to_its_wall() -> None:
    # As the lug, but it stands 2 mm over the other piece, 0.2 mm off its wall.
    strip = [corner(0.0, -2.0), corner(0.0, 0.0), corner(1.2, 0.0, "side[back]"),
             corner(1.2, 2.0, "top"), corner(2.2, 2.0, "side[front]"),
             corner(2.2, -2.0, "bottom")]
    flat = joint("plug", LEFT, [("a", 29.0, 4.5, 0.0)], strip, 1.0)
    tab = left(sloped(flat, "start", 3.2, (2.0, 0.0, 1.0), (4.2, 1.0, 0.0)))
    result = rebuild_part(tab)
    assert main(result)["solids"] == 1
    # The strip over the other piece ends 2 mm further down at the cut than at
    # its top. Its root goes on along the wall, and the first plane takes a
    # corner of that off next to the cut.
    over = 1.0 * (2.0 * 1.0 + 2.0)
    free = 1.2 * 1.0 * 2.0
    under = 2.0 * (1.2 * 2.0 + 1.2 * 1.2 / 2.0) - 1.2**3 / 6.0
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + over + free + under)
    assert lean(tab, "j[a].start") == pytest.approx([-45.0, -45.0])
    assert clash_mm3(tab, right()) == pytest.approx(0.0, abs=1e-6)


@pytest.mark.parametrize("change, says", [
    ({"sloped": "middle"}, "one of start, end"),
    ({"sloped": "start"}, "needs the planes"),
])
def test_an_end_that_cannot_slope_says_why(change: dict[str, Any], says: str) -> None:
    feature = joint("plug", LEFT, [("a", 0.0, 3.0, 0.0)], box(1.0, 3.0, "top"), 4.0)
    feature["points"][0].update(change)
    err = stops(left(feature))
    assert err.code == "INVALID_INPUT"
    assert says in err.detail


def test_a_copy_of_a_joint_lands_like_any_other() -> None:
    finger = joint("plug", LEFT, [("a", -15.0, 3.0, 0.0)], box(3.0, 6.0, "top"), THICK, 1.0,
                   trim=True)
    result = rebuild_part(left(finger, mirror("m", ["j"], {"plane": "XZ", "offset_mm": 0.0})))
    assert main(result)["volume_mm3"] == pytest.approx(BLOCK_MM3 + 2 * 6.0 * 6.0 * THICK)
    assert main(result)["names"]["m[1]/j[a].top"] == 1


@pytest.mark.parametrize("feature, says", [
    (joint("middle", LEFT, [("a", 0.0, 3.0, 0.0)], box(1.0, 3.0, "top"), 4.0), "plug, socket"),
    (joint("plug", LEFT, [("a", 0.0, 30.0, 0.0)], box(1.0, 3.0, "top"), 4.0), "lies off the face"),
    (joint("socket", LEFT, [("a", 0.0, 3.0, 0.0)], box(1.0, 50.0, "floor"), 4.0),
     "runs out of the part"),
    (joint("plug", LEFT, [("a", 0.0, 3.0, 0.0)], box(1.0, 3.0, "top")[:2], 4.0), "three corners"),
    (joint("plug", LEFT, [("a", 0.0, 3.0, 90.0)],
           [corner(5.0, 0.0), corner(9.0, 0.0), corner(9.0, 3.0), corner(5.0, 3.0)], 40.0),
     "loose solid"),
])
def test_a_joint_that_cannot_be_built_says_why(feature: dict[str, Any], says: str) -> None:
    err = stops(left(feature))
    assert err.code == "INVALID_INPUT"
    assert says in err.detail


# ---- Looking at a face ---------------------------------------------------


def ask(params: dict[str, Any], what: str, on: str, **more: Any) -> dict[str, Any]:
    spec = {"what": what, "refs": [{"face": on}], **more}
    assert check(spec) is None
    return query({**params, "measure": spec})


def test_the_outline_of_a_face_is_its_borders_in_its_frame() -> None:
    outline = ask(right(), "outline", RIGHT)["outline"]
    assert outline["normal"] == pytest.approx([-1.0, 0.0, 0.0])
    assert outline["x"] == pytest.approx([0.0, 1.0, 0.0])
    assert outline["y"] == pytest.approx([0.0, 0.0, -1.0])
    [loop] = outline["loops_mm"]
    assert sorted(tuple(round(c, 6) + 0.0 for c in p) for p in loop) == [
        (-30.0, -6.0), (-30.0, 0.0), (30.0, -6.0), (30.0, 0.0)]
    # Each point follows the one before along an edge: no corner is skipped.
    for p, q in zip(loop, [*loop[1:], loop[0]], strict=True):
        assert (abs(p[0] - q[0]) < 1e-9) != (abs(p[1] - q[1]) < 1e-9)
    assert outline["area_mm2"] == pytest.approx(WIDE * THICK)
    assert outline["body"] == "main"
    assert outline["bbox_mm"]["size"] == pytest.approx([LONG, WIDE, THICK])


def test_a_round_border_is_followed_closely() -> None:
    bar = part(sketch("s", [
        {"id": "c", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 20.0}},
        {"id": "h", "circle": {"centre_mm": [0.0, 0.0], "d_mm": 12.0}}]), extrude("bar", "s", 30.0))
    loops = ask(bar, "outline", "bar.end")["outline"]["loops_mm"]
    assert len(loops) == 2
    radii = sorted({round(math.hypot(*p), 6) for loop in loops for p in loop})
    assert radii == [6.0, 10.0]
    for loop, r in zip(sorted(loops, key=lambda ps: -math.hypot(*ps[0])), (10.0, 6.0),
                       strict=True):
        for p, q in zip(loop, [*loop[1:], loop[0]], strict=True):
            sag = r - math.hypot((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
            assert 0.0 <= sag < 0.03


def test_points_are_told_inside_or_outside_the_material() -> None:
    points = [[0.0, -3.0, -1.0], [0.0, -3.0, 1.0], [0.0, -3.0, -39.0], [0.0, -3.0, -41.0],
              [0.0, 1.0, -1.0], [29.0, -5.0, -20.0]]
    assert ask(right(), "inside", RIGHT, points_mm=points)["inside"] == [
        True, False, True, False, False, True]


def test_a_line_onward_meets_the_material_or_none() -> None:
    # Over the plate, in it, beyond its far end, and beside it: the line runs
    # from the face into the piece.
    points = [[0.0, 1.0, 5.0], [0.0, -3.0, 5.0], [0.0, -3.0, -39.0], [0.0, -3.0, -41.0],
              [31.0, -3.0, 5.0]]
    answer = ask(right(), "inside", RIGHT, points_mm=[], onward_mm=points)
    assert answer == {"inside": [], "onward": [False, True, True, False, False]}
    # However thin and far, a wall in the way is met: a fin 0.4 mm thick,
    # 35 mm behind the face. Up is against the frame's second axis.
    fin = right(sketch("t", rect("f", 35.0, -5.0, 35.4, 5.0)),
                extrude("fin", "t", 12.0, operation="add"))
    over = [[0.0, -9.0, -1.0], [0.0, -13.0, -1.0], [6.0, -9.0, -1.0], [0.0, -9.0, -36.0]]
    assert ask(fin, "inside", RIGHT, points_mm=[], onward_mm=over)["onward"] == [
        True, False, False, False]


@pytest.mark.parametrize("spec, says", [
    ({"what": "outline"}, "one face"),
    ({"what": "outline", "refs": [{"face": LEFT}], "points_mm": []}, "refs only"),
    ({"what": "inside", "refs": [{"face": LEFT}], "points_mm": [], "onward_mm": [[0.0]]},
     "three finite"),
    ({"what": "inside", "refs": [{"face": LEFT}]}, "at most"),
    ({"what": "inside", "refs": [{"face": LEFT}], "points_mm": [[0.0, 1.0]]}, "three finite"),
    ({"what": "inside", "refs": [{"face": LEFT}], "points_mm": [[0.0, 1.0, math.nan]]},
     "three finite"),
])
def test_a_query_of_a_face_that_is_none_is_refused(spec: dict[str, Any], says: str) -> None:
    refused = check(spec)
    assert refused is not None and says in refused
