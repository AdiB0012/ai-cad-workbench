"""Where a body touches itself along an edge (F-101, ACW-197).

A union or a cut can leave a body whose two sides meet only along an edge:
two blocks that share one corner, two pockets that meet at one, a hole whose
wall just reaches the outside. The kernel calls such a body valid. It cannot
be made, since the joint has no width, and its export mesh has sides that
four triangles share, which a slicer would have to repair (AC-04).

Around an ordinary edge the body has two sides, one on each face there, or
both on one face where that face closes on itself. A body that touches
itself has more. So counting the sides of every edge finds it without a mesh.
"""

from __future__ import annotations

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.GeomAbs import GeomAbs_Line
from OCP.gp import gp_Pnt
from OCP.TopAbs import (
    TopAbs_EDGE,
    TopAbs_EXTERNAL,
    TopAbs_FORWARD,
    TopAbs_INTERNAL,
    TopAbs_REVERSED,
)
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Shape

from acw_geometry.naming import Names, edges_of, faces_of

# How many sides a face has at an edge, by the way it holds the edge. A round
# bar that lies on a plate leaves its line inside the plate's face, which goes
# on at both sides of it.
SIDES = {TopAbs_FORWARD: 1, TopAbs_REVERSED: 1, TopAbs_INTERNAL: 2, TopAbs_EXTERNAL: 0}

# A point this close to an edge lies on it (mm).
ON_EDGE_MM = 1e-4


def touching(shape: TopoDS_Shape) -> list[TopoDS_Edge]:
    """The edges along which `shape` touches itself, in the order its faces
    meet them."""
    # Each edge with its number of sides, by its hash.
    met: dict[int, list[tuple[TopoDS_Edge, int]]] = {}
    found: list[TopoDS_Edge] = []
    for face in faces_of(shape):
        explorer = TopExp_Explorer(face, TopAbs_EDGE)
        while explorer.More():
            edge = TopoDS.Edge(explorer.Current())
            explorer.Next()
            sides = SIDES[edge.Orientation()]
            bucket = met.setdefault(hash(edge), [])
            for i, (known, before) in enumerate(bucket):
                if known.IsSame(edge):
                    bucket[i] = (known, before + sides)
                    # A cone's tip is an edge without a length.
                    if before <= 2 < before + sides and not BRep_Tool.Degenerated_s(edge):
                        found.append(known)
                    break
            else:
                bucket.append((edge, sides))
    return found


def middle(edge: TopoDS_Edge) -> gp_Pnt:
    """The point in the middle of `edge`."""
    curve = BRepAdaptor_Curve(edge)
    return curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2)


def edge_at(edges: list[TopoDS_Edge], point: gp_Pnt) -> TopoDS_Edge | None:
    """The one of `edges` that `point` lies on, if any."""
    vertex = BRepBuilderAPI_MakeVertex(point).Vertex()
    for edge in edges:
        if BRepExtrema_DistShapeShape(vertex, edge).Value() <= ON_EDGE_MM:
            return edge
    return None


def place(edge: TopoDS_Edge) -> str:
    """Where `edge` lies, for a message: its two ends when it is straight, or
    the point in its middle."""
    curve = BRepAdaptor_Curve(edge)
    if curve.GetType() != GeomAbs_Line:
        return f"through {_point(middle(edge))} mm"
    ends = (curve.Value(curve.FirstParameter()), curve.Value(curve.LastParameter()))
    first, last = sorted(ends, key=lambda p: (p.Z(), p.Y(), p.X()))
    return f"from {_point(first)} to {_point(last)} mm"


def _point(p: gp_Pnt) -> str:
    # Whole hundredths, as values show (NF-21), and no negative zero.
    return f"({', '.join(f'{round(c, 2) + 0.0:g}' for c in (p.X(), p.Y(), p.Z()))})"


def reference(shape: TopoDS_Shape, names: Names, edge: TopoDS_Edge, feature: str) -> str | None:
    """`edge` as an edge reference (Appendix B, 5.1, rule 4): the names of two
    faces it lies between, first one that `feature` made, then one that was
    there before, and a side rather than a cap, since a side has the sizes that
    decide where the edge lies. None when no face there has a name."""
    def made(name: str) -> bool:
        return name.startswith((f"{feature}.", f"{feature}["))

    def pick(among: list[str], own: bool) -> str:
        return min(among, key=lambda name: (made(name) != own, "side[" not in name, name))

    around = [face for face in faces_of(shape) if any(edge.IsSame(e) for e in edges_of(face))]
    named = [pick(called, True) for called in map(names.names_of, around) if called]
    if not named:
        return None
    first = pick(named, True)
    return f"edge({first}, {pick([name for name in named if name != first] or [first], False)})"
