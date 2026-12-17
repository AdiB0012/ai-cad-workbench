# Stable references: R0 spike

Ticket ACW-17: references inside one part. Spike code only: never shipped, and not the worker's design.

The question is AD-06 (status "Confirm in R0"): do names given at creation and carried by the kernel's history keep features on the right faces after upstream edits? And do they fail loudly when they cannot?

## Run it

From the repository root:

```bash
uv sync --frozen --project spike/references
```

```bash
uv run --frozen --project spike/references python spike/references/one_part.py
```

```bash
uv run --frozen --project spike/references pytest spike/references
```

`one_part.py` prints the outcome table below. The tests pin it. Versions: build123d 0.13.0, OCP 8.0.1.1, Python 3.12, all locked in `uv.lock`.

## Files

| File | What it holds |
| --- | --- |
| `naming.py` | Names that follow the kernel's history, references, `REF_NOT_FOUND` and `REF_AMBIGUOUS` |
| `features.py` | Replays a small feature list through OCP, keeping each operation's history. Also two common alternatives, for comparison: names by face index and by geometric signature |
| `one_part.py` | The ACW-17 part, its eight upstream variants, and an oracle that knows where each reference should land |
| `test_one_part.py` | Pins the outcome table |
| `test_history_coverage.py` | History for the feature types `one_part.py` does not use: revolve, loft, sweep, chamfer, shell, mirror |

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

## Not covered

- Sketch-editor rules for keeping ids (F-108 is R2), and splines.
- Faces of B-spline surfaces, and parts with more than one body.
- Speed. The spike compares faces in O(n²) loops; the worker should use OCP's indexed shape maps.
- References between parts: ACW-18.
