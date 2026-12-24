"""The states of parts that a rebuild can go on from (NF-02, ACW-115;
architecture, "Kept solids").

A rebuild keeps what the part was after each of its features, under a key
made of everything that went into it: this worker build, the kernel's version
and every feature up to that one. The next rebuild takes the state after the
last feature whose key it finds and builds only the rest. A key says nothing
of the project or the part, so an undo, a preview or a copy of the part finds
its solids too.

States are held in memory, and the ones that took long to build in a folder
as well, so that a worker that was stopped or an app that was closed goes on
where it was. Both have a limit, and the states used longest ago go first.
The folder lies in the app's own cache folder, never in a project: a project
that came from somewhere else cannot bring solids that its features do not
make. It can be deleted at any time. A file that cannot be read, or that
does not match its checksum, is a state that was not kept.

A state is a set of named blocks of bytes. This module does not look into
them, and needs no kernel.
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import platform
import struct
import sys
import tempfile
from collections import Counter, OrderedDict
from collections.abc import Mapping, Sequence
from functools import cache as once
from importlib import metadata
from pathlib import Path
from typing import Any

from acw_geometry.cache import sweep

# The OpenCascade bindings.
OCP_DISTRIBUTION = "cadquery-ocp-novtk"

# How much the memory and the folder hold, in bytes. All states of a part of
# 50 features take 2 MB, and those of one with long texts 3 MB.
MEMORY_BYTES = 128 * 1024 * 1024
DISK_BYTES = 256 * 1024 * 1024

SUFFIX = ".brep"
MAGIC = b"ACWB"
# A file starts with the magic and the SHA-256 of its key and of all that
# follows: the length of the list of blocks, the list, which is JSON and holds
# each block's name and length, and the blocks.
HEADER = struct.Struct("<4s32s")
LENGTH = struct.Struct("<Q")

State = Mapping[str, bytes]


@once
def build() -> bytes:
    """What a state depends on beside the features: this worker's own code,
    the kernel and the Python that runs them (AD-15)."""
    return build_of(Path(__file__).parent)


def build_of(sources: Path) -> bytes:
    """`build` for a worker whose code is in the folder `sources`."""
    digest = hashlib.sha256()
    for name in (OCP_DISTRIBUTION, "build123d", "numpy"):
        digest.update(f"{name} {metadata.version(name)}\n".encode())
    digest.update(f"{platform.python_version()} {sys.platform} {platform.machine()}\n".encode())
    for source in sorted(sources.glob("*.py")):
        digest.update(f"{source.name}\n".encode())
        digest.update(hashlib.sha256(source.read_bytes()).digest())
    return digest.digest()


def keys(features: Sequence[Any]) -> list[str]:
    """The key of the state after each of `features`. The core sends a hash
    with each feature, but a wrong one would bring a wrong solid, so the
    worker makes its own."""
    out = []
    last = build()
    for feature in features:
        inputs = {k: v for k, v in feature.items() if k != "hash"} \
            if isinstance(feature, dict) else feature
        text = json.dumps(inputs, sort_keys=True, separators=(",", ":"))
        last = hashlib.sha256(last + text.encode()).digest()
        out.append(last.hex())
    return out


class Kept:
    """The states kept in memory and, once `open` named a folder, there."""

    def __init__(self, memory_bytes: int = MEMORY_BYTES, disk_bytes: int = DISK_BYTES) -> None:
        self.memory_bytes = memory_bytes
        self.disk_bytes = disk_bytes
        self.forget()

    def forget(self) -> None:
        """Drop every state in memory, and no longer use the folder."""
        # The states in memory, the one used last at the end.
        self._states: OrderedDict[str, State] = OrderedDict()
        # States share the blocks a feature did not change, so each block is
        # counted once: by its id, how many states hold it.
        self._holders: Counter[int] = Counter()
        self._held_bytes = 0
        self._folder: Path | None = None

    def open(self, folder: Path) -> None:
        """Keep states in `folder` too, and use the ones already there."""
        try:
            folder.mkdir(parents=True, exist_ok=True)
            sweep(folder)
            self._trim(folder)
        except OSError as err:
            _say("the folder for kept solids cannot be used", err)
            return
        self._folder = folder

    def get(self, key: str) -> State | None:
        """The state kept under `key`."""
        state = self._states.get(key)
        if state is not None:
            self._states.move_to_end(key)
            return state
        if self._folder is not None:
            state = self._read(self._folder / f"{key}{SUFFIX}", key)
        if state is not None:
            self._hold(key, state)
        return state

    def put(self, key: str, state: State, *, save: bool) -> None:
        """Keep `state` in memory, and with `save` in the folder."""
        self._hold(key, state)
        if save and self._folder is not None:
            self._write(self._folder, key, state)

    # ---- Memory ----------------------------------------------------------

    def _hold(self, key: str, state: State) -> None:
        self._drop(key)
        if sum(map(len, state.values())) > self.memory_bytes:
            return  # It would push out every other state, and then itself.
        self._states[key] = state
        for block in state.values():
            if not self._holders[id(block)]:
                self._held_bytes += len(block)
            self._holders[id(block)] += 1
        while self._held_bytes > self.memory_bytes:
            self._drop(next(iter(self._states)))

    def _drop(self, key: str) -> None:
        for block in self._states.pop(key, {}).values():
            self._holders[id(block)] -= 1
            if not self._holders[id(block)]:
                del self._holders[id(block)]
                self._held_bytes -= len(block)

    # ---- The folder --------------------------------------------------------
    #
    # The worker keeps no list of what lies there: another worker may use the
    # folder too, and anybody may delete it.

    def _read(self, path: Path, key: str) -> State | None:
        """The state in the file at `path`. A file that is gone, cut short or
        changed is no state, and is deleted."""
        try:
            data = path.read_bytes()
        except OSError:
            return None
        state = _state(key, data)
        with contextlib.suppress(OSError):
            if state is None:
                path.unlink()
            else:
                os.utime(path)  # Used now: it goes later than the others.
        return state

    def _write(self, folder: Path, key: str, state: State) -> None:
        """Write `state` under a temporary name, then give it its own. It is
        not flushed to the disk: a file that a power cut leaves half written
        does not match its checksum."""
        data = _bytes(key, state)
        if len(data) > self.disk_bytes:
            return
        temporary = None
        try:
            folder.mkdir(parents=True, exist_ok=True)  # It may be deleted at any time.
            fd, temporary = tempfile.mkstemp(dir=folder, prefix=".", suffix=".part")
            with os.fdopen(fd, "wb") as out:
                out.write(data)
            os.replace(temporary, folder / f"{key}{SUFFIX}")
            temporary = None
            self._trim(folder)
        except OSError as err:
            _say("a solid was not kept on the disk", err)
        finally:
            if temporary is not None:
                with contextlib.suppress(OSError):
                    os.unlink(temporary)

    def _trim(self, folder: Path) -> None:
        """Delete the files used longest ago until the rest is within the
        limit. A file's time is when it was written or read last."""
        found = []
        for entry in os.scandir(folder):
            with contextlib.suppress(OSError):  # Another worker deleted it.
                if entry.name.endswith(SUFFIX) and entry.is_file(follow_symlinks=False):
                    about = entry.stat(follow_symlinks=False)
                    found.append((about.st_mtime_ns, entry.path, about.st_size))
        total = sum(size for _, _, size in found)
        for _, path, size in sorted(found):
            if total <= self.disk_bytes:
                break
            with contextlib.suppress(OSError):
                os.unlink(path)
            total -= size


def _checksum(key: str, body: bytes | memoryview) -> bytes:
    digest = hashlib.sha256(key.encode())
    digest.update(body)
    return digest.digest()


def _bytes(key: str, state: State) -> bytes:
    """`state` as the file of `key` holds it."""
    blocks = json.dumps([[name, len(block)] for name, block in state.items()]).encode()
    body = b"".join((LENGTH.pack(len(blocks)), blocks, *state.values()))
    return HEADER.pack(MAGIC, _checksum(key, body)) + body


def _state(key: str, data: bytes) -> State | None:
    """The state in the bytes of the file of `key`, or None when they are not
    what was written there."""
    if len(data) < HEADER.size + LENGTH.size:
        return None
    magic, digest = HEADER.unpack_from(data)
    if magic != MAGIC or _checksum(key, memoryview(data)[HEADER.size:]) != digest:
        return None
    (length,) = LENGTH.unpack_from(data, HEADER.size)
    at = HEADER.size + LENGTH.size + length
    state = {}
    for name, size in json.loads(data[at - length:at]):
        state[name] = data[at:at + size]
        at += size
    return state


def _say(what: str, err: OSError) -> None:
    """A line for the worker's log. It names no path, which may hold a user
    name (NF-13)."""
    print(f"{what}: {err.strerror or type(err).__name__}", file=sys.stderr, flush=True)


# The states this worker keeps.
KEPT = Kept()
