# Fit-test coupon: R0 spike

Ticket ACW-16. Spike code only: never shipped. In R1 the calibration wizard prints its own coupon (F-501), with the same steps and the same peg. Print that one: here the peg and the key share a base, so the key goes only into the slots at the plate's ends, and the peg only with the piece turned a quarter (ACW-225).

The coupon measures which clearance gives a press, a sliding and a loose fit on your printer, per material, and how much its holes shrink. The steps are the test's design, not fit data.

## What it is

- **Plate:** 104 × 40 × 4 mm. One row of round holes and one row of slots, eight columns. Each column is one clearance step, engraved between the rows in hundredths of a millimetre per side: `00`, `05`, `10`, `15`, `20`, `25`, `30` and `40`.
- **Peg piece:** one round peg (6 mm) and one rectangular key (6 mm wide), both at the nominal size. Their tips are chamfered to ease them in; the shank below is what fits.

A step's hole is the peg plus twice the step, and its slot is the key plus twice the step. The tests check every step on the built geometry.

## Make the files

From the repository root:

```bash
uv sync --frozen --project spike/fit-coupon
```

```bash
uv run --frozen --project spike/fit-coupon python spike/fit-coupon/coupon.py
```

This writes `spike/fit-coupon/out/`, which git ignores:

- `fit_coupon.3mf`, with both pieces laid out apart on the plate;
- an STL and a STEP file for each piece.

The 3MF and the STL files are the same on every run.

```bash
uv run --frozen --project spike/fit-coupon pytest spike/fit-coupon
```

## Print and test

1. Print both pieces flat, labels up, in the material you want to calibrate. Use the slicer profile you print parts with, because the fit depends on it.
2. Test from the top of the plate. The first layer can flare out and make the bottom tighter.
3. Push the peg into every hole and the key into every slot. Put each step in one class:
   - **no fit:** it does not go in;
   - **press:** it goes in with force and holds;
   - **sliding:** it moves by hand with no play;
   - **loose:** it drops in and rattles.
4. Push a 6 mm steel pin, such as a drill shank or a dowel pin, into every hole too, and class each step the same way. The smallest step where it slides with no play is the hole shrink: how much a printed hole comes out smaller than designed. Heat-insert holes use it (F-501).

## Record the result

Copy this into a comment on ACW-16, one per material:

```
Material, brand and colour:
Printer, nozzle, plate:
Slicer and profile, layer height:

Step (mm per side)   | 00 | 05 | 10 | 15 | 20 | 25 | 30 | 40
Hole + printed peg   |    |    |    |    |    |    |    |
Slot + printed key   |    |    |    |    |    |    |    |
Hole + 6 mm steel    |    |    |    |    |    |    |    |

Press: smallest step that goes in with force and holds:
Sliding: smallest step that moves by hand with no play:
Loose: smallest step that rattles:
Hole shrink: smallest step where the steel pin slides with no play:
```

The four steps per material become the first real fit table, and a check on the default tables (F-501).

## Versions

build123d 0.13.0 (Apache 2.0), OCP 8.0.1.1 and pytest 9.2.0 (MIT), locked with hashes in `uv.lock`, on Python 3.12.
