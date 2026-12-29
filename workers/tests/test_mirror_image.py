"""`mirror_image`: a part as the mirror image of another one (ACW-147).

The core sends a mirrored part as the features of its original and this one
after them. So what these tests ask is that the right part is the left one to
the last digit, except for what may not be mirrored: the letters, a thread
and what was bought.
"""

from __future__ import annotations

import copy
import json
import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.gp import gp_Dir
from OCP.TopAbs import TopAbs_VERTEX
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from test_blends import edge, fillet
from test_component import MOTOR, SERVO, component
from test_export import mesh_volume, no_app_cache, objects, project
from test_holes_patterns import circle, hole, linear, mirror
from test_kept import folder
from test_rebuild import centre, extrude, main, part, plate, rect, sketch, stops
from test_text import letter_l, scaled, text

from acw_geometry.checks import check
from acw_geometry.export import export_part
from acw_geometry.flat import plane_of
from acw_geometry.kept import KEPT
from acw_geometry.rebuild import measure, mirror_in, rebuild_part, replay
from acw_geometry.sketch import outward_normal

__all__ = ["folder", "no_app_cache"]

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
REQUESTS = [path for path in sorted(GOLDEN.glob("*/requests/*.json"))
            if all(f["type"] != "import" for f in json.loads(path.read_text("utf-8"))["features"])]
AXIS = {"YZ": 0, "XZ": 1, "XY": 2}


def image(plane: str = "XZ", **more: Any) -> dict[str, Any]:
    return {"id": "image", "type": "mirror_image", "plane": plane, **more}


def mirrored(params: dict[str, Any], plane: str = "XZ", **more: Any) -> dict[str, Any]:
    """The request for the mirror image of a part, its texts as they were."""
    other = copy.deepcopy(params)
    for f in other["features"]:
        if f["type"] == "text":
            f["mirrored"] = plane
    other["features"].append(image(plane, **more))
    return other


def lug() -> dict[str, Any]:
    """A plate with something on one side only: a boss, a hole and a round."""
    return part(*plate(),
                sketch("s", [circle("c", 10.0, 5.0, 8.0)], offset_mm=6.0),
                extrude("boss", "s", 4.0, "add"),
                hole("seat", [("a", -12.0, 4.0)], 4.0, depth_mm=5.0),
                fillet("round", [edge("e", ["plate.end", "plate.side[e_left]"])], 2.0))


def at(value: Any, plane: str) -> list[float]:
    """A point or a direction as the plane mirrors it."""
    out = list(value)
    out[AXIS[plane]] = -out[AXIS[plane]]
    return out


# ---- The same size, on the other side --------------------------------------


@pytest.mark.parametrize("plane", ["XY", "XZ", "YZ"])
def test_the_image_has_every_face_at_the_mirrored_place(plane: str) -> None:
    left, _ = replay(lug())
    right, _ = replay(mirrored(lug(), plane))
    here, there = left.bodies["main"].names.faces, right.bodies["main"].names.faces
    assert list(here) == list(there)
    for name, faces in here.items():
        got = sorted(centre(face) for face in there[name])
        want = sorted(tuple(at(centre(face), plane)) for face in faces)
        for a, b in zip(got, want, strict=True):
            assert a == pytest.approx(b, abs=1e-9), name


def test_a_seat_has_the_same_diameter_to_the_last_digit() -> None:
    def radius(params: dict[str, Any]) -> float:
        state, _ = replay(params)
        [wall] = state.bodies["main"].names.faces["seat[a].wall"]
        return BRepAdaptor_Surface(wall).Cylinder().Radius()

    assert radius(mirrored(lug())) == radius(lug()) == 2.0


@pytest.mark.parametrize("path", REQUESTS, ids=[f"{p.parent.parent.name}/{p.stem}" for p in REQUESTS])
def test_the_image_of_a_golden_part_measures_what_the_part_does(path: Path) -> None:
    params = json.loads(path.read_text(encoding="utf-8"))
    # What is alike on both sides can be mirrored front to back, too.
    lettered = any(f["type"] == "text" for f in params["features"])
    left, right = rebuild_part(params), rebuild_part(mirrored(params, "YZ"))
    for name, want in left["bodies"].items():
        got = right["bodies"][name]
        for key in ("solids", "faces", "edges", "names"):
            assert lettered or got[key] == want[key], key
        for key in ("volume_mm3", "area_mm2"):
            assert got[key] == pytest.approx(want[key], rel=1e-9), key
        assert got["bbox_mm"]["size"] == pytest.approx(want["bbox_mm"]["size"], abs=1e-6)
        if not lettered:
            assert got["centre_mm"] == pytest.approx(at(want["centre_mm"], "YZ"), abs=1e-6)
    assert right["features"][:-1] == left["features"]
    assert right["features"][-1] == {"id": "image", "faces_made": []}


CHECKS = {"overhang": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08},
          "min_wall": {"min_mm": 1.2, "max_lean_deg": 40.0}}


@pytest.mark.parametrize("name", sorted(p.stem for p in GOLDEN.glob("printing/requests/*.json")))
def test_the_print_checks_find_in_the_image_what_they_find_in_the_part(name: str) -> None:
    params = json.loads((GOLDEN / "printing" / "requests" / f"{name}.json").read_text("utf-8"))
    params["checks"] = CHECKS
    left, right = check(params), check(mirrored(params))
    for one in CHECKS:
        assert close(left[one], right[one]), one


@pytest.mark.parametrize("name", ["shells/side_pod", "shapes/wishbone", "profiles/intake",
                                  "split/grooved", "blends/tray", "standard-parts/cover"])
def test_the_image_is_exported_whole_with_its_faces_outward(name: str, tmp_path: Path) -> None:
    group, stem = name.split("/")
    params = json.loads((GOLDEN / group / "requests" / f"{stem}.json").read_text("utf-8"))
    folder = project(tmp_path)
    sizes = []
    for features in (params["features"], mirrored(params)["features"]):
        answer = export_part({"part": params["part"], "features": features, "format": "3mf",
                              "out_dir": str(folder)})
        sizes.append([mesh_volume(o) for o in objects((folder / answer["file"]).read_bytes())])
    for a, b in zip(*sizes, strict=True):
        assert a > 0 and a == pytest.approx(b, rel=1e-3)


def close(left: Any, right: Any) -> bool:
    """Whether two findings say the same, whatever places they name."""
    if isinstance(left, dict):
        return left.keys() == right.keys() and all(
            key.endswith(("at_mm", "from_mm", "to_mm")) or close(left[key], right[key]) for key in left)
    if isinstance(left, list):
        return len(left) == len(right) and all(map(close, left, right))
    if isinstance(left, float):
        return left == pytest.approx(right, abs=1e-3)
    return bool(left == right)


def test_the_image_of_the_image_is_the_part() -> None:
    params = lug()
    twice = mirrored(params)
    twice["features"].append({**image(), "id": "back"})
    before, after = replay(params)[0], replay(twice)[0]
    for name, faces in before.bodies["main"].names.faces.items():
        for a, b in zip(faces, after.bodies["main"].names.faces[name], strict=True):
            assert centre(a) == pytest.approx(centre(b), abs=1e-12)


# ---- What comes after it ---------------------------------------------------


def test_a_feature_after_the_image_is_not_mirrored() -> None:
    params = mirrored(lug())
    params["features"].append(hole("extra", [("a", 15.0, -7.0)], 2.0))
    state, _ = replay(params)
    [wall] = state.bodies["main"].names.faces["extra[a].wall"]
    assert centre(wall)[:2] == pytest.approx((15.0, -7.0))


@pytest.mark.parametrize("again", [
    linear("row", ["seat"], 2, 6.0),
    mirror("row", ["seat"], {"plane": "XZ", "offset_mm": 0.0}),
])
def test_an_earlier_feature_is_copied_from_where_it_is_now(again: dict[str, Any]) -> None:
    params = mirrored(lug())
    params["features"].append(again)
    state, _ = replay(params)
    faces = state.bodies["main"].names.faces
    [made], [copied] = faces["seat[a].wall"], faces["row[1]/seat[a].wall"]
    x, y, z = centre(made)
    assert (x, y) == pytest.approx((-12.0, -4.0))
    there = (x + 6.0, y, z) if again["type"] == "pattern" else (x, -y, z)
    assert centre(copied) == pytest.approx(there)


def test_what_was_drilled_is_screwed_where_it_is_now() -> None:
    params = mirrored(lug())
    params["features"].append(hole("wide", [("a", -12.0, -4.0)], 5.0, depth_mm=2.0))
    state, _ = replay(params)
    points, normal = state.holes["seat"]
    assert [(pid, [p.X(), p.Y(), p.Z()]) for pid, p in points] == [("a", pytest.approx([-12.0, -4.0, 6.0]))]
    assert normal.IsEqual(gp_Dir(0, 0, 1), 1e-9)


def test_a_sketch_from_before_is_gone() -> None:
    params = mirrored(lug())
    params["features"].append(extrude("late", "s", 2.0, "add"))
    assert (stops(params).code, stops(params).feature) == ("INVALID_INPUT", "late")


def test_an_unknown_plane_is_refused() -> None:
    assert stops(part(*plate(), image("XX"))).code == "INVALID_INPUT"


# ---- Kept solids -----------------------------------------------------------


def test_a_kept_image_goes_on_as_a_new_one_does(folder: Path) -> None:
    KEPT.forget()
    params = mirrored(lug(), "YZ")
    params["features"].append(linear("row", ["seat"], 2, 6.0, {"axis": "Y", "reverse": True}))
    fresh = json.dumps(rebuild_part(params))
    KEPT.forget()
    KEPT.open(folder)
    image_alone = rebuild_part({**params, "features": params["features"][:-1]})
    assert image_alone["features"][-1]["id"] == "image"
    KEPT.forget()
    KEPT.open(folder)
    assert json.dumps(rebuild_part(params)) == fresh


# ---- Text ------------------------------------------------------------------


# A point 3 mm up each side of the plate, in the frame the side has.
SIDES = {"plate.side[e_front]": (0.0, 3.0), "plate.side[e_back]": (0.0, -3.0),
         "plate.side[e_right]": (0.0, 3.0), "plate.side[e_left]": (0.0, -3.0)}


def small_l(face: str, at: tuple[float, float], angle: float = 0.0) -> dict[str, Any]:
    """An engraved L, 2.5 mm high and 1.5 mm wide, round `at`."""
    return text([{**w, "pieces": [scaled(p, 0.5) for p in w["pieces"]]} for w in [letter_l(-1.5)]],
                face=face, at=at, depth=0.4, angle=angle)


@pytest.mark.parametrize("plane", ["XY", "XZ", "YZ"])
@pytest.mark.parametrize("face", [*SIDES, "plate.end", "plate.start"])
@pytest.mark.parametrize("angle", [0.0, 90.0])
def test_a_text_reads_right_in_the_image(plane: str, face: str, angle: float) -> None:
    """The L has its foot to the right of its stem, as a reader in front of
    the face sees it: turned over it would be on the left, however the text
    is turned."""
    params = part(*plate(), small_l(face, SIDES.get(face, (0.0, 0.0)), angle))
    for asked in (params, mirrored(params, plane)):
        state, _ = replay(asked)
        [floor] = state.bodies["main"].names.faces["label.floor"]
        assert sense(floor) > 0


def sense(floor: Any) -> float:
    """How an L's foot lies to its stem, to a reader in front of its floor:
    more than 0 when it reads right."""
    points: list[tuple[float, float, float]] = []
    walk = TopExp_Explorer(floor, TopAbs_VERTEX)
    while walk.More():
        p = BRep_Tool.Pnt_s(TopoDS.Vertex(walk.Current()))
        q = (round(p.X(), 6), round(p.Y(), 6), round(p.Z(), 6))
        if q not in points:
            points.append(q)
        walk.Next()
    assert len(points) == 6
    found = plane_of(floor)
    assert found is not None
    out = outward_normal(floor, found)

    # The corner of the L is where its two long sides meet: 5 and 3 long.
    for corner in points:
        foot = [p for p in points if abs(math.dist(corner, p) - 1.5) < 1e-6]
        top = [p for p in points if abs(math.dist(corner, p) - 2.5) < 1e-6]
        for f in foot:
            for t in top:
                a = [f[i] - corner[i] for i in range(3)]
                b = [t[i] - corner[i] for i in range(3)]
                if abs(sum(x * y for x, y in zip(a, b, strict=True))) < 1e-6:
                    c = (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
                         a[0] * b[1] - a[1] * b[0])
                    return sum(x * y for x, y in zip(c, out, strict=True))
    raise AssertionError("no corner of the L")


def test_a_text_on_a_wall_stays_upright_and_one_on_a_deck_runs_on() -> None:
    """The foot of the L is its lowest edge on a wall, and on a deck it lies
    where a reader who stands behind the car sees it below."""
    def floor(asked: dict[str, Any]) -> tuple[float, float, float]:
        state, _ = replay(asked)
        return centre(state.bodies["main"].names.faces["label.floor"][0])

    # An L is heavy at its foot and its stem, so its middle lies low and left.
    wall = small_l("plate.side[e_front]", (4.0, 3.0))
    x, y, z = floor(part(*plate(), wall))
    assert x < 4.0 and z < 3.0
    across = floor(mirrored(part(*plate(), wall), "XZ"))
    assert across == pytest.approx((8.0 - x, -y, z)) or across == pytest.approx((x, -y, z))
    assert across[2] < 3.0
    assert floor(mirrored(part(*plate(), wall), "YZ"))[2] < 3.0


# ---- What was bought -------------------------------------------------------


def box_of(shape: Any) -> list[float]:
    box = measure(shape)["bbox_mm"]
    return [*box["min"], *box["max"]]


def seat(name: str, state: Any) -> tuple[Any, Any]:
    placed = state.components[name]
    p, d = placed.origin, placed.along
    return [p.X(), p.Y(), p.Z()], [d.X(), d.Y(), d.Z()]


@pytest.mark.parametrize("solid", [MOTOR, SERVO])
def test_a_bought_part_stands_where_its_image_would_and_is_no_image(solid: dict[str, Any]) -> None:
    params = part(*plate(), component(solid, at=(4.0, 3.0)))
    left, _ = replay(params)
    right, _ = replay(mirrored(params))
    assert seat("c", left)[0] == pytest.approx([4.0, 3.0, 6.0])
    assert seat("c", right)[0] == pytest.approx([4.0, -3.0, 6.0])
    here, there = left.standard["c"], right.standard["c"]
    assert BRepCheck_Analyzer(there.shape).IsValid()
    # A part that is alike on both sides fills the very same room.
    trsf = mirror_in("XZ")
    assert box_of(BRepBuilderAPI_Transform(here.shape, trsf, True).Shape()) == \
        pytest.approx(box_of(there.shape), abs=1e-6)
    # Its faces keep the names they have on the part itself, not on the image.
    [shaft] = there.names.faces["c.face[shaft]"]
    assert centre(shaft) == pytest.approx(at(centre(here.names.faces["c.face[shaft]"][0]), "XZ"))
    results = rebuild_part(params), rebuild_part(mirrored(params))
    assert results[0]["standard_parts"]["c"]["volume_mm3"] == \
        pytest.approx(results[1]["standard_parts"]["c"]["volume_mm3"], rel=1e-12)


def test_a_part_alike_front_to_back_is_turned_half_round() -> None:
    params = part(*plate(), component(SERVO))
    straight, _ = replay(mirrored(params))
    turned, _ = replay(mirrored(params, half_turned=["c"]))
    assert seat("c", straight)[1] == pytest.approx([1, 0, 0])
    assert seat("c", turned)[1] == pytest.approx([-1, 0, 0])
    assert seat("c", turned)[0] == pytest.approx(seat("c", straight)[0])


# ---- The first example -----------------------------------------------------


def test_a_window_added_on_the_left_is_on_the_right() -> None:
    before = lug()
    after = lug()
    after["features"] += [sketch("cut", rect("q", -3.0, -9.0, 3.0, -4.0), offset_mm=6.0),
                          extrude("window", "cut", 6.0, "cut", direction="reverse")]
    volumes = [main(rebuild_part(p))["volume_mm3"]
               for p in (before, mirrored(before), after, mirrored(after))]
    assert volumes[0] == pytest.approx(volumes[1], rel=1e-12)
    assert volumes[2] == pytest.approx(volumes[3], rel=1e-12)
    assert volumes[0] - volumes[2] > 1.0
