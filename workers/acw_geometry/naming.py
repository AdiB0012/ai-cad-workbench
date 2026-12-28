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

from OCP.BRep import BRep_Tool
from OCP.BRepTools import BRepTools_History
from OCP.Geom import Geom_Surface
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_ShapeEnum
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Edge, TopoDS_Face, TopoDS_Shape
from OCP.collections import List_TopoDS_Shape

from acw_geometry.errors import RebuildError

Expect = Literal["one", "all"]


class ShapeSet:
    """Shapes told apart the way `IsSame` does it: by their geometry record
    and location, not their orientation.

    A shape's hash follows the same rule, so a lookup compares a shape only
    with those that share its hash, where comparing it with every other took
    time in proportion to the faces of the part (NF-02). Hashes only pick the
    bucket: the order of `items` is the order shapes were added, so results
    do not depend on them (NF-09).
    """

    def __init__(self, shapes: Iterable[TopoDS_Shape] = ()) -> None:
        # The places in `items` of the shapes with each hash.
        self._buckets: dict[int, list[int]] = {}
        self.items: list[TopoDS_Shape] = []
        for shape in shapes:
            self.add(shape)

    def index(self, shape: TopoDS_Shape) -> int | None:
        """The place in `items` of the same shape as `shape`, if any."""
        for i in self._buckets.get(hash(shape), ()):
            if self.items[i].IsSame(shape):
                return i
        return None

    def find(self, shape: TopoDS_Shape) -> TopoDS_Shape | None:
        """The member that is the same shape as `shape`, if any."""
        i = self.index(shape)
        return None if i is None else self.items[i]

    def add(self, shape: TopoDS_Shape) -> bool:
        """Add `shape` unless the same shape is a member; whether it was."""
        if self.index(shape) is not None:
            return False
        self._buckets.setdefault(hash(shape), []).append(len(self.items))
        self.items.append(shape)
        return True


def listed(shapes: List_TopoDS_Shape) -> list[TopoDS_Shape]:
    """The members of a list of the kernel. A loop over one ends with an
    exception in C++, which takes 0.2 ms, and a part's names ask for hundreds
    of lists, nearly all of them this short (NF-02)."""
    count = shapes.Size()
    if count == 0:
        return []
    if count == 1:
        return [shapes.First()]
    if count == 2:
        return [shapes.First(), shapes.Last()]
    return list(shapes)


def subshapes(shape: TopoDS_Shape, kind: TopAbs_ShapeEnum) -> list[TopoDS_Shape]:
    """Distinct sub-shapes of one kind, in the kernel's explorer order."""
    found = ShapeSet()
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        found.add(explorer.Current())
        explorer.Next()
    return found.items


def faces_of(shape: TopoDS_Shape) -> list[TopoDS_Face]:
    """The distinct faces of a shape."""
    return [TopoDS.Face(s) for s in subshapes(shape, TopAbs_FACE)]


def edges_of(shape: TopoDS_Shape) -> list[TopoDS_Edge]:
    """The distinct edges of a shape."""
    return [TopoDS.Edge(s) for s in subshapes(shape, TopAbs_EDGE)]


def unique(shapes: Iterable[TopoDS_Shape]) -> list[TopoDS_Shape]:
    """The shapes without repeats, in their first order."""
    return ShapeSet(shapes).items


class FaceIndex:
    """The distinct faces of a result, to look up by identity."""

    def __init__(self, shape: TopoDS_Shape) -> None:
        self._faces = ShapeSet(faces_of(shape))

    def find(self, shape: TopoDS_Shape) -> TopoDS_Face | None:
        """The result's own copy of `shape`, or None when it is no face of it."""
        match = self._faces.find(shape)
        return None if match is None else TopoDS.Face(match)


class SurfaceSet:
    """The surfaces that some faces lie on. A feature that trims a face gives
    it a new identity and keeps its surface, so this finds a face again after
    later features cut it, also one without a name."""

    def __init__(self, faces: Iterable[TopoDS_Face]) -> None:
        # Python sees one object per surface of the kernel, as long as that
        # object is held.
        self._held = {id(surface): surface for surface in map(self._surface, faces)}

    def holds(self, face: TopoDS_Face) -> bool:
        """Whether `face` lies on one of the surfaces."""
        return id(self._surface(face)) in self._held

    @staticmethod
    def _surface(face: TopoDS_Face) -> Geom_Surface:
        # With a location of its own to fill, the kernel does not move the
        # surface, which would make a copy.
        return BRep_Tool.Surface_s(face, TopLoc_Location())


def bound(shapes: Iterable[TopoDS_Shape], present: FaceIndex) -> list[TopoDS_Face]:
    """The result's own copy of each shape that is a face of the result.

    History answers with a face as the operation made it. Inside the solid
    the same face can be reversed, and only the solid's copy has the outward
    normal.
    """
    kept = ShapeSet()
    for shape in shapes:
        match = present.find(shape)
        if match is not None:
            kept.add(match)
    return [TopoDS.Face(f) for f in kept.items]


class History(Protocol):
    """What an operation says about one sub-shape of its input."""

    # Whether a face still in the result was left alone. True for the
    # kernel's own history: the kernel gives every face it changes a new
    # identity. A history that moves names off faces it keeps says False.
    keeps_present: bool

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]: ...

    def removed(self, shape: TopoDS_Shape) -> bool: ...


class BuilderHistory:
    """History from a `BRepBuilderAPI_MakeShape`: booleans, fillets, prisms."""

    keeps_present = True

    def __init__(self, builder: object) -> None:
        self.builder = builder

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return listed(self.builder.Modified(shape))  # type: ignore[attr-defined]

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.builder.IsDeleted(shape))  # type: ignore[attr-defined]


class ToolsHistory:
    """History from a `BRepTools_History`, as `UnifySameDomain` keeps it."""

    keeps_present = True

    def __init__(self, history: BRepTools_History) -> None:
        self.history = history

    def modified(self, shape: TopoDS_Shape) -> list[TopoDS_Shape]:
        return listed(self.history.Modified(shape))

    def removed(self, shape: TopoDS_Shape) -> bool:
        return bool(self.history.IsRemoved(shape))


class Names:
    """The names of one body's faces, carried from feature to feature."""

    def __init__(self) -> None:
        self.faces: dict[str, list[TopoDS_Face]] = {}
        # Why a name stopped resolving: name -> the feature that removed it.
        self.lost: dict[str, str] = {}
        # A flat face that its feature makes in several pieces -> how many.
        # Together they are the one face its name stands for (`resolve`).
        self.pieces: dict[str, int] = {}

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
        self.pieces.update(other.pieces)

    def carry(self, history: History, result: TopoDS_Shape, feature: str) -> None:
        """Move every name to the faces its faces became in `result`."""
        present = FaceIndex(result)
        carried: dict[str, list[TopoDS_Face]] = {}
        for name, faces in self.faces.items():
            images: list[TopoDS_Shape] = []
            for face in faces:
                # Not asking the history about a face the operation left
                # alone saves most of the time a rebuild spends on names
                # (NF-02). A history that does not say whether it may skip
                # is asked about every face.
                if getattr(history, "keeps_present", False) \
                        and present.find(face) is not None:
                    images.append(face)
                    continue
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
        present = FaceIndex(result)
        bound_faces = {name: bound(faces, present) for name, faces in self.faces.items()}
        self.faces = {name: faces for name, faces in bound_faces.items() if faces}

    def names_of(self, face: TopoDS_Shape) -> list[str]:
        """Every name a face answers to, sorted."""
        return sorted(n for n, fs in self.faces.items() if any(face.IsSame(f) for f in fs))

    def counts(self) -> dict[str, int]:
        """Each name with the number of faces it resolves to, sorted by name."""
        return {name: len(self.faces[name]) for name in sorted(self.faces)}

    def resolve(self, name: str, expect: Expect, feature: str) -> list[TopoDS_Face]:
        """The faces named `name`, or the error that stops the rebuild. A
        face its feature made in pieces is one face, until a later feature
        splits it further."""
        faces = self.faces.get(name, [])
        if not faces:
            if name in self.lost:
                detail = f"its faces were removed by feature {self.lost[name]!r}"
            else:
                detail = "no feature made a face with this name"
            raise RebuildError("REF_NOT_FOUND", feature, detail, reference=name)
        if expect == "one" and len(faces) > self.pieces.get(name, 1):
            raise RebuildError(
                "REF_AMBIGUOUS", feature,
                f"expected one face, found {len(faces)} pieces", reference=name,
            )
        return faces


def name_of(names: Names, face: TopoDS_Face, counts: dict[str, int]) -> str | None:
    """The name a finding lists `face` by: the one the fewest faces carry,
    the first in name order among equals; None when it has none."""
    listed = names.names_of(face)
    if not listed:
        return None
    return min(listed, key=lambda name: (counts.get(name, 0), name))
