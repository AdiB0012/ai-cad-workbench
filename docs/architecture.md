# AI CAD Workbench system architecture

Dec 16, 2026 · @Andrei Batrincea

## Purpose, drivers and constraints

This architecture turns Pflichtenheft v0.2 into a buildable system. A Rust core owns all state, typed tools are the only way to change a model, and geometry and analysis run in isolated worker processes. It covers R0 to R3; R4 items appear only where they need a hook.

### Drivers

| Driver | What it forces in the architecture | Source |
| --- | --- | --- |
| The AI decides what, tools decide the numbers | A typed tool registry and a rules engine; the language model never writes a dimension | Core rule, sections 1 and 4.5 |
| One command path | Hand edits, chat, scripts and MCP clients share one registry, one undo history and one log | F-201, F-902 |
| Reproducible geometry | A JSON feature graph as source of truth; rebuild with no clock or randomness | F-104, NF-09 |
| Crash isolation | Geometry, analysis and scripts run in separate processes | NF-08, architecture rule 3 |
| Offline and private | One egress-guarded network client, keychain secrets, no telemetry | F-304, NF-13, NF-16 |
| Stable references | Faces named at creation and checked after every rebuild | F-106, top risk in section 11 |
| One developer, 10–15 h a week | Few moving parts, no own kernel, no server | Sections 9 and 11 |

### Quality goals, in priority order

1. **Parts fit when printed.** Sizes, fits and clearances come from calibrated data and are checked before a result counts as done.
2. **Nothing is lost and there is always a way back.** Zero lost edits after a crash; every failure offers fixes and the last good state.
3. **The app stays responsive.** UI reacts within 100 ms; a 50-feature part rebuilds in under 2 s.
4. **The user stays in control.** Previews before changes, budgets per AI turn, and no print starts without a click.
5. **The geometry engine can be replaced.** A Rust worker can take over from Python later without touching the core or the project format.

### Constraints

- OpenCascade through build123d; no own geometry kernel.
- Single-user desktop app with no server; Windows and Linux in R1, macOS in R2.
- GPL and AGPL tools (slicers, Gmsh, CalculiX) run only as separate programs, never linked (NF-25).
- Current Bambu Lab firmware accepts outside jobs only through Bambu Connect or in Developer Mode.

## System context

*Diagram: A single-user desktop app: every outside link is optional or local (system context · one app, eight outside links)*

With a local model and file handoff, the app runs fully offline; cloud AI, Bambu Connect and MCP clients are opt-in (F-304).

| Link | Protocol | Release |
| --- | --- | --- |
| Cloud AI providers | HTTPS, each provider’s API | R1 |
| Local model runtimes | OpenAI-compatible HTTP on localhost | R1 |
| Slicers | Command line plus 3MF or STL | R1 open file, R2 metrics |
| Bambu Connect | `bambu-connect://import-file` | R2 |
| Printer over LAN | MQTT status and FTP upload in Developer Mode | R3 |
| MCP clients | MCP over stdio and local HTTP, per-session token | R3 |
| Project folder | TOML, JSON and JSON Lines on disk, git | R1 |
| OS keychain | Platform keychain API | R1 |

## Runtime processes

*Diagram: Only the Rust core holds state; every worker can crash and restart (runtime processes · 1 core, 4 kinds of worker)*

The UI and every worker can be restarted at any time, because the core holds the only copy of the project state.

| Process | Language | Lifetime | When it crashes | Release |
| --- | --- | --- | --- | --- |
| Rust core | Rust | Whole session | Next start replays the journal over the last saved files | R1 |
| Webview UI | TypeScript, Svelte | Whole session | View reloads and asks the core for the current state | R1 |
| Geometry worker | Python, pinned | Started on first use, kept warm | Supervisor restarts it and replays the last committed state | R1; a pool of workers in R2 |
| Slicer | OrcaSlicer or PrusaSlicer CLI | One job | Job fails with the slicer’s message | R1 open file, R2 metrics |
| Analysis worker | Python with Gmsh and CalculiX | On demand | Analysis fails and can be rerun | R3 |
| Script sandbox | Python, no network, temp folder only | One script run | Killed at its CPU, memory or time limit; the script feature fails | R3 |

The supervisor in the core sends a heartbeat to each worker, puts a time limit on every call and restarts a dead worker with back-off. A worker never writes project files; it writes only to `.cache/` and returns handles.

## Rust core components

*Diagram: Every entry point changes a part through one tool registry (Rust core · 12 crates in 3 layers)*

The UI, the agent and later MCP clients all reach parts through `acw-tools`. That single gate is what makes undo, the action log and the intent record work the same for every source of change (F-902).

| Crate | Responsibility | Requirements | Release |
| --- | --- | --- | --- |
| `acw-app` | Tauri shell; maps UI commands to tool calls and pushes state patches as events | F-107, F-109, NF-05 | R1 |
| `acw-agent` | Agent phases, context builder, per-turn budgets, stop button | F-203 to F-205, F-209, F-214 | R1 |
| `acw-gateway` | Provider adapters, capability detection, cost ledger, streaming | F-300 to F-309 | R1 |
| `acw-mcp` | MCP server exposing the tool registry; MCP client for outside servers | F-310, F-311, NF-15 | R3 |
| `acw-tools` | Tool registry, schema validation, risk policy, dispatch to executors, action log | F-201, F-202, F-213 | R1 |
| `acw-core` | Project state, transactions, undo and redo, journal, autosave, lifecycle status | F-104, F-105, F-115, F-900 | R1 |
| `acw-rules` | Fit tables, materials, hole and insert sizes; gear mesh and layout math from R2 | F-501 to F-503, F-410, F-411 | R1 |
| `acw-checks` | Runs checks after each rebuild and target change; stores results per part version and target | F-504, F-802, F-805 | R1 |
| `acw-print` | Manufacturing targets, 3MF handoff, slicer CLI, Bambu Connect, LAN in R3 | F-509, F-800, F-807, F-808 | R1 |
| `acw-workers` | Starts, watches and restarts worker processes; JSON-RPC client | NF-04, NF-08 | R1 |
| `acw-store` | Project files, schema migrations, SQLite library, file watcher | F-100, NF-22 | R1 |
| `acw-net` | The one HTTP client: loopback-only mode, connection log, keychain access | F-304, F-306, NF-17 | R1 |

`acw-eval` sits beside these as a headless entry point: it drives `acw-agent` and `acw-tools` for the evaluation suite without a UI.

## The life of an AI turn

*Diagram: Nothing reaches the saved model until the user accepts the preview (one AI turn · clarify, plan, act, verify, preview, commit)*

Every tool call inside the loop works on a copy; only Accept commits, as a single undo step. Dashed arrows are replies.

What the commit does, in order:

1. Writes the transaction to the journal and fsyncs it.
2. Applies the change set to the project state and bumps the revision.
3. Pushes one undo entry for the whole turn and appends the tool calls to the action log (F-105, F-213).
4. Stores the intent records the turn created (F-207).
5. Updates lifecycle status and marks earlier prints of changed parts as outdated (F-900, F-903).
6. Sends a state patch to the UI and schedules autosave (NF-10).

A hand edit takes the same path from step 1, without the model and without a preview: the user’s own click is the approval (F-902).

## Tool layer contract

A tool is a versioned, deterministic function from typed inputs and the current model to a proposed change plus measurements. Tools propose; only the transaction manager commits. A preview is simply a change set that has not been committed yet (F-205).

### Tool definition

Each tool is defined once in Rust. Its JSON Schema, its documentation and its MCP descriptor are generated from that definition (NF-24).

| Field | Purpose |
| --- | --- |
| `name@version`, e.g. `add_hole@1` | Stable id in the action log, MCP and the evaluation suite |
| `group` | modeling, query, component, manufacturing, analysis, export, project |
| `input` schema | Validated in Rust before dispatch; every length and angle carries its unit |
| `effect` | `read` (no change), `propose` (returns a change set), `io` (export, slicer, printer) |
| `risk` | `safe`, `confirm` (delete, overwrite, leave the project) or `never_ai` (start a print) |
| `executor` | rules engine in the core, geometry worker, analysis worker or an outside program |
| `result` schema | The measurements and warnings the agent must check against its plan |
| `errors` | The failure codes this tool can return, each with suggested fixes |

### Result shape

Every tool returns the same envelope. The values below are illustrative only.

```json
{
  "ok": true,
  "change": {
    "part": "motor_mount",
    "ops": [{ "add_feature": { "id": "f12", "type": "hole", "kind": "heat_insert", "size": "M3", "on": "motor_mount.top" } }]
  },
  "measure": { "hole_d_mm": 4.1, "hole_depth_mm": 5.7, "fit_source": "default:P1S/PETG" },
  "warnings": [{ "code": "FIT_UNCALIBRATED", "part": "motor_mount" }],
  "affected": ["motor_mount"]
}
```

### Error codes

| Code | Meaning | Recovery offered |
| --- | --- | --- |
| `INVALID_INPUT` | Schema, range or unit check failed before dispatch | Corrected input |
| `REF_NOT_FOUND`, `REF_AMBIGUOUS` | A named face or edge resolves to none or several | Re-pick the face, or remove the feature |
| `KERNEL_FAILED` | An OpenCascade operation failed at a named feature | Smaller value, other feature order, remove the feature |
| `CHECK_FAILED` | The rebuild worked but a size, clearance or print check failed | Fix suggestions or accept with a warning |
| `LIMIT_EXCEEDED` | A turn budget or a worker time limit was reached | Stop, or raise the limit |
| `WORKER_CRASHED` | The worker died; it restarts with the last committed state | Retry |
| `DENIED` | Policy refused the call, e.g. an AI asking to start a print | None; the user acts |

Every error names where it happened (part, feature, reference) and carries up to three fixes for guided recovery (F-214).

### Rules

1. Same inputs and same model give the same output (NF-09): no clock, no randomness, fixed tessellation tolerances.
2. Internal unit is the millimetre in double precision; values show to 0.01 mm (NF-21).
3. A released tool version never changes. A change is a new version, and old action logs replay through a migration (NF-22).
4. Models see only tools whose `risk` allows them; `never_ai` tools are not in any model’s tool list.
5. Appendix A, written in R0, fills the catalogue; R1 starts with about the 20 most-used tools.

## Geometry worker, feature graph and stable references

Each part is a JSON feature graph that the Python worker replays through build123d. Faces and edges get semantic names when a feature creates them, so later features can find them again after upstream edits.

### Feature graph

- A part holds an ordered list of features (D-03, D-04). Each feature has a type, inputs, named references and an intent id.
- Inputs are literals or parameter expressions. The core resolves expressions to numbers before it sends anything to the worker.
- The core keeps a dependency index (which features use which parameter or named face), so an edit marks only the affected features dirty.
- The build123d script in `parts/*.py` is generated from the graph as a read-only view. It is never parsed back.

### Rebuild pipeline

1. The core sends `rebuild_part` with the feature list, the resolved values and the hash of each feature’s inputs.
2. The worker finds the first feature whose input hash differs from its cache and replays from there.
3. Each feature’s resulting solid is cached under the hash of its inputs plus its parent’s hash.
4. After each feature, the naming step names the new faces and edges and maps existing names forward.
5. The reference check confirms that every name used further down resolves to exactly one entity. If not, the rebuild stops at that feature with `REF_NOT_FOUND` or `REF_AMBIGUOUS`.
6. The worker tessellates changed parts, writes the meshes to the content-addressed cache and returns handles, measurements and the name map.
7. The core runs the checks for the part’s manufacturing target and commits or rejects the transaction.

### Stable naming

- **Names come from intent, not indices.** A feature declares its output faces by role, e.g. `extrude.top`, `hole.wall`, `pocket.floor`, picked with build123d selectors on the faces that operation created.
- **Aliases for people and the AI.** `motor_mount.top` is an alias stored in the feature graph that points at a role name.
- **Matching after an edit.** First by creating feature and role; then, as a tie-breaker, by a geometric signature (surface type, normal and centroid in the feature’s own frame).
- **Failure is loud.** An unresolved name never falls back to the nearest face. It stops the rebuild and starts guided recovery.
- **Decided in R0.** The two reference tests (ACW-17, ACW-18) fix the final rules for Appendix B.

### Worker API (JSON-RPC 2.0 over stdio)

| Method | Purpose |
| --- | --- |
| `rebuild_part` | Replay a part from its first dirty feature |
| `preview_change` | Apply a change set to a copy and return meshes and measurements |
| `query` | Measure distances, bounding box, mass properties (F-600) |
| `check` | Printability checks against the target’s nozzle, material and volume (F-504, F-802) |
| `export` | STEP, STL and 3MF geometry (F-702) |
| `health`, `shutdown` | Heartbeat and clean stop for the supervisor |

### Caches and meshes

- Solids are cached in worker memory (bounded, least-recently-used) and in `.cache/brep/`, keyed by hash.
- Meshes go to `.cache/mesh/<hash>.bin` (positions, indices and a face id per triangle). JSON-RPC carries only the handle, which keeps messages small and makes repeat views free.
- From R3, a `script` feature runs its build123d code in the sandbox worker and must still declare its named output faces (F-116, F-210).

## Data and storage

The project folder on disk is the durable truth. The core holds one in-memory copy and changes it only in transactions, and each transaction is written to a journal before it is applied.

### Layers

- **Project folder** (section 5 of the spec): text files with stable key order and pretty-printing, so git diffs stay readable.
- **In-memory state** in the core: parameters, parts and their feature graphs, skeleton, interfaces, plan, print records and check results, under one revision number that goes up with every commit.
- **Transactions:** a tool’s change set is validated, applied to a copy, the affected parts rebuilt and checked, then committed as one undo step. One AI turn groups its tool calls into one transaction (F-105).
- **Journal:** an append-only, fsync’d write-ahead log in `.cache/journal/`. Autosave writes the project files every 60 s and after every AI turn, then trims the journal (NF-10). After a crash, the core replays the journal over the last saved files (NF-08).
- **Undo:** a stack of inverse change sets. Undo and redo are transactions too, so they land in the journal and the action log.
- **Library database:** SQLite in the user’s app-data folder for components, materials, printer profiles, fit tables, model capabilities and evaluation results. Fit tables are per printer and material, not per project; a check result records which fit-table version it used.

### Files

| File | Format | In git | Release |
| --- | --- | --- | --- |
| `project.toml`, `params.toml` | TOML | Yes | R1 |
| `parts/*.feat.json` | JSON, Appendix B schema | Yes | R1 |
| `parts/*.py` | Generated build123d script, read-only | Yes | R1 |
| `intent.jsonl`, `prints.jsonl` | JSON Lines | Yes | R1 |
| `checks/` | JSON, latest result per part and target | Yes | R1 |
| `logs/agent/` | JSON Lines, one file per session | Optional | R1 |
| `skeleton.json`, `interfaces.json`, `assembly.json`, `plan.json`, `components.lock` | JSON | Yes | R2 |
| `.cache/` | Meshes, solids, journal | No | R1 |

### Rules

- The core is the only writer. If files change on disk from outside (a git checkout, a hand edit), a file watcher notices and the app offers to reload.
- Every file carries `schema_version`. On open, the core backs the project up and runs ordered migrations (NF-22).
- Secrets never enter the folder or the library database. API keys and the printer access code live in the OS keychain (F-306, F-811).

## AI agent and model gateway

The agent is a state machine in the Rust core. It reaches models only through the gateway and changes the model only through tools. Every turn runs under a budget and ends in a question, a preview or a clean stop.

### Agent phases

The sequence diagram under “The life of an AI turn” shows these phases in one turn.

| Phase | What happens | Leaves to |
| --- | --- | --- |
| Clarify | Checks the request against the model summary for missing or conflicting dimensions; at most 3 questions, each with a default (F-203) | User answers, or Plan |
| Plan | Writes the plan card: parts, key dimensions, components, and the measurements that will prove success (F-204) | User edits or approves |
| Act | Calls tools one at a time; each result is compared with the plan | Verify, or Recover on an error |
| Verify | Runs the checks and compares measured values with the plan’s tolerances; bounded retries | Preview, or back to Act |
| Preview | Shows the uncommitted change set as a ghost with a list of changed parameters (F-205) | Accept commits; Reject discards |
| Recover | Says in plain words what failed and where; offers up to 3 previewed fixes and the last good state (F-214) | Preview, or Stop |

### Context builder

The model never sees raw geometry (F-307). Each call carries the tool rules, a compact summary (feature tree, parameters, components, open warnings), the selected named references (F-110), the plan and the recent tool results. The builder sizes this to the model’s context window from capability detection.

### Gateway

- One trait for all providers: a streaming `chat` call with messages, tools, images and usage, plus a `capabilities` call.
- R1 adapters: Anthropic Messages API, and one OpenAI-compatible adapter for OpenAI, OpenRouter, Ollama, LM Studio, llama.cpp server and vLLM (F-300).
- Capability detection probes each model and caches the result in the library database; every value can be overridden by hand (F-302).
- Cost: a user-editable price table times reported usage gives a ledger per turn, project and provider. Budgets warn first, then stop the turn (F-305).
- All requests go through the shared egress-guarded client in `acw-net`; in local-only mode it connects to loopback addresses only and logs every connection (F-304, NF-17).
- R3 adds native Gemini and Mistral adapters, routing per role with a fallback chain, and a JSON fallback for models without tool calling (F-301, F-303, F-308).

### Guardrails

- Per-turn limits on tool calls, wall time, tokens and cost; the stop button cancels the stream and the tool call in flight (F-209).
- Tools with `risk: confirm` pause for a user click; `never_ai` tools are not offered to any model.
- Text from imported files, datasheets and web pages enters the context only as quoted data inside tool results. It can never unlock a tool that leaves the project, spends money or changes settings (NF-12).

### Evaluation

The core runs headless for the evaluation suite: same agent, same tools, no UI. Results per model (pass rate, tool calls, tokens, cost, time) go to the library database and feed the model benchmark in R2 (F-312).

## Manufacturing, printer and part lifecycle

Manufacturing knowledge lives in the Rust rules engine and in data, never in the model. The lifecycle status is derived from the model, the checks and the print records; only Printed and Fit confirmed are set by the user (F-900).

*Diagram: Any geometry edit sends a part back to Modeled; fit feedback closes the loop (part lifecycle · 6 states, 2 loops back)*

A geometry edit on any later state returns the part to Modeled; a fit correction does the same for every part it touches.

### Rules engine (`acw-rules`)

- **Fit tables:** each built-in printer profile ships a default table per material, marked uncalibrated. Calibration stores press, sliding and loose clearances per printer and material (F-501).
- **Intent to numbers:** hole kinds, insert specs, bearing seats and pins turn into exact diameters and depths from the active fit table (F-503).
- **Materials:** density, strength, heat limit, shrinkage and minimum wall, user-editable (F-502).
- **Mechanisms, from R2:** gear centre distance from module and tooth counts plus backlash; layout checks for wheelbase, track width and ride height (F-410, F-411). Steering geometry follows in R3 (F-412).
- Pure functions with unit tests. The geometry worker receives finished numbers, never a fit rule.

### Checks and targets

- Every part has a manufacturing target: printer, nozzle, plate, material and fit table, from the project default or a per-part override (F-800).
- After each committed rebuild, `acw-checks` runs the live fit check against the usable volume (F-802) and the R1 printability checks: overhangs, minimum wall, smallest feature (F-504).
- A result is stored per part version and target, so changing the target re-runs everything and lists what changed (F-805).
- Parts built on an uncalibrated fit table carry a flag and update in one click after calibration.

### Printer paths

| Path | How it works | Release |
| --- | --- | --- |
| File handoff | Writes the 3MF with plates, orientation and material, then opens it in Bambu Studio or OrcaSlicer | R1 |
| Bambu Connect | Slices on the command line, then opens the job with `bambu-connect://import-file` | R2 |
| Direct LAN | Reads status and AMS filaments over MQTT, uploads over FTP, starts after the user clicks Start | R3 |

`start_print` is a `never_ai` tool. Only the print dialog, which shows plate preview, filament and nozzle, can call it (F-810).

## UI architecture

The Svelte UI is a thin view. It renders state the core pushes, sends commands back, and holds no model logic and no geometry.

### Talking to the core

- **Commands** (Tauri `invoke`) for requests: run a tool, accept or reject a preview, undo, send a chat message.
- **Events** for pushes: `state:patch` (JSON diffs tagged with the revision), `agent:stream` (tokens and tool-call trace), `checks:update`, `lifecycle:update`. The UI drops a patch older than the revision it holds.
- **Meshes** through a custom `mesh://<hash>` scheme served by the core straight from `.cache/mesh/`. Binary buffers load into Three.js without passing through JSON.

### State in the UI

One Svelte store per slice, each fed only by events: project tree with lifecycle status, parameters, selection, chat and plan card, checks, settings. A hand edit such as a slider drag sends a tool call; the UI never edits its own copy (F-107, F-902).

### Viewport

- **Picking:** the hit triangle gives a face id; the core turns it into a named reference such as `motor_mount.top`, which goes into the selection and the chat context (F-110).
- **Ghost preview:** the pending change set’s meshes are drawn see-through over the current model, beside the list of changed parameters (F-205).
- **Section view and measuring:** clipping planes in Three.js for the view; exact distances come from the worker’s `query`, not from the mesh (F-109).
- **Speed:** level of detail per part, frustum culling and instancing for repeated fasteners keep 60 fps at 1 million triangles (NF-01).
- **Fallback:** if a system webview is too slow, a native wgpu viewer can replace the viewport behind the same mesh and picking interface.

### Layout, modes and languages

- Four areas from section 7 of the spec: project tree, viewport, AI panel, issues and history.
- Mode tabs: Design and Print prep in R1; Assemble arrives with R2, Analyze with R3. A mode changes the toolbar and which checks run, never the data.
- Every toolbar button and menu item is a registered action, so the Ctrl+K command palette lists them all (NF-20).
- UI strings come from message files: English first, German from day one (NF-19).

## Security, reliability and performance

*Diagram: Every input and every outgoing call passes a checked gate (trust boundaries · 4 gates)*

Four gates guard the core: one for tool calls, one for imported text, one for scripts and one for the network. The injection test set checks the first two on every release (NF-12).

### Security and privacy

- API keys and the printer access code are read from the OS keychain at the moment of use; logs pass a redaction filter (NF-13).
- No telemetry by default; crash reports are opt-in (NF-16).
- Signed installers, with Rust and Python dependencies locked by hash (NF-14).
- The MCP server listens on localhost only and needs a per-session token (NF-15, R3).
- Before the user turns on Developer Mode, the app explains what it opens on the network (F-811).

### Reliability

- Write-ahead journal plus autosave every 60 s and after every AI turn: zero lost edits after a crash (NF-08, NF-10).
- The worker supervisor uses heartbeats, per-call time limits and restart with back-off; after a restart it replays the last committed state.
- Rebuilds are deterministic: fixed tolerances and no clock or randomness. Golden tests hold volume and size within 0.01% (NF-09).

### Performance budgets

| Path | Budget | How the architecture meets it |
| --- | --- | --- |
| UI response while work runs | < 100 ms | All heavy work off the UI thread; async IPC (NF-05) |
| Tool-call overhead | < 50 ms | Warm worker, small JSON, meshes passed by handle (NF-04) |
| Rebuild, part with up to 50 features | < 2 s | Replay from the first dirty feature with cached solids (NF-02) |
| Rebuild, 150-part assembly after one change | < 10 s | Only affected parts, spread across a worker pool (NF-03, R2) |
| Viewport, 1 million triangles | ≥ 60 fps | Level of detail, culling, instancing (NF-01) |
| Warm start until usable | < 5 s | Lazy worker start, cached meshes (NF-06) |

## Code organisation, build and test

One repository holds a Cargo workspace, a Python package for the workers and the Svelte app. Each layer has one test command, and CI runs them all on Windows and Linux.

### Repository layout

```
ai-cad-workbench/
  Cargo.toml              # workspace, Cargo.lock committed
  crates/
    acw-app/              # Tauri shell, IPC commands and events
    acw-agent/            # agent loop, context builder, guardrails
    acw-gateway/          # provider adapters, capabilities, cost ledger
    acw-mcp/              # MCP server and client (R3, rmcp)
    acw-tools/            # tool registry, schemas, dispatch, generated docs
    acw-core/             # project state, transactions, undo, journal
    acw-rules/            # fit tables, materials, hole, fit and gear math
    acw-checks/           # check orchestration and results
    acw-print/            # targets, slicer CLI, Bambu Connect, LAN (R3)
    acw-workers/          # process supervisor, JSON-RPC client
    acw-store/            # file formats, migrations, SQLite library
    acw-net/              # egress-guarded HTTP client, keychain, connection log
    acw-eval/             # headless evaluation runner
  workers/
    acw_geometry/         # build123d replay, naming, tessellation
    acw_analysis/         # Gmsh and CalculiX driver, SIMP optimizer (R3)
    acw_sandbox/          # restricted script runner (R3)
    pyproject.toml        # dependencies locked with hashes
  ui/                     # Svelte, TypeScript, Three.js
  schemas/                # generated JSON Schemas: tools, feature graph, files
  eval/tasks/             # evaluation tasks with hidden checks
  golden/                 # reference projects for geometry golden tests
```

### Build and packaging

- Tauri’s bundler makes the Windows installer and the Linux AppImage and .deb; macOS follows in R2.
- A pinned standalone Python with build123d and OCP ships inside the installer, so no system Python is needed. The supervisor starts the geometry worker lazily and keeps it warm (NF-06).
- Rust and Python dependencies are locked with hashes, and releases are signed (NF-14).
- A licence check in CI confirms that GPL and AGPL tools are only called as separate programs (NF-25).

### Tests

| Level | What it checks | Tool | When |
| --- | --- | --- | --- |
| Unit | Fit and material math, expressions, schemas, migrations | cargo test, pytest | Every commit |
| Geometry golden | Reference projects rebuild with equal volume, size and face count | pytest on `golden/` | Every commit |
| Gateway contract | Each adapter against recorded responses | cargo test | Every commit; live weekly |
| UI | Main flows in the real app | Playwright | Every commit |
| Injection, recovery, workflow | Hostile text, planted failures, end-to-end flows | acw-eval scenarios | Every release |
| Agent evaluation | 20 tasks in R1, 60 by R3, per configured model | acw-eval | Nightly and before each release |
| Physical | Fit coupon, motor mount, bearing seat; split joint and gear mesh from R2 | Owner’s P1 | Every release |

## Evolution by release

The architecture is built once in R1 and then extended, never rewritten. Each later release adds crates, tools and workers behind the same tool registry, worker protocol and project format.

*Diagram: Each release adds modules behind the same registry and protocol (architecture by release · R0 to R3, 4 gates)*

Months count from the start in December 2026; all estimates are redone at each gate from logged hours.

### Hooks R1 must leave for later

- **Feature graph:** cross-part references (F-119) are a reserved reference form in the R1 schema, so R2 adds skeleton and interfaces without a format break.
- **Workers:** the supervisor manages a list of workers from day one, so the R2 pool and the R3 analysis worker and sandbox are configuration, not new code paths.
- **Tools:** `risk` and `effect` already exist in R1, so printer tools and MCP exposure in R3 need no new policy layer.
- **Network:** every request already goes through `acw-net`, so Bambu Connect and LAN connections inherit local-only mode and the connection log.

### Path to more Rust

The geometry worker sits behind the same JSON-RPC interface as every other worker. Once the Rust bindings for OpenCascade mature, a Rust worker can replace the Python one without changes to the core, the tools or the project format. Doing this from the start would add an estimated 2–3 months.

## Decisions and open questions

Twelve decisions shape this architecture. Three take the spec as given, six are proposed here, and three wait for the R0 spike.

| ID | Decision | Reason | Status |
| --- | --- | --- | --- |
| AD-01 | The Rust core owns all state; the UI and workers hold none | One writer keeps undo, journal and recovery simple | Proposed |
| AD-02 | The JSON feature graph is the source of truth; the build123d script is generated from it | Tools can validate and edit structured data safely | From spec |
| AD-03 | Geometry runs in a Python build123d worker over JSON-RPC on stdio | Most complete open CAD API; the worker can be swapped later | From spec |
| AD-04 | Fit and mechanism math lives in a Rust rules engine, not in the worker | Numbers are computed and unit-tested once, before any geometry | Proposed |
| AD-05 | Meshes travel through a content-addressed cache and a `mesh://` scheme, not JSON | Keeps JSON-RPC small and makes repeat views free | Proposed |
| AD-06 | Faces are named by role at creation, with a geometric tie-breaker; never by index | Stable references are the top project risk | Confirm in R0 |
| AD-07 | Own thin model gateway with two adapters in R1 | No lock-in to an agent framework; cloud and local alike | From spec |
| AD-08 | One egress-guarded network client for every outgoing connection | Makes local-only mode provable with one log | Proposed |
| AD-09 | Tauri 2, Svelte and Three.js; egui and wgpu as fallback | Mature 3D viewer and fast UI work | Confirm in R0 |
| AD-10 | Write-ahead journal plus autosave | Zero lost edits after any crash (NF-08) | Proposed |
| AD-11 | planegcs from FreeCAD as the 2D constraint solver | LGPL and proven; no solver written in-house | Confirm in R0 |
| AD-12 | A pool of geometry workers from R2 rebuilds independent parts in parallel | Meets 10 s for a 150-part assembly (NF-03) | Proposed |

### Open questions

- Which naming rules survive the R0 reference tests, and do role names alone cover fillets and patterns?
- Is the cache-file path for meshes fast enough on Windows for a 1-million-triangle part, or do meshes need binary frames on stdio?
- Is the owner’s printer a P1P or a P1S, and is an AMS attached? This decides material routing (F-806).
- Does the planegcs port’s licence allow shipping inside an Apache 2.0 app?
- How much of the verify step should be fixed code in the core rather than left to the model? The evaluation suite will show.
