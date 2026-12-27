---
paths:
  - "ui/**/*"
---

# UI (Svelte, TypeScript, Three.js)

The UI is a thin view: it renders the state the core pushes and sends commands back. It holds no model logic and no geometry. Details: `docs/architecture.md`, "UI architecture"; layout: spec section 7.

- Requests go to the core as Tauri commands (`invoke`). State arrives as events: `state:patch`, `agent:stream`, `checks:update`. Each part's lifecycle status travels in the parts slice of `state:patch`. Drop a patch older than the revision you hold; if a revision is missing in between, ask the core for a full snapshot.
- The UI never edits its own copy of the model. A slider drag or a field edit sends a tool call and waits for the patch (F-107, F-902).
- One Svelte store per slice, fed only by events.
- Meshes load from `mesh://<hash>` as binary buffers, never through JSON.
- Exact measurements come from the worker's `query`, not from the mesh (F-109).
- The chat sits beside the viewport, never on top of it.
- Every button and menu item is a registered action, so the Ctrl+K palette lists it (NF-20).
- No hard-coded user-facing strings. Every string comes from the message files; add the English and the German entry together (NF-19).
- The viewport holds 60 fps at 1 million triangles (NF-01): bodies share their meshes, lines too small to see are left out, bodies outside the picture are not drawn.
- UI flows are tested with Playwright against a mocked core in a browser. To see a change in the real app: the drive-app skill.
