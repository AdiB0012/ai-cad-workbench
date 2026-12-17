"""ACW-18: references between two parts through one shared interface.

A plate and a motor-mount block meet at one interface (F-118): an outline, a
hole pattern, a locating spigot with its fit, and a fixed joint. The
interface sits on a skeleton point and plane (F-117).

Neither part refers to the other. Each feature list names only the interface
and the skeleton (F-119). ``resolve`` stands in for the core: it turns those
names into numbers for one side of the interface, with hole sizes and fit
clearances from tables (AD-04). The replay then gets finished numbers.

Every change below edits only the interface or the skeleton. Both parts are
rebuilt from the same feature lists, the mount is placed by the skeleton,
and the line-up is measured on the geometry.

Run from the repository root:

    uv run --frozen --project spike/references python spike/references/two_parts.py

R0 spike code: never shipped.
"""

from __future__ import annotations

import math
import sys
from dataclasses import dataclass, field, replace
from typing import Any

from build123d import Vector
from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepGProp import BRepGProp
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from OCP.GProp import GProp_GProps
from OCP.TopoDS import TopoDS_Shape

from features import Feature, HistoryResolver, InputError, Rebuild, place, rebuild
from naming import Ref, RefError

# ---- Tables: stand-ins for targets.lock ----------------------------------------
# Placeholder numbers, not calibrated data. The test only needs both sides to
# take them from the same place. The real ones come from acw-rules (AD-04) and
# the fit coupon (ACW-16), and each project pins them in targets.lock (AD-13),
# so here they belong to the Project and a change can edit them.
DEFAULT_HOLE_D_MM = {
    ("M3", "clearance"): 3.4,
    ("M3", "heat_insert"): 4.0,
    ("M4", "clearance"): 4.5,
    ("M4", "heat_insert"): 5.6,
}
DEFAULT_FIT_MM = {
    "slide": {"radial": 0.15, "axial": 0.3},
    "loose": {"radial": 0.3, "axial": 0.3},
}
SIDE_HOLE_KIND = {"base": "clearance", "attached": "heat_insert"}


# ---- Project data: skeleton and interface ----------------------------------


@dataclass(frozen=True)
class Interface:
    """A mating interface (D-14), defined once for both parts."""

    name: str
    at_point: str  # skeleton point the interface origin sits on
    on_plane: str  # skeleton plane the base side's face lies in
    outline_mm: tuple[float, float]
    hole_layout: str  # "square" (pitch) or "circle" (pitch-circle diameter)
    hole_pitch_mm: float
    hole_count: int
    screw: str
    locator_d_mm: float
    locator_depth_mm: float
    fit: str
    joint: str = "fixed"

    def hole_points(self) -> list[tuple[float, float]]:
        """Hole centres in the interface frame, in a fixed order."""
        if self.hole_layout == "square":
            if self.hole_count != 4:
                raise ValueError(f"a square layout has 4 holes, not {self.hole_count}")
            p = self.hole_pitch_mm / 2
            return [(-p, -p), (p, -p), (p, p), (-p, p)]
        r = self.hole_pitch_mm / 2
        return [
            (
                round(r * math.cos(math.pi / 2 + 2 * math.pi * i / self.hole_count), 9),
                round(r * math.sin(math.pi / 2 + 2 * math.pi * i / self.hole_count), 9),
            )
            for i in range(self.hole_count)
        ]


@dataclass(frozen=True)
class Project:
    points_mm: dict[str, tuple[float, float]] = field(default_factory=dict)  # skeleton points
    planes_mm: dict[str, float] = field(default_factory=dict)  # skeleton planes, as Z
    interfaces: dict[str, Interface] = field(default_factory=dict)
    # targets.lock: hole diameter per (screw, hole kind), and fit clearances per class.
    hole_d_mm: dict[tuple[str, str], float] = field(default_factory=lambda: dict(DEFAULT_HOLE_D_MM))
    fit_mm: dict[str, dict[str, float]] = field(
        default_factory=lambda: {k: dict(v) for k, v in DEFAULT_FIT_MM.items()}
    )


@dataclass(frozen=True)
class Use:
    """A cross-part reference (F-119): a skeleton element or an interface item,
    never another part's faces. ``side`` says which side of the interface the
    part is on; ``frame`` says whether it wants the item in the interface's
    own frame or placed on the skeleton."""

    source: str  # "skeleton" or an interface name
    item: str
    side: str | None = None
    frame: str = "part"

    @property
    def name(self) -> str:
        return f"{self.source}.{self.item}"


def rect_loop(x_mm: float, y_mm: float) -> list[tuple[str, tuple[float, float]]]:
    x, y = x_mm / 2, y_mm / 2
    return [("o_front", (-x, -y)), ("o_right", (x, -y)), ("o_back", (x, y)), ("o_left", (-x, y))]


# ---- The two parts: feature lists that name only the interface and skeleton

PLATE: list[Feature] = [
    {
        "id": "base",
        "type": "extrude",
        "sketch": rect_loop(100, 80),
        "height_mm": Use("skeleton", "deck"),
    },
    {
        "id": "screws",
        "type": "hole_set",
        "on": Ref("base.top"),
        "at": Use("motor_mount", "hole_points", frame="skeleton"),
        "d_mm": Use("motor_mount", "hole_d", side="base"),
        "depth_mm": "through",
    },
    {
        "id": "socket",
        "type": "hole",
        "on": Ref("base.top"),
        "at": Use("motor_mount", "origin", frame="skeleton"),
        "d_mm": Use("motor_mount", "locator_d", side="base"),
        "depth_mm": Use("motor_mount", "locator_depth"),
    },
]

MOUNT: list[Feature] = [
    {"id": "body", "type": "extrude", "sketch": Use("motor_mount", "outline"), "height_mm": 25.0},
    {
        "id": "spigot",
        "type": "boss",
        "on": Ref("body.bottom"),
        "at_mm": Use("motor_mount", "origin"),
        "d_mm": Use("motor_mount", "locator_d", side="attached"),
        "height_mm": Use("motor_mount", "spigot_height", side="attached"),
    },
    {
        "id": "inserts",
        "type": "hole_set",
        "on": Ref("body.bottom"),
        "at": Use("motor_mount", "hole_points"),
        "d_mm": Use("motor_mount", "hole_d", side="attached"),
        "depth_mm": 6.0,
    },
]

PARTS = {"plate": PLATE, "mount": MOUNT}
# Where each part sits in the assembly. The plate is the fixed base.
PLACEMENT: dict[str, Use | None] = {"plate": None, "mount": Use("motor_mount", "placement")}


# ---- The core's job: resolve names to numbers ------------------------------


def value(use: Use, project: Project, feature: str) -> Any:
    """The number, point list or sketch a reference stands for. Each item looks
    up only the project data it needs, and a missing entry is REF_NOT_FOUND at
    the feature that names it."""
    if use.source == "skeleton":
        if use.item in project.planes_mm:
            return project.planes_mm[use.item]
        if use.item in project.points_mm:
            return project.points_mm[use.item]
        raise RefError("REF_NOT_FOUND", feature, use.name, "no such skeleton element")
    iface = project.interfaces.get(use.source)
    if iface is None:
        raise RefError("REF_NOT_FOUND", feature, use.name, "no such interface")
    if use.item == "outline":
        return rect_loop(*iface.outline_mm)
    if use.item == "origin":
        return _origin(use, iface, project, feature)
    if use.item == "hole_points":
        ox, oy = _origin(use, iface, project, feature)
        try:
            points = iface.hole_points()
        except ValueError as err:
            raise InputError(feature, f"interface {iface.name!r}: {err}") from err
        return [(x + ox, y + oy) for x, y in points]
    if use.item == "hole_d":
        kind = SIDE_HOLE_KIND[_side(use, feature)]
        if (iface.screw, kind) not in project.hole_d_mm:
            detail = f"targets.lock has no {iface.screw} {kind} hole"
            raise RefError("REF_NOT_FOUND", feature, use.name, detail)
        return project.hole_d_mm[(iface.screw, kind)]
    if use.item == "locator_d":
        if _side(use, feature) == "attached":
            return iface.locator_d_mm
        return iface.locator_d_mm + 2 * _fit(iface, project, "radial", feature, use)
    if use.item == "locator_depth":
        return iface.locator_depth_mm
    if use.item == "spigot_height":
        return iface.locator_depth_mm - _fit(iface, project, "axial", feature, use)
    if use.item == "placement":
        ox, oy = _skeleton(project.points_mm, iface.at_point, feature, use)
        return Vector(ox, oy, _skeleton(project.planes_mm, iface.on_plane, feature, use))
    raise RefError("REF_NOT_FOUND", feature, use.name, "the interface has no such item")


def _skeleton(elements: dict[str, Any], name: str, feature: str, use: Use) -> Any:
    if name not in elements:
        raise RefError("REF_NOT_FOUND", feature, use.name, f"no skeleton element {name!r}")
    return elements[name]


def _origin(use: Use, iface: Interface, project: Project, feature: str) -> tuple[float, float]:
    if use.frame != "skeleton":
        return (0.0, 0.0)
    return _skeleton(project.points_mm, iface.at_point, feature, use)


def _fit(iface: Interface, project: Project, key: str, feature: str, use: Use) -> float:
    if iface.fit not in project.fit_mm:
        detail = f"targets.lock has no fit class {iface.fit!r}"
        raise RefError("REF_NOT_FOUND", feature, use.name, detail)
    return project.fit_mm[iface.fit][key]


def _side(use: Use, feature: str) -> str:
    if use.side not in SIDE_HOLE_KIND:
        raise RefError("REF_NOT_FOUND", feature, use.name, "the reference names no side")
    return use.side


def resolve(part: list[Feature], project: Project) -> list[Feature]:
    """The part's feature list with every ``Use`` replaced by its value."""
    return [
        {k: value(v, project, f["id"]) if isinstance(v, Use) else v for k, v in f.items()}
        for f in part
    ]


def depends_on(use: Use, project: Project) -> set[str]:
    """What a reference's value is computed from: the interface, the skeleton
    elements it sits on, and the targets.lock rows it reads."""
    if use.source == "skeleton":
        return {f"skeleton.{use.item}"}
    found = {use.source}
    iface = project.interfaces.get(use.source)
    if iface is None:
        return found  # resolve() reports the missing interface
    if use.frame == "skeleton" or use.item == "placement":
        found.add(f"skeleton.{iface.at_point}")
    if use.item == "placement":
        found.add(f"skeleton.{iface.on_plane}")
    if use.item == "hole_d" and use.side in SIDE_HOLE_KIND:
        found.add(f"targets.hole.{iface.screw}.{SIDE_HOLE_KIND[use.side]}")
    if use.item == "locator_d" and use.side == "base":
        found.add(f"targets.fit.{iface.fit}.radial")
    if use.item == "spigot_height":
        found.add(f"targets.fit.{iface.fit}.axial")
    return found


def affected(changed: set[str], project: Project) -> dict[str, list[str]]:
    """The parts a change reaches, before it is applied (F-119): whose
    geometry it rebuilds, and whose placement it moves."""
    geometry = [
        name
        for name, part in PARTS.items()
        if any(
            changed & depends_on(v, project) for f in part for v in f.values() if isinstance(v, Use)
        )
    ]
    placement = [
        name
        for name, use in PLACEMENT.items()
        if use is not None and changed & depends_on(use, project)
    ]
    return {"geometry": sorted(geometry), "placement": sorted(placement)}


# ---- Build and measure -------------------------------------------------------


def build(project: Project, mount: list[Feature] | None = None) -> tuple[Rebuild, Rebuild]:
    """Rebuild both parts and place them in the assembly."""
    plate = rebuild(resolve(PLATE, project), HistoryResolver())
    mount_features = mount if mount is not None else resolve(MOUNT, project)
    body = rebuild(mount_features, HistoryResolver())
    for part in (plate, body):
        if part.error is not None:
            raise part.error
    placement = PLACEMENT["mount"]
    assert placement is not None
    return plate, place(body, value(placement, project, "placement"))


@dataclass(frozen=True)
class Axis:
    x: float
    y: float
    r: float


def full_turn(face: TopoDS_Shape) -> bool:
    """True when a cylindrical face goes all the way round: the hole lies
    inside its part and does not break out of a side."""
    u_min, u_max, _, _ = BRepTools.UVBounds_s(face)
    return abs((u_max - u_min) - 2 * math.pi) < 1e-6


def walls(part: Rebuild, prefix: str) -> tuple[list[Axis], list[str]]:
    """The axes of the holes ``<prefix>[i].wall``, and every hole that breaks out."""
    axes, problems = [], []
    names = [n for n in part.names.faces if n.startswith(f"{prefix}[") and n.endswith(".wall")]
    for name in sorted(names):
        faces = part.names.resolve(Ref(name, "all"), "measure")
        if len(faces) != 1 or not full_turn(faces[0]):
            problems.append(f"{name} breaks out of the part")
        axes.append(cylinder(part, name, faces[0]))
    return sorted(axes, key=lambda a: (round(a.x, 6), round(a.y, 6))), problems


def cylinder(part: Rebuild, name: str, face: TopoDS_Shape | None = None) -> Axis:
    if face is None:
        (face,) = part.names.resolve(Ref(name), "measure")
    surface = BRepAdaptor_Surface(face)
    assert surface.GetType() == GeomAbs_Cylinder, name
    c = surface.Cylinder()
    loc = c.Axis().Location()
    return Axis(loc.X(), loc.Y(), c.Radius())


def plane_z(part: Rebuild, name: str) -> float:
    faces = part.names.resolve(Ref(name, "all"), "measure")
    zs = set()
    for face in faces:
        surface = BRepAdaptor_Surface(face)
        assert surface.GetType() == GeomAbs_Plane, name
        zs.add(round(surface.Plane().Location().Z(), 9))
    assert len(zs) == 1, name
    return zs.pop()


def bbox_xy(shape: TopoDS_Shape) -> tuple[float, float, float, float]:
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    lo, hi = box.CornerMin(), box.CornerMax()  # Get() does not convert in OCP 8
    return lo.X(), lo.Y(), hi.X(), hi.Y()


def overlap_mm3(a: TopoDS_Shape, b: TopoDS_Shape) -> float:
    common = BRepAlgoAPI_Common(a, b)
    common.Build()
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(common.Shape(), props)
    return abs(props.Mass())


def line_up(plate: Rebuild, mount: Rebuild, project: Project) -> list[str]:
    """Everything that does not line up, measured on the placed geometry."""
    iface = project.interfaces["motor_mount"]
    fit = project.fit_mm[iface.fit]
    tol = 1e-6
    problems: list[str] = []

    screws, broken = walls(plate, "screws")
    problems += broken
    inserts, broken = walls(mount, "inserts")
    problems += broken
    if len(screws) != len(inserts):
        problems.append(f"{len(screws)} plate holes, {len(inserts)} mount holes")
    for s, i in zip(screws, inserts, strict=False):
        if math.hypot(s.x - i.x, s.y - i.y) > tol:
            problems.append(f"hole at ({s.x:.3f}, {s.y:.3f}) meets ({i.x:.3f}, {i.y:.3f})")
    if any(abs(2 * s.r - project.hole_d_mm[(iface.screw, "clearance")]) > tol for s in screws):
        problems.append("plate hole is not the clearance size")
    if any(abs(2 * i.r - project.hole_d_mm[(iface.screw, "heat_insert")]) > tol for i in inserts):
        problems.append("mount hole is not the insert size")

    socket, spigot = cylinder(plate, "socket.wall"), cylinder(mount, "spigot.side")
    if math.hypot(socket.x - spigot.x, socket.y - spigot.y) > tol:
        problems.append("spigot is off the socket axis")
    if abs((socket.r - spigot.r) - fit["radial"]) > tol:
        problems.append(f"radial gap {socket.r - spigot.r:.4f} mm, fit says {fit['radial']}")

    deck, seat = plane_z(plate, "base.top"), plane_z(mount, "body.bottom")
    if abs(deck - seat) > tol:
        problems.append(f"mount seat at z={seat:.3f}, deck at z={deck:.3f}")
    gap = plane_z(mount, "spigot.top") - plane_z(plate, "socket.floor")
    if abs(gap - fit["axial"]) > tol:
        problems.append(f"axial gap {gap:.4f} mm, fit says {fit['axial']}")

    assert plate.solid is not None and mount.solid is not None
    px0, py0, px1, py1 = bbox_xy(plate.solid)
    mx0, my0, mx1, my1 = bbox_xy(mount.solid)
    if mx0 < px0 - tol or my0 < py0 - tol or mx1 > px1 + tol or my1 > py1 + tol:
        problems.append("mount overhangs the plate")
    if overlap_mm3(plate.solid, mount.solid) > 1e-6:
        problems.append("parts overlap")
    return problems


# ---- Changes -------------------------------------------------------------------

BASELINE = Project(
    points_mm={"mount_origin": (20.0, 10.0)},
    planes_mm={"deck": 4.0},
    interfaces={
        "motor_mount": Interface(
            name="motor_mount",
            at_point="mount_origin",
            on_plane="deck",
            outline_mm=(40.0, 40.0),
            hole_layout="square",
            hole_pitch_mm=30.0,
            hole_count=4,
            screw="M3",
            locator_d_mm=22.0,
            locator_depth_mm=2.0,
            fit="slide",
        )
    },
)


def with_fit(project: Project, fit: str, key: str, mm: float) -> Project:
    table = {k: dict(v) for k, v in project.fit_mm.items()}
    table[fit][key] = mm
    return replace(project, fit_mm=table)


def with_hole(project: Project, screw: str, kind: str, mm: float) -> Project:
    return replace(project, hole_d_mm={**project.hole_d_mm, (screw, kind): mm})


def with_interface(project: Project, **changes: Any) -> Project:
    iface = replace(project.interfaces["motor_mount"], **changes)
    return replace(project, interfaces={"motor_mount": iface})


@dataclass(frozen=True)
class Change:
    key: str
    what: str
    project: Project
    changed: frozenset[str]


def changes() -> list[Change]:
    b = BASELINE
    moved = replace(b, points_mm={"mount_origin": (-25.0, 5.0)})
    thicker = replace(b, planes_mm={"deck": 6.0})
    every = with_interface(
        replace(b, points_mm={"mount_origin": (-25.0, 5.0)}, planes_mm={"deck": 6.0}),
        outline_mm=(46.0, 46.0),
        hole_layout="circle",
        hole_pitch_mm=34.0,
        hole_count=3,
        screw="M4",
        locator_d_mm=26.0,
        fit="loose",
    )
    iface = frozenset({"motor_mount"})
    return [
        Change("C0", "baseline", b, frozenset()),
        Change(
            "C1",
            "hole pitch 30 -> 34 mm, outline 40 -> 46 mm",
            with_interface(b, hole_pitch_mm=34.0, outline_mm=(46.0, 46.0)),
            iface,
        ),
        Change(
            "C2",
            "locator 22 -> 26 mm, fit slide -> loose",
            with_interface(b, locator_d_mm=26.0, fit="loose"),
            iface,
        ),
        Change(
            "C3",
            "4 holes on a square -> 3 on a 34 mm circle",
            with_interface(b, hole_layout="circle", hole_pitch_mm=34.0, hole_count=3),
            iface,
        ),
        Change("C4", "screws M3 -> M4", with_interface(b, screw="M4"), iface),
        Change(
            "C5",
            "interface moved on the skeleton",
            moved,
            frozenset({"skeleton.mount_origin"}),
        ),
        Change("C6", "deck plane 4 -> 6 mm", thicker, frozenset({"skeleton.deck"})),
        Change(
            "C7",
            "all of the above at once",
            every,
            frozenset({"motor_mount", "skeleton.mount_origin", "skeleton.deck"}),
        ),
        Change(
            "C8",
            "targets.lock: slide fit 0.15 -> 0.20 mm per side",
            with_fit(b, "slide", "radial", 0.20),
            frozenset({"targets.fit.slide.radial"}),
        ),
        Change(
            "C9",
            "targets.lock: M3 insert hole 4.0 -> 4.2 mm",
            with_hole(b, "M3", "heat_insert", 4.2),
            frozenset({"targets.hole.M3.heat_insert"}),
        ),
    ]


def main() -> int:
    copied = resolve(MOUNT, BASELINE)  # a mount whose numbers were copied by hand
    failures = 0
    print(f"{'change':6} {'what':44} {'affected':38} {'interface':10} copied numbers")
    for c in changes():
        plate, mount = build(c.project)
        problems = line_up(plate, mount, c.project)
        plate_c, mount_c = build(c.project, mount=copied)
        problems_c = line_up(plate_c, mount_c, c.project)
        reach = affected(set(c.changed), c.project)
        reach_text = f"geometry {reach['geometry']}, placement {reach['placement']}"
        verdict = "lines up" if not problems else f"FAILS: {problems[0]}"
        copied_text = "lines up" if not problems_c else f"drifts: {problems_c[0]}"
        print(f"{c.key:6} {c.what:44} {reach_text:38} {verdict:10} {copied_text}")
        failures += bool(problems)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
