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
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from OCP.GProp import GProp_GProps
from OCP.TopoDS import TopoDS_Shape

from features import Feature, HistoryResolver, Rebuild, place, rebuild
from naming import Ref, RefError

# ---- Tables: stand-ins for acw-rules ------------------------------------------
# Placeholder numbers, not calibrated data. The test only needs both sides to
# take them from the same place. The real ones come from acw-rules (AD-04) and
# the fit coupon (ACW-16).
HOLE_D_MM = {
    ("M3", "clearance"): 3.4,
    ("M3", "heat_insert"): 4.0,
    ("M4", "clearance"): 4.5,
    ("M4", "heat_insert"): 5.6,
}
FIT_MM = {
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
    """The number, point list or sketch a reference stands for."""
    if use.source == "skeleton":
        if use.item in project.planes_mm:
            return project.planes_mm[use.item]
        if use.item in project.points_mm:
            return project.points_mm[use.item]
        raise RefError("REF_NOT_FOUND", feature, use.name, "no such skeleton element")
    iface = project.interfaces.get(use.source)
    if iface is None:
        raise RefError("REF_NOT_FOUND", feature, use.name, "no such interface")
    ox, oy = project.points_mm[iface.at_point]
    shift = (ox, oy) if use.frame == "skeleton" else (0.0, 0.0)
    fit = FIT_MM[iface.fit]
    if use.item == "outline":
        return rect_loop(*iface.outline_mm)
    if use.item == "origin":
        return shift
    if use.item == "hole_points":
        return [(x + shift[0], y + shift[1]) for x, y in iface.hole_points()]
    if use.item == "hole_d":
        return HOLE_D_MM[(iface.screw, SIDE_HOLE_KIND[_side(use, feature)])]
    if use.item == "locator_d":
        grow = 2 * fit["radial"] if _side(use, feature) == "base" else 0.0
        return iface.locator_d_mm + grow
    if use.item == "locator_depth":
        return iface.locator_depth_mm
    if use.item == "spigot_height":
        return iface.locator_depth_mm - fit["axial"]
    if use.item == "placement":
        return Vector(ox, oy, project.planes_mm[iface.on_plane])
    raise RefError("REF_NOT_FOUND", feature, use.name, "the interface has no such item")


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
    """What a reference's value is computed from."""
    if use.source == "skeleton":
        return {f"skeleton.{use.item}"}
    iface = project.interfaces[use.source]
    found = {use.source}
    if use.frame == "skeleton" or use.item == "placement":
        found.add(f"skeleton.{iface.at_point}")
    if use.item == "placement":
        found.add(f"skeleton.{iface.on_plane}")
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


def cylinder(part: Rebuild, name: str) -> Axis:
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
    fit = FIT_MM[iface.fit]
    tol = 1e-6
    problems: list[str] = []

    screws = sorted(
        (
            cylinder(plate, n)
            for n in plate.names.faces
            if n.startswith("screws[") and n.endswith(".wall")
        ),
        key=lambda a: (round(a.x, 6), round(a.y, 6)),
    )
    inserts = sorted(
        (
            cylinder(mount, n)
            for n in mount.names.faces
            if n.startswith("inserts[") and n.endswith(".wall")
        ),
        key=lambda a: (round(a.x, 6), round(a.y, 6)),
    )
    if len(screws) != len(inserts):
        problems.append(f"{len(screws)} plate holes, {len(inserts)} mount holes")
    for s, i in zip(screws, inserts, strict=False):
        if math.hypot(s.x - i.x, s.y - i.y) > tol:
            problems.append(f"hole at ({s.x:.3f}, {s.y:.3f}) meets ({i.x:.3f}, {i.y:.3f})")
    if any(abs(2 * s.r - HOLE_D_MM[(iface.screw, "clearance")]) > tol for s in screws):
        problems.append("plate hole is not the clearance size")
    if any(abs(2 * i.r - HOLE_D_MM[(iface.screw, "heat_insert")]) > tol for i in inserts):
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
