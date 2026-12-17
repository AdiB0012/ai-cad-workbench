"""ACW-17: stable references inside one part after upstream changes.

One plate, seven features, eight variants of its upstream sketch and feature
list. Each variant is rebuilt three times, resolving references by kernel
history (the rule under test), by face index and by geometric signature. An
oracle that knows the intended geometry checks every resolution.

Run from the repository root:

    uv run --frozen --project spike/references python spike/references/one_part.py

R0 spike code: never shipped.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass, field, replace
from typing import Any

from build123d import Edge, Face, GeomType, Vector

from features import (
    Feature,
    HistoryResolver,
    IndexResolver,
    Rebuild,
    Recording,
    RecordingResolver,
    Resolver,
    SignatureResolver,
    face_signature,
    rebuild,
)
from naming import EdgeRef, Ref

Loop = list[tuple[str, tuple[float, float]]]


@dataclass(frozen=True)
class Variant:
    """One upstream state of the part."""

    key: str
    change: str
    length_mm: float = 60.0  # along X
    width_mm: float = 40.0  # along Y
    height_mm: float = 6.0
    corner_chamfer_mm: float = 0.0  # cuts the corner between e_front and e_right
    notch_mm: tuple[float, float] = (0.0, 0.0)  # half-width, depth of a notch in e_front
    loop_start: int = 0  # which edge the sketch loop is drawn from
    front_id: str = "e_front"  # a redrawn edge gets a new id
    slot: bool = False  # add a slot across the top before the top hole
    top_hole_expect: str = "one"

    def loop(self) -> Loop:
        x, y = self.length_mm / 2, self.width_mm / 2
        c = self.corner_chamfer_mm
        n, d = self.notch_mm
        front: Loop
        if n:
            front = [
                (self.front_id, (-x, -y)),
                ("e_n1", (-n, -y)),
                ("e_n2", (-n, -y + d)),
                ("e_n3", (n, -y + d)),
                ("e_front_r", (n, -y)),
            ]
        else:
            front = [(self.front_id, (-x, -y))]
        corner: Loop = [("e_cf", (x - c, -y))] if c else []
        right_start = (x, -y + c)
        rest: Loop = [("e_right", right_start), ("e_back", (x, y)), ("e_left", (-x, y))]
        loop = front + corner + rest
        k = self.loop_start
        return loop[k:] + loop[:k]

    def segment(self, edge_id: str) -> tuple[Vector, Vector]:
        loop = self.loop()
        i = next(i for i, (eid, _) in enumerate(loop) if eid == edge_id)
        a, b = loop[i][1], loop[(i + 1) % len(loop)][1]
        return Vector(a[0], a[1], 0), Vector(b[0], b[1], 0)


BOSS_AT = (15.0, 0.0)
BOSS_H_MM = 5.0
TOP_HOLE_AT = (-20.0, 0.0)
FILLET_EDGE = EdgeRef(("base.top", "base.side[e_right]"))


def features(v: Variant) -> list[Feature]:
    fs: list[Feature] = [
        {"id": "base", "type": "extrude", "sketch": v.loop(), "height_mm": v.height_mm},
        {
            "id": "boss",
            "type": "boss",
            "on": Ref("base.top"),
            "at_mm": BOSS_AT,
            "d_mm": 16.0,
            "height_mm": BOSS_H_MM,
        },
        {
            "id": "h_top",
            "type": "hole",
            "on": Ref("base.top", v.top_hole_expect),  # type: ignore[arg-type]
            "at": TOP_HOLE_AT,
            "d_mm": 3.4,
            "depth_mm": "through",
        },
        {
            "id": "h_front",
            "type": "hole",
            "on": Ref("base.side[e_front]"),
            "at": "mid",
            "d_mm": 2.5,
            "depth_mm": 8.0,
        },
        {"id": "round", "type": "fillet", "edges": FILLET_EDGE, "r_mm": 1.5},
        {
            "id": "h_right",
            "type": "hole",
            "on": Ref("base.side[e_right]"),
            "at": "mid",
            "d_mm": 2.5,
            "depth_mm": 6.0,
        },
        {
            "id": "ring",
            "type": "hole_pattern",
            "on": Ref("boss.top"),
            "at": BOSS_AT,
            "radius_mm": 4.0,
            "count": 3,
            "d_mm": 2.0,
            "depth_mm": 3.0,
        },
    ]
    if v.slot:
        slot = {
            "id": "slot",
            "type": "slot",
            "on": Ref("base.top"),
            "from_mm": (-10.0, -v.width_mm),
            "to_mm": (-10.0, v.width_mm),
            "width_mm": 3.0,
            "depth_mm": 2.0,
        }
        fs.insert(2, slot)
    return fs


BASELINE = Variant("V0", "baseline: 60 x 40 x 6 mm plate")
VARIANTS = [
    BASELINE,
    Variant("V1", "sketch resized to 70 x 46 mm", length_mm=70, width_mm=46),
    Variant("V2", "extrude height 6 -> 10 mm", height_mm=10),
    Variant("V3", "corner chamfer adds a sketch edge before e_right", corner_chamfer_mm=8),
    Variant("V4", "same rectangle, loop drawn from another edge", loop_start=2),
    Variant("V5", "notch splits e_front; the left part keeps its id", notch_mm=(5, 4)),
    Variant("V6", "e_front deleted and redrawn (new id)", front_id="e_front_2"),
    Variant("V7", "slot added upstream splits base.top", slot=True),
]
V7_ALL = replace(
    VARIANTS[-1], key="V7b", change="V7, top hole accepts all fragments", top_hole_expect="all"
)


# ---- Oracle -----------------------------------------------------------------


@dataclass(frozen=True)
class Target:
    normal: Vector | None  # None for edges
    point: Vector  # a point that must lie on the intended face or edge


def target(v: Variant, feature: str, ref: str) -> Target:
    """Where the reference should land, from the variant's intended geometry."""
    h = v.height_mm
    up = Vector(0, 0, 1)
    if ref == "base.top":
        at = {"boss": BOSS_AT, "h_top": TOP_HOLE_AT, "slot": (-10.0, 0.0)}[feature]
        return Target(up, Vector(at[0], at[1], h))
    if ref == "boss.top":
        return Target(up, Vector(BOSS_AT[0], BOSS_AT[1], h + BOSS_H_MM))
    if ref == FILLET_EDGE.name:
        a, b = v.segment("e_right")
        return Target(None, (a + b) * 0.5 + Vector(0, 0, h))
    if ref.startswith("base.side["):
        edge_id = ref[len("base.side[") : -1]
        # The intent stays "the front edge", even where it was redrawn under a new id.
        a, b = v.segment(v.front_id if edge_id == "e_front" else edge_id)
        along = (b - a).normalized()
        outward = Vector(along.Y, -along.X, 0)
        return Target(outward, (a + b) * 0.5 + Vector(0, 0, h / 2))
    raise KeyError(ref)


def on_target(shapes: list[Any], t: Target) -> bool:
    if t.normal is None:
        return any(Edge(e).distance_to(t.point) < 1e-6 for e in shapes)
    for s in shapes:
        f = Face(s)
        if f.geom_type != GeomType.PLANE or (f.normal_at() - t.normal).length > 1e-6:
            return False
    return any(Face(s).distance_to(t.point) < 1e-6 for s in shapes)


# ---- Runs ---------------------------------------------------------------------


@dataclass
class Outcome:
    variant: Variant
    strategy: str
    result: Rebuild
    wrong: list[tuple[str, str]] = field(default_factory=list)  # (feature, ref)

    @property
    def verdict(self) -> str:
        err = self.result.error
        if self.wrong:
            feature, ref = self.wrong[0]
            if err is None:  # the rebuild went on and reported success
                return f"WRONG face, silently: {ref} in {feature}"
            return f"WRONG face: {ref} in {feature}, then {err.code} in {err.feature}"
        if err is not None:
            return f"{err.code} in {err.feature}"
        return "right"


def run(v: Variant, strategy: str, resolver: Resolver) -> Outcome:
    result = rebuild(features(v), resolver)
    out = Outcome(v, strategy, result)
    for r in result.resolutions:
        if not on_target(r.shapes, target(v, r.feature, r.ref)):
            out.wrong.append((r.feature, r.ref))
    return out


def record_baseline() -> Recording:
    recorder = RecordingResolver()
    rebuild(features(BASELINE), recorder)
    return recorder.recording


def run_all(variants: list[Variant] | None = None) -> list[Outcome]:
    recording = record_baseline()
    strategies: dict[str, Resolver] = {
        "history": HistoryResolver(),
        "index": IndexResolver(recording),
        "signature": SignatureResolver(recording),
    }
    return [
        run(v, name, r) for v in (variants or [*VARIANTS, V7_ALL]) for name, r in strategies.items()
    ]


def name_map(result: Rebuild) -> dict[str, list[tuple[float, ...]]]:
    """Each name with the rounded centres of its faces: comparable across runs."""
    return {
        name: sorted(tuple(round(c, 6) for c in face_signature(f).centre) for f in faces)
        for name, faces in sorted(result.names.faces.items())
    }


def main() -> int:
    outcomes = run_all()
    width = max(len(o.variant.change) for o in outcomes)
    col = {
        s: max(len(o.verdict) for o in outcomes if o.strategy == s) for s in ("history", "index")
    }
    print(
        f"{'variant':7} {'upstream change':{width}}  "
        f"{'history':{col['history']}}  {'index':{col['index']}}  signature"
    )
    by_variant: dict[str, dict[str, Outcome]] = {}
    for o in outcomes:
        by_variant.setdefault(o.variant.key, {})[o.strategy] = o
    for key, row in by_variant.items():
        v = row["history"].variant
        print(
            f"{key:7} {v.change:{width}}  {row['history'].verdict:{col['history']}}  "
            f"{row['index'].verdict:{col['index']}}  {row['signature'].verdict}"
        )
    print()
    for o in outcomes:
        if o.strategy == "history" and o.result.error is not None:
            print(f"{o.variant.key}: {o.result.error}")
    history_ok = [o for o in outcomes if o.strategy == "history" and o.result.error is None]
    for o in history_ok:
        unnamed = len(o.result.names.unnamed(o.result.solid))
        named = len(o.result.names.faces)
        print(f"{o.variant.key}: valid={o.result.valid} unnamed faces={unnamed} names={named}")
    silent = [o for o in outcomes if o.strategy == "history" and o.wrong]
    return 1 if silent else 0


if __name__ == "__main__":
    sys.exit(main())
