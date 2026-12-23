"""How far the two halves of each joint reach into each other, in mm3, and
how many solids each piece is. `joint_halves.rs` runs this with the worker's own
Python.

It reads a list of pairs from stdin: for each, the pieces `a` and `b`, each a
`rebuild_part` request and a body's id. A piece drawn apart brings `turn`:
the place and the direction of the axis that half a turn about brings it to
the other one.
"""

import json
import math
import sys

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer

from acw_geometry.rebuild import _volume, replay


def solid(piece):
    shape = replay(piece["request"])[0].bodies[piece["body"]].shape
    turn = piece.get("turn")
    if turn is None:
        return shape
    move = gp_Trsf()
    move.SetRotation(gp_Ax1(gp_Pnt(*turn["at_mm"]), gp_Dir(*turn["axis"])), math.pi)
    return BRepBuilderAPI_Transform(shape, move, True).Shape()


def solids(shape):
    explorer, count = TopExp_Explorer(shape, TopAbs_SOLID), 0
    while explorer.More():
        count += 1
        explorer.Next()
    return count


def main():
    out = []
    for pair in json.load(sys.stdin):
        a, b = solid(pair["a"]), solid(pair["b"])
        out.append({"overlap_mm3": _volume(BRepAlgoAPI_Common(a, b).Shape()),
                    "solids": [solids(a), solids(b)]})
    json.dump(out, sys.stdout)


main()
