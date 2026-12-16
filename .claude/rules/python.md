---
paths:
  - "workers/**/*"
  - "golden/**/*"
---

# Python workers

Worker API: `docs/architecture.md`, "Geometry worker, feature graph and stable references".

- Workers speak JSON-RPC 2.0 over stdio. stdout carries only protocol messages; all logging goes to stderr.
- Methods: `rebuild_part`, `preview_change`, `query`, `check`, `export`, `health`, `shutdown`. A new method is an architecture change.
- The worker replays what the core sends. It never resolves parameter expressions and never computes fits; it receives finished numbers.
- The worker never writes project files. It writes only to `.cache/` (solids in `.cache/brep/`, meshes in `.cache/mesh/<hash>.bin`) and returns handles. Meshes never travel inside JSON.
- Rebuilds are deterministic: fixed tessellation tolerances, no time, no randomness, no dependence on set order.
- A feature declares its output faces by role (`extrude.top`, `hole.wall`) when it creates them, picked with build123d selectors on the faces that operation created. Never refer to a face by index.
- Errors map to the fixed tool error codes and name the part and feature that failed.
- The Python version and all dependencies are pinned, with hashes (NF-14). The worker runs on the bundled Python without network access.
- Type hints on every public function. Tests use pytest; golden projects live in `golden/`.
