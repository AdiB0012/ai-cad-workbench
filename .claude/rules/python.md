---
paths:
  - "workers/**/*"
  - "golden/**/*"
---

# Python workers

Worker API: `docs/architecture.md`, "Geometry worker, feature graph and stable references".

- Workers speak JSON-RPC 2.0 over stdio, and every message is length-prefixed. At start the worker sends Python's and the kernel's own output to a log file, so the protocol has the pipe to itself.
- A new method is an architecture change: `docs/architecture.md`, "Worker API (JSON-RPC 2.0 over stdio)".
- The worker replays what the core sends. It never resolves parameter expressions and never computes fits; it receives finished numbers.
- The worker keeps no model between calls. Every call carries the full feature list with its hashes, and cache keys include the worker build and the OCP version (AD-15).
- The worker never writes project files. It writes only to `.cache/` and returns handles. Meshes never travel inside JSON. Kept solids go to the app's own cache folder, never into a project (`docs/architecture.md`, "Kept solids").
- Rebuilds are deterministic: fixed tessellation tolerances, no time, no randomness, no dependence on set order.
- A feature declares its output faces by role (`extrude.top`, `hole.wall`) when it creates them. How names are matched after an edit follows AD-06 and Appendix B. Never refer to a face by index, and never fall back to the nearest face.
- Errors map to the fixed tool error codes and name the part and feature that failed.
- The Python version and all dependencies are pinned, with hashes (NF-14). The worker runs on the bundled Python without network access.
- Type hints on every public function. Tests use pytest; golden projects live in `golden/`.
