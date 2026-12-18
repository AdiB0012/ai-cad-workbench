"""Face names that follow the kernel's history (AD-06; Appendix B, 5.1).

A feature names the faces it makes, by role, when it makes them. After every
later operation the names move to the faces the kernel reports those faces
became (`Modified`), and disappear with faces it removed. A reference to a
name resolves to the faces that carry it, or it stops the rebuild with
`REF_NOT_FOUND` or `REF_AMBIGUOUS`. Nothing falls back to the nearest face
(F-106).

Edges have no names of their own: an edge reference names the two faces the
edge lies between.
"""

from __future__ import annotations

from collections.abc import Iterable
from typing import Literal, Protocol

from OCP.BRepTools import BRepTools_History
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_ShapeEnum
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

from acw_geometry.errors import RebuildError

Expect = Literal["one", "all"]


def subshapes(shape: TopoDS_Shape, kind: TopAbs_ShapeEnum) -> list[TopoDS_Shape]:
    """Distinct sub-shapes of one kind, in the kernel's explorer order."""
    found: list[TopoDS_Shape] = []
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        current = explorer.Current()
        if not any(current.IsSame(s) for s in found):
            found.append(current)
        explorer.Next()
    return found


def faces_of(shape: TopoDS_Shape) -> list[TopoDS_Face]:
    """The distinct faces of a shape."""
    return [TopoDS.Face(s) for s in subshapes(shape, TopAbs_FACE)]


def edges_of(shape: TopoDS_Shape) -> list[TopoDS_Edge]:
    """The distinct edges of a shape."""
    return [TopoDS.Edge(s) for s in subshapes(shape, TopAbs_EDGE)]


def unique(shapes: Iterable[TopoDS_Shape]) -> list[TopoDS_Shape]:
    """The shapes without repeats, in their first order."""
    out: list[TopoDS_Shape] = []
    for shape in shapes:
        if not any(shape.IsSame(s) for s in out):
            out.append(shape)
    return out


def bound(shapes: Iterable[TopoDS_Shape], present: list[TopoDS_Face]) -> list[TopoDS_Face]:
    """The result's own copy of each shape that is a face of the result.

    History answers with a face as the operation made it. Inside the solid
    the same face can be reversed, and only the solid's copy has the outward
    normal.
    """
    out: list[TopoDS_Face] = []
    for shape in shapes:
        match = next((p for p in present if p.IsSame(shape)), None)
        if match is not None and not any(match.IsSame(o) for o in out):
            out.append(match)
    return out


class History(Protocol):
    """What an operation says about one sub-shape of its input."""

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]: ...

    def removed(self, shape: TopoDS_Shape) -> bool: ...


class BuilderHistory:
    """History from a `BRepBuilderAPI_MakeShape`: booleans, fillets, prisms."""

    def __init__(self, builder: object) -> None:
        self.builder = builder

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return list(self.builder.Modified(shape))  # type: ignore[attr-defined]

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.builder.IsDeleted(shape))  # type: ignore[attr-defined]


class ToolsHistory:
    """History from a `BRepTools_History`, as `UnifySameDomain` keeps it."""

    def __init__(self, history: BRepTools_History) -> None:
        self.history = history

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return list(self.history.Modified(shape))

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.history.IsRemoved(shape))


class Names:
    """The names of one body's faces, carried from feature to feature."""

    def __init__(self) -> None:
        self.faces: dict[str, list[TopoDS_Face]] = {}
        # Why a name stopped resolving: name -> the feature that removed it.
        self.lost: dict[str, str] = {}

    def add(self, name: str, faces: Iterable[TopoDS_Shape]) -> None:
        """Give `faces` the name `name`, as well as any names they have."""
        merged = unique([*self.faces.get(name, []), *faces])
        self.faces[name] = [TopoDS.Face(f) for f in merged]
        self.lost.pop(name, None)

    def absorb(self, other: Names) -> None:
        """Take over every name of another body, such as a tool body."""
        for name, faces in other.faces.items():
            self.add(name, faces)
        for name, feature in other.lost.items():
            self.lost.setdefault(name, feature)

    def carry(self, history: History, result: TopoDS_Shape, feature: str) -> None:
        """Move every name to the faces its faces became in `result`."""
        present = faces_of(result)
        carried: dict[str, list[TopoDS_Face]] = {}
        for name, faces in self.faces.items():
            images: list[TopoDS_Shape] = []
            for face in faces:
                if history.removed(face):
                    continue
                made = [m for m in history.modified(face) if m.ShapeType() == TopAbs_FACE]
                images.extend(made or [face])
            # A face the operation left alone keeps its identity. Keep only
            # images that really are faces of the result.
            kept = bound(unique(images), present)
            if kept:
                carried[name] = kept
            else:
                self.lost[name] = feature
        self.faces = carried

    def bind(self, result: TopoDS_Shape) -> None:
        """Point every name at the result's own copy of its faces."""
        present = faces_of(result)
        bound_faces = {name: bound(faces, present) for name, faces in self.faces.items()}
        self.faces = {name: faces for name, faces in bound_faces.items() if faces}

    def names_of(self, face: TopoDS_Shape) -> list[str]:
        """Every name a face answers to, sorted."""
        return sorted(n for n, fs in self.faces.items() if any(face.IsSame(f) for f in fs))

    def counts(self) -> dict[str, int]:
        """Each name with the number of faces it resolves to, sorted by name."""
        return {name: len(self.faces[name]) for name in sorted(self.faces)}

    def resolve(self, name: str, expect: Expect, feature: str) -> list[TopoDS_Face]:
        """The faces named `name`, or the error that stops the rebuild."""
        faces = self.faces.get(name, [])
        if not faces:
            if name in self.lost:
                detail = f"its faces were removed by feature {self.lost[name]!r}"
            else:
                detail = "no feature made a face with this name"
            raise RebuildError("REF_NOT_FOUND", feature, detail, reference=name)
        if expect == "one" and len(faces) > 1:
            raise RebuildError(
                "REF_AMBIGUOUS", feature,
                f"expected one face, found {len(faces)} pieces", reference=name,
            )
        return faces
