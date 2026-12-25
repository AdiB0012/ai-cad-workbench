"""How the two halves of each joint go together. `joint_halves.rs` runs this
with the worker's own Python.

It reads a list of pairs from stdin: for each, the pieces `a` and `b`, each a
`rebuild_part` request and a body's id. A piece drawn apart brings `turn`:
the place and the direction of the axis that half a turn about, or `deg`
degrees, brings it to the other one. A joint with a loose piece, the key of a
bow-tie or a pin, brings it as `key`, with the place its top's middle goes
to. The pieces meet on a plane square to X.

For each pair it answers how far the halves reach into each other, in mm3,
with the key between them if there is one, and how many solids each piece is.
`axes` lists where the round walls along X of each piece have their middles,
which the holes of a joint share. With `play`, a list of distances
in mm, `moved` gives for each how far the halves reach into each other once
the second one is moved by it along +Y, -Y, +Z and -Z.
"""

import json
import math
import sys

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer

from acw_geometry.naming import faces_of
from acw_geometry.rebuild import _volume, replay


def solid(piece):
    shape = replay(piece["request"])[0].bodies[piece["body"]].shape
    turn = piece.get("turn")
    if turn is None:
        return shape
    move = gp_Trsf()
    move.SetRotation(gp_Ax1(gp_Pnt(*turn["at_mm"]), gp_Dir(*turn["axis"])),
                     math.radians(turn.get("deg", 180.0)))
    return BRepBuilderAPI_Transform(shape, move, True).Shape()


def moved(shape, by):
    move = gp_Trsf()
    move.SetTranslation(gp_Vec(*by))
    return BRepBuilderAPI_Transform(shape, move, True).Shape()


def placed(key):
    """The key, with the middle of its top at its place."""
    shape = solid(key)
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    low, high = box.CornerMin(), box.CornerMax()
    middle = ((low.X() + high.X()) / 2, (low.Y() + high.Y()) / 2, high.Z())
    return moved(shape, [a - b for a, b in zip(key["top_mm"], middle, strict=True)])


def solids(shape):
    explorer, count = TopExp_Explorer(shape, TopAbs_SOLID), 0
    while explorer.More():
        count += 1
        explorer.Next()
    return count


def axes(shape):
    found = set()
    for face in faces_of(shape):
        surface = BRepAdaptor_Surface(face)
        if surface.GetType() == GeomAbs_Cylinder:
            axis = surface.Cylinder().Axis()
            if abs(axis.Direction().X()) > 1 - 1e-9:
                found.add((round(axis.Location().Y(), 4) + 0.0, round(axis.Location().Z(), 4) + 0.0))
    return sorted(found)


def overlap(one, other):
    return _volume(BRepAlgoAPI_Common(one, other).Shape())


def main():
    out = []
    for pair in json.load(sys.stdin):
        a, b = solid(pair["a"]), solid(pair["b"])
        # A key fits when it goes into the slots of both pieces.
        inner = [placed(pair["key"])] if "key" in pair else [b]
        around = [a, b] if "key" in pair else [a]
        reach = lambda by: sum(  # noqa: E731
            overlap(one, moved(it, by)) for it in inner for one in around)
        ways = [(0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
        out.append({
            "overlap_mm3": overlap(a, b) + reach((0, 0, 0)),
            "solids": [solids(a), solids(b)],
            "axes": [axes(a), axes(b)],
            "moved": [[reach([mm * w for w in way]) for way in ways]
                      for mm in pair.get("play", [])],
        })
    json.dump(out, sys.stdout)


main()
