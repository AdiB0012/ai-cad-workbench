"""The stage script's licence audit, prune step and `runtime.toml`."""

from __future__ import annotations

import re
import tomllib
from pathlib import Path
from typing import Any

import pytest

import stage_runtime

GPL3_TEXT = """                    GNU GENERAL PUBLIC LICENSE
                       Version 3, 29 June 2007

 Copyright (C) 2007 Free Software Foundation, Inc. <https://fsf.org/>
"""


def row(name: str = "pkg", version: str = "1.0", *, expression: str = "",
        licence: str = "", classifiers: tuple[str, ...] = ()) -> dict[str, Any]:
    return {"name": name, "version": version, "expression": expression,
            "licence": licence, "classifiers": list(classifiers)}


@pytest.mark.parametrize("package", [
    row(expression="MIT"),
    row(expression="Apache-2.0 OR BSD-2-Clause"),
    row(expression="LGPL-2.1-or-later"),
    row(licence="BSD 3-Clause License\n\nCopyright (c) the authors"),
    row(licence="UNKNOWN", classifiers=("License :: OSI Approved :: ISC License (ISCL)",)),
    row(classifiers=("License :: OSI Approved :: GNU Lesser General Public License v3 (LGPLv3)",)),
    row(classifiers=("License :: OSI Approved :: GNU Library or Lesser General Public License (LGPL)",)),
    row(licence="GNU LESSER GENERAL PUBLIC LICENSE\nVersion 2.1, February 1999"),
])
def test_permissive_and_lgpl_licences_pass(package: dict[str, Any]) -> None:
    [entry] = stage_runtime.audit([package], [])
    assert entry["audit"] == "ok"


@pytest.mark.parametrize("package", [
    row(expression="GPL-3.0-only"),
    row(expression="AGPL-3.0-or-later"),
    row(expression="MIT OR GPL-2.0"),
    row(licence="gpl"),
    # The whole field counts, in any case: a title line in capitals, and a
    # GPL text after a permissive first line.
    row(licence=GPL3_TEXT),
    row(licence="BSD-3-Clause\n\nBundled code:\n" + GPL3_TEXT),
    row(licence="GNU AFFERO GENERAL PUBLIC LICENSE"),
    row(classifiers=("License :: OSI Approved :: GNU General Public License v3 (GPLv3)",)),
    row(classifiers=("License :: OSI Approved :: GNU Affero General Public License v3",)),
])
def test_gpl_and_agpl_fail_the_run(package: dict[str, Any]) -> None:
    with pytest.raises(SystemExit, match=r"GPL or AGPL in the licence: pkg 1\.0"):
        stage_runtime.audit([package], [])


@pytest.mark.parametrize("package", [
    row(),
    row(licence="UNKNOWN"),
    row(licence="  "),
    row(classifiers=("License :: OSI Approved",)),
])
def test_a_package_that_names_no_licence_fails_the_run(package: dict[str, Any]) -> None:
    with pytest.raises(SystemExit, match=r"no licence in the metadata: pkg 1\.0"):
        stage_runtime.audit([package], [])


def test_a_review_settles_one_version_only() -> None:
    reviewed = [{"name": "Some_Package", "version": "1.0", "licence": "BSD-3-Clause",
                 "note": "checked by hand"}]
    [entry] = stage_runtime.audit([row("some-package", "1.0", licence=GPL3_TEXT)], reviewed)
    assert entry == {"name": "some-package", "version": "1.0",
                     "licence": "BSD-3-Clause", "audit": "reviewed"}
    with pytest.raises(SystemExit) as stopped:
        stage_runtime.audit([row("some-package", "2.0", licence=GPL3_TEXT)], reviewed)
    # The new version is audited again, and the old review is reported.
    assert "GPL or AGPL in the licence: some-package 2.0" in str(stopped.value)
    assert "reviewed in runtime.toml but not installed: Some_Package 1.0" in str(stopped.value)


def test_every_problem_is_named_in_one_message() -> None:
    with pytest.raises(SystemExit) as stopped:
        stage_runtime.audit([row("a", expression="GPL-2.0"), row("b"), row("c", expression="MIT")],
                            [])
    message = str(stopped.value)
    assert "GPL or AGPL in the licence: a 1.0" in message
    assert "no licence in the metadata: b 1.0" in message
    assert "c 1.0" not in message


def test_the_record_shows_a_short_licence() -> None:
    entries = stage_runtime.audit([
        row("a", expression="MIT"),
        row("b", licence="BSD 3-Clause License\n\nlong text"),
        row("c", licence="UNKNOWN", classifiers=("License :: OSI Approved :: MIT License",)),
    ], [])
    assert [e["licence"] for e in entries] == ["MIT", "BSD 3-Clause License", "MIT License"]


def test_prune_removes_files_and_folders(tmp_path: Path) -> None:
    (tmp_path / "lib" / "tk9.0").mkdir(parents=True)
    (tmp_path / "lib" / "tk9.0" / "tk.tcl").write_text("x")
    (tmp_path / "lib" / "libtcl9.0.so").write_text("x")
    (tmp_path / "lib" / "threading.py").write_text("keep")
    removed = stage_runtime.prune(tmp_path, ["lib/tk[0-9]*", "lib/libtcl*"])
    assert removed == ["lib/tk9.0", "lib/libtcl9.0.so"]
    assert sorted(p.name for p in (tmp_path / "lib").iterdir()) == ["threading.py"]


def test_a_prune_pattern_that_matches_nothing_stops_the_run(tmp_path: Path) -> None:
    with pytest.raises(SystemExit, match="matches nothing"):
        stage_runtime.prune(tmp_path, ["lib/tk[0-9]*"])


def test_runtime_toml_pins_every_target() -> None:
    settings = tomllib.loads((stage_runtime.HERE / "runtime.toml").read_text(encoding="utf-8"))
    targets = settings["python"]["targets"]
    assert set(targets) == {"x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"}
    for name, target in targets.items():
        assert re.fullmatch(r"[0-9a-f]{64}", target["sha256"]), name
        assert target["archive"].startswith(f"cpython-{settings['python']['version']}+"), name
        assert target["prune"], name
        # A prune pattern never reaches the worker's own packages or threading.
        for pattern in target["prune"]:
            assert "site-packages" not in pattern and not pattern.lower().endswith("thread*")
    # Berkeley DB, under the Sleepycat License, does not ship (NF-25, AD-24).
    # The Windows archive has no such module.
    assert "lib/python3.12/lib-dynload/_dbm.*" in targets["x86_64-unknown-linux-gnu"]["prune"]
    for review in settings["licences"]["reviewed"]:
        assert set(review) == {"name", "version", "licence", "note"}, review
