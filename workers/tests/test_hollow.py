"""Shells on lofts and other bodies with round corners (ACW-200): the wall is
the one asked for, or the rebuild says that it cannot be made."""

from __future__ import annotations

import math
from typing import Any

import pytest
from OCP.BRep import BRep_Builder
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Intersection, GeomAbs_Plane
from OCP.gp import gp_Pnt
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Face
from test_blends import shell
from test_curves import ring as closed
from test_profiles import arc, line, loft
from test_rebuild import extrude, main, part, sketch, stops

from acw_geometry import rebuild
from acw_geometry.hollow import NoWall, hollow
from acw_geometry.naming import faces_of
from acw_geometry.rebuild import rebuild_part, replay
from acw_geometry.wall import fault

Features = list[dict[str, Any]]

WALL = 1.6
CORNERS = ("south", "south_east", "east", "north_east", "north", "north_west", "west",
           "south_west")


def rounded(width: float, depth: float, r: float, x: float = 0.0) -> Features:
    """A rounded rectangle about (x, 0), its edges named as on a map."""
    w, d, k = width / 2, depth / 2, r * (1 - math.sqrt(0.5))
    corners = [((x + a * w, b * d), (x + a * (w - r), b * d), (x + a * w, b * (d - r)),
                (x + a * (w - k), b * (d - k))) for a, b in ((1, -1), (1, 1), (-1, 1), (-1, -1))]
    (_, s1, e0, se), (_, n0, e1, ne), (_, n1, w0, nw), (_, s0, w1, sw) = corners
    edges = [line("south", [*s0], [*s1]), arc("south_east", [*s1], [*se], [*e0]),
             line("east", [*e0], [*e1]), arc("north_east", [*e1], [*ne], [*n0]),
             line("north", [*n0], [*n1]), arc("north_west", [*n1], [*nw], [*w0]),
             line("west", [*w0], [*w1]), arc("south_west", [*w1], [*sw], [*s0])]
    return edges


def lofted(sections: list[tuple[float, Features]], **kw: Any) -> Features:
    """A loft `body` through outlines, each with its height."""
    return [*(sketch(f"s{i}", outline, offset_mm=z) for i, (z, outline) in enumerate(sections)),
            loft("body", [f"s{i}" for i in range(len(sections))], **kw)]


def disc(d: float, x: float = 0.0) -> Features:
    return [{"id": "c", "circle": {"centre_mm": [x, 0.0], "d_mm": d}}]


def sharp(width: float, depth: float) -> Features:
    w, d = width / 2, depth / 2
    corners = [[-w, -d], [w, -d], [w, d], [-w, d]]
    return [line(name, a, b) for name, a, b in
            zip(("south", "east", "north", "west"), corners, corners[1:] + corners[:1],
                strict=True)]


# The two shapes of the ticket first. The kernel called the first one's wall
# valid with most of it missing, and failed on the second.
POD = lofted([(0.0, rounded(20, 50, 6)), (40.0, rounded(36, 50, 6)),
              (75.0, rounded(42, 50, 6)), (110.0, rounded(32, 50, 6))])
NOSE = lofted([(0.0, rounded(60, 44, 10)), (90.0, rounded(18, 12, 4))], ruled=True)
BODIES = {
    "a smooth loft with round corners": POD,
    "a straight loft with round corners": NOSE,
    "two equal profiles": lofted([(0.0, rounded(34, 50, 6)), (40.0, rounded(34, 50, 6))],
                                 ruled=True),
    "a straight loft in three steps": lofted(
        [(0.0, rounded(30, 40, 6)), (25.0, rounded(44, 48, 9)), (45.0, rounded(40, 36, 7, 4)),
         (80.0, rounded(26, 30, 5, 2))], ruled=True),
    "a smooth loft through circles": lofted(
        [(0.0, disc(24)), (30.0, disc(36, 4)), (70.0, disc(20))]),
    "a smooth loft with sharp corners": lofted(
        [(0.0, sharp(30, 40)), (40.0, sharp(44, 46)), (80.0, sharp(28, 36))]),
    "a circle that becomes a rounded rectangle": lofted(
        [(0.0, disc(40)), (50.0, rounded(50, 30, 8))]),
}


def apart(point: gp_Pnt, faces: TopoDS_Compound) -> float:
    return float(BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(point).Vertex(),
                                            faces).Value())


def together(faces: list[TopoDS_Face]) -> TopoDS_Compound:
    build, out = BRep_Builder(), TopoDS_Compound()
    build.MakeCompound(out)
    for face in faces:
        build.Add(out, face)
    return out


def walls(features: Features) -> list[float]:
    """How thick the wall is at places on its inner sides: the distance to the
    nearest place on the outside. A place nearer to an open end than that
    faces no wall there and is left out."""
    names = replay(part(*features))[0].bodies["main"].names.faces
    inner = [n for n in names if n.startswith("hollow.inner[")]
    outer = together([f for n in inner for f in names[n.removeprefix("hollow.inner[")[:-1]]])
    rims = together([f for n in names if n.startswith("body.") and f"hollow.inner[{n}]" not in names
                     for f in names[n]])
    found = []
    for name in inner:
        for face in names[name]:
            surface = BRepAdaptor_Surface(face)
            if surface.GetType() == GeomAbs_Plane:
                continue
            u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
            for i in range(5):
                for j in range(5):
                    p = surface.Value(u0 + (u1 - u0) * i / 4, v0 + (v1 - v0) * j / 4)
                    if apart(p, rims) > 2 * WALL:
                        found.append(apart(p, outer))
    return found


@pytest.mark.parametrize("direction", ["inward", "outward"])
@pytest.mark.parametrize("opened", [["body.start", "body.end"], ["body.start"]],
                         ids=["both ends open", "one end open"])
@pytest.mark.parametrize("name", BODIES)
def test_a_loft_gets_an_even_wall(name: str, opened: list[str], direction: str) -> None:
    features = [*BODIES[name], shell("hollow", opened, WALL, direction)]
    found = walls(features)
    assert len(found) >= 15
    assert min(found) > WALL - 0.02 and max(found) < WALL + 0.02


def test_the_wall_of_the_side_pod_is_whole_where_it_was_missing() -> None:
    # A slice of 0.01 mm at the second profile. The kernel's own shell left
    # 68.5 mm² there.
    body = [*POD, shell("hollow", ["body.start", "body.end"], WALL)]
    big = sketch("big", sharp(200, 200), offset_mm=40.0)
    cut = main(rebuild_part(part(*body, big, extrude("slab", "big", 0.01, "intersect"))))
    # The outline is 158.9 mm long less what the four corners save, and the
    # sides lean by up to 20 degrees.
    assert cut["volume_mm3"] / 0.01 == pytest.approx(252.3, abs=0.5)


def test_equal_profiles_give_the_wall_of_an_extrusion() -> None:
    body = main(rebuild_part(part(*BODIES["two equal profiles"],
                                  shell("hollow", ["body.start", "body.end"], WALL))))
    corner = math.pi - 4
    ring = (34 * 50 + corner * 36) - ((34 - 2 * WALL) * (50 - 2 * WALL) + corner * (6 - WALL) ** 2)
    assert body["volume_mm3"] == pytest.approx(40 * ring, rel=1e-5)


def test_the_names_of_an_inward_shell_stay_on_the_outside() -> None:
    names = main(rebuild_part(part(*POD, shell("hollow", ["body.end"], WALL))))["names"]
    sides = {f"body.side[{c}]" for c in CORNERS}
    assert set(names) == sides | {"body.start", "body.end"} | {
        f"hollow.inner[{n}]" for n in sides | {"body.start"}}
    assert set(names.values()) == {1}


@pytest.mark.parametrize("direction, reach", [("inward", 0.0), ("outward", WALL)])
def test_the_named_faces_lie_outside(direction: str, reach: float) -> None:
    body = part(*NOSE, shell("hollow", ["body.start"], WALL, direction))
    names = replay(body)[0].bodies["main"].names.faces
    tip, inside = (BRepAdaptor_Surface(names[n][0]).Plane().Location().Z()
                   for n in ("body.end", "hollow.inner[body.end]"))
    assert (tip, inside) == pytest.approx((90 + reach, 90 + reach - WALL))


def test_a_wall_thicker_than_the_corners_are_round_meets_in_a_sharp_corner() -> None:
    # The kernel fails here, and four corners have no inner side.
    box = [sketch("s", rounded(60, 40, 2)), extrude("body", "s", 20)]
    body = main(rebuild_part(part(*box, shell("hollow", ["body.end"], 3.0))))
    outer = 60 * 40 - (4 - math.pi) * 4
    assert body["volume_mm3"] == pytest.approx(outer * 20 - 54 * 34 * 17, rel=1e-6)
    inner = {n for n in body["names"] if n.startswith("hollow.inner[")}
    assert inner == {f"hollow.inner[body.{n}]" for n in
                     ("start", "side[south]", "side[east]", "side[north]", "side[west]")}


def test_a_later_feature_builds_on_the_hollow() -> None:
    foot = sketch("foot", disc(4))
    foot["on"] = {"face": "hollow.inner[body.end]"}
    body = part(*NOSE, shell("hollow", ["body.start"], WALL), foot,
                extrude("pin", "foot", 6, "add"))
    assert main(rebuild_part(body))["solids"] == 1


@pytest.mark.parametrize("wall, says", [
    (3.0, "the body curves about as tightly as the wall is thick"),
    (25.0, "there is no room for a hollow"),
])
def test_a_wall_that_does_not_fit_says_why_and_what_does(wall: float, says: str) -> None:
    # The corners shrink from 6 to 2 mm, and the far end is 12 mm wide.
    horn = lofted([(0.0, rounded(40, 40, 6)), (60.0, rounded(12, 12, 2))], ruled=True)
    stopped = stops(part(*horn, shell("hollow", ["body.start"], wall)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "hollow")
    assert f"a wall of {wall:g} mm does not fit" in stopped.detail
    assert says in stopped.detail
    assert "cut the hollow with a second loft through smaller profiles" in stopped.detail
    assert main(rebuild_part(part(*horn, shell("hollow", ["body.start"], 1.2))))["solids"] == 1


def test_the_kernels_wrong_wall_is_found() -> None:
    body = replay(part(*POD))[0].bodies["main"]
    opened = [body.names.faces[n][0] for n in ("body.start", "body.end")]
    kept = [f for n, faces in body.names.faces.items() if ".side[" in n for f in faces]
    made = rebuild._kernel_shell(body.shape, opened, -WALL, GeomAbs_Intersection)
    # It is a valid solid to the kernel.
    rebuild._check(made.shape, "hollow")
    rims = [f for face in opened for f in made.history.modified(face)]
    assert fault(body.shape, kept, made.shape, rims, WALL, False) is not None


def test_a_curved_body_with_a_hole_is_hollowed_right_or_not_at_all() -> None:
    # The kernel gives a valid solid here that lacks most of its inner faces.
    ring = sketch("ring", [{"id": "c", "circle": {"centre_mm": [0.0, 30.0], "d_mm": 6.0}}],
                  plane="XZ", offset_mm=-60.0)
    drilled = [*NOSE, ring, extrude("hole", "ring", 120, "cut")]
    ends = ["body.start", "body.end"]
    stopped = stops(part(*drilled, shell("hollow", ends, WALL)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "hollow")
    assert "its faces do not meet" in stopped.detail
    assert "add the shell first" in stopped.detail
    first = [*NOSE, shell("hollow", ends, WALL), *drilled[-2:]]
    assert main(rebuild_part(part(*first)))["solids"] == 1


@pytest.mark.parametrize("inside, says", [
    ((-18.0, -13.0, 18.0, 13.0, 2.0), None),
    ((-18.5, -13.0, 18.0, 13.0, 2.0), "it is 1.50 mm thick in one place"),
    ((-17.5, -13.0, 18.0, 13.0, 2.0), "it is too thick in one place"),
    ((-18.0, -13.0, 18.0, 13.0, 1.0), "it is 1.00 mm thick in one place"),
    ((-18.0, -13.0, 18.0, 16.0, 2.0), "a face of the body is gone"),
])
def test_a_wall_is_measured_on_every_face(inside: tuple[float, ...], says: str | None) -> None:
    x0, y0, x1, y1, floor = inside
    box = replay(part(sketch("s", sharp(40, 30)), extrude("body", "s", 20)))[0].bodies["main"]
    top = box.names.faces["body.end"][0]
    tool = BRepPrimAPI_MakeBox(gp_Pnt(x0, y0, floor), gp_Pnt(x1, y1, 40)).Shape()
    cut = BRepAlgoAPI_Cut(box.shape, tool)
    rims = [TopoDS.Face(rim) for rim in cut.Modified(top)]
    kept = [face for face in faces_of(box.shape) if not face.IsSame(top)]
    assert fault(box.shape, kept, cut.Shape(), rims, 2.0, False) == says


BOX = [sketch("s", sharp(40, 30)), extrude("body", "s", 20)]


def on_top(d: float, height: float) -> Features:
    """A round boss on the box."""
    return [*BOX, sketch("b", disc(d, 5), offset_mm=20), extrude("boss", "b", height, "add")]


@pytest.mark.parametrize("features, opened, direction", [
    (on_top(2, 3), "body.start", "inward"),
    (on_top(3, 1), "body.start", "inward"),
    ([*BOX, sketch("b", disc(2, 5)), extrude("hole", "b", 8, "cut")], "body.end", "outward"),
], ids=["a boss as wide as the wall", "a low boss", "a blind hole outward"])
def test_a_boss_or_hole_too_narrow_for_the_wall_is_refused(
        features: Features, opened: str, direction: str) -> None:
    # The kernel turns the far side of so narrow a face inside out, and calls
    # what is left of the wall there valid.
    stopped = stops(part(*features, shell("hollow", [opened], 2.0, direction)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "hollow")
    assert "mm thick in one place" in stopped.detail
    assert "add the shell before bosses and holes narrower than twice the wall" in stopped.detail


def test_a_hollow_that_runs_into_itself_is_refused() -> None:
    # The body steps down over a blind hole from below. The far side of the
    # hole's wall runs across that of the step, and every face is where it
    # should be: only the wall over the hole is missing.
    lower = sketch("n", [line("s", [-20, -21], [20, -21]), line("e", [20, -21], [20, -15]),
                         line("n", [20, -15], [-20, -15]), line("w", [-20, -15], [-20, -21])],
                   offset_mm=7.6)
    hole = sketch("h", [{"id": "c", "circle": {"centre_mm": [-3.7, -9.3], "d_mm": 4.3}}])
    box = [sketch("s", sharp(23, 40)), extrude("body", "s", 13)]
    stopped = stops(part(*box, lower, extrude("step", "n", 20, "cut"), hole,
                         extrude("hole", "h", 6.6, "cut"), shell("hollow", ["body.end"], 2.0)))
    assert (stopped.code, stopped.feature) == ("KERNEL_FAILED", "hollow")
    assert "its faces run through each other" in stopped.detail


def test_a_hollow_without_a_width_is_refused() -> None:
    # An arm 3.4 mm wide at one end and 3.21 mm at the other leaves 0.01 mm
    # between two walls of 1.6 mm.
    def corner(arm: float) -> Features:
        points = [[0, 0], [25, 0], [25, 8], [arm, 8], [arm, 20], [0, 20]]
        return [line(f"e{i}", a, b) for i, (a, b) in
                enumerate(zip(points, points[1:] + points[:1], strict=True))]

    body = replay(part(*lofted([(0.0, corner(3.4)), (30.0, corner(3.21))])))[0].bodies["main"]
    with pytest.raises(NoWall, match="the hollow gets too narrow"):
        hollow(body.shape, [TopoDS.Face(body.names.faces["body.end"][0])], WALL, False)


STEP = [sketch("s", sharp(40, 30)), extrude("body", "s", 10),
        sketch("b", sharp(39, 29), offset_mm=10), extrude("step", "b", 10, "add")]


@pytest.mark.parametrize("features, volume", [
    # The hollow has the step 2 mm further in: 36 x 26 x 8 and 35 x 25 x 10 mm.
    (STEP, 40 * 30 * 10 + 39 * 29 * 10 - 36 * 26 * 8 - 35 * 25 * 10),
    # And here a pad of 3 mm radius on its top.
    (on_top(10, 0.6), 40 * 30 * 20 + math.pi * 25 * 0.6 - 36 * 26 * 18 - math.pi * 9 * 0.6),
], ids=["a low step round the side", "a low pad"])
def test_a_step_lower_than_the_wall_is_followed(features: Features, volume: float) -> None:
    # Beside the step the wall is thicker than asked, up to the corner where
    # the far sides of two faces meet.
    body = main(rebuild_part(part(*features, shell("hollow", ["body.start"], 2.0))))
    assert body["volume_mm3"] == pytest.approx(volume, abs=1e-3)


def test_a_turned_body_gets_an_even_wall() -> None:
    outline = [line("low", [0, 0], [20, 0]), arc("side", [20, 0], [28, 20], [15, 40]),
               line("top", [15, 40], [0, 40]), line("middle", [0, 40], [0, 0])]
    turned = {"id": "body", "type": "revolve", "profile": "s", "axis": {"axis": "Z"},
              "angle_deg": 360, "operation": "new", "body": "main"}
    names = replay(part(sketch("s", outline, plane="XZ"), turned,
                        shell("hollow", ["body.side[top]"], WALL)))[0].bodies["main"].names.faces
    outer = together([f for n in ("low", "side") for f in names[f"body.side[{n}]"]])
    surface = BRepAdaptor_Surface(names["hollow.inner[body.side[side]]"][0])
    u0, u1, v0, v1 = BRepTools.UVBounds_s(names["hollow.inner[body.side[side]]"][0])
    found = [apart(surface.Value(u0 + (u1 - u0) * i / 12, v0 + (v1 - v0) * j / 40), outer)
             for i in range(13) for j in range(41)]
    assert min(found) == pytest.approx(WALL, abs=1e-3)


def arched() -> Features:
    """A smooth body with a flat underside, as a car's body or a cover has."""
    sections = [(0.0, 16.0, 15.0), (40.0, 26.0, 24.0), (80.0, 34.0, 30.0), (120.0, 30.0, 26.0)]
    return [*(sketch(f"s{i}", [arc("over", [w, 0], [0, h], [-w, 0]),
                               line("under", [-w, 0], [w, 0])],
                     plane="YZ", offset_mm=x) for i, (x, w, h) in enumerate(sections)),
            loft("body", [f"s{i}" for i in range(len(sections))])]


UNDER = "body.side[under]"
OPENINGS = {
    "only underneath": [UNDER],
    "underneath and at the start": [UNDER, "body.start"],
    "underneath and at the end": ["body.end", UNDER],
    "all along": [UNDER, "body.start", "body.end"],
}


@pytest.mark.parametrize("direction", ["inward", "outward"])
@pytest.mark.parametrize("opened", OPENINGS.values(), ids=OPENINGS)
def test_a_body_opens_underneath(opened: list[str], direction: str) -> None:
    features = [*arched(), shell("hollow", opened, WALL, direction)]
    found = walls(features)
    assert len(found) >= 9
    assert min(found) > WALL - 0.02 and max(found) < WALL + 0.02

    # What is left of each opened face is flat, keeps its name and lies where
    # the face lay. Where the opening runs from end to end, that is two strips.
    names = replay(part(*features))[0].bodies["main"].names.faces
    strips = names[UNDER]
    assert len(strips) == (2 if len(opened) == 3 else 1)
    for strip in strips:
        plane = BRepAdaptor_Surface(strip)
        assert plane.GetType() == GeomAbs_Plane
        assert abs(plane.Plane().Axis().Direction().Z()) == pytest.approx(1)
        assert plane.Plane().Location().Z() == pytest.approx(0, abs=1e-6)


def test_a_body_open_underneath_holds_what_its_walls_do() -> None:
    # A half pipe of 20 mm radius, open all along: half a ring of 1.6 mm.
    pipe = [*(sketch(f"s{i}", [arc("over", [20, 0], [0, 20], [-20, 0]),
                               line("under", [-20, 0], [20, 0])], plane="YZ", offset_mm=x)
              for i, x in enumerate((0.0, 50.0, 100.0))), loft("body", ["s0", "s1", "s2"])]
    body = main(rebuild_part(part(*pipe, shell("hollow", OPENINGS["all along"], WALL))))
    ring_mm2 = math.pi / 2 * (20 ** 2 - (20 - WALL) ** 2)
    assert body["volume_mm3"] == pytest.approx(ring_mm2 * 100, rel=2e-3)


def test_a_side_that_runs_on_smoothly_cannot_be_opened() -> None:
    # The flat side of a slot goes over into its round ends without a corner.
    slot = lofted([(z, rounded(40, 30, 6)) for z in (0.0, 40.0, 80.0)])
    err = stops(part(*slot, shell("hollow", ["body.side[south]", "body.start"], WALL)))
    assert (err.code, err.feature) == ("KERNEL_FAILED", "hollow")


def test_a_side_of_many_points_is_not_left_to_the_kernel(monkeypatch: pytest.MonkeyPatch) -> None:
    # The kernel does not end within minutes on one, and nothing stops it.
    def never(*_: Any) -> None:
        raise AssertionError("the kernel was asked")

    monkeypatch.setattr(rebuild, "_kernel_shell", never)
    monkeypatch.setattr("acw_geometry.freeform.MANY_POLES", 10)
    # Too thick for the body, so the worker lays none either.
    err = stops(part(*arched(), shell("hollow", ["body.start"], 20.0)))
    assert (err.code, err.feature) == ("KERNEL_FAILED", "hollow")
    assert "a wall of 20 mm does not fit" in str(err)


def test_a_side_of_many_points_with_a_knob_still_goes_to_the_kernel(
        monkeypatch: pytest.MonkeyPatch) -> None:
    # The worker lays no wall in a body that does not run from end to end.
    monkeypatch.setattr("acw_geometry.freeform.MANY_POLES", 10)
    knob = [sketch("k", [{"id": "d", "circle": {"centre_mm": [0.0, 40.0], "d_mm": 8.0}}],
                   plane="YZ", offset_mm=10.0), extrude("knob", "k", 20.0, operation="add")]
    bowl = lofted([(z, [closed("c", [[d, 0], [0, d], [-d, 0], [0, -d]])])
                   for z, d in ((0.0, 20.0), (40.0, 24.0), (80.0, 20.0))])
    whole = main(rebuild_part(part(*bowl, *knob)))["volume_mm3"]
    hollowed = main(rebuild_part(part(*bowl, *knob, shell("hollow", ["body.end"], WALL))))
    assert 0 < hollowed["volume_mm3"] < 0.5 * whole
