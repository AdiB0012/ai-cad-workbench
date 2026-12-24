"""A rebuild from kept solids: it builds only what changed, and gives what a
full rebuild gives, to the last digit (NF-02, NF-09; ACW-115)."""

from __future__ import annotations

import copy
import json
import os
import shutil
import subprocess
import sys
from collections.abc import Iterator
from importlib import metadata
from pathlib import Path
from typing import Any

import pytest

from acw_geometry import cache, frame, kept, rebuild
from acw_geometry.errors import RebuildError
from acw_geometry.kept import KEPT, SUFFIX, Kept, keys
from acw_geometry.packing import pack, unpack
from acw_geometry.query import query
from acw_geometry.rebuild import rebuild_part

from test_profiles import circle
from test_rebuild import extrude, part, plate, sketch
from test_server import WORKERS, call

GOLDEN = Path(__file__).resolve().parents[2] / "golden"
REQUESTS = sorted(GOLDEN.glob("*/requests/*.json"))
DECK = GOLDEN / "fifty" / "requests" / "deck.json"


def load(path: Path) -> dict[str, Any]:
    data: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    return data


@pytest.fixture
def folder(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """A folder that every state goes to, however fast it was built."""
    monkeypatch.setattr(rebuild, "SAVE_AFTER_S", 0.0)
    solids = tmp_path / ".cache" / "brep"
    KEPT.open(solids)
    return solids


@pytest.fixture
def built(monkeypatch: pytest.MonkeyPatch) -> Iterator[list[str]]:
    """The features that were built, in order."""
    ids: list[str] = []
    build = rebuild._build

    def noted(state: Any, i: int, f: Any) -> None:
        ids.append(f["id"])
        build(state, i, f)

    monkeypatch.setattr(rebuild, "_build", noted)
    yield ids


def taken(ids: list[str]) -> list[str]:
    """What `built` noted since the last look."""
    out = ids[:]
    ids.clear()
    return out


def bosses(*widths: float) -> list[dict[str, Any]]:
    """A plate with one round boss of each width: `s0`, `b0`, `s1`, `b1`..."""
    out = plate()
    for i, width in enumerate(widths):
        out += [sketch(f"s{i}", [circle("c", [-20.0 + 10 * i, 0.0], width)]),
                extrude(f"b{i}", f"s{i}", 10.0, "add")]
    return out


# ---- The same result -------------------------------------------------------


@pytest.mark.parametrize("path", REQUESTS, ids=lambda p: f"{p.parent.parent.name}/{p.stem}")
def test_a_golden_part_is_the_same_without_with_a_cold_and_with_a_warm_cache(
        path: Path, folder: Path, tmp_path: Path) -> None:
    (tmp_path / "project.toml").touch()
    request = {**load(path), "mesh_dir": str(tmp_path / ".cache" / "mesh")}
    cold = rebuild_part(request)
    assert all("mesh" in body for body in cold["bodies"].values())
    states = dict(KEPT._states)
    assert sorted(f.stem for f in folder.iterdir()) == sorted(states)

    assert rebuild_part(request) == cold  # From memory.
    KEPT.forget()
    KEPT.open(folder)
    assert rebuild_part(request) == cold  # From the files.
    # From the first, the middle and the last state but one, each alone.
    known = [key for key in keys(request["features"]) if key in states]
    for key in {known[0], known[len(known) // 2], known[max(0, len(known) - 2)]}:
        KEPT.forget()
        KEPT.put(key, states[key], save=False)
        assert rebuild_part(request) == cold
    # Without any: nothing fits into the memory, and there is no folder.
    KEPT.forget()
    KEPT.memory_bytes = 0
    try:
        assert rebuild_part(request) == cold
        assert not KEPT._states
    finally:
        KEPT.memory_bytes = kept.MEMORY_BYTES


def test_a_feature_that_fails_says_the_same_on_a_kept_solid() -> None:
    bad = [*bosses(4.0, 6.0), extrude("up", "nowhere", 3.0, "add")]
    with pytest.raises(RebuildError) as full:
        rebuild_part(part(*bad))
    with pytest.raises(RebuildError) as again:
        rebuild_part(part(*bad))
    assert again.value.data() == full.value.data()
    assert full.value.feature == "up"


# ---- Only what changed -------------------------------------------------------


def test_a_rebuild_starts_at_the_first_feature_that_changed(built: list[str]) -> None:
    features = bosses(4.0, 5.0, 6.0)
    base = [f["id"] for f in plate()]
    rebuild_part(part(*features))
    assert taken(built) == [*base, "s0", "b0", "s1", "b1", "s2", "b2"]
    rebuild_part(part(*features))
    assert taken(built) == []

    # The last feature, one in the middle, and a sketch in the middle.
    last, middle, drawn = (copy.deepcopy(features) for _ in range(3))
    last[-1]["distance_mm"] = 12.0
    middle[-3]["distance_mm"] = 12.0
    drawn[-4]["entities"][0]["circle"]["d_mm"] = 5.5
    rebuild_part(part(*last))
    # The sketch before it is drawn again: only solids are kept.
    assert taken(built) == ["s2", "b2"]
    rebuild_part(part(*middle))
    assert taken(built) == ["s1", "b1", "s2", "b2"]
    rebuild_part(part(*drawn))
    assert taken(built) == ["s1", "b1", "s2", "b2"]

    # A feature more, one less, and the way back to what it was.
    rebuild_part(part(*features, *bosses(1, 1, 1, 7.0)[-2:]))
    assert taken(built) == ["s3", "b3"]
    rebuild_part(part(*features[:-2]))
    rebuild_part(part(*features))
    assert taken(built) == []


def test_a_question_about_a_part_builds_nothing_again(built: list[str]) -> None:
    features = bosses(4.0)
    rebuild_part(part(*features))
    taken(built)
    asked = {**part(*features), "measure": {"what": "bbox", "refs": []}}
    first = query(asked)
    assert query(asked) == first
    assert taken(built) == []


def test_after_a_failure_only_the_corrected_feature_is_built(built: list[str]) -> None:
    features = bosses(4.0, 5.0)
    bad = copy.deepcopy(features)
    bad[-1]["distance_mm"] = 0.0
    with pytest.raises(RebuildError):
        rebuild_part(part(*bad))
    taken(built)
    rebuild_part(part(*features))
    assert taken(built) == ["s1", "b1"]


def test_a_key_is_made_of_the_features_and_the_build_not_of_the_hash_sent(
        monkeypatch: pytest.MonkeyPatch) -> None:
    features = bosses(4.0)
    first = keys(features)
    assert len(set(first)) == len(features)
    # A core that sends the old hash with a new value gets no old solid.
    assert keys([{**f, "hash": "0" * 64} for f in features]) == first
    changed = copy.deepcopy(features)
    changed[1]["distance_mm"] = 7.0
    assert [a == b for a, b in zip(first, keys(changed), strict=True)] == [True, *[False] * 3]
    # Another worker, or another kernel, has none of these solids (AD-15).
    monkeypatch.setattr(kept, "build", lambda: b"another")
    assert not set(first) & set(keys(features))


def test_the_build_is_made_of_every_source_file_and_the_kernels_version(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """An update of the app must not take solids the old one made."""
    copied = tmp_path / "acw_geometry"
    sources = WORKERS / "acw_geometry"
    shutil.copytree(sources, copied, ignore=shutil.ignore_patterns("__pycache__"))
    same = kept.build_of(copied)
    assert same == kept.build()
    for source in sorted(copied.iterdir()):
        text = source.read_bytes()
        source.write_bytes(text + b"\n")
        assert kept.build_of(copied) != same, source.name
        source.write_bytes(text)
    (copied / "new.py").touch()
    assert kept.build_of(copied) != same
    (copied / "new.py").unlink()
    assert kept.build_of(copied) == same
    version = metadata.version
    for name in (kept.OCP_DISTRIBUTION, "build123d", "numpy"):
        monkeypatch.setattr(metadata, "version",
                            lambda asked, name=name: version(asked) + "x" * (asked == name))
        assert kept.build_of(copied) != same, name


# ---- Files -------------------------------------------------------------------


def broken(data: bytes, how: str) -> bytes:
    half = len(data) // 2
    return {
        "empty": b"",
        "short": data[:half],
        "a bit": data[:half] + bytes([data[half] ^ 1]) + data[half + 1:],
        "no solids": b"these are no solids" * 100,
    }[how]


@pytest.mark.parametrize("how", ["empty", "short", "a bit", "no solids"])
def test_a_damaged_file_costs_a_rebuild_and_nothing_else(
        how: str, folder: Path, built: list[str]) -> None:
    request = part(*bosses(4.0, 5.0))
    good = rebuild_part(request)
    names = taken(built)
    files = sorted(folder.iterdir())
    whole = {file: file.read_bytes() for file in files}
    for file, data in whole.items():
        file.write_bytes(broken(data, how))
    KEPT.forget()
    KEPT.open(folder)
    assert rebuild_part(request) == good
    assert taken(built) == names
    # Each was written again as it was.
    assert {file: file.read_bytes() for file in sorted(folder.iterdir())} == whole


def test_a_file_under_the_name_of_another_is_not_taken(folder: Path) -> None:
    request = part(*bosses(4.0, 5.0))
    good = rebuild_part(request)
    first, *_, last = (folder / f"{key}{SUFFIX}" for key in keys(request["features"])
                       if (folder / f"{key}{SUFFIX}").exists())
    last.write_bytes(first.read_bytes())
    KEPT.forget()
    KEPT.open(folder)
    assert rebuild_part(request) == good


def test_the_folder_may_be_deleted_while_the_worker_runs(folder: Path) -> None:
    request = part(*bosses(4.0, 5.0))
    good = rebuild_part(request)
    files = sorted(folder.iterdir())
    KEPT.forget()
    KEPT.open(folder)
    # The whole `.cache`, as a user would.
    shutil.rmtree(folder.parent)
    assert rebuild_part(request) == good
    # What is built from now on is kept there again.
    assert sorted(folder.iterdir()) == files


def test_a_folder_that_takes_no_files_stops_no_rebuild(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str]) -> None:
    monkeypatch.setattr(rebuild, "SAVE_AFTER_S", 0.0)
    request = part(*plate())
    good = rebuild_part(request)
    # A file is in the place of the folder.
    (tmp_path / "file").touch()
    KEPT.forget()
    KEPT.open(tmp_path / "file")
    assert rebuild_part(request) == good
    # A file takes its place after the start.
    KEPT.forget()
    KEPT.open(tmp_path / "gone")
    (tmp_path / "gone").rmdir()
    (tmp_path / "gone").touch()
    assert rebuild_part(request) == good
    said = capsys.readouterr().err
    assert "cannot be used" in said and "was not kept" in said
    assert str(tmp_path) not in said


def test_only_what_took_long_to_build_goes_to_the_disk(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    KEPT.open(tmp_path)
    monkeypatch.setattr(rebuild, "SAVE_AFTER_S", 1000.0)
    rebuild_part(part(*bosses(4.0)))
    assert len(KEPT._states) == 2
    assert not list(tmp_path.iterdir())


def test_the_folder_is_the_apps_own_and_no_link(
        tmp_path: Path, monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str]) -> None:
    monkeypatch.setattr(cache, "_app_cache", None)
    assert cache.brep_folder() is None
    cache.set_app_cache(str(tmp_path))
    assert cache.brep_folder() == tmp_path / ".cache" / "brep"
    if sys.platform != "win32":  # A link needs a right of its own there.
        (tmp_path / "elsewhere").mkdir()
        (tmp_path / ".cache").symlink_to(tmp_path / "elsewhere")
        assert cache.brep_folder() is None
        assert "must not pass through a link" in capsys.readouterr().err


# ---- Limits --------------------------------------------------------------------


def test_the_memory_drops_the_state_used_longest_ago() -> None:
    held = Kept(memory_bytes=250)
    shared = b"s" * 50
    held.put("a", {"own": b"a" * 60, "shared": shared}, save=False)
    held.put("b", {"own": b"b" * 60, "shared": shared}, save=False)
    # The shared block counts once.
    assert held._held_bytes == 170
    assert held.get("a") is not None
    held.put("c", {"own": b"c" * 81}, save=False)
    assert held.get("b") is None
    assert held.get("a") is not None and held.get("c") is not None
    assert held._held_bytes == 191
    # A state larger than all of it is not held, and pushes no other out.
    held.put("d", {"own": b"d" * 251}, save=False)
    assert held.get("d") is None
    assert held.get("a") is not None and held.get("c") is not None
    assert held._held_bytes == 191


def test_the_folder_drops_the_file_used_longest_ago_also_after_a_start(tmp_path: Path) -> None:
    held = Kept(disk_bytes=3500)
    held.open(tmp_path)
    for i, key in enumerate("abc"):
        held.put(key, {"block": key.encode() * 1000}, save=True)
        os.utime(tmp_path / f"{key}{SUFFIX}", (1000 + i, 1000 + i))
    (tmp_path / "notes.txt").write_text("not a state")
    again = Kept(disk_bytes=3500)
    again.open(tmp_path)
    assert again.get("a") == {"block": b"a" * 1000}
    # `a` was read just now, so `b` is the oldest: for the next one, and for
    # a worker that starts with less room.
    again.put("d", {"block": b"d" * 1000}, save=True)
    assert sorted(p.name for p in tmp_path.iterdir()) == [
        f"a{SUFFIX}", f"c{SUFFIX}", f"d{SUFFIX}", "notes.txt"]
    less = Kept(disk_bytes=2500)
    less.open(tmp_path)
    assert less.get("c") is None
    assert less.get("a") is not None and less.get("d") is not None
    # A state larger than all of it is not written.
    less.put("e", {"block": b"e" * 2500}, save=True)
    assert not (tmp_path / f"e{SUFFIX}").exists()


def test_two_workers_on_one_folder_keep_its_limit_together(tmp_path: Path) -> None:
    one, other = Kept(disk_bytes=3500), Kept(disk_bytes=3500)
    one.open(tmp_path)
    other.open(tmp_path)
    for i, (held, key) in enumerate([(one, "a"), (other, "b"), (one, "c"), (other, "d")]):
        held.put(key, {"block": key.encode() * 1000}, save=True)
        if key != "d":
            os.utime(tmp_path / f"{key}{SUFFIX}", (1000 + i, 1000 + i))
    assert sorted(p.name for p in tmp_path.iterdir()) == [f"{key}{SUFFIX}" for key in "bcd"]
    # What one wrote, the other finds.
    assert one.get("b") == {"block": b"b" * 1000}


# ---- Packing ---------------------------------------------------------------------


def test_what_cannot_be_kept_is_said_at_once() -> None:
    with pytest.raises(TypeError, match="keeps no set"):
        pack({"faces": {1, 2}})


def test_an_unpacked_body_shares_nothing_with_the_one_packed() -> None:
    state, _ = rebuild.replay(part(*plate()))
    body = state.bodies["main"]
    again = unpack(pack(body))
    assert not again.shape.IsSame(body.shape)
    assert again.checked is again.shape
    faces = {name: [f for f in found] for name, found in again.names.faces.items()}
    assert faces.keys() == body.names.faces.keys()
    # The names carry the new solid's own faces, the same way round.
    own = rebuild.faces_of(again.shape)
    for name, found in faces.items():
        for face, old in zip(found, body.names.faces[name], strict=True):
            assert any(face.IsEqual(f) for f in own)
            assert face.Orientation() == old.Orientation()


# ---- The worker --------------------------------------------------------------------


def test_a_worker_that_starts_again_goes_on_from_the_files(tmp_path: Path) -> None:
    request = load(DECK)

    def answer() -> dict[str, Any]:
        worker = subprocess.Popen(
            [sys.executable, "-m", "acw_geometry", "--app-cache", str(tmp_path)],
            cwd=WORKERS, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, env={**os.environ, "PYTHONPATH": str(WORKERS)})
        assert worker.stdin is not None and worker.stdout is not None
        try:
            frame.write(worker.stdin, {**call(1, "rebuild_part"), "params": request})
            reply: dict[str, Any] = json.loads(frame.read_body(worker.stdout) or b"null")
            return reply
        finally:
            # As the app stops one that is busy: without a word.
            worker.kill()
            worker.wait()

    first = answer()
    assert "result" in first, first
    folder = tmp_path / ".cache" / "brep"
    files = {file: file.stat().st_mtime_ns for file in folder.iterdir()}
    assert files
    assert answer() == first
    # One was read, which marks it as used, and the ones before it were not
    # built again.
    after = {file: file.stat().st_mtime_ns for file in folder.iterdir()}
    changed = [file for file in files if after[file] != files[file]]
    assert len(changed) == 1
