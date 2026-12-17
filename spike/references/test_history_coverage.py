"""ACW-17: does OCP report history for every feature type of F-101?

Each test builds a small input with named faces or sketch edges, runs one
OpenCascade operation, carries the names through the operation's history and
names the faces it generated. The test passes when every face of the result
carries a name, without any geometric matching.

Sketch, extrude, boolean, hole, pattern of holes and fillet are covered by
``test_one_part.py``.
"""

from __future__ import annotations

import math

from build123d import Vector
from OCP.BRepAlgoAPI import BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeWire,
    BRepBuilderAPI_Transform,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer
from OCP.BRepOffsetAPI import (
    BRepOffsetAPI_MakePipe,
    BRepOffsetAPI_MakeThickSolid,
    BRepOffsetAPI_ThruSections,
)
from OCP.BRepPrimAPI import BRepPrimAPI_MakeRevol
from OCP.BRepTools import BRepTools
from OCP.collections import List_TopoDS_Shape
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf
from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
from OCP.TopoDS import TopoDS_Shape

from features import Profile, polygon, prism
from naming import BuilderHistory, EdgeRef, Names, Ref, ToolsHistory

SQUARE = [("a", (10.0, 0.0)), ("b", (20.0, 0.0)), ("c", (20.0, 10.0)), ("d", (10.0, 10.0))]
X, Y, Z = Vector(1, 0, 0), Vector(0, 1, 0), Vector(0, 0, 1)


def name_sweep(names: Names, fid: str, builder: object, profile: Profile) -> None:
    """Name what a profile-sweeping operation made: one side face per sketch
    edge, and the start and end caps."""
    for eid, edge in profile.edges.items():
        names.add(f"{fid}.side[{eid}]", builder.Generated(edge))  # type: ignore[attr-defined]
    names.add(f"{fid}.start", [builder.FirstShape()])  # type: ignore[attr-defined]
    names.add(f"{fid}.end", [builder.LastShape()])  # type: ignore[attr-defined]


def assert_all_named(names: Names, result: TopoDS_Shape) -> None:
    names.bind(result)
    assert BRepCheck_Analyzer(result).IsValid()
    assert names.unnamed(result) == []


def extruded_box() -> tuple[TopoDS_Shape, Names]:
    p = prism(polygon(SQUARE, Vector(0, 0, 0), X, Y), Z * 10)
    names = Names()
    names.add("box.bottom", [p.start])
    names.add("box.top", [p.end])
    for eid, faces in p.side.items():
        names.add(f"box.side[{eid}]", faces)
    names.bind(p.solid)
    return p.solid, names


def test_revolve_names_sides_from_sketch_edges_and_caps() -> None:
    profile = polygon(SQUARE, Vector(0, 0, 0), X, Z)  # in the XZ plane
    builder = BRepPrimAPI_MakeRevol(
        profile.face, gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), math.pi / 2
    )
    builder.Build()
    names = Names()
    name_sweep(names, "rev", builder, profile)
    assert_all_named(names, builder.Shape())


def test_loft_names_sides_from_first_section_edges() -> None:
    low = polygon(SQUARE, Vector(0, 0, 0), X, Y)
    high = polygon([(e, (x * 0.6 + 4, y * 0.6)) for e, (x, y) in SQUARE], Vector(0, 0, 20), X, Y)
    builder = BRepOffsetAPI_ThruSections(True)
    builder.AddWire(BRepTools.OuterWire_s(low.face))
    builder.AddWire(BRepTools.OuterWire_s(high.face))
    builder.Build()
    names = Names()
    name_sweep(names, "loft", builder, low)
    assert_all_named(names, builder.Shape())


def test_sweep_names_sides_from_profile_edges() -> None:
    profile = polygon(SQUARE, Vector(0, 0, 0), X, Y)
    spine_edge = BRepBuilderAPI_MakeEdge(gp_Pnt(15, 5, 0), gp_Pnt(15, 5, 30)).Edge()
    builder = BRepOffsetAPI_MakePipe(BRepBuilderAPI_MakeWire(spine_edge).Wire(), profile.face)
    builder.Build()
    names = Names()
    name_sweep(names, "sweep", builder, profile)
    assert_all_named(names, builder.Shape())


def test_chamfer_names_its_face_and_keeps_trimmed_neighbours() -> None:
    solid, names = extruded_box()
    (edge,) = names.resolve_edges(EdgeRef(("box.top", "box.side[a]")), solid, "cham")
    builder = BRepFilletAPI_MakeChamfer(solid)
    builder.Add(1.0, edge)
    builder.Build()
    result = builder.Shape()
    names.carry(BuilderHistory(builder), result, "cham")
    names.add("cham.face", builder.Generated(edge))
    assert_all_named(names, result)
    assert len(names.resolve(Ref("box.top"), "check")) == 1


def test_shell_names_inner_faces_after_the_outer_face_they_offset() -> None:
    solid, names = extruded_box()
    (opening,) = names.resolve(Ref("box.top"), "shell")
    outer = {n: fs[0] for n, fs in names.faces.items()}
    removed = List_TopoDS_Shape()
    removed.Append(opening)
    builder = BRepOffsetAPI_MakeThickSolid()
    builder.MakeThickSolidByJoin(solid, removed, -1.0, 1e-6)
    builder.Build()
    result = builder.Shape()
    names.carry(BuilderHistory(builder), result, "shell")
    for name, face in outer.items():
        names.add(f"shell.inner[{name}]", builder.Generated(face))
    assert_all_named(names, result)
    # The removed face became the rim of the opening and keeps its name.
    assert len(names.resolve(Ref("box.top"), "check")) == 1


def test_mirror_copies_names_and_unify_merges_them() -> None:
    solid, names = extruded_box()
    trsf = gp_Trsf()
    trsf.SetMirror(gp_Ax2(gp_Pnt(10, 0, 0), gp_Dir(1, 0, 0)))  # mirror about side a's start
    mirror = BRepBuilderAPI_Transform(solid, trsf, True)
    copy_names = Names()
    for name, faces in names.faces.items():
        copy_names.add(f"mir[1]/{name}", [m for f in faces for m in mirror.Modified(f)])

    fuse = BRepAlgoAPI_Fuse(solid, mirror.Shape())
    fuse.Build()
    names.carry(BuilderHistory(fuse), fuse.Shape(), "mir")
    copy_names.carry(BuilderHistory(fuse), fuse.Shape(), "mir")
    for name, faces in copy_names.faces.items():
        names.add(name, faces)

    unify = ShapeUpgrade_UnifySameDomain(fuse.Shape(), True, True, True)
    unify.Build()
    result = unify.Shape()
    names.carry(ToolsHistory(unify.History()), result, "mir")
    assert_all_named(names, result)
    # The two tops merged into one face that answers to both names.
    (top,) = names.resolve(Ref("box.top"), "check")
    assert names.names_of(top) == ["box.top", "mir[1]/box.top"]
    # The faces that met at the mirror plane are gone, and say why.
    assert names.lost["box.side[d]"] == "mir"
