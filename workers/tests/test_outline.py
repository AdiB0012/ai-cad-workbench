"""`export` with a face: its outline as a DXF or an SVG (F-703): the size, the
round holes and the arcs, read back by the app's own readers of drawings, how
thick the body is under it, the same bytes every time (NF-09), and what has no
outline."""

from __future__ import annotations

import json
import math
import re
from pathlib import Path
from typing import Any

import pytest
from build123d import Shape
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopoDS import TopoDS
from test_curves import EGG
from test_export import project
from test_holes_patterns import circle, hole
from test_mirror_image import REQUESTS, mirrored
from test_rebuild import extrude, part, plate, rect, sketch
from test_server import ready_kernel
from test_standard import fastened

from acw_geometry import drawing, server
from acw_geometry.drawing_curves import Arc, Line
from acw_geometry.errors import RebuildError
from acw_geometry.export import export_part
from acw_geometry.flat import plane_of
from acw_geometry.naming import subshapes
from acw_geometry.outline import CLOSE_MM, Outline, outline
from acw_geometry.outline_file import drawn
from acw_geometry.rebuild import replay

HOLES = hole("bolt", [("a", -10.0, 0.0), ("b", 10.0, 5.0)], 3.4)


def of(face: str, *features: dict[str, Any]) -> Outline:
    return outline(replay(part(*features))[0], face)


def refused(face: str, *features: dict[str, Any]) -> RebuildError:
    with pytest.raises(RebuildError) as stopped:
        of(face, *features)
    assert (stopped.value.feature, stopped.value.reference) == (None, face)
    return stopped.value


def dxf_groups(data: bytes) -> list[tuple[int, str]]:
    lines = data.decode("ascii").splitlines()
    return [(int(code), value) for code, value in zip(lines[::2], lines[1::2], strict=True)]


def entities(data: bytes) -> list[dict[int, list[str]]]:
    """The drawn curves of a DXF, each group's values by its code."""
    found: list[dict[int, list[str]]] = []
    section = ""
    groups = dxf_groups(data)
    for n, (code, value) in enumerate(groups):
        if code == 0 and value in ("SECTION", "ENDSEC"):
            section = groups[n + 1][1] if value == "SECTION" else ""
        elif section == "ENTITIES" and (code, value) != (2, "ENTITIES"):
            if code == 0:
                found.append({})
            found[-1].setdefault(code, []).append(value)
    return found


# ---- The outline -----------------------------------------------------------


def test_a_plate_has_its_size_its_holes_and_its_thickness() -> None:
    shown = of("plate.end", *plate(), HOLES)
    assert shown.described() == {"size_mm": [40.0, 20.0], "holes": 2, "thickness_mm": 6.0}
    border, *holes = shown.loops
    assert [type(curve) for curve in border] == [Line] * 4
    # The corner of the drawing is the lowest left one of the plate.
    assert {(round(c.start.real, 9), round(c.start.imag, 9)) for c in border} \
        == {(0, 0), (40, 0), (40, 20), (0, 20)}
    round_ones = [loop[0] for loop in holes]
    assert all(isinstance(c, Arc) and abs(c.turn) == math.tau for c in round_ones)
    assert sorted((c.centre.real, c.centre.imag, c.radius) for c in round_ones
                  if isinstance(c, Arc)) == [pytest.approx((10, 10, 1.7)),
                                             pytest.approx((30, 15, 1.7))]


def test_the_underside_is_seen_from_below() -> None:
    shown = of("plate.start", *plate(), HOLES)
    centres = sorted((c.centre.real, c.centre.imag) for loop in shown.loops for c in loop
                     if isinstance(c, Arc))
    # Turned over about the first axis, so what was at the back is at the front.
    assert centres == [pytest.approx((10, 10)), pytest.approx((30, 5))]
    assert shown.described() == {"size_mm": [40.0, 20.0], "holes": 2, "thickness_mm": 6.0}


def test_round_ends_and_corners_stay_arcs() -> None:
    slot = [{"id": "low", "line": {"from_mm": [-8.0, -3.0], "to_mm": [8.0, -3.0]}},
            {"id": "right", "arc": {"from_mm": [8.0, -3.0], "through_mm": [11.0, 0.0],
                                    "to_mm": [8.0, 3.0]}},
            {"id": "high", "line": {"from_mm": [8.0, 3.0], "to_mm": [-8.0, 3.0]}},
            {"id": "left", "arc": {"from_mm": [-8.0, 3.0], "through_mm": [-11.0, 0.0],
                                   "to_mm": [-8.0, -3.0]}}]
    shown = of("plate.end", sketch("s", slot), extrude("plate", "s", 3.0))
    assert shown.size_mm == (22.0, 6.0)
    (loop,) = shown.loops
    arcs = [curve for curve in loop if isinstance(curve, Arc)]
    assert len(loop) == 4
    assert [(round(a.radius, 9), round(a.turn, 9)) for a in arcs] == [(3, round(math.pi, 9))] * 2
    (curve,) = entities(drawn(shown.loops, shown.size_mm, "dxf"))
    assert curve[0] == ["LWPOLYLINE"]
    assert curve[70] == ["1"]
    # Half a circle has a bulge of one.
    assert curve[42] == ["1.0", "1.0"]


def test_an_arc_of_more_than_half_a_circle_is_drawn_as_two() -> None:
    # A disc of 20 mm with a flat side.
    keyed = [{"id": "flat", "line": {"from_mm": [6.0, 8.0], "to_mm": [-6.0, 8.0]}},
             {"id": "round", "arc": {"from_mm": [-6.0, 8.0], "through_mm": [0.0, -10.0],
                                     "to_mm": [6.0, 8.0]}}]
    shown = of("disc.end", sketch("s", keyed), extrude("disc", "s", 3.0))
    assert shown.size_mm == pytest.approx((20, 18))
    (loop,) = shown.loops
    assert len(loop) == 2
    (curve,) = entities(drawn(shown.loops, shown.size_mm, "dxf"))
    assert len(curve[10]) == 3
    turn = math.tau - 2 * math.atan2(6, 8)
    assert [float(bulge) for bulge in curve[42]] == pytest.approx([math.tan(turn / 8)] * 2)


def test_a_free_curve_is_followed_by_arcs() -> None:
    shown = of("plate.end", sketch("s", [EGG]), extrude("plate", "s", 3.0))
    state = replay(part(sketch("s", [EGG]), extrude("plate", "s", 3.0)))[0]
    (loop,) = shown.loops
    assert 8 < len(loop) < 80
    low = _low_corner(state)
    (face,) = state.faces("plate.end", "all", "test")
    for edge in subshapes(face, TopAbs_EDGE):
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
        first, last = curve.FirstParameter(), curve.LastParameter()
        for n in range(200):
            point = curve.Value(first + (last - first) * n / 200)
            at = complex(point.X(), point.Y()) - low
            assert min(_apart(at, c) for c in loop) < 1.5 * CLOSE_MM


def _low_corner(state: Any) -> complex:
    box = Shape.cast(state.bodies["main"].shape).bounding_box()
    return complex(box.min.X, box.min.Y)


def _apart(at: complex, curve: Line | Arc) -> float:
    if isinstance(curve, Arc):
        return abs(abs(at - curve.centre) - curve.radius)
    way = curve.end - curve.start
    return abs(((at - curve.start) * way.conjugate()).imag) / abs(way)


def test_a_face_in_two_pieces_gives_both_outlines() -> None:
    groove = [sketch("g", rect("g", -2, -10, 2, 10), face="plate.end"),
              extrude("groove", "g", 2.0, "cut", "reverse")]
    shown = of("plate.end", *plate(), *groove)
    assert len(shown.loops) == 2
    # Both together are as wide as the plate, and what lies between is no hole.
    assert shown.described() == {"size_mm": [40.0, 20.0], "holes": 0}


def test_a_side_and_a_tilted_face_lie_flat_in_the_drawing() -> None:
    assert of("plate.side[e_front]", *plate()).size_mm == (40.0, 6.0)
    ramp = [{"id": n, "line": {"from_mm": a, "to_mm": b}} for n, a, b in (
        ("floor", [0.0, 0.0], [30.0, 0.0]), ("back", [30.0, 0.0], [30.0, 40.0]),
        ("slope", [30.0, 40.0], [0.0, 0.0]))]
    shown = of("wedge.side[slope]", sketch("s", ramp, plane="XZ"), extrude("wedge", "s", 12.0))
    assert sorted(shown.size_mm) == pytest.approx([12, 50])


# Parts that take seconds to build, and show nothing here that others don't.
SLOW = {"winch", "fit_coupon", "signs"}


@pytest.mark.parametrize("path", [path for path in REQUESTS if path.stem not in SLOW],
                         ids=lambda path: path.stem)
def test_the_outline_of_every_flat_face_holds_the_area_of_the_face(path: Path) -> None:
    params = json.loads(path.read_text("utf-8"))
    seen = 0
    for state in (replay(params)[0], replay(mirrored(params))[0]):
        for name in {name for body in state.bodies.values() for name in body.names.faces}:
            faces = state.faces(name, "all", "test")
            if len(faces) > 1 or plane_of(faces[0]) is None:
                continue
            border, *holes = outline(state, name).loops
            held = GProp_GProps()
            BRepGProp.SurfaceProperties_s(faces[0], held)
            long = sum(_length(curve) for loop in (border, *holes) for curve in loop)
            assert _area(border) - sum(map(_area, holes)) == pytest.approx(
                held.Mass(), abs=long * CLOSE_MM), name
            seen += 1
    assert seen


def _area(loop: list[Line | Arc]) -> float:
    """What a closed outline holds, by its formula: its corners, and the piece
    of a disc between each arc and its chord."""
    return abs(sum((c.start.conjugate() * c.end).imag
                   + (c.radius**2 * (c.turn - math.sin(c.turn)) if isinstance(c, Arc) else 0)
                   for c in loop)) / 2


def _length(curve: Line | Arc) -> float:
    return abs(curve.turn) * curve.radius if isinstance(curve, Arc) \
        else abs(curve.end - curve.start)


# ---- What lies under it ------------------------------------------------------


def chamfer(*edge: str) -> dict[str, Any]:
    return {"id": "c", "type": "chamfer", "body": "main", "distance_mm": 0.5,
            "edges": [{"id": "rim", "edge": list(edge), "expect": "one"}]}


MIDDLE = [("a", 0.0, 0.0)]


@pytest.mark.parametrize(("features", "through"), [
    ([hole("h", MIDDLE, 5.0)], True),
    ([hole("h", MIDDLE, 5.0, 2.0)], False),
    ([hole("h", MIDDLE, 5.0, 2.0, on="plate.start")], False),
    ([hole("h", MIDDLE, 5.0), chamfer("plate.end", "h[a].wall")], False),
    ([hole("h", MIDDLE, 5.0), chamfer("plate.start", "h[a].wall")], False),
    ([hole("h", [("a", 0.0, 3.0)], 2.0, on="plate.side[e_front]")], False),
    ([chamfer("plate.end", "plate.side[e_front]")], False),
], ids=["through", "blind", "blind_below", "countersunk", "countersunk_below", "from_the_side",
        "chamfer"])
def test_the_thickness_is_told_only_of_a_body_that_is_the_same_all_the_way(
        features: list[dict[str, Any]], through: bool) -> None:
    assert of("plate.end", *plate(), *features).thickness_mm == (6.0 if through else None)


def test_a_rounded_corner_stands_upright() -> None:
    edge = {"id": "corner", "edge": ["plate.side[e_front]", "plate.side[e_right]"],
            "expect": "one"}
    fillet = {"id": "soft", "type": "fillet", "body": "main", "radius_mm": 4.0, "edges": [edge]}
    shown = of("plate.end", *plate(), fillet)
    assert shown.thickness_mm == 6.0
    assert [round(c.radius, 6) for c in shown.loops[0] if isinstance(c, Arc)] == [4.0]


# ---- The files ---------------------------------------------------------------


@pytest.mark.parametrize("file_format", ["dxf", "svg"])
def test_the_file_reads_back_at_its_size(file_format: str) -> None:
    shown = of("plate.end", *plate(), HOLES)
    raw = drawing.read(drawn(shown.loops, shown.size_mm, file_format), file_format)
    read = drawing.outlines(raw)
    assert (read["unit_mm"], read["size"]) == (1.0, [40.0, 20.0])
    assert read["loops"][1:] == ["O -10 0 3.4", "O 10 5 3.4"]
    assert not read["left"]


@pytest.mark.parametrize("file_format", ["dxf", "svg"])
def test_a_free_outline_reads_back_the_way_it_turns(file_format: str) -> None:
    shown = of("plate.end", sketch("s", [EGG, circle("c", *_middle_of_egg(), 6.0)]),
               extrude("plate", "s", 3.0))
    raw = drawing.read(drawn(shown.loops, shown.size_mm, file_format), file_format)
    read = drawing.outlines(raw)
    # An arc that bulged the wrong way would make it wider.
    assert read["size"] == pytest.approx(list(shown.size_mm), abs=1e-3)
    assert len(read["loops"]) == 2
    assert not read["left"]


def _middle_of_egg() -> tuple[float, float]:
    poles = EGG["spline"]["poles_mm"]
    return tuple(sum(p[i] for p in poles) / len(poles) for i in (0, 1))  # type: ignore[return-value]


def test_a_dxf_says_millimetres_and_names_everything_once() -> None:
    shown = of("plate.end", *plate(), HOLES)
    data = drawn(shown.loops, shown.size_mm, "dxf")
    groups = dxf_groups(data)
    assert groups[groups.index((9, "$ACADVER")) + 1] == (1, "AC1015")
    assert groups[groups.index((9, "$INSUNITS")) + 1] == (70, "4")
    header = groups.index((0, "ENDSEC"))
    handles = [value for code, value in groups[header:] if code in (5, 105)]
    assert len(handles) == len(set(handles))
    # The next free name lies above all of them.
    seed = int(groups[groups.index((9, "$HANDSEED")) + 1][1], 16)
    assert seed > max(int(handle, 16) for handle in handles)
    # What refers to something names a thing that is there.
    pointed = {value for code, value in groups[header:] if code in (330, 340, 350, 390)}
    assert pointed <= {*handles, "0"}
    kinds = [curve[0][0] for curve in entities(data)]
    assert kinds == ["LWPOLYLINE", "CIRCLE", "CIRCLE"]
    assert [curve[40] for curve in entities(data)[1:]] == [["1.7"], ["1.7"]]


def test_an_svg_is_as_large_as_the_part() -> None:
    shown = of("plate.end", *plate(), HOLES)
    text = drawn(shown.loops, shown.size_mm, "svg").decode()
    assert 'width="40.0mm" height="20.0mm" viewBox="0 0 40.0 20.0"' in text
    # Y runs down: the hole at the back is near the upper edge.
    assert re.findall(r'<circle cx="([\d.]+)" cy="([\d.]+)"', text) == [
        ("10.0", "10.0"), ("30.0", "5.0")]


# ---- Through the worker ------------------------------------------------------


def test_the_reply_names_the_file_and_what_it_shows(tmp_path: Path) -> None:
    folder = project(tmp_path)
    params = {**part(*plate(), HOLES), "format": "dxf", "face": "plate.end",
              "out_dir": str(folder)}
    result = export_part(params)
    file = folder / result["file"]
    assert result == {"part": "test", "format": "dxf", "file": file.name,
                      "bytes": file.stat().st_size,
                      "outline": {"size_mm": [40.0, 20.0], "holes": 2, "thickness_mm": 6.0}}
    # The same part gives the same file (NF-09).
    assert export_part(params) == result


def test_only_a_flat_face_of_the_part_has_an_outline() -> None:
    assert refused("plate.top", *plate()).code == "REF_NOT_FOUND"
    err = refused("disc.side[c]", sketch("s", [circle("c", 0, 0, 20.0)]), extrude("disc", "s", 3))
    assert (err.code, err.detail) == ("INVALID_INPUT", "only a flat face has an outline to export")
    err = refused("s[a].top", *fastened())
    assert (err.code, err.detail) == (
        "INVALID_INPUT", "only a face of the part's own body has an outline to export, not one"
                         " of a bought part or an imported file")


@pytest.mark.parametrize(("more", "says"), [
    ({"format": "dxf"}, "takes the name of a face"),
    ({"format": "svg", "face": 3}, "takes the name of a face"),
    ({"format": "step", "face": "plate.end"}, "face takes the format dxf or svg"),
    ({"format": "dxf", "face": "plate.end", "resolution": "fine"}, "resolution"),
    ({"format": "dxf", "face": "plate.end",
      "orientation": {"down": [0, 0, -1]}}, "an outline takes no orientation"),
])
def test_a_call_that_mixes_a_solid_with_an_outline_is_refused(
        tmp_path: Path, more: dict[str, Any], says: str) -> None:
    reply = server.export(1, {**part(*plate()), "out_dir": str(project(tmp_path)), **more},
                          ready_kernel())
    assert reply["error"]["code"] == server.INVALID_PARAMS
    assert says in reply["error"]["message"]


def test_a_face_that_is_gone_is_named_in_the_reply(tmp_path: Path) -> None:
    reply = server.export(1, {**part(*plate()), "out_dir": str(project(tmp_path)),
                              "format": "dxf", "face": "gone.end"}, ready_kernel())
    data = reply["error"]["data"]
    assert (data["code"], data["feature"], data["reference"]) == ("REF_NOT_FOUND", None, "gone.end")
