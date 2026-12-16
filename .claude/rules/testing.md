---
paths:
  - "crates/**/*"
  - "workers/**/*"
  - "ui/**/*"
  - "eval/**/*"
  - "golden/**/*"
---

# Testing

Test levels: spec section 10 and `docs/architecture.md`, "Tests".

- Every change comes with tests at the level that would catch its failure. Run the affected suites before calling the work done, and say which ones ran.
- Rules-engine functions (fits, materials, gear and layout math) are pure and fully unit-tested, edge values included.
- Geometry golden tests rebuild the projects in `golden/` and compare volume and size within 0.01% and face count exactly (NF-09). Don't widen the tolerance to get a test passing.
- Crash recovery is tested by killing the core and each worker in the middle of a transaction. Every committed edit is back after the restart (NF-08).
- Gateway adapters are tested against recorded responses. Recordings contain no keys and no account data.
- Recovery is tested with planted failures (failed fillet, failed boolean, broken reference). Each must get a working fix or a clean return to the last good state (AC-18).
- Never weaken, skip or delete a failing test to make a change pass. Fix the cause, or stop and report it.
- Performance targets (NF-01 to NF-07) are measured, not assumed. A change on a hot path reports the number.
