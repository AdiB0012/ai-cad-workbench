# Stable references: R0 spike

Tickets ACW-17 (references inside one part) and ACW-18 (references between two parts). Spike code only: never shipped, and not the worker's design.

ACW-17 asks the question of AD-06 (status "Confirm in R0"): do names given at creation and carried by the kernel's history keep features on the right faces after upstream edits? And do they fail loudly when they cannot?

ACW-18 asks whether two parts that meet at one interface still line up after the interface changes, without edits to either part (F-117 to F-119).

## Run it

From the repository root:

```bash
uv sync --frozen --project spike/references
```

```bash
uv run --frozen --project spike/references python spike/references/one_part.py
```

```bash
uv run --frozen --project spike/references python spike/references/two_parts.py
```

```bash
uv run --frozen --project spike/references pytest spike/references
```

`one_part.py` and `two_parts.py` print the outcome tables below. The tests pin them. Versions: build123d 0.13.0, OCP 8.0.1.1, Python 3.12, all locked in `uv.lock`.

## Files

| File | What it holds |
| --- | --- |
| `naming.py` | Names that follow the kernel's history, references, `REF_NOT_FOUND` and `REF_AMBIGUOUS` |
| `features.py` | Replays a small feature list through OCP, keeping each operation's history. Also two common alternatives, for comparison: names by face index and by geometric signature |
| `one_part.py` | The ACW-17 part, its eight upstream variants, and an oracle that knows where each reference should land |
| `test_one_part.py` | Pins the outcome table |
| `test_history_coverage.py` | History for the feature types `one_part.py` does not use: revolve, loft, sweep, chamfer, shell, mirror |
| `two_parts.py` | The ACW-18 plate and mount, their shared interface and skeleton, a stand-in for the core that resolves cross-part references, and the line-up measurements |
| `test_two_parts.py` | Pins the ACW-18 results |

## ACW-17: one part

The part is a 60 × 40 × 6 mm plate. Seven features follow the sketch:

- `boss`, on `base.top`;
- `h_top`, a through hole on `base.top`;
- `h_front`, a blind hole on `base.side[e_front]`;
- `round`, a fillet on `edge(base.top, base.side[e_right])`;
- `h_right`, a blind hole on the filleted `base.side[e_right]`;
- `ring`, a pattern of three holes on `boss.top`.

Each variant changes something upstream. Each is rebuilt with three ways of resolving references. The baseline V0 records the face index and the face signature (kind, normal, centre) of every reference. An oracle computes, from the variant's own sketch, a point and normal that the intended face must have.

| Variant | Upstream change | History names | Face index | Geometric signature |
| --- | --- | --- | --- | --- |
| V0 | Baseline | right | right | right |
| V1 | Sketch resized to 70 × 46 mm | right | right | right |
| V2 | Extrude height 6 → 10 mm | right | right | right |
| V3 | Corner chamfer adds a sketch edge | right | **wrong, silently**: the boss lands on another face | right |
| V4 | Same rectangle, loop drawn from another edge | right | **wrong, silently**: three references | right |
| V5 | A notch splits `e_front`; the left part keeps the id | right | **wrong**, then a kernel failure | **wrong, silently**: the front hole goes into the notch floor |
| V6 | `e_front` deleted and redrawn under a new id | `REF_NOT_FOUND` at `h_front` | right | right |
| V7 | A slot added upstream splits `base.top` in two | `REF_AMBIGUOUS` at `h_top` | **wrong**: a side face, then a kernel failure | **wrong**: the slot floor, then `INVALID_INPUT`, because the hole position lies off it |
| V7b | V7, and `h_top` accepts all fragments | right | wrong, as in V7 | wrong, as in V7 |

In V7 the signature picks the slot floor, 2 mm below `base.top`. Only the placement check stops it: every position must lie inside the face it was resolved on. Without that check, the through hole would still have been cut, a blind hole would have come out 2 mm too deep, and the rebuild would have reported success.

In V3 the face index of `base.top` points at the bottom face after the sketch gains an edge. The boss grows downwards from the bottom, the pattern follows it, and the rebuild reports success.

Every successful history rebuild leaves no face without a name. Names are identical whether the loop is drawn from one edge or another (V0 = V4). They also hold with and without `UnifySameDomain`, the face merge that build123d's `clean()` runs after every boolean.

## ACW-18: two parts, one interface

A 100 × 80 mm plate and a motor-mount block meet at one interface, `motor_mount` (D-14). The interface has:

- an outline;
- a hole pattern with a screw size;
- a locating spigot with a depth and a fit class;
- a fixed joint.

It sits on a skeleton point, `mount_origin`, and a skeleton plane, `deck` (D-13).

Neither part names the other. Each feature list names only its own faces, the skeleton and the interface, together with the part's side of it. The plate is the `base` side, the mount the `attached` side:

- **Plate:** clearance holes through `base.top`, and a socket for the spigot.
- **Mount:** its outline, a spigot on `body.bottom`, and heat-insert holes.

`resolve` stands in for the core. It turns each reference into a number for that side. Hole sizes and fit clearances come from the project's tables, which stand in for `targets.lock` (AD-13). Their values are placeholders: the test needs only that both sides read the same table.

A missing skeleton element, interface, hole size or fit class stops resolution with `REF_NOT_FOUND` at the feature that names it. A square hole layout with a count other than 4 is `INVALID_INPUT`.

Each change edits only the interface, the skeleton or a table. Both parts are rebuilt from the same feature lists, and the mount is placed by the skeleton. The script then measures the geometry:

- hole axes, and every hole wall going all the way round, so no hole breaks out of its part;
- the sizes against the tables;
- the spigot's axis and its radial and axial gaps;
- the seat on the deck, overhang, and overlap.

As a control, a second mount has the baseline numbers copied in by hand.

| Change | Edits | Parts it reaches, listed before it is applied | Interface-driven parts | Mount with copied numbers |
| --- | --- | --- | --- | --- |
| C1 | Hole pitch 30 → 34 mm, outline 40 → 46 mm | geometry: mount, plate; placement: mount | line up | holes miss |
| C2 | Locator 22 → 26 mm, fit slide → loose | geometry: mount, plate; placement: mount | line up | 2.3 mm radial gap |
| C3 | 4 holes on a square → 3 on a 34 mm circle | geometry: mount, plate; placement: mount | line up | 3 holes meet 4 |
| C4 | Screws M3 → M4 | geometry: mount, plate; placement: mount | line up | wrong insert hole |
| C5 | Interface moved on the skeleton | geometry: plate; placement: mount | line up | line up |
| C6 | Deck plane 4 → 6 mm | geometry: plate; placement: mount | line up | line up |
| C7 | All of the above at once | geometry: mount, plate; placement: mount | line up | 3 holes meet 4 |
| C8 | `targets.lock`: slide fit 0.15 → 0.20 mm per side | geometry: plate | line up | line up |
| C9 | `targets.lock`: M3 insert hole 4.0 → 4.2 mm | geometry: mount | line up | wrong insert hole |

The interface-driven parts line up after every change, and neither feature list was edited. The copied numbers drift wherever the interface's shape or a table row they need changes. They survive C5 and C6 because the mount's own geometry does not depend on where it sits, and C8 because only the plate's socket reads the fit clearance.

Each reference records the table rows it reads, so a table change lists only the side that reads the row (C8, C9). Within the interface itself the list works per whole interface: a change to the outline also lists the mount's placement, which the outline does not move. Dependencies per field would narrow it.

## History coverage

Every feature type of F-101 reports the history names need through OCP 8.0.1:

| Feature | What names it | Test |
| --- | --- | --- |
| Extrude, revolve, loft, sweep | `Generated(sketch edge)` gives the side face; `FirstShape` and `LastShape` give the caps | `one_part.py`, `test_history_coverage.py` |
| Boolean, hole | `Modified` and `IsDeleted` for both inputs, the tool included | `one_part.py` |
| Fillet, chamfer | `Generated(edge)` gives the new face; `Modified` gives the trimmed neighbours | both |
| Shell | `Generated(outer face)` gives the inner face; the removed face becomes the rim and keeps its name | `test_history_coverage.py` |
| Mirror, pattern | `Modified` on the transform gives each copied face | `test_history_coverage.py` |
| Hole pattern | Each instance is its own tool, named by its place in the pattern | `one_part.py` |
| Face merge (`clean`) | `History()` of `UnifySameDomain`; a merged face answers to every name of its parts | both |

build123d 0.13 records this history itself for booleans, `clean()`, fillet and chamfer (`ShapeHistory`). Its extrude, revolve, loft and sweep drop the builder, and with it the side-face names. The worker therefore has to call those OCP builders directly, or get the history added upstream.

## Recommended naming rules for Appendix B

These rules held in every variant. Appendix B (ACW-21) should take them, and AD-06 can move to Accepted once the owner agrees.

1. **Sketch edges have ids in the feature graph.** Tools keep an edge's id when it moves, changes length or is trimmed. When an edge is split, the original id stays on one piece and the new piece gets a new id; Appendix B has to say which piece keeps it. A deleted and redrawn edge gets a new id.
2. **A feature names its faces when it makes them, from the operation's own output.** Role names in the spike:
   - profile features: `<f>.side[<edge id>]`, plus the two caps (`top`/`bottom` for an extrude, `start`/`end` for the others);
   - holes: `<f>.wall` and `<f>.floor`;
   - pattern instances: `<f>[i].…`;
   - fillets and chamfers: `<f>.face`;
   - shells: `<f>.inner[<outer name>]`;
   - mirrored copies: `<f>[i]/<original name>`.

   Kernel order never appears in a name.
3. **Names follow history after every operation:** `Modified` moves a name to the trimmed face or to every fragment, `IsDeleted` removes it, and an untouched face keeps it. The face merge after booleans is an operation too.
4. **Edges have no names of their own.** An edge reference names the two faces it lies between: `edge(base.top, base.side[e_right])`.
5. **A reference says how many faces it expects:** `one` (the default) or `all`. If it finds none, that is `REF_NOT_FOUND`, naming the feature that removed the faces or saying that none made them. If it expects one and finds several, that is `REF_AMBIGUOUS`. A reference never falls back to the nearest face.
6. **The geometric signature never resolves a reference during a rebuild.** V5 shows it picks the wrong face silently. V6 shows where it helps: after a redraw, it can propose the new face as one of the fixes of guided recovery (F-214). The user then confirms the rebind.
7. **A position must lie inside the face it is placed on.** The right face is not enough: after an upstream edit a point can fall into a slot, into an earlier hole or off the face's edge. That is `INVALID_INPUT` at the feature, never a cut somewhere else. Pattern offsets use two axes in the face's plane.

## Recommended cross-part reference forms for Appendix B

These forms held in every ACW-18 change. Appendix B (ACW-21) should take them for F-117 to F-119.

1. **A feature may name only three kinds of things:**
   - its own part's faces, such as `body.bottom`;
   - a skeleton element, such as `skeleton.mount_origin` or `skeleton.deck`;
   - an interface item, such as `motor_mount.hole_points`, with the part's side of it (`base` or `attached`).

   Another part's faces are never named.
2. **An interface is one record** with its place on the skeleton (a point and a plane), an outline, an ordered hole pattern, a screw size, a locator with a fit class, and a joint kind.
3. **The core turns a side and an item into numbers from `acw-rules`.** The hole kind follows the side: clearance on the base, heat insert on the attached part. The socket is the locator plus twice the radial clearance, and the spigot is shorter than the socket by the axial gap. The worker only ever gets numbers.
4. **A part asks for an item in one of two frames:**
   - the interface's own frame, for the attached part, which the joint then places;
   - placed on the skeleton, for the base part.
5. **Pattern items keep the interface's order.** Hole `i` is `screws[i]` on one side and `inserts[i]` on the other, whatever order the kernel returns faces in.
6. **Each reference records what its value is computed from:** the interface, the skeleton elements and the `targets.lock` rows. A change can then list, before it is applied, which parts it rebuilds and which it only moves. A missing interface, item, skeleton element or table row is `REF_NOT_FOUND` at the feature that names it.

## Not covered

- Sketch-editor rules for keeping ids (F-108 is R2), and splines.
- Faces of B-spline surfaces, and parts with more than one body.
- Speed. The spike compares faces in O(n²) loops; the worker should use OCP's indexed shape maps.
- Joints that rotate, interfaces on curved faces, and a part with two interfaces.
- A component's mounting interface (F-119). It would take the same form, with the component as the attached side.
