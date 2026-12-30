---
name: run-tests
description: >-
  Build AI CAD Workbench and run its checks and tests without wasted runs: which layers a change
  needs, how to wait for them, where a failure shows, and what a cloud container or a Windows PC
  needs first. Use before any cargo, npm or pytest command here, for a red test, a full disk or a
  missing package.
---

# Build, check and test

`tools/run_tests.py` runs every layer (`--list` shows them). It stages the geometry worker's Python when the worker's files changed, and in a cloud container it sets what keeps the disk free.

## What to run

| When | Run |
| --- | --- |
| A fresh cloud container | `bash tools/cloud_setup.sh`, half a minute, once |
| While building | The one target the change touches: `cargo test --workspace --locked --test <target>` (with the geometry worker: "By hand" below), `cd ui && npx vitest run <file>`, `cd ui && npx playwright test <file>`, `cd workers && uv run --frozen pytest -q tests/<file>` |
| Before the pull request | `python3.12 tools/run_tests.py lint --quiet` and the layers the change touches |
| Before the merge, on the finished version | `python3.12 tools/run_tests.py commit --quiet`, once: 6 to 8 minutes with a warm `target/`. What to run if `main` moves after it: the ticket skill, "Merge" |

`cargo test --workspace` alone leaves out every test with the real worker: those are the kernel suites of `golden`, `crash`, `recovery`, `workflow` and `feedback`. The runner takes several layers at once, and `--kind rust,kernel,slicer,python,ui` narrows them.

## Waiting for a run

Each look at a running test sends the whole conversation again, and that is what makes a session expensive. So never loop over `sleep` and `grep`.

- Give one call the time it needs, up to 10 minutes: `--quiet` prints one line for each suite, and the end of the log of one that failed.
- A first build takes about 8 minutes: start it in the background, go on with other work, and wait to be told that it ended.
- After a failure, read `target/test-logs/<suite>.log` for `panicked`, `error` or `FAILED`, mend it, and run only that target again. A run that passed does not run again until a file changed.

## A red test

- Look for the cause before you call it slow or a flake: the timing tests found real faults of the app more than once. Never weaken or skip it.
- Red on `main` too: say so on the ticket.
- GitHub's runs can stop for a reason of their own, such as billing, so a local run decides. A red job is still read.

## By hand

- **cargo:** in a cloud container, `export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0` in every call. With other values cargo builds everything again, and with debug information the test programs fill the disk at about 50 GB: the linker then dies with "signal 7 [Bus error]". Delete `target/debug/incremental`, then `cargo clean -p` the workspace's crates. Two worktrees never share one target folder.
- **The worker's Python:** `python3.12 workers/stage_runtime.py --target x86_64-unknown-linux-gnu --out target/python-runtime`, then `ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3`, as an absolute path, since cargo runs tests in the crate's folder. Stage it again after a change in `workers/`. On Windows: `--target x86_64-pc-windows-msvc`, with `uv` from `workers/build-tools.txt`, and `target\python-runtime\python\python.exe`.
- **One target with the real worker:** `ACW_PYTHON=... cargo test --workspace --locked --test <target> -- --include-ignored`. Its tests are marked `#[ignore]`, so without the last word cargo runs none of them and still says "ok". `IGNORED` in `tools/run_tests.py` names these targets.
- **UI flows:** `ACW_CHROMIUM=/opt/pw-browsers/chromium npm run test:ui` in a cloud container. On Windows name an installed Chrome and add `-- --workers=2`: more windows at once time out while loading. A `vite preview` left on port 4173 makes the flows test an old build.
- **Slicer:** `ACW_SLICER` names Bambu Studio's or OrcaSlicer's program. Without it Linux downloads OrcaSlicer once to `target/slicer` (200 MB), and Windows leaves the suite out. PrusaSlicer from a Linux package: `ACW_PRUSA_SLICER=/usr/bin/prusa-slicer cargo test --workspace --test real_prusaslicer -- --ignored`.
- **Recorded files:** `ACW_UPDATE_GOLDEN=1` or `ACW_UPDATE_SCHEMAS=1` before the test writes them anew. Read the diff before you commit it.
- **The real keychain on Linux:** install `gnome-keyring` and `dbus`; under `dbus-run-session`, run `printf 'pw\n' | gnome-keyring-daemon --unlock --components=secrets`, then `cargo test -p acw-net --test system_keychain -- --ignored`.
- **The evaluation suite:** `cargo run -p acw-eval -- run --model reference` is free and takes about a minute (`eval/README.md`). A model that costs money runs only when the owner says so, each time.
