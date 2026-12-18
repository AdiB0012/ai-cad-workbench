"""Stable references survive upstream edits (F-106, ACW-28).

`golden/references/` holds one plate in six versions. Each changes something
upstream of the plate's holes, as the ACW-17 variants did:

- v0 is the baseline;
- v1 resizes the outline;
- v2 makes the plate thicker;
- v3 adds a sketch edge with a chamfered corner;
- v4 draws the same outline from another edge;
- v5 splits the front edge with a notch, and the left piece keeps the id.

`golden/references/oracle.json` says, for each version, where each hole must
be. It is worked out by hand from that version's own sketch: the point where
the hole enters, the way it goes in, its length and its diameter. A hole on
the wrong face fails here even when the solid looks plausible.

The tests also check the reference report that each rebuild returns. Every
reference resolves in every version to the same faces, of the same kind and
facing the same way, so the core warns about none of them.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import pytest
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.GProp import GProp_GProps
from OCP.TopoDS import TopoDS_Face

from acw_geometry.rebuild import rebuild_part, replay

GOLDEN = Path(__file__).resolve().parents[2] / "golden" / "references"
ORACLE: dict[str, dict[str, dict[str, Any]]] = json.loads(
    (GOLDEN / "oracle.json").read_text(encoding="utf-8"))
PARTS = sorted(ORACLE)
CLOSE_MM = 1e-6

Vec = tuple[float, float, float]


def request(part: str) -> dict[str, Any]:
    return json.loads((GOLDEN / "requests" / f"{part}.json").read_text(encoding="utf-8"))


def centroid(faces: list[TopoDS_Face]) -> Vec:
    """The area-weighted centre of `faces`."""
    props = GProp_GProps()
    for face in faces:
        BRepGProp.SurfaceProperties_s(face, props)
    c = props.CentreOfMass()
    return (c.X(), c.Y(), c.Z())


def along(base: list[float], into: list[float], length: float) -> Vec:
    return (base[0] + into[0] * length, base[1] + into[1] * length, base[2] + into[2] * length)


def assert_close(got: Vec, want: Vec, what: str) -> None:
    assert math.dist(got, want) < CLOSE_MM, f"{what}: {got} is not {want}"


def test_every_golden_version_has_an_oracle() -> None:
    requests = sorted(p.stem for p in (GOLDEN / "requests").glob("*.json"))
    assert requests == PARTS


@pytest.mark.parametrize("part", PARTS)
def test_the_holes_stay_on_the_right_faces(part: str) -> None:
    state, _ = replay(request(part))
    names = state.bodies["main"].names.faces
    for hole, want in sorted(ORACLE[part].items()):
        where = f"{part}, {hole}"
        entry, into = want["entry_mm"], want["into"]
        wall = names[f"{hole}[a].wall"]
        for face in wall:
            surface = BRepAdaptor_Surface(face)
            assert surface.GetType() == GeomAbs_Cylinder, f"{where}: wall is no cylinder"
            cylinder = surface.Cylinder()
            assert cylinder.Radius() == pytest.approx(want["diameter_mm"] / 2), where
            axis = cylinder.Axis()
            d = axis.Direction()
            # The axis runs the way the hole goes in...
            assert abs(d.X() * into[0] + d.Y() * into[1] + d.Z() * into[2]) \
                == pytest.approx(1.0), f"{where}: axis"
            # ...through the point where it enters.
            o = axis.Location()
            offset = (entry[0] - o.X(), entry[1] - o.Y(), entry[2] - o.Z())
            along_axis = offset[0] * d.X() + offset[1] * d.Y() + offset[2] * d.Z()
            off_axis = math.sqrt(max(0.0, sum(c * c for c in offset) - along_axis**2))
            assert off_axis < CLOSE_MM, f"{where}: axis misses the entry by {off_axis} mm"
        # The wall starts at the entry and is as long as the hole.
        assert_close(centroid(wall), along(entry, into, want["length_mm"] / 2), f"{where}: wall")
        if want["through"]:
            assert f"{hole}[a].floor" not in names, f"{where}: a through hole has no floor"
        else:
            floor = names[f"{hole}[a].floor"]
            assert_close(centroid(floor), along(entry, into, want["length_mm"]),
                         f"{where}: floor")


def facings(part: str) -> list[tuple[str, str, int, str, list[float] | None]]:
    return [(r["feature"], r["reference"], r["faces"], r["kind"], r.get("facing"))
            for r in rebuild_part(request(part))["references"]]


@pytest.mark.parametrize("part", [p for p in PARTS if p != "v0_base"])
def test_no_reference_moves_in_an_upstream_edit(part: str) -> None:
    assert facings(part) == facings("v0_base")


def test_the_report_names_each_reference_once_in_the_order_it_was_met() -> None:
    report = facings("v0_base")
    assert [(f, r) for f, r, *_ in report] == [
        ("boss_s", "base.end"),
        ("h_top", "base.end"),
        ("h_boss", "boss.end"),
        ("h_front", "base.side[e_front]"),
        ("round", "base.end"),
        ("round", "base.side[e_right]"),
        ("h_right", "base.side[e_right]"),
    ]
    by_name = {(f, r): (n, kind, facing) for f, r, n, kind, facing in report}
    assert by_name[("h_front", "base.side[e_front]")] == (1, "plane", [0.0, -1.0, 0.0])
    assert by_name[("h_right", "base.side[e_right]")] == (1, "plane", [1.0, 0.0, 0.0])


def test_a_split_face_reports_its_pieces_and_kinds() -> None:
    # A slot across the top splits base.end in two. A chamfer that takes
    # every piece's edge to the front face reports two planar pieces.
    params = request("v0_base")
    features = params["features"][:2] + [
        {"id": "slot_s", "type": "sketch", "body": "main",
         "on": {"face": "base.end", "expect": "one"},
         "entities": [
             {"id": "s1", "line": {"from_mm": [28.0, -1.0], "to_mm": [32.0, -1.0]}},
             {"id": "s2", "line": {"from_mm": [32.0, -1.0], "to_mm": [32.0, 41.0]}},
             {"id": "s3", "line": {"from_mm": [32.0, 41.0], "to_mm": [28.0, 41.0]}},
             {"id": "s4", "line": {"from_mm": [28.0, 41.0], "to_mm": [28.0, -1.0]}},
         ]},
        {"id": "slot", "type": "extrude", "body": "main", "profile": "slot_s",
         "distance_mm": 2.0, "direction": "reverse", "operation": "cut"},
        {"id": "edge", "type": "chamfer", "body": "main", "distance_mm": 0.5,
         "edges": [{"id": "e", "edge": ["base.end", "base.side[e_front]"], "expect": "all"}]},
    ]
    report = rebuild_part({"part": "v0_base", "features": features})["references"]
    pieces = next(r for r in report if r["feature"] == "edge" and r["reference"] == "base.end")
    assert pieces == {"feature": "edge", "reference": "base.end", "faces": 2, "kind": "plane",
                      "facing": [0.0, 0.0, 1.0]}
