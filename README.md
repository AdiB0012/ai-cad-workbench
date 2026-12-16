# AI CAD Workbench

A desktop app where an AI agent builds parametric CAD models from plain language. The agent works only through real, validated modeling tools, so every result can be manufactured. Release 1 targets FDM 3D printing. The reference project is a 1:7 RC Formula 1 car built around off-the-shelf motors, wheels and electronics.

The core rule: **the AI decides what to build, and deterministic tools decide the exact numbers.** Fits, wall thickness, print orientation, gear mesh and layout values live in tools and data, not in the language model.

## Status

Early planning, phase R0 (spike). There is no application code yet.

## Documents

- [Pflichtenheft (requirements specification)](docs/pflichtenheft.md): goals, use cases, requirements, release plan, acceptance criteria
- [System architecture](docs/architecture.md): processes, crates, tool contract, data and storage, decisions

## Planned stack

- Rust core with Tauri 2 and Tokio
- Svelte and TypeScript UI with a Three.js viewport
- Python geometry worker with build123d on OpenCascade, over JSON-RPC
- Cloud models and local models (Ollama, LM Studio, llama.cpp, vLLM) through one gateway; works fully offline
- Bambu Lab P1 as the first target printer

## Licence

Not chosen yet. Apache 2.0 is proposed and will be decided during R0. Until a licence file is added, all rights are reserved.
