"""What a feature left behind, as bytes and back (ACW-115; architecture,
"Kept solids").

`pack` writes a value with the shapes in it as one block of bytes, and
`unpack` makes a new value from it that shares nothing with the first. The
kernel's binary format holds every number in full, and shapes of one value
that share a face, an edge or a surface still share it afterwards.

A direction read back may differ in its last digit, because the kernel
scales it to length 1 again. So `unpack(pack(x))` is not `x`, but it is the
same every time. A rebuild goes on from the unpacked value after each
feature, whether the bytes are kept or not, and that is what makes a rebuild
from kept bytes equal a full one to the last digit (NF-09).

A value is made of plain values, lists, tuples, dicts, points, directions,
shapes and the classes `packed_class` marks. A face is written as its place
in the solid it belongs to, so a name still finds the solid's own face.
"""

from __future__ import annotations

import io
import json
import struct
from typing import Any

from OCP.BinTools import BinTools, BinTools_FormatVersion
from OCP.BRep import BRep_Builder
from OCP.gp import gp_Dir, gp_Pnt
from OCP.TopAbs import TopAbs_FACE, TopAbs_Orientation
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Face, TopoDS_Iterator, TopoDS_Shape

from acw_geometry.naming import ShapeSet, faces_of

# The bytes start with the length of the structure, which is JSON; the
# shapes follow it.
LENGTH = struct.Struct("<Q")

_CLASSES: dict[str, type] = {}


def packed_class[T](kind: type[T]) -> type[T]:
    """Marks a class whose objects `pack` takes. All their attributes are
    written, so a new one needs nothing here."""
    _CLASSES[kind.__name__] = kind
    return kind


def pack(value: Any) -> bytes:
    """`value` as bytes. Raises `TypeError` for something no rebuild keeps."""
    writer = _Writer()
    structure = json.dumps(writer.plain(value), separators=(",", ":")).encode()
    return b"".join((LENGTH.pack(len(structure)), structure, writer.shapes()))


def unpack(data: bytes) -> Any:
    """A new value from the bytes `pack` made."""
    (length,) = LENGTH.unpack_from(data)
    end = LENGTH.size + length
    return _Reader(data[end:]).value(json.loads(data[LENGTH.size:end]))


class _Writer:
    """Turns a value into JSON, and collects its shapes on the way."""

    def __init__(self) -> None:
        self.roots: list[TopoDS_Shape] = []
        # The faces of the first roots: of as many as a face was looked for in.
        self.faces: list[ShapeSet] = []

    def plain(self, value: Any) -> Any:
        """`value` as JSON. A list or an object is a pair: what it is, and
        what is in it."""
        if value is None or isinstance(value, (bool, int, float, str)):
            return value
        if isinstance(value, TopoDS_Shape):
            return ["shape", *self.shape(value)]
        if isinstance(value, gp_Pnt):
            return ["point", value.X(), value.Y(), value.Z()]
        if isinstance(value, gp_Dir):
            return ["direction", value.X(), value.Y(), value.Z()]
        if isinstance(value, list):
            return ["list", [self.plain(v) for v in value]]
        if isinstance(value, tuple):
            return ["tuple", [self.plain(v) for v in value]]
        if isinstance(value, dict):
            return ["dict", [[self.plain(k), self.plain(v)] for k, v in value.items()]]
        kind = type(value)
        if _CLASSES.get(kind.__name__) is not kind:
            raise TypeError(f"a rebuild keeps no {kind.__name__}")
        return ["object", kind.__name__, [[k, self.plain(v)] for k, v in vars(value).items()]]

    def shape(self, shape: TopoDS_Shape) -> tuple[int, ...]:
        """Where `shape` is: its root, and for a face of a root its place
        there and which way round it is."""
        if shape.ShapeType() == TopAbs_FACE:
            for i, root in enumerate(self.roots):
                if i == len(self.faces):
                    self.faces.append(ShapeSet(faces_of(root)))
                place = self.faces[i].index(shape)
                if place is not None:
                    return (i, place, int(shape.Orientation()))
        for i, root in enumerate(self.roots):
            if root.IsEqual(shape):
                return (i,)
        self.roots.append(shape)
        return (len(self.roots) - 1,)

    def shapes(self) -> bytes:
        """The roots in the kernel's binary format, without any mesh."""
        if not self.roots:
            return b""
        builder = BRep_Builder()
        all_ = TopoDS_Compound()
        builder.MakeCompound(all_)
        for root in self.roots:
            builder.Add(all_, root)
        out = io.BytesIO()
        BinTools.Write_s(all_, out, False, False,
                         BinTools_FormatVersion.BinTools_FormatVersion_CURRENT)
        return out.getvalue()


class _Reader:
    """Makes the value again from its JSON and its shapes."""

    def __init__(self, shapes: bytes) -> None:
        self.roots: list[TopoDS_Shape] = []
        self.faces: dict[int, list[TopoDS_Face]] = {}
        if not shapes:
            return
        all_ = TopoDS_Shape()
        BinTools.Read_s(all_, io.BytesIO(shapes))
        each = TopoDS_Iterator(all_)
        while each.More():
            self.roots.append(each.Value())
            each.Next()

    def value(self, plain: Any) -> Any:
        if not isinstance(plain, list):
            return plain
        kind, *rest = plain
        if kind == "shape":
            return self.shape(*rest)
        if kind == "point":
            return gp_Pnt(*rest)
        if kind == "direction":
            return gp_Dir(*rest)
        if kind == "list":
            return [self.value(v) for v in rest[0]]
        if kind == "tuple":
            return tuple(self.value(v) for v in rest[0])
        if kind == "dict":
            return {self.value(k): self.value(v) for k, v in rest[0]}
        name, attributes = rest
        # Without the class's own `__init__`, as for a copy.
        made = object.__new__(_CLASSES[name])
        vars(made).update({k: self.value(v) for k, v in attributes})
        return made

    def shape(self, root: int, place: int | None = None, turned: int = 0) -> TopoDS_Shape:
        if place is None:
            return self.roots[root]
        if root not in self.faces:
            self.faces[root] = faces_of(self.roots[root])
        face = self.faces[root][place]
        if int(face.Orientation()) == turned:
            return face
        return TopoDS.Face(face.Oriented(TopAbs_Orientation(turned)))
