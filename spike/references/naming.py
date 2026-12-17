"""Face and edge names that follow OpenCascade's modeling history (ACW-17).

R0 spike code. It is never shipped and is not the worker's design; it tests
whether the naming rule of AD-06 holds:

- A feature names the faces it creates by role when it creates them.
- After every later operation, names move to the faces the kernel says they
  became (``Modified``), and disappear with faces the kernel removed.
- A reference to a name never falls back to the nearest face. It resolves, or
  it stops the rebuild with ``REF_NOT_FOUND`` or ``REF_AMBIGUOUS``.

Edges are not named on their own. An edge reference names the two faces it
lies between, so it follows those faces.
"""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import Literal, Protocol

from OCP.BRepTools import BRepTools_History
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_ShapeEnum
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape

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
    return [TopoDS.Face(s) for s in subshapes(shape, TopAbs_FACE)]


def edges_of(shape: TopoDS_Shape) -> list[TopoDS_Edge]:
    return [TopoDS.Edge(s) for s in subshapes(shape, TopAbs_EDGE)]


def unique(shapes: Iterable[TopoDS_Shape]) -> list[TopoDS_Shape]:
    out: list[TopoDS_Shape] = []
    for shape in shapes:
        if not any(shape.IsSame(s) for s in out):
            out.append(shape)
    return out


def _bound(shapes: Iterable[TopoDS_Shape], present: list[TopoDS_Face]) -> list[TopoDS_Face]:
    """The result's copy of each shape that is a face of the result."""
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
    """History from any ``BRepBuilderAPI_MakeShape``: booleans, fillets, prisms."""

    def __init__(self, builder: object) -> None:
        self.builder = builder

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return list(self.builder.Modified(shape))  # type: ignore[attr-defined]

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.builder.IsDeleted(shape))  # type: ignore[attr-defined]


class ToolsHistory:
    """History from a ``BRepTools_History``, as ``UnifySameDomain`` keeps it."""

    def __init__(self, history: BRepTools_History) -> None:
        self.history = history

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return list(self.history.Modified(shape))

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.history.IsRemoved(shape))


@dataclass(frozen=True)
class Ref:
    """A reference to named faces."""

    name: str
    expect: Expect = "one"


@dataclass(frozen=True)
class EdgeRef:
    """A reference to the edges two named faces share."""

    between: tuple[str, str]
    expect: Expect = "one"

    @property
    def name(self) -> str:
        return f"edge({self.between[0]}, {self.between[1]})"


class RefError(Exception):
    """A reference that does not resolve: the rebuild stops at this feature."""

    def __init__(self, code: str, feature: str, ref: str, detail: str) -> None:
        super().__init__(f"{code} in feature {feature!r}, reference {ref!r}: {detail}")
        self.code = code
        self.feature = feature
        self.ref = ref
        self.detail = detail


@dataclass
class Names:
    """Names of the faces of one solid, carried from feature to feature."""

    faces: dict[str, list[TopoDS_Face]] = field(default_factory=dict)
    # Why a name stopped resolving: name -> the feature that removed its faces.
    lost: dict[str, str] = field(default_factory=dict)

    def add(self, name: str, faces: Iterable[TopoDS_Shape]) -> None:
        merged = unique([*self.faces.get(name, []), *faces])
        self.faces[name] = [TopoDS.Face(f) for f in merged]
        self.lost.pop(name, None)

    def carry(self, history: History, result: TopoDS_Shape, feature: str) -> None:
        """Move every name to the faces its faces became in ``result``."""
        present = faces_of(result)
        carried: dict[str, list[TopoDS_Face]] = {}
        for name, faces in self.faces.items():
            images: list[TopoDS_Shape] = []
            for face in faces:
                if history.removed(face):
                    continue
                modified = [m for m in history.modified(face) if m.ShapeType() == TopAbs_FACE]
                images.extend(modified or [face])
            # A face the operation left alone keeps its identity. Keep only
            # images that really are faces of the result.
            kept = _bound(unique(images), present)
            if kept:
                carried[name] = kept
            else:
                self.lost[name] = feature
        self.faces = carried

    def bind(self, result: TopoDS_Shape) -> None:
        """Point every name at the result's own copy of its faces.

        History answers with the face as the operation made it. Inside the
        solid the same face can be reversed, and only the solid's copy has
        the outward normal.
        """
        present = faces_of(result)
        self.faces = {name: _bound(faces, present) for name, faces in self.faces.items()}

    def names_of(self, face: TopoDS_Shape) -> list[str]:
        return sorted(n for n, fs in self.faces.items() if any(face.IsSame(f) for f in fs))

    def unnamed(self, result: TopoDS_Shape) -> list[TopoDS_Face]:
        return [f for f in faces_of(result) if not self.names_of(f)]

    def resolve(self, ref: Ref, feature: str) -> list[TopoDS_Face]:
        faces = self.faces.get(ref.name, [])
        if not faces:
            if ref.name in self.lost:
                detail = f"its faces were removed by feature {self.lost[ref.name]!r}"
            else:
                detail = "no feature made a face with this name"
            raise RefError("REF_NOT_FOUND", feature, ref.name, detail)
        if ref.expect == "one" and len(faces) > 1:
            raise RefError(
                "REF_AMBIGUOUS",
                feature,
                ref.name,
                f"expected one face, found {len(faces)} fragments",
            )
        return faces

    def resolve_edges(self, ref: EdgeRef, solid: TopoDS_Shape, feature: str) -> list[TopoDS_Edge]:
        a = self.resolve(Ref(ref.between[0], "all"), feature)
        b = self.resolve(Ref(ref.between[1], "all"), feature)
        edges_a = [e for f in a for e in edges_of(f)]
        shared = [e for f in b for e in edges_of(f) if any(e.IsSame(x) for x in edges_a)]
        shared = [TopoDS.Edge(e) for e in unique(shared)]
        if not shared:
            raise RefError("REF_NOT_FOUND", feature, ref.name, "the two faces share no edge")
        if ref.expect == "one" and len(shared) > 1:
            raise RefError(
                "REF_AMBIGUOUS", feature, ref.name, f"expected one edge, found {len(shared)}"
            )
        return shared
