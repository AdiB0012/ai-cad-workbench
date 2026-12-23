# AI CAD Workbench

A desktop app where an AI agent builds parametric CAD models from plain language. The agent works only through real, validated modeling tools, so every result can be manufactured. Release 1 targets FDM 3D printing. The reference project is a 1:7 RC Formula 1 car built around off-the-shelf motors, wheels and electronics.

The core rule: **the AI decides what to build, and deterministic tools decide the exact numbers.** Fits, wall thickness, print orientation, gear mesh and layout values live in tools and data, not in the language model.

## Documents

- [Pflichtenheft (requirements specification)](docs/pflichtenheft.md): goals, use cases, requirements, release plan, acceptance criteria
- [System architecture](docs/architecture.md): processes, crates, tool contract, data and storage, decisions

## Build and run

You need Rust (rustup installs the version that `rust-toolchain.toml` pins) and Node.js 22. On Linux, also install the WebKitGTK packages from Tauri's [prerequisites](https://v2.tauri.app/start/prerequisites/). Windows 10 and 11 ship the WebView2 runtime the app needs.

Start the app in development mode:

```bash
npm --prefix ui ci
```

```bash
npm --prefix ui run tauri -- dev
```

Run the tests, one layer at a time or every layer CI runs on a commit (it needs Rust, Python 3.12 with `uv`, and Node):

```bash
python tools/run_tests.py --list
```

```bash
python tools/run_tests.py commit
```

Build the installers (Windows: NSIS; Linux: AppImage and .deb) into `target/release/bundle/`:

```bash
npm --prefix ui run tauri -- build
```

## Stack

- Rust core with Tauri 2 and Tokio
- Svelte and TypeScript UI with a Three.js viewport
- Python geometry worker with build123d on OpenCascade, over JSON-RPC
- Cloud models and local models (Ollama, LM Studio, llama.cpp, vLLM) through one gateway; works fully offline
- Bambu Lab P1 as the first target printer

## Licence

The app is under the [Apache License 2.0 with the Commons Clause](LICENSE). In short, and the file decides:

- You may use it for free, also at work.
- You may change it and share it, changed or not, if you pass this licence along.
- You may not sell it or a changed version of it, nor a service whose value comes entirely or substantially from it, such as hosting it or paid support for it.

Because of the last point the app is source-available, not open source as the [Open Source Initiative](https://opensource.org/osd) defines it.

The libraries it ships with keep their own licences. [NOTICE](NOTICE) names those that ask for more than a mention.
