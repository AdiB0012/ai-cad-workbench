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

Each suite has a kind: `rust` (cargo), `kernel` (cargo with the geometry
worker's Python), `python` (the worker's pytest, through uv) and `ui` (npm in
ui/). `--kind rust,kernel` runs only those, as CI's jobs do. A kernel suite
takes the Python that ACW_PYTHON names, or the staged runtime in
target/python-runtime, and stages one with workers/stage_runtime.py when
there is none.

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
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable, Optional, Sequence

ROOT = Path(__file__).resolve().parents[1]
WORKERS = ROOT / "workers"
UI = ROOT / "ui"
RUNTIME = ROOT / "target" / "python-runtime"

KINDS = ("rust", "kernel", "python", "ui")
COMMIT, RELEASE, WEEKLY = "commit", "release", "weekly"
# What each set holds, by the `when` of its layers.
SETS = {COMMIT: (COMMIT,), RELEASE: (COMMIT, RELEASE)}

# Targets with ignored tests, by name, and what those tests need:
#   kernel  the geometry worker's Python; the layer that names the target
#           runs them with it.
#   live    a real model and its key; the weekly live check runs them
#           (.github/workflows/live-models.yml, and the live layer below).
#   manual  something only a person can give; they run by hand (memory.md).
IGNORED = {
    "rebuild": "kernel",
    "coupon": "kernel",
    "recovery": "kernel",
    "workflow": "kernel",
    "injection": "kernel",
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
    # Arguments after `--` for its kernel tests.
    kernel_args: tuple[str, ...] = ()


CARGO_TEST = ("cargo", "test", "--workspace", "--locked")

LAYERS: tuple[Layer, ...] = (
    Layer(
        "lint",
        "Formatting, lints, the UI's type check and the Python lock file",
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
            ("ui-check", "ui", UI, ("npm", "run", "check")),
        ),
    ),
    Layer(
        "unit",
        "Rules engine, expressions, schemas, migrations, tools, the UI's units: every target no other layer names",
        COMMIT,
        extra=(("ui-unit", "ui", UI, ("npm", "test")),),
    ),
    Layer(
        "contract",
        "Each provider adapter against recorded responses and stand-in servers",
        COMMIT,
        rust=("contract", "capabilities", "claude_code"),
    ),
    Layer(
        "golden",
        "Golden projects rebuild to the recorded solids, in the worker and through the core",
        COMMIT,
        rust=("golden", "rebuild", "coupon"),
        python=("test_golden.py", "test_references.py", "test_rebuild_time.py"),
        # The rebuild time goes to CI's summary (NF-02).
        kernel_args=("--nocapture",),
    ),
    Layer(
        "crash",
        "Autosave, journal and worker restarts: no committed edit is lost (NF-08)",
        COMMIT,
        rust=("session", "transactions", "supervisor"),
    ),
    Layer(
        "recovery",
        "Planted failures each get a fix that rebuilds, or the last good state (AC-18)",
        COMMIT,
        rust=("recovery",),
    ),
    Layer(
        "workflow",
        "The flows of spec section 2 in this release, end to end with a scripted model",
        COMMIT,
        rust=("workflow",),
    ),
    Layer(
        "ui",
        "The UI's flows in a browser against the mocked core",
        COMMIT,
        extra=(("ui-flows", "ui", UI, ("npm", "run", "test:ui")),),
    ),
    Layer(
        "secrets",
        "No secret in a tracked file, or in the files and logs of a session (NF-13)",
        COMMIT,
        rust=("secrets",),
        pending="ACW-76",
    ),
    # Spec section 10 asks for injection, recovery and workflow tests every
    # release. They need no model, so they run on every commit.
    Layer(
        "injection",
        "Hostile text in imported files, datasheets and images triggers no tool (NF-12)",
        COMMIT,
        rust=("injection",),
        pending="ACW-76",
    ),
    Layer(
        "eval",
        "The agent evaluation suite against each configured model (AC-01, AC-02)",
        RELEASE,
        pending="ACW-74",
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

    def target_names(self) -> set[str]:
        return {t.name for t in self.targets}


def has_ignored(path: Path) -> bool:
    """Whether `path`, or the module folder a `main.rs` heads, has an ignored test."""
    files = sorted(path.parent.rglob("*.rs")) if path.name == "main.rs" else [path]
    return any("#[ignore" in f.read_text(encoding="utf-8") for f in files)


def read_repo() -> Repo:
    """Reads the test targets with `cargo metadata`, and the pytest files."""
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
        if "#[ignore" in f.read_text(encoding="utf-8")
    ]
    pytest_files = sorted(p.name for p in (WORKERS / "tests").glob("test_*.py"))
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
            if name not in names:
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
        elif need == "kernel" and target.name not in claimed:
            problems.append(f"{where} has kernel tests, but no layer names the target {target.name}")
        elif need == "live" and not any(target.name in layer.ignored for layer in layers):
            problems.append(f"{where} has live tests, but no layer runs the target {target.name}")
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
        kernel = [n for n in present if IGNORED.get(n) == "kernel"]
        if kernel:
            kernel_args = tuple(a for n in kernel for a in ("--test", n))
            out.append(
                Suite(
                    layer.name,
                    f"kernel-{layer.name}",
                    "kernel",
                    ROOT,
                    ((*CARGO_TEST, *kernel_args, "--", "--ignored", *layer.kernel_args),),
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
        out.append(Suite(layer.name, name, kind, folder, (command,)))
    order = {"rust": 0, "python": 1, "ui": 2, "kernel": 3}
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


def worker_python() -> Path:
    """The geometry worker's Python: ACW_PYTHON, the staged runtime, or one staged now."""
    named = os.environ.get("ACW_PYTHON")
    if named:
        return Path(named)
    if platform.system() == "Windows":
        staged = RUNTIME / "python" / "python.exe"
    else:
        staged = RUNTIME / "python" / "bin" / "python3"
    if not staged.exists():
        command = [sys.executable, "workers/stage_runtime.py", "--target", runtime_target(), "--out", str(RUNTIME)]
        print(f"\n== staging the geometry worker's Python: {' '.join(command)}", flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
    return staged


def program(argv: Sequence[str]) -> list[str]:
    """`argv` with its program found on PATH, so npm.cmd runs on Windows too."""
    found = shutil.which(argv[0])
    return [found or argv[0], *argv[1:]]


def run_suite(suite: Suite, env: dict[str, str]) -> Result:
    started = time.monotonic()
    for command in suite.commands:
        print(f"\n== {suite.layer} / {suite.name}: {' '.join(command)}", flush=True)
        try:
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


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("names", nargs="*", help="layers or sets: commit, release")
    parser.add_argument("--list", action="store_true", help="show the layers, their suites and commands")
    parser.add_argument("--kind", default="", help=f"run only suites of these kinds: {', '.join(KINDS)}")
    parser.add_argument("--skip", default="", help="suites to leave out, by name, such as rust-fmt")
    parser.add_argument("--check", action="store_true", help="run no suite: check the layers and pending ones")
    args = parser.parse_args(argv)

    repo = read_repo()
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

    kinds = {k for k in args.kind.split(",") if k}
    if kinds - set(KINDS):
        parser.error(f"unknown kind: {', '.join(sorted(kinds - set(KINDS)))}")
    skip = {s for s in args.skip.split(",") if s}
    layers, release = pick(args.names)
    explicit = {n for n in args.names if n not in SETS}

    results: list[Result] = []
    failed = False
    env = dict(os.environ)
    for layer in layers:
        if is_pending(layer, repo):
            fails = not kinds and (release or layer.name in explicit)
            failed |= fails
            results.append(Result(layer.name, "-", "pending", note=f"{layer.pending} builds it"))
            continue
        for suite in suites(layer, LAYERS, repo):
            if (kinds and suite.kind not in kinds) or suite.name in skip:
                continue
            if args.check:
                continue
            if suite.kind == "ui" and not (UI / "node_modules").is_dir():
                subprocess.run(program(("npm", "ci")), cwd=UI, check=True)
            if suite.kind == "kernel" and "ACW_PYTHON" not in env:
                env["ACW_PYTHON"] = str(worker_python())
            result = run_suite(suite, env)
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
