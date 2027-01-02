"""The `apart` method (F-112, F-708): which of two parts stops the other on a
straight way, what stands in the way of a tool, and what a screw goes
through."""

from __future__ import annotations

import io
import json
import math
import re
from typing import Any

import pytest
from build123d import Face, ThreePointArc, Wire
from test_component import MOTOR, component
from test_holes_patterns import circle, hole
from test_rebuild import extrude, part, plate, rect, sketch
from test_snap_fits import LENGTH, THICK, UNDERCUT, WIDTH, hook
from test_standard import M3, M3_INSERT, standard

from acw_geometry import frame
from acw_geometry.apart import NARROW_MM, _triangles, _width, apart, request
from acw_geometry.collide import forget
from acw_geometry.server import INVALID_PARAMS, REBUILD_FAILED, Kernel, serve

Features = list[dict[str, Any]]
Way = list[float]

X: Way = [1.0, 0.0, 0.0]
Y: Way = [0.0, 1.0, 0.0]
Z: Way = [0.0, 0.0, 1.0]
TOP = {"face": "plate.end", "expect": "one"}
# The room a screw's head takes, and the long arm of its key.
KEY = [{"d_mm": 5.5, "length_mm": 10.0}, {"d_mm": 2.82, "length_mm": 57.0}]
IRON = [{"d_mm": 6.35, "length_mm": 217.0}]


def back(way: Way) -> Way:
    return [-c for c in way]


def at(x: float = 0.0, y: float = 0.0, z: float = 0.0,
       turned: list[Way] | None = None) -> dict[str, Any]:
    return {"rotation": turned or [X, Y, Z], "move_mm": [x, y, z]}


def ask(a: dict[str, Any], b: dict[str, Any] | None, **rest: Any) -> dict[str, Any]:
    """What one ask about `a`, and `b` when there is one, comes to."""
    parts = {"a": a, **({"b": b} if b else {})}
    params = {"parts": parts, "asks": [{"a": "a", **({"b": "b"} if b else {}), **rest}]}
    assert request(params) is None
    (answer,) = apart(params)["asks"]
    return answer


def stops(a: Features, b: Features, where: dict[str, Any], way: Way) -> tuple[bool, bool]:
    """Whether `b` is in the way of `a`, which goes along `way`, and whether
    `a` is in the way of `b`. A look at the way back has to say the reverse,
    and so has one from the other part's side."""
    def look(way: Way) -> tuple[bool, bool]:
        answer = ask(part(*a), part(*b), at=where, along=way)
        assert "failed" not in answer, answer
        if not answer["found"]:
            return False, False
        (one,) = answer["found"]
        assert (one["a"], one["a_body"], one["b"], one["b_body"]) == (None, "main", None, "main")
        return one["stops_a"], one["stops_b"]

    ahead, behind = look(way)
    assert look(back(way)) == (behind, ahead)
    return ahead, behind


def bar(d_mm: float, length_mm: float, name: str = "bar") -> Features:
    return [sketch(f"{name}_ring", [circle("r", 0, 0, d_mm)]), extrude(name, f"{name}_ring", length_mm)]


def outline(points: list[tuple[float, float]], length_mm: float) -> Features:
    lines = [{"id": f"l{i}", "line": {"from_mm": list(point), "to_mm": list(points[(i + 1) % len(points)])}}
             for i, point in enumerate(points)]
    return [sketch("shape", lines), extrude("bar", "shape", length_mm)]


# ---- Along a way -------------------------------------------------------------


def test_a_part_above_another_leaves_upward_and_not_downward() -> None:
    assert stops(plate(), plate(), at(z=6.0), Z) == (True, False)
    # Faces that lie on each other are no obstacle to a way along them.
    assert stops(plate(), plate(), at(z=6.0), X) == (False, False)
    # Neither is a part that stands beside the way, however near.
    assert stops(plate(), plate(), at(y=20.0, z=30.0), Z) == (False, False)
    # One far away on the way is.
    assert stops(plate(), plate(), at(y=19.0, z=300.0), Z) == (True, False)


@pytest.mark.parametrize("deg", [0.0, 30.0, 45.0])
@pytest.mark.parametrize("aside", [0.0, 0.07, 0.13])
@pytest.mark.parametrize(("lip_mm", "counts"), [(0.4, False), (0.6, True)])
def test_a_lip_counts_from_0_6_mm(deg: float, aside: float, lip_mm: float, counts: bool) -> None:
    # Two cubes of 10 mm, one behind the other on a way that leans by `deg`:
    # seen along it, each is 10 (cos + sin) mm wide.
    cube = [sketch("base", rect("e", -5, -5, 5, 5)), extrude("cube", "base", 10.0)]
    sin, cos = math.sin(math.radians(deg)), math.cos(math.radians(deg))
    shift = 10 * (cos + sin) - lip_mm
    where = at(50 * sin + shift * cos, aside, 50 * cos - shift * sin)
    assert stops(cube, cube, where, [sin, 0.0, cos]) == (counts, False)


def test_a_peg_comes_out_of_its_bore_and_a_collar_holds_it() -> None:
    bored = [*plate(), hole("h", [("a", 0, 0)], 12.0)]
    # Also one that is pressed in: 0.1 mm too thick all round.
    for d_mm in (11.8, 12.2):
        peg = bar(d_mm, 30.0)
        assert stops(peg, bored, at(z=10.0), Z) == (False, False)
        assert stops(peg, bored, at(z=10.0), X) == (True, True)
    # A collar on it lets it go one way.
    collared = [*bar(11.8, 30.0), sketch("wide", [circle("r", 0, 0, 13.2)], offset_mm=16.0),
                extrude("collar", "wide", 3.0, "add")]
    assert stops(collared, bored, at(z=10.0), Z) == (False, True)


def test_a_dovetail_slides_out_along_itself_alone() -> None:
    slot = outline([(-10, 0), (10, 0), (10, 10), (3, 10), (5, 5), (-5, 5), (-3, 10), (-10, 10)], 30.0)
    tongue = outline([(-4.7, 5.2), (4.7, 5.2), (2.8, 10.2), (8, 10.2), (8, 14), (-8, 14), (-8, 10.2),
                      (-2.8, 10.2)], 30.0)
    assert stops(tongue, slot, at(), Z) == (False, False)
    assert stops(tongue, slot, at(), X) == (True, True)
    assert stops(tongue, slot, at(), Y) == (True, True)


def test_a_turned_part_is_looked_at_where_it_stands() -> None:
    # The bored plate stands on its edge: its Z runs along the peg's Y.
    bored = [*plate(), hole("h", [("a", 0, 0)], 12.0)]
    on_edge = [X, [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]
    lying = [sketch("ring", [circle("r", 0, 0, 11.8)], plane="XZ"), extrude("peg", "ring", 30.0, direction="symmetric")]
    assert stops(lying, bored, at(y=3.0, turned=on_edge), Y) == (False, False)
    assert stops(lying, bored, at(y=3.0, turned=on_edge), Z) == (True, True)


def test_a_snap_hook_bends_out_of_the_way() -> None:
    # A slab under the hook's undercut, beside its arm.
    slab = [sketch("base", rect("e", THICK / 2 + 0.3, -8, 20, 8)), extrude("slab", "base", 5.0)]
    where = at(z=6.0 + LENGTH - 5.2)
    assert stops([*plate(), hook("c", [("a", 0.0, 0.0)])], slab, where, Z) == (True, False)
    # The same shape that is no hook holds the slab down.
    arm = [sketch("post", rect("p", -THICK / 2, -WIDTH / 2, THICK / 2, WIDTH / 2), offset_mm=6.0),
           extrude("arm", "post", LENGTH + 2.0, "add"),
           sketch("edge", rect("l", 0.0, -WIDTH / 2, THICK / 2 + UNDERCUT, WIDTH / 2), offset_mm=6.0 + LENGTH),
           extrude("lip", "edge", 2.0, "add")]
    assert stops([*plate(), *arm], slab, where, Z) == (True, True)


def test_each_body_and_each_bought_part_is_looked_at_by_itself() -> None:
    screwed = part(*plate(), hole("h", [("a", 0, 0)], 3.4), standard("s", "screw", M3, {"hole": "h"}, TOP))
    # In its own part: the head lies on the plate, so the screw goes up alone.
    (one,) = ask(screwed, None, along=Z)["found"]
    assert one == {"a": None, "a_body": "main", "b": "s[a]", "b_body": None, "stops_a": True, "stops_b": False}
    # With a cover above it, the cover is in the way of both.
    found = ask(screwed, part(*plate()), at=at(z=30.0), along=Z)["found"]
    assert [(one["a"], one["b"], one["stops_a"], one["stops_b"]) for one in found] == [
        (None, None, True, False), ("s[a]", None, True, False)]
    # The bodies of a part stay together, and so does an insert with its body.
    post = [sketch("other", rect("o", -3, -3, 3, 3), offset_mm=20.0), extrude("post", "other", 5.0, body="post")]
    molten = part(*plate(), hole("h", [("a", 0, 0)], 4.0), standard("i", "heat_insert", M3_INSERT, {"hole": "h"}, TOP), *post)
    assert ask(molten, None, along=X) == {"found": []}


# ---- Tools and screws --------------------------------------------------------


def screwed(**more: Any) -> dict[str, Any]:
    """The plate with an M3 screw at X 10, the top of its head at Z 9."""
    return {**part(*plate(), hole("h", [("a", 10, 0)], 3.4), standard("s", "screw", M3, {"hole": "h"}, TOP)),
            "tools": {"s": KEY}, **more}


ROOF = [sketch("base", rect("e", 0, -10, 40, 10)), extrude("roof", "base", 3.0)]


@pytest.mark.parametrize(("where", "free_mm", "middle"), [
    # Right over the screw: the key hits the roof's underside.
    (at(z=30.0), 21.0, (10.0, 0.0, 31.5)),
    # Its edge is 2 mm beside the axis: past the key, not past the head.
    (at(x=12.0, z=30.0), None, None),
    (at(x=12.0, z=17.0), 8.0, None),
    # Further away than the key is long.
    (at(z=66.5), None, None),
])
def test_a_key_is_free_up_to_what_is_in_its_way(where: dict[str, Any], free_mm: float | None,
                                                middle: tuple[float, float, float] | None) -> None:
    answer = ask(screwed(), part(*ROOF), at=where)
    assert answer["holds"] == []
    if free_mm is None:
        assert answer["reach"] == []
        return
    (one,) = answer["reach"]
    assert (one["of"], one["item"], one["by"], one["by_body"]) == ("a", "s[a]", None, "main")
    assert one["free_mm"] == pytest.approx(free_mm)
    if middle:
        assert one["at_mm"] == pytest.approx(middle, abs=1e-6)


def test_a_tool_is_looked_at_from_both_sides_of_a_pair() -> None:
    # The screw is in the second part, and `at_mm` is where the first one is.
    (one,) = ask(part(*ROOF), screwed(), at=at(z=-30.0))["reach"]
    assert (one["of"], one["item"], one["by"]) == ("b", "s[a]", None)
    assert one["free_mm"] == pytest.approx(21.0)
    assert one["at_mm"] == pytest.approx((10.0, 0.0, 1.5), abs=1e-6)
    # Without a tool nothing is asked of it.
    assert ask(part(*ROOF), {**screwed(), "tools": {}}, at=at(z=-30.0)) == {"reach": [], "holds": []}


def test_a_screw_goes_through_what_it_holds() -> None:
    # The hole in its own part, and the one it is screwed into below.
    own = ask(screwed(), None)
    assert own["reach"] == []
    assert own["holds"] == [{"of": "a", "item": "s[a]", "by": None, "by_body": "main"}]
    below = [*plate(), hole("h", [("a", 10, 0)], 2.6)]
    assert [one["by_body"] for one in ask(screwed(), part(*below), at=at(z=-6.0))["holds"]] == ["main"]
    # A plate without a hole, beside the shank, is not held.
    beside = [sketch("base", rect("e", 12, -10, 20, 10)), extrude("slab", "base", 6.0)]
    assert ask(screwed(), part(*beside), at=at(z=-6.0))["holds"] == []


def test_an_iron_needs_its_room_over_the_insert() -> None:
    def melted(*roof: dict[str, Any]) -> dict[str, Any]:
        params = part(*plate(), hole("h", [("a", 0, 0)], 4.0),
                      standard("i", "heat_insert", M3_INSERT, {"hole": "h"}, TOP),
                      standard("s", "screw", M3, [("a", 0, 0)], TOP), *roof)
        return ask({**params, "tools": {"i": IRON}}, None)

    # Its own screw comes later, so it is not in the way.
    assert melted() == {"reach": [], "holds": []}
    wall = [sketch("side", rect("w", -20, -10, -16, 10), offset_mm=6.0), extrude("wall", "side", 25.0, "add")]
    assert melted(*wall)["reach"] == []
    roof = [sketch("over", rect("r", -20, -10, 10, 10), offset_mm=31.0), extrude("roof", "over", 3.0, "add")]
    (one,) = melted(*wall, *roof)["reach"]
    assert (one["item"], one["by_body"]) == ("i[a]", "main")
    assert one["free_mm"] == pytest.approx(25.0)


def test_only_a_wide_face_without_a_mesh_keeps_a_part_from_being_looked_at(
        monkeypatch: pytest.MonkeyPatch) -> None:
    """The kernel's mesher leaves a face out now and then, as the sliver where
    two lofts nearly meet. What is narrower than what counts is no reason to
    say nothing. For a wider one, the answer says which face it is, and of
    which of the two parts."""
    wedge = outline([(0, 0), (40, 0), (40, 0.1), (0, 8)], 30)
    above = at(z=40.0)
    whole = stops(wedge, wedge, above, Z)
    assert whole == (True, False)
    missing = 0.1
    monkeypatch.setattr("acw_geometry.apart._triangles", lambda face: (
        None if abs(_width(face) - 2 * missing * 30 / (missing + 30)) < 1e-6 else _triangles(face)))
    forget()
    assert stops(wedge, wedge, above, Z) == whole
    missing = 8.0
    forget()
    (failed,) = ask(part(*ROOF), {**part(*wedge), "part": "hood"}, at=above, along=Z)["failed"]
    assert re.fullmatch(r"the face \S+ of hood has no mesh", failed["message"])


def test_a_long_sliver_is_narrow_and_a_small_square_is_not() -> None:
    """A crescent 13 mm long that is 0.07 mm wide in its middle covers no three
    points in a row, and a square of 0.6 mm does."""
    ends = (-6.5, 0), (6.5, 0)
    arcs = [ThreePointArc(ends[0], (0, high), ends[1]) for high in (1.0, 1.07)]
    assert 0.08 < _width(Face(Wire(arcs)).wrapped) < 0.1 < NARROW_MM
    square = Face(Wire.make_rect(0.6, 0.6)).wrapped
    assert NARROW_MM < _width(square) == pytest.approx(0.6)


def test_an_item_is_read_once_however_often_it_is_asked_about(monkeypatch: pytest.MonkeyPatch) -> None:
    read = []
    monkeypatch.setattr("acw_geometry.apart._triangles",
                        lambda face: read.append(face) or _triangles(face))
    forget()
    for way in (X, Y, Z):
        ask(part(*plate()), part(*ROOF), at=at(z=60.0), along=way)
    assert len(read) == 12


def test_what_cannot_be_looked_at_stops_nothing_else() -> None:
    # A component has no top face to put a tool on.
    motor = {**part(*plate(), component(MOTOR, "m"), hole("h", [("a", -18, 0)], 3.4),
                    standard("s", "screw", M3, {"hole": "h"}, TOP)), "tools": {"m": KEY, "s": KEY}}
    answer = ask(motor, part(*ROOF), at=at(x=-30.0, z=60.0))
    assert [one["item"] for one in answer["reach"]] == ["s[a]"]
    (failed,) = answer["failed"]
    assert (failed["of"], failed["item"], failed["by_body"]) == ("a", "m", "main")
    assert failed["message"]


# ---- The request and its answer ----------------------------------------------


@pytest.mark.parametrize(("change", "says"), [
    ({"asks": None}, "parts and asks"),
    ({"parts": {"a": {"part": "test"}}}, "a part id and a feature list"),
    ({"parts": {"a": {**part(*plate()), "tools": []}}}, "tools"),
    ({"parts": {"a": {**part(*plate()), "tools": {"s": [{"d_mm": 5.5}]}}}}, "round bars"),
    ({"parts": {"a": {**part(*plate()), "tools": {"s": [{"d_mm": 0, "length_mm": 1.0}]}}}}, "round bars"),
    ({"asks": [{"a": "c"}]}, "names its first part"),
    ({"asks": [{"a": "a", "b": "a"}]}, "takes b and at"),
    ({"asks": [{"a": "a", "at": at()}]}, "takes b and at"),
    ({"asks": [{"a": "a", "b": "c", "at": at()}]}, "takes b and at"),
    # A mirrored place is none.
    ({"asks": [{"a": "a", "b": "a", "at": at(turned=[X, Y, back(Z)])}]}, "takes b and at"),
    ({"asks": [{"a": "a", "along": [0.0, 0.0, 2.0]}]}, "length one"),
    ({"asks": [{"a": "a", "along": [0.0, 1.0]}]}, "length one"),
    ({"asks": [{"a": "a", "along": [0.0, 0.0, True]}]}, "length one"),
])
def test_a_request_the_method_does_not_take_is_refused(change: dict[str, Any], says: str) -> None:
    fine = {"parts": {"a": part(*plate())}, "asks": [{"a": "a"}, {"a": "a", "along": Z}]}
    assert request(fine) is None
    assert says in str(request({**fine, **change}))


def _ask(params: Any) -> dict[str, Any]:
    inp, out = io.BytesIO(), io.BytesIO()
    frame.write(inp, {"jsonrpc": "2.0", "id": 1, "method": "apart", "params": params})
    inp.seek(0)
    kernel = Kernel()
    kernel.start()
    serve(inp, out, kernel)
    out.seek(0)
    body = frame.read_body(out)
    assert body is not None
    answer: dict[str, Any] = json.loads(body)
    return answer


def test_the_server_answers_and_names_why_it_stops() -> None:
    fine = {"parts": {"a": screwed(), "b": part(*ROOF)},
            "asks": [{"a": "a", "b": "b", "at": at(z=30.0), "along": Z}, {"a": "a", "b": "b", "at": at(z=30.0)}]}
    along, tools = _ask(fine)["result"]["asks"]
    assert [one["stops_a"] for one in along["found"]] == [True, True]
    assert tools["reach"][0]["free_mm"] == pytest.approx(21.0)
    assert _ask([])["error"]["code"] == INVALID_PARAMS
    assert _ask({**fine, "asks": [{"a": "x"}]})["error"]["code"] == INVALID_PARAMS
    # A part that does not rebuild says which it is.
    bad = {**fine, "parts": {**fine["parts"], "b": {"part": "roof", "features": [extrude("roof", "none", 3.0)]}}}
    err = _ask(bad)["error"]
    assert err["code"] == REBUILD_FAILED
    assert (err["data"]["part"], err["data"]["feature"]) == ("roof", "roof")
