# AI CAD Workbench

Desktop app where an AI agent builds parametric CAD models from plain language. The agent changes a model only through typed, validated tools, so every result can be manufactured. Release 1 targets FDM printing on a Bambu Lab P1. The reference project is a 1:7 RC Formula 1 car.

**Core rule:** the AI decides *what* to build; deterministic tools decide the exact numbers. Fits, wall thickness, gear mesh and layout values come from tools and data, never from a language model.

## Where things stand

Phase **R0 (spike)**. There is no application code yet. Read the relevant section before you design or build anything:

- `docs/pflichtenheft.md`: requirements with IDs (F, NF, D, UC, AC), priorities, releases R0 to R4
- `docs/architecture.md`: processes, crates, tool contract, worker API, decisions AD-01 to AD-12

Both are long. Search for the ID or heading you need instead of reading them whole.

## Stack

Rust core (Tauri 2, Tokio) · Svelte and TypeScript UI with Three.js · Python geometry worker (build123d on OpenCascade) over JSON-RPC 2.0 on stdio · TOML and JSON project files · SQLite library.

## Layout

Planned in `docs/architecture.md`, "Repository layout". Create directories when the work needs them.

```
crates/acw-*/   Rust workspace (app, agent, gateway, tools, core, rules, checks, print, workers, store, net, eval)
workers/        Python workers: acw_geometry (R1), acw_analysis and acw_sandbox (R3)
ui/             Svelte app
schemas/        generated JSON Schemas
eval/tasks/     agent evaluation tasks
golden/         reference projects for geometry golden tests
docs/           specification, architecture, appendices
```

## Commands

None yet. Add the build, test and lint commands here as soon as they exist.

## Rules

Topic rules live in `.claude/rules/`. Language and tool rules load when you work on matching files.
