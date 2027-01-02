"""Tests of tools/run_tests.py: its checks, its suites and when a pending
layer fails a run. They read no repository and run no suite:
`python -m unittest discover -s tools -p "test_*.py"`, or the unit layer."""

from __future__ import annotations

import contextlib
import io
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import run_tests
from run_tests import COMMIT, RELEASE, Layer, Repo, Target

ROOT = run_tests.ROOT


def target(name: str, ignored: bool = False, crate: str = "acw-app") -> Target:
    return Target(name, crate, ROOT / "crates" / crate / "tests" / f"{name}.rs", ignored)


def repo(*targets: Target, pytest_files: tuple[str, ...] = ("test_golden.py", "test_mesh.py")) -> Repo:
    return Repo(list(targets), list(pytest_files))


LAYERS = (
    Layer("unit", "units", COMMIT),
    Layer("golden", "golden", COMMIT, rust=("golden", "rebuild"), python=("test_golden.py",)),
    Layer("injection", "injection", COMMIT, rust=("injection",), pending="ACW-76"),
    Layer("eval", "eval", RELEASE, pending="ACW-74"),
    Layer("live", "live", "weekly", ignored=("live",)),
)
# What the targets of these tests need, in place of the repository's own.
FAKE_IGNORED = {"rebuild": "kernel", "live": "live"}


class FakeIgnored(unittest.TestCase):
    def setUp(self) -> None:
        patch = mock.patch.dict(run_tests.IGNORED, FAKE_IGNORED, clear=True)
        patch.start()
        self.addCleanup(patch.stop)


class Check(FakeIgnored):
    def test_the_layers_fit_a_repository_that_has_what_they_name(self) -> None:
        found = repo(target("golden"), target("rebuild", ignored=True), target("live", ignored=True))
        self.assertEqual(run_tests.check(LAYERS, found), [])

    def test_ignored_tests_that_no_layer_runs_stop_the_run(self) -> None:
        found = repo(
            target("golden"), target("rebuild", ignored=True), target("live", ignored=True), target("orphan", ignored=True)
        )
        problems = run_tests.check(LAYERS, found)
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("crates/acw-app/tests/orphan.rs has ignored tests that no layer runs", problems[0])

    def test_kernel_tests_need_a_layer_that_names_their_target(self) -> None:
        layers = (Layer("golden", "golden", COMMIT, rust=("golden",)), LAYERS[-1])
        found = repo(target("golden"), target("rebuild", ignored=True), target("live", ignored=True))
        problems = run_tests.check(layers, found)
        self.assertEqual(problems, ["crates/acw-app/tests/rebuild.rs has kernel tests, but no layer names the target rebuild"])

    def test_live_tests_need_the_layer_that_runs_them(self) -> None:
        layers = LAYERS[:2]
        found = repo(target("golden"), target("rebuild", ignored=True), target("live", ignored=True))
        problems = run_tests.check(layers, found)
        self.assertEqual(problems, ["crates/acw-app/tests/live.rs has live tests, but no layer runs the target live"])

    def test_a_built_layer_names_only_what_exists(self) -> None:
        found = repo(target("golden"), pytest_files=())
        problems = run_tests.check(LAYERS, found)
        self.assertIn("the golden layer names the test target rebuild, which no crate has", problems)
        self.assertIn("the golden layer names workers/tests/test_golden.py, which does not exist", problems)
        self.assertIn("the live layer names the test target live, which no crate has", problems)

    def test_a_pending_layer_may_name_targets_that_do_not_exist_yet(self) -> None:
        found = repo(target("golden"), target("rebuild"), target("live"))
        self.assertFalse(any("injection" in p for p in run_tests.check(LAYERS, found)))

    def test_two_layers_cannot_name_one_target(self) -> None:
        layers = (*LAYERS, Layer("crash", "crash", COMMIT, rust=("rebuild",)))
        found = repo(target("golden"), target("rebuild"), target("live"))
        self.assertIn(
            "layers golden and crash both name the test target rebuild", run_tests.check(layers, found)
        )

    def test_an_ignored_test_outside_an_integration_target_stops_the_run(self) -> None:
        found = repo(target("golden"), target("rebuild", ignored=True), target("live", ignored=True))
        found.ignored_elsewhere = [ROOT / "crates" / "acw-core" / "src" / "lib.rs"]
        problems = run_tests.check(LAYERS, found)
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("crates/acw-core/src/lib.rs has an ignored test outside", problems[0])

    def test_ignored_names_only_targets_that_have_ignored_tests(self) -> None:
        found = repo(target("golden"), target("rebuild"), target("live", ignored=True))
        self.assertEqual(
            run_tests.check(LAYERS, found),
            [
                "IGNORED in tools/run_tests.py names 'rebuild', but no test target of that name has ignored tests: "
                "remove it"
            ],
        )

    def test_without_the_rust_targets_only_python_is_checked(self) -> None:
        found = Repo([], ["test_golden.py"], rust_read=False)
        self.assertEqual(run_tests.check(LAYERS, found), [])


class Pending(unittest.TestCase):
    def test_a_layer_with_targets_is_built_once_one_exists(self) -> None:
        injection = LAYERS[2]
        self.assertTrue(run_tests.is_pending(injection, repo()))
        self.assertFalse(run_tests.is_pending(injection, repo(target("injection", crate="acw-tools"))))

    def test_a_layer_without_targets_stays_pending(self) -> None:
        self.assertTrue(run_tests.is_pending(LAYERS[3], repo(target("eval"))))

    def test_a_pending_layer_fails_a_release_or_a_run_that_names_it(self) -> None:
        injection = LAYERS[2]
        self.assertTrue(run_tests.pending_fails(injection, release=True, explicit=set()))
        self.assertTrue(run_tests.pending_fails(injection, release=False, explicit={"injection"}))
        self.assertFalse(run_tests.pending_fails(injection, release=False, explicit={"unit"}))

    def test_the_sets_hold_their_layers(self) -> None:
        commit, release = run_tests.pick(["commit"]), run_tests.pick(["release"])
        self.assertFalse(commit[1])
        self.assertTrue(release[1])
        names = {layer.name for layer in commit[0]}
        self.assertTrue({"unit", "golden", "recovery", "workflow", "injection", "secrets"} <= names)
        self.assertNotIn("eval", names)
        self.assertNotIn("live", names)
        self.assertIn("eval", {layer.name for layer in release[0]})
        with self.assertRaises(SystemExit):
            run_tests.pick(["nightly"])


class Suites(FakeIgnored):
    def suites(self, name: str, found: Repo) -> dict[str, run_tests.Suite]:
        layer = next(layer for layer in LAYERS if layer.name == name)
        return {s.name: s for s in run_tests.suites(layer, LAYERS, found)}

    def test_unit_runs_every_target_no_layer_names_and_live_targets_normal_tests(self) -> None:
        found = repo(target("golden"), target("rebuild", ignored=True), target("chat"), target("live", ignored=True))
        rust = self.suites("unit", found)["rust-unit"].commands
        self.assertEqual(
            rust[0], (*run_tests.CARGO_TEST, "--lib", "--bins", "--test", "chat", "--test", "live")
        )
        self.assertEqual(rust[1], (*run_tests.CARGO_TEST, "--doc"))
        python = self.suites("unit", found)["python-unit"].commands[0]
        self.assertIn("--ignore=tests/test_golden.py", python)

    def test_kernel_targets_run_their_ignored_tests_with_the_worker(self) -> None:
        found = repo(target("golden"), target("rebuild", ignored=True))
        suites = self.suites("golden", found)
        self.assertEqual(
            suites["rust-golden"].commands, ((*run_tests.CARGO_TEST, "--test", "golden", "--test", "rebuild"),)
        )
        self.assertEqual(suites["kernel-golden"].kind, "kernel")
        self.assertEqual(
            suites["kernel-golden"].commands,
            ((*run_tests.CARGO_TEST, "--test", "rebuild", "--", "--ignored", "--nocapture"),),
        )
        self.assertEqual(suites["python-golden"].commands[0][-1], "tests/test_golden.py")

    def test_a_kernel_target_without_ignored_tests_gets_no_kernel_suite(self) -> None:
        suites = self.suites("golden", repo(target("golden"), target("rebuild")))
        self.assertIn("rust-golden", suites)
        self.assertNotIn("kernel-golden", suites)

    def test_slicer_targets_run_apart_from_the_kernel_s(self) -> None:
        layers = (Layer("golden", "golden", COMMIT, rust=("rebuild", "print_time")),)
        found = repo(target("rebuild", ignored=True), target("print_time", ignored=True))
        with mock.patch.dict(run_tests.IGNORED, {"print_time": "slicer"}):
            suites = {suite.name: suite for suite in run_tests.suites(layers[0], layers, found)}
        self.assertEqual(list(suites), ["rust-golden", "kernel-golden", "slicer-golden"])
        self.assertEqual(suites["slicer-golden"].kind, "slicer")
        self.assertEqual(
            suites["slicer-golden"].commands,
            ((*run_tests.CARGO_TEST, "--test", "print_time", "--", "--ignored", "--nocapture"),),
        )
        self.assertNotIn("print_time", suites["kernel-golden"].commands[0])

    def test_a_slicer_suite_takes_the_named_slicer_or_the_pinned_one(self) -> None:
        suite = run_tests.Suite("workflow", "slicer-workflow", "slicer", ROOT, ())

        def prepared(named: dict[str, str], supported: bool) -> tuple[object, str]:
            env = {run_tests.PYTHON_SET: "1"}
            pinned = Path("/slicer/app/orca-slicer")
            with (
                mock.patch.dict(os.environ, named, clear=True),
                mock.patch.object(run_tests.stage_slicer, "supported", return_value=supported),
                mock.patch.object(run_tests.stage_slicer, "stage", return_value=pinned),
            ):
                result = run_tests.prepare(suite, env)
            return result, env.get("ACW_SLICER", "")

        own = str(Path("bambu-studio").absolute())
        self.assertEqual(prepared({"ACW_SLICER": "bambu-studio"}, False), (None, own))
        self.assertEqual(prepared({}, True), (None, str(Path("/slicer/app/orca-slicer"))))
        # Elsewhere the suite is left out, and that fails no run.
        result, slicer = prepared({}, False)
        self.assertEqual((result.status, slicer), ("left out", ""))

    def test_the_ui_flows_take_two_windows_at_once_with_an_installed_chrome_on_windows(self) -> None:
        ui = (Layer("ui", "ui", COMMIT, extra=((run_tests.UI_FLOWS, "ui", run_tests.UI, ("npm", "run", "test:ui")),)),)

        def command(system: str, env: dict[str, str]) -> tuple[str, ...]:
            with mock.patch.object(run_tests.platform, "system", return_value=system), mock.patch.dict(
                os.environ, env, clear=True
            ):
                return run_tests.suites(ui[0], ui, repo())[0].commands[0]

        self.assertEqual(command("Windows", {"ACW_CHROMIUM": "chrome.exe"}), ("npm", "run", "test:ui", "--", "--workers=2"))
        self.assertEqual(command("Windows", {}), ("npm", "run", "test:ui"))
        self.assertEqual(command("Linux", {"ACW_CHROMIUM": "/opt/chromium"}), ("npm", "run", "test:ui"))

    def test_the_live_layer_runs_only_ignored_tests(self) -> None:
        found = repo(target("live", ignored=True))
        self.assertEqual(
            self.suites("live", found)["rust-live"].commands,
            ((*run_tests.CARGO_TEST, "--test", "live", "--", "--ignored"),),
        )

    def test_the_repository_s_own_layers_name_each_target_once(self) -> None:
        claimed = [name for layer in run_tests.LAYERS for name in layer.rust]
        self.assertEqual(len(claimed), len(set(claimed)))
        for name, need in run_tests.IGNORED.items():
            self.assertIn(need, ("kernel", "slicer", "live", "manual"), name)


class Files(unittest.TestCase):
    def test_a_module_folder_counts_its_files_ignored_tests(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "big"
            folder.mkdir()
            (folder / "main.rs").write_text("mod part;\n", encoding="utf-8")
            (folder / "part.rs").write_text("#[test]\n#[ignore = \"slow\"]\nfn slow() {}\n", encoding="utf-8")
            self.assertTrue(run_tests.has_ignored(folder / "main.rs"))
            plain = Path(tmp) / "plain.rs"
            plain.write_text("#[test]\nfn quick() {}\n", encoding="utf-8")
            self.assertFalse(run_tests.has_ignored(plain))

    def test_an_ignore_under_cfg_attr_counts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            some = Path(tmp) / "some.rs"
            for attr in (
                "#[ignore]",
                '#[ignore = "slow"]',
                "#[cfg_attr(windows, ignore)]",
                '#[cfg_attr(not(feature = "kernel"), ignore = "needs the kernel")]',
                "#[ cfg_attr(any(a, b), ignore) ]",
            ):
                some.write_text(f"#[test]\n{attr}\nfn slow() {{}}\n", encoding="utf-8")
                self.assertTrue(run_tests.has_ignored(some), attr)
            for text in (
                '#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]',
                "// cargo test -- --include-ignored",
                "#[cfg_attr(test, derive(Debug))]\nstruct Ignored;",
            ):
                some.write_text(text, encoding="utf-8")
                self.assertFalse(run_tests.has_ignored(some), text)

    def test_a_relative_acw_python_reaches_the_tests_absolute(self) -> None:
        with mock.patch.dict(os.environ, {"ACW_PYTHON": os.path.join("venv", "bin", "python3")}):
            self.assertEqual(run_tests.worker_python(), Path("venv", "bin", "python3").absolute())
        with mock.patch.dict(os.environ, {"ACW_PYTHON": "python3"}):
            self.assertEqual(run_tests.worker_python(), Path("python3"))

    def test_the_staged_runtime_is_out_of_date_once_a_worker_file_changes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            workers = Path(tmp)
            (workers / "acw_geometry").mkdir()
            for name in ("pyproject.toml", "uv.lock", "runtime.toml", "stage_runtime.py"):
                (workers / name).write_text(name, encoding="utf-8")
            (workers / "acw_geometry" / "server.py").write_text("one", encoding="utf-8")
            with mock.patch.object(run_tests, "WORKERS", workers):
                before = run_tests.staged_from()
                (workers / "acw_geometry" / "__pycache__").mkdir()
                (workers / "acw_geometry" / "__pycache__" / "server.pyc").write_bytes(b"cache")
                self.assertEqual(run_tests.staged_from(), before, "a cache is not the worker's code")
                (workers / "acw_geometry" / "server.py").write_text("two", encoding="utf-8")
                self.assertNotEqual(run_tests.staged_from(), before)


class Quiet(unittest.TestCase):
    def run_it(self, *scripts: str) -> tuple[run_tests.Result, str]:
        commands = tuple((sys.executable, "-c", script) for script in scripts)
        suite = run_tests.Suite("unit", "some", "python", ROOT, commands)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            result = run_tests.run_suite(suite, dict(os.environ), quiet=True)
        return result, out.getvalue()

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.logs = Path(folder.name) / "test-logs"
        patch = mock.patch.object(run_tests, "LOGS", self.logs)
        patch.start()
        self.addCleanup(patch.stop)

    def test_what_a_suite_prints_goes_to_its_log(self) -> None:
        result, shown = self.run_it("print('one')", "import sys; print('two', file=sys.stderr)")
        self.assertEqual((result.status, shown), ("passed", ""))
        self.assertEqual((self.logs / "some.log").read_text(encoding="utf-8").strip(), "one")
        self.assertEqual((self.logs / "some-2.log").read_text(encoding="utf-8").strip(), "two")

    def test_a_failed_suite_shows_the_end_of_its_log(self) -> None:
        result, shown = self.run_it("import sys; [print('line', n) for n in range(100)]; sys.exit(3)")
        self.assertEqual((result.status, result.note), ("failed", "exit 3"))
        self.assertIn("line 99", shown)
        self.assertNotIn("line 39\n", shown)

    def test_a_red_rust_test_is_shown_though_other_targets_ran_after_it(self) -> None:
        log = """
running 2 tests
thread 'a::panics_as_it_should' (7) panicked at crates/a/src/lib.rs:1:1:
on purpose
test a::panics_as_it_should ... ok
test a::adds ... FAILED

failures:

---- a::adds stdout ----

thread 'a::adds' (8) panicked at crates/a/src/lib.rs:9:5:
assertion failed: one == two

failures:
    a::adds

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
"""
        _, shown = self.run_it(f"import sys; print({log!r}, *['more'] * 100, sep='\\n'); sys.exit(1)")
        self.assertTrue(
            shown.startswith("red: a::adds\n    crates/a/src/lib.rs:9:5:\n    assertion failed: one == two\nThe last "),
            shown,
        )


class Ci(unittest.TestCase):
    """.github/workflows/ci.yml shares the suites out to its jobs."""

    def setUp(self) -> None:
        text = (run_tests.ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        self.calls = re.findall(r"run_tests\.py (.+?) --kind (\S+)", text)
        self.parts = re.findall(r"^ +suites: (.+)$", text, re.M)

    def test_every_kind_runs_but_the_paid_models(self) -> None:
        kinds = [kind for _, asked in self.calls for kind in asked.split(",")]
        self.assertEqual(sorted(kinds), sorted(set(run_tests.KINDS) - {"model"}))

    def test_what_one_kernel_job_leaves_out_runs_in_the_other(self) -> None:
        # The targets as the layers name them, since this test runs without Rust.
        named = [target(n, ignored=n in run_tests.IGNORED) for layer in run_tests.LAYERS for n in layer.rust]
        every = {s.name for layer in run_tests.LAYERS for s in run_tests.suites(layer, run_tests.LAYERS, repo(*named))}
        ran = []
        for part in self.parts:
            names, _, skipped = part.partition(" --skip ")
            layers, _ = run_tests.pick([RELEASE if names == "$LAYERS" else names])
            self.assertLessEqual({skipped} - {""}, every, "the runner says nothing of a name it does not know")
            ran += [
                s.name
                for layer in layers
                for s in run_tests.suites(layer, run_tests.LAYERS, repo(*named))
                if s.kind in run_tests.IN_LAYERS and s.name != skipped
            ]
        wanted = [name for name in every if name.startswith(run_tests.IN_LAYERS)]
        self.assertEqual(sorted(ran), sorted(wanted), "each once, and none left out")


class Cloud(unittest.TestCase):
    def test_a_cloud_container_builds_without_debug_information(self) -> None:
        env = run_tests.for_this_computer({"CLAUDE_CODE_REMOTE": "true", "CARGO_INCREMENTAL": "1"})
        self.assertEqual(env["CARGO_PROFILE_TEST_DEBUG"], "0")
        self.assertEqual(env["CARGO_INCREMENTAL"], "1", "what is set stays")

    def test_any_other_computer_keeps_its_own(self) -> None:
        self.assertEqual(run_tests.for_this_computer({"PATH": "x"}), {"PATH": "x"})


if __name__ == "__main__":
    unittest.main()
