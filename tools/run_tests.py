#!/usr/bin/env python3
"""Every test layer with one command (spec section 10, NF-23, ACW-75).

LAYERS below says what each layer runs; docs/architecture.md, "Tests", says
when CI runs it.

    python tools/run_tests.py --list        the layers, their suites and commands
    python tools/run_tests.py unit          one layer, or several
    python tools/run_tests.py commit        the layers CI runs on every commit
    python tools/run_tests.py release       every layer of a release
    python tools/run_tests.py release --check
                                            only the checks below, and whether
                                            any layer of the set is not built yet
    python tools/run_tests.py unit --quiet  one line for each suite; what a
                                            suite prints goes to target/test-logs/,
                                            and the end of it is shown when it fails

In a cloud container (CLAUDE_CODE_REMOTE) it sets what the container needs,
unless it is set: no debug information and no incremental builds, which would
fill the disk, and the installed browser for the UI flows.

Each suite has a kind: `rust` (cargo), `kernel` (cargo with the geometry
worker's Python), `slicer` (with that and a real slicer), `python` (the
worker's pytest, through uv), `ui` (npm in ui/) and `model` (with the worker's
Python and a real model, whose key it needs and whose use costs money).
`--kind rust,kernel` runs only those, as CI's jobs do; only the release's
evaluation job runs `model`. Kernel, slicer and model suites take the Python
that ACW_PYTHON names, or the runtime in target/python-runtime. It stages that
runtime with workers/stage_runtime.py when there is none, or when the worker's
code or locked packages changed since it was staged, as the installer would
ship them.

Slicer suites run the program that ACW_SLICER names: Bambu Studio's or
OrcaSlicer's, with the presets it ships beside it. Without one they download
OrcaSlicer on 64-bit Linux (tools/stage_slicer.py) and are left out elsewhere:
the unit layer slices with a stand-in on every system.

A layer that is not built yet is pending. A run of the release set fails on
one, and so does a run that names it, unless `--kind` narrows the run: then
the release workflow's gate checks the whole set.

Before anything runs, the layers are checked against the repository:

- A Rust test target falls to the unit layer unless a layer names it.
- A target with ignored tests must be in IGNORED, with what those tests
  need, and a kernel target must be in a layer that runs it with the worker.
  So no test is left out of every layer.
- Every target and pytest file a built layer names exists.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable, Optional, Sequence

import stage_slicer

ROOT = Path(__file__).resolve().parents[1]
WORKERS = ROOT / "workers"
UI = ROOT / "ui"
RUNTIME = ROOT / "target" / "python-runtime"
# Beside the staged runtime: what it was staged from (staged_from).
STAMP = "staged-from.txt"
# Set in the tests' environment once the worker's Python is checked.
PYTHON_SET = "ACW_TEST_PYTHON_CHECKED"
# Where --quiet puts what the suites print, and how much of it a failed suite
# shows: its last lines, each cut to a width.
LOGS = ROOT / "target" / "test-logs"
SHOWN_LINES, SHOWN_WIDTH = 60, 300
# What a cloud container needs. All test programs with debug information take
# over 80 GB and fill its disk, which the linker reports as "signal 7 [Bus
# error]"; without it they take 20 GB. CI sets the same on Linux (ci.yml).
CLOUD_ENV = {
    "CARGO_INCREMENTAL": "0",
    "CARGO_PROFILE_DEV_DEBUG": "0",
    "CARGO_PROFILE_TEST_DEBUG": "0",
}
CLOUD_CHROMIUM = Path("/opt/pw-browsers/chromium")

KINDS = ("rust", "kernel", "slicer", "python", "ui", "model")
# The kinds that run with the geometry worker's Python.
WITH_WORKER = ("kernel", "slicer", "model")
# What IGNORED says of tests that a layer runs with the worker, by the kind of
# the suite that runs them.
IN_LAYERS = ("kernel", "slicer")
COMMIT, RELEASE, WEEKLY = "commit", "release", "weekly"
# What each set holds, by the `when` of its layers.
SETS = {COMMIT: (COMMIT,), RELEASE: (COMMIT, RELEASE)}

# An ignored test: `#[ignore]`, or `#[cfg_attr(..., ignore)]`, which leaves
# it out on some systems or builds.
IGNORE_ATTR = re.compile(r"#!?\[\s*(?:cfg_attr\([^\]]*?,\s*)?ignore\b")
# The suite of the UI's flows in a browser.
UI_FLOWS = "ui-flows"

# Targets with ignored tests, by name, and what those tests need:
#   kernel  the geometry worker's Python; the layer that names the target
#           runs them with it.
#   slicer  the worker's Python and a slicer; the layer that names the target
#           runs them with both.
#   live    a real model and its key; the weekly live check runs them
#           (.github/workflows/live-models.yml, and the live layer below).
#   manual  something only a person can give; they run by hand (the run-tests
#           skill in .claude/skills/ says how).
IGNORED = {
    "rebuild": "kernel",
    "rebuild_time": "kernel",
    "assembly_time": "kernel",
    "real_prusaslicer": "manual",
    "coupon": "kernel",
    "joint_halves": "kernel",
    "print_checks": "kernel",
    "print_failures": "kernel",
    "print_fixes": "kernel",
    "optimize": "kernel",
    "ready_parts": "kernel",
    "mirrored_parts": "kernel",
    "component_swaps": "kernel",
    "split_parts": "kernel",
    "recovery": "kernel",
    "workflow": "kernel",
    "feedback": "kernel",
    "eval_tasks": "kernel",
    "in_the_app": "kernel",
    "stop": "kernel",
    "message_after_accept": "kernel",
    "placed_parts": "kernel",
    "linkages": "kernel",
    "motion_check": "kernel",
    "imported_files": "kernel",
    "traced_body": "kernel",
    "kept_versions": "kernel",
    "component_files": "kernel",
    "problem_report": "kernel",
    "shopping": "kernel",
    "outlines_and_gltf": "kernel",
    "build_plates": "kernel",
    "print_test_piece": "kernel",
    "print_time": "slicer",
    "live": "live",
    # Claude Code signed in with a Claude plan, or on this computer.
    "live_claude_code": "manual",
    # Changes the OS keychain of the user who runs it.
    "system_keychain": "manual",
}


@dataclass(frozen=True)
class Layer:
    """A level of spec section 10, "Other tests"."""

    name: str
    what: str
    when: str
    # Rust test targets, by name in any crate: their tests run here, and the
    # ignored ones too when IGNORED says they need the kernel.
    rust: tuple[str, ...] = ()
    # Rust test targets whose ignored tests alone run here; their other
    # tests stay in the unit layer.
    ignored: tuple[str, ...] = ()
    # Pytest files in workers/tests.
    python: tuple[str, ...] = ()
    # Further suites: (name, kind, folder, command).
    extra: tuple[tuple[str, str, Path, tuple[str, ...]], ...] = ()
    # The ticket that builds the layer. With `rust`, the layer is pending
    # only while no crate has one of its targets.
    pending: Optional[str] = None


# A red target keeps none of those after it from running.
CARGO_TEST = ("cargo", "test", "--workspace", "--locked", "--no-fail-fast")

LAYERS: tuple[Layer, ...] = (
    Layer(
        "lint",
        "Formatting, lints, the UI's type check, the Python lock file and the instructions for agents",
        COMMIT,
        extra=(
            ("rust-fmt", "rust", ROOT, ("cargo", "fmt", "--all", "--check")),
            (
                "rust-clippy",
                "rust",
                ROOT,
                ("cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"),
            ),
            ("python-lock", "python", WORKERS, ("uv", "lock", "--check")),
            # The instructions for agents: their size, and that what they name exists.
            ("agent-rules", "python", ROOT, (sys.executable, "tools/check_rules.py")),
            ("ui-check", "ui", UI, ("npm", "run", "check")),
        ),
    ),
    Layer(
        "unit",
        "Rules engine, expressions, schemas, migrations, tools, the UI's units: every target no other layer names",
        COMMIT,
        extra=(
            ("ui-unit", "ui", UI, ("npm", "test")),
            # This command's own tests.
            ("tools-unit", "python", ROOT, (sys.executable, "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py")),
        ),
    ),
    Layer(
        "contract",
        "Each provider adapter against recorded responses and stand-in servers",
        COMMIT,
        rust=("contract", "capabilities", "claude_code"),
    ),
    Layer(
        "golden",
        "Golden projects rebuild to the recorded solids, in the worker and through the core, placed parts are compared (F-112), imported files stand at their real size and a body stays on the lines traced on a blueprint (F-700), a kept version exports the same file again (F-114), every ready-made part prints over the whole range of its form, a mirrored part has the holes of its original (F-101), a part too big for its printer comes apart in pieces that fit (F-803), and at least eight of ten swaps of a component need no edit by hand (AC-07)",
        COMMIT,
        rust=("golden", "rebuild", "rebuild_time", "assembly_time", "coupon", "joint_halves", "print_checks", "print_fixes", "print_failures", "optimize", "placed_parts", "linkages", "motion_check", "imported_files", "traced_body", "kept_versions", "component_files", "ready_parts", "mirrored_parts", "split_parts", "component_swaps"),
        python=("test_golden.py", "test_references.py", "test_rebuild_time.py"),
    ),
    Layer(
        "crash",
        "Autosave, journal, worker restarts and stops: no committed edit is lost (NF-08), and a crash is in the problem report (F-121)",
        COMMIT,
        rust=("session", "transactions", "supervisor", "stop", "problem_report"),
    ),
    Layer(
        "recovery",
        "Planted failures each get a fix that rebuilds, or the last good state (AC-18)",
        COMMIT,
        rust=("recovery",),
    ),
    Layer(
        "workflow",
        "The Single part flow of spec section 2, a message beside running print checks (NF-05), what a part and a test piece take to print in a real slicer (F-510, F-513), the shopping list of a car (AC-09), its files for other programs (F-703), its parts on build plates (F-511) and the evaluation suite's tasks, with a scripted model and the real worker",
        COMMIT,
        rust=("workflow", "message_after_accept", "print_time", "shopping", "outlines_and_gltf", "build_plates", "eval_tasks", "in_the_app"),
    ),
    Layer(
        "ui",
        "The UI's flows in a browser against the mocked core",
        COMMIT,
        extra=((UI_FLOWS, "ui", UI, ("npm", "run", "test:ui")),),
    ),
    # Spec section 10 runs each flow "on the reference project, including
    # one round of fit feedback". The workflow and feedback targets run on
    # parts of their own, since the reference project's parts wait on ACW-14.
    Layer(
        "feedback",
        "The Print feedback flow of spec section 2, with one round of fit feedback (UC-09, F-904), and a test piece of a bearing's seat and of a joint (F-513)",
        COMMIT,
        rust=("feedback", "print_test_piece"),
    ),
    Layer(
        "secrets",
        "No secret in a tracked file, or in the files and logs of a session (NF-13)",
        COMMIT,
        rust=("secrets",),
    ),
    # Spec section 10 asks for injection, recovery and workflow tests every
    # release. They need no model, so they run on every commit.
    Layer(
        "injection",
        "Hostile text in imported files, datasheets and images triggers no tool (NF-12)",
        COMMIT,
        rust=("injection",),
    ),
    # Suites of kind `model`: the release's evaluation job gives them the key.
    # A run costs money (eval/README.md), so it stops at an amount. AC-02's
    # local model runs on the owner's computer, not here.
    Layer(
        "eval",
        "The agent evaluation suite with a frontier cloud model: at least 70% of its tasks pass (AC-01)",
        RELEASE,
        extra=(
            (
                "eval-anthropic",
                "model",
                ROOT,
                (
                    *("cargo", "run", "-p", "acw-eval", "--release", "--locked", "--", "run"),
                    *("--model", "anthropic:claude-sonnet-5-5", "--min-pass", "0.70", "--max-usd", "20"),
                ),
            ),
        ),
    ),
    Layer(
        "live",
        "The weekly live check: each real provider answers and calls a tool; needs their keys",
        WEEKLY,
        ignored=("live",),
    ),
)


@dataclass(frozen=True)
class Target:
    """A Rust integration test target."""

    name: str
    crate: str
    path: Path
    ignored: bool


@dataclass(frozen=True)
class Suite:
    layer: str
    name: str
    kind: str
    folder: Path
    commands: tuple[tuple[str, ...], ...]


@dataclass
class Result:
    layer: str
    suite: str
    status: str
    seconds: float = 0.0
    note: str = ""


@dataclass
class Repo:
    """What the checks and the commands read from the repository."""

    targets: list[Target]
    pytest_files: list[str]
    # Source files outside integration tests that hold ignored tests.
    ignored_elsewhere: list[Path] = field(default_factory=list)
    # False when the run reads no Rust targets: a run of Python or UI suites
    # alone needs no Rust toolchain.
    rust_read: bool = True

    def target_names(self) -> set[str]:
        return {t.name for t in self.targets}


def has_ignored(path: Path) -> bool:
    """Whether `path`, or the module folder a `main.rs` heads, has an ignored test."""
    files = sorted(path.parent.rglob("*.rs")) if path.name == "main.rs" else [path]
    return any(IGNORE_ATTR.search(f.read_text(encoding="utf-8")) for f in files)


def read_repo(rust: bool = True) -> Repo:
    """Reads the test targets with `cargo metadata`, unless `rust` is false,
    and the pytest files."""
    pytest_files = sorted(p.name for p in (WORKERS / "tests").glob("test_*.py"))
    if not rust:
        return Repo([], pytest_files, rust_read=False)
    out = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    targets = []
    for package in json.loads(out)["packages"]:
        for target in package["targets"]:
            if "test" in target["kind"]:
                path = Path(target["src_path"])
                targets.append(Target(target["name"], package["name"], path, has_ignored(path)))
    elsewhere = [
        f
        for f in sorted((ROOT / "crates").glob("*/src/**/*.rs"))
        if IGNORE_ATTR.search(f.read_text(encoding="utf-8"))
    ]
    return Repo(sorted(targets, key=lambda t: (t.name, t.crate)), pytest_files, elsewhere)


def is_pending(layer: Layer, repo: Repo) -> bool:
    if layer.pending is None:
        return False
    if not layer.rust:
        return True
    return not (set(layer.rust) & repo.target_names())


def check(layers: Sequence[Layer], repo: Repo) -> list[str]:
    """What is wrong with the layers for this repository; empty when nothing is."""
    problems = []
    claimed: dict[str, str] = {}
    for layer in layers:
        for name in layer.rust:
            if name in claimed:
                problems.append(f"layers {claimed[name]} and {layer.name} both name the test target {name}")
            claimed[name] = layer.name
    names = repo.target_names()
    for layer in layers:
        if layer.pending:
            # Another ticket adds this layer's targets; they may not all
            # exist yet.
            continue
        for name in (*layer.rust, *layer.ignored):
            if repo.rust_read and name not in names:
                problems.append(f"the {layer.name} layer names the test target {name}, which no crate has")
        for name in layer.python:
            if name not in repo.pytest_files:
                problems.append(f"the {layer.name} layer names workers/tests/{name}, which does not exist")
    for target in repo.targets:
        if not target.ignored:
            continue
        need = IGNORED.get(target.name)
        where = target.path.relative_to(ROOT).as_posix()
        if need is None:
            problems.append(
                f"{where} has ignored tests that no layer runs: add {target.name!r} to IGNORED in "
                "tools/run_tests.py, with what they need"
            )
        elif need in IN_LAYERS and target.name not in claimed:
            problems.append(f"{where} has {need} tests, but no layer names the target {target.name}")
        elif need == "live" and not any(target.name in layer.ignored for layer in layers):
            problems.append(f"{where} has live tests, but no layer runs the target {target.name}")
    if repo.rust_read:
        with_ignored = {t.name for t in repo.targets if t.ignored}
        for name in sorted(set(IGNORED) - with_ignored):
            problems.append(
                f"IGNORED in tools/run_tests.py names {name!r}, but no test target of that name has ignored "
                "tests: remove it"
            )
    for path in repo.ignored_elsewhere:
        problems.append(
            f"{path.relative_to(ROOT).as_posix()} has an ignored test outside an integration test target, "
            "where no layer can run it: move it to a file in the crate's tests/ folder"
        )
    return problems


def suites(layer: Layer, layers: Sequence[Layer], repo: Repo) -> list[Suite]:
    """The suites of `layer`, with their commands."""
    out = []
    names = repo.target_names()
    if layer.name == "unit":
        claimed = {n for other in layers for n in other.rust}
        mine = sorted(n for n in names if n not in claimed)
        test_args = [a for n in mine for a in ("--test", n)]
        out.append(
            Suite(
                layer.name,
                "rust-unit",
                "rust",
                ROOT,
                (
                    (*CARGO_TEST, "--lib", "--bins", *test_args),
                    (*CARGO_TEST, "--doc"),
                ),
            )
        )
        taken = {f for other in layers for f in other.python}
        ignores = [f"--ignore=tests/{f}" for f in sorted(taken)]
        out.append(
            Suite(layer.name, "python-unit", "python", WORKERS, (("uv", "run", "--frozen", "pytest", "-q", *ignores),))
        )
    present = [n for n in layer.rust if n in names]
    if present:
        test_args = tuple(a for n in present for a in ("--test", n))
        out.append(Suite(layer.name, f"rust-{layer.name}", "rust", ROOT, ((*CARGO_TEST, *test_args),)))
        with_ignored = {t.name for t in repo.targets if t.ignored}
        for kind in IN_LAYERS:
            mine = [n for n in present if IGNORED.get(n) == kind and n in with_ignored]
            if not mine:
                continue
            kind_args = tuple(a for n in mine for a in ("--test", n))
            out.append(
                Suite(
                    layer.name,
                    f"{kind}-{layer.name}",
                    kind,
                    ROOT,
                    # The tests print their times, such as NF-02's rebuild.
                    ((*CARGO_TEST, *kind_args, "--", "--ignored", "--nocapture"),),
                )
            )
    ignored = [n for n in layer.ignored if n in names]
    if ignored:
        test_args = tuple(a for n in ignored for a in ("--test", n))
        out.append(Suite(layer.name, f"rust-{layer.name}", "rust", ROOT, ((*CARGO_TEST, *test_args, "--", "--ignored"),)))
    if layer.python:
        files = tuple(f"tests/{f}" for f in layer.python)
        out.append(
            Suite(layer.name, f"python-{layer.name}", "python", WORKERS, (("uv", "run", "--frozen", "pytest", "-q", *files),))
        )
    for name, kind, folder, command in layer.extra:
        if name == UI_FLOWS and platform.system() == "Windows" and os.environ.get("ACW_CHROMIUM"):
            # With an installed Chrome, more than two windows at once time out
            # while loading.
            command = (*command, "--", "--workers=2")
        out.append(Suite(layer.name, name, kind, folder, (command,)))
    order = {"rust": 0, "python": 1, "ui": 2, "kernel": 3, "slicer": 4, "model": 5}
    return sorted(out, key=lambda s: order[s.kind])


def runtime_target() -> str:
    """The runtime.toml target of this computer."""
    machine = platform.machine().lower()
    if machine not in ("x86_64", "amd64"):
        raise SystemExit(f"workers/runtime.toml has no Python runtime for {machine}: set ACW_PYTHON")
    system = platform.system()
    if system == "Linux":
        return "x86_64-unknown-linux-gnu"
    if system == "Windows":
        return "x86_64-pc-windows-msvc"
    raise SystemExit(f"workers/runtime.toml has no Python runtime for {system}: set ACW_PYTHON")


def staged_from() -> str:
    """A hash of what a staged runtime is made from: the worker's code, its
    locked packages and the staging script. A runtime staged from other
    files is out of date."""
    files = sorted(
        [*(WORKERS / name for name in ("pyproject.toml", "uv.lock", "runtime.toml", "stage_runtime.py"))]
        + [f for f in (WORKERS / "acw_geometry").rglob("*") if f.is_file() and "__pycache__" not in f.parts]
    )
    digest = hashlib.sha256()
    for f in files:
        digest.update(f.relative_to(WORKERS).as_posix().encode())
        digest.update(b"\0")
        digest.update(f.read_bytes())
        digest.update(b"\0")
    return digest.hexdigest()


def worker_python() -> Path:
    """The geometry worker's Python: the one ACW_PYTHON names, or the staged
    runtime, staged again when the worker's files changed since."""
    if platform.system() == "Windows":
        staged = RUNTIME / "python" / "python.exe"
    else:
        staged = RUNTIME / "python" / "bin" / "python3"
    named = os.environ.get("ACW_PYTHON")
    if named:
        path = Path(named)
        # cargo test runs in each crate's folder, so a relative path is made
        # absolute here; a bare name stays a name the tests find on PATH.
        if path.parent != Path("."):
            path = path.absolute()
        if path.resolve() != staged.resolve():
            return path
    stamp = RUNTIME / STAMP
    wanted = staged_from()
    current = stamp.read_text(encoding="utf-8").strip() if stamp.exists() else ""
    if not staged.exists() or current != wanted:
        why = "none is staged" if not staged.exists() else "the worker's files changed since it was staged"
        command = [sys.executable, "workers/stage_runtime.py", "--target", runtime_target(), "--out", str(RUNTIME)]
        print(f"\n== staging the geometry worker's Python, since {why}: {' '.join(command)}", flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
        stamp.write_text(wanted + "\n", encoding="utf-8")
    return staged


def slicer_program() -> Optional[Path]:
    """The slicer the tests run: the one ACW_SLICER names, or the pinned one,
    downloaded once. None where neither is to be had."""
    named = os.environ.get("ACW_SLICER")
    if named:
        # cargo test runs in each crate's folder.
        return Path(named).absolute()
    return stage_slicer.stage() if stage_slicer.supported() else None


def program(argv: Sequence[str]) -> list[str]:
    """`argv` with its program found on PATH, so npm.cmd runs on Windows too."""
    found = shutil.which(argv[0])
    return [found or argv[0], *argv[1:]]


def for_this_computer(env: dict[str, str]) -> dict[str, str]:
    """`env`, in a cloud container with what CLOUD_ENV and the installed browser add."""
    if env.get("CLAUDE_CODE_REMOTE") != "true":
        return env
    added = dict(CLOUD_ENV)
    if CLOUD_CHROMIUM.exists():
        added["ACW_CHROMIUM"] = str(CLOUD_CHROMIUM)
    return {**added, **env}


def red_tests(lines: Sequence[str]) -> list[str]:
    """The red tests of every Rust target in the log `lines`, each with where it
    panicked and what it said."""
    names: list[str] = []
    listed: list[str] = []
    for line in lines:
        if line == "failures:":
            listed = []
        elif line.startswith("test result: FAILED"):
            names += listed
        elif re.fullmatch(r" {4}\S+", line):
            listed.append(line.strip())
    out = []
    for name in names:
        out.append(f"red: {name}")
        for line, reason in zip(lines, [*lines[1:], ""]):
            if line.startswith(f"thread '{name}'") and "panicked at " in line:
                out += [f"    {line.partition('panicked at ')[2]}", f"    {reason}"]
    return out


def run_to_log(command: Sequence[str], folder: Path, env: dict[str, str], log: Path) -> int:
    """Runs `command` with its output in `log`. When it fails, shows its red Rust
    tests, which may stand far from the end, and the end."""
    log.parent.mkdir(parents=True, exist_ok=True)
    with open(log, "wb") as out:
        code = subprocess.run(command, cwd=folder, env=env, stdout=out, stderr=subprocess.STDOUT).returncode
    if code != 0:
        lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
        for line in red_tests(lines):
            print(line[:SHOWN_WIDTH])
        print(f"The last {SHOWN_LINES} of {len(lines)} lines in {log}:")
        for line in lines[-SHOWN_LINES:]:
            print(line[:SHOWN_WIDTH])
    return code


def run_suite(suite: Suite, env: dict[str, str], quiet: bool = False) -> Result:
    started = time.monotonic()
    for number, command in enumerate(suite.commands):
        try:
            if quiet:
                log = LOGS / f"{suite.name}{f'-{number + 1}' if number else ''}.log"
                code = run_to_log(program(command), suite.folder, env, log)
            else:
                print(f"\n== {suite.layer} / {suite.name}: {' '.join(command)}", flush=True)
                code = subprocess.run(program(command), cwd=suite.folder, env=env).returncode
        except FileNotFoundError:
            return Result(suite.layer, suite.name, "failed", time.monotonic() - started, f"{command[0]} not found")
        if code != 0:
            return Result(suite.layer, suite.name, "failed", time.monotonic() - started, f"exit {code}")
    return Result(suite.layer, suite.name, "passed", time.monotonic() - started)


def pick(names: Iterable[str]) -> tuple[list[Layer], bool]:
    """The layers `names` asks for, and whether a set was among them."""
    by_name = {layer.name: layer for layer in LAYERS}
    picked: list[Layer] = []
    release = False
    for name in names:
        if name in SETS:
            release |= name == RELEASE
            picked += [layer for layer in LAYERS if layer.when in SETS[name]]
        elif name in by_name:
            picked.append(by_name[name])
        else:
            known = ", ".join([*SETS, *by_name])
            raise SystemExit(f"no layer or set named {name!r}; there are: {known}")
    unique = list(dict.fromkeys(picked))
    return unique, release


def pending_fails(layer: Layer, release: bool, explicit: set[str]) -> bool:
    """Whether a pending `layer` fails the run: in a release, or when named."""
    return release or layer.name in explicit


def summary(results: Sequence[Result]) -> str:
    lines = ["| Layer | Suite | Result | Time |", "| --- | --- | --- | --- |"]
    for r in results:
        result = f"{r.status} ({r.note})" if r.note else r.status
        lines.append(f"| {r.layer} | {r.suite} | {result} | {r.seconds:.0f} s |")
    return "\n".join(lines)


def list_layers(repo: Repo) -> None:
    for layer in LAYERS:
        state = f", pending: {layer.pending}" if is_pending(layer, repo) else ""
        print(f"{layer.name} ({layer.when}{state}): {layer.what}")
        if is_pending(layer, repo):
            continue
        for suite in suites(layer, LAYERS, repo):
            for command in suite.commands:
                print(f"  {suite.name} [{suite.kind}]: {' '.join(command)}")
    print(f"\nSets: commit = {', '.join(l.name for l in LAYERS if l.when in SETS[COMMIT])}")
    print(f"      release = {', '.join(l.name for l in LAYERS if l.when in SETS[RELEASE])}")


def prepare(suite: Suite, env: dict[str, str]) -> Optional[Result]:
    """Gets what `suite` needs: the UI's packages, or the worker's Python and
    a slicer in `env`. A result when the suite cannot run: failed, or left
    out where there is no slicer to run it with. Else None."""
    try:
        if suite.kind == "ui" and not (UI / "node_modules").is_dir():
            print("\n== installing the UI's packages: npm ci", flush=True)
            subprocess.run(program(("npm", "ci")), cwd=UI, check=True)
        if suite.kind == "slicer":
            slicer = slicer_program()
            if slicer is None:
                return Result(suite.layer, suite.name, "left out", note="ACW_SLICER names no slicer")
            env["ACW_SLICER"] = str(slicer)
        if suite.kind in WITH_WORKER and PYTHON_SET not in env:
            env["ACW_PYTHON"] = str(worker_python())
            env[PYTHON_SET] = "1"
    except (subprocess.CalledProcessError, OSError) as err:
        return Result(suite.layer, suite.name, "failed", note=f"could not prepare: {err}")
    return None


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("names", nargs="*", help="layers or sets: commit, release")
    parser.add_argument("--list", action="store_true", help="show the layers, their suites and commands")
    parser.add_argument("--kind", default="", help=f"run only suites of these kinds: {', '.join(KINDS)}")
    parser.add_argument("--skip", default="", help="suites to leave out, by name, such as rust-fmt")
    parser.add_argument("--check", action="store_true", help="run no suite: check the layers and pending ones")
    parser.add_argument("--quiet", action="store_true", help="what the suites print goes to target/test-logs/")
    args = parser.parse_args(argv)

    kinds = {k for k in args.kind.split(",") if k}
    if kinds - set(KINDS):
        parser.error(f"unknown kind: {', '.join(sorted(kinds - set(KINDS)))}")
    repo = read_repo(rust=not kinds or bool(kinds & {"rust", *IN_LAYERS}))
    problems = check(LAYERS, repo)
    if args.list:
        list_layers(repo)
    if problems:
        print("\nThe test layers do not match the repository:", file=sys.stderr)
        for problem in problems:
            print(f"- {problem}", file=sys.stderr)
        return 1
    if args.list:
        return 0
    if not args.names:
        parser.error("name a layer or a set, or use --list")

    skip = {s for s in args.skip.split(",") if s}
    layers, release = pick(args.names)
    explicit = {n for n in args.names if n not in SETS}

    results: list[Result] = []
    failed = False
    env = for_this_computer(dict(os.environ))
    for layer in layers:
        if is_pending(layer, repo):
            if kinds:
                # The release workflow's gate checks the whole set.
                continue
            fails = pending_fails(layer, release, explicit)
            failed |= fails
            note = f"{layer.pending} builds it" + ("; a release needs it" if fails else "")
            results.append(Result(layer.name, "-", "pending", note=note))
            continue
        if args.check:
            results.append(Result(layer.name, "-", "built"))
            continue
        for suite in suites(layer, LAYERS, repo):
            if (kinds and suite.kind not in kinds) or suite.name in skip:
                continue
            ready = prepare(suite, env)
            result = ready or run_suite(suite, env, args.quiet)
            if args.quiet:
                print(f"{result.layer} / {result.suite}: {result.status}, {result.seconds:.0f} s", flush=True)
            failed |= result.status == "failed"
            results.append(result)

    table = summary(results)
    print(f"\n{table}")
    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary and results:
        with open(step_summary, "a", encoding="utf-8") as f:
            f.write(f"### Test layers: {' '.join(args.names)}{' (' + args.kind + ')' if kinds else ''}\n\n{table}\n\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
