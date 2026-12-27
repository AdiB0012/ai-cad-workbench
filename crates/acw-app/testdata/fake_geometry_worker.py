"""A fake geometry worker for the core's tests (ACW-71).

It speaks the wire format of `workers/acw_geometry` and answers `health` and
`shutdown` the same way, with the same keys, without loading a kernel.

    python fake_geometry_worker.py MODE

MODE:

- loads: the kernel is `loading` for two answers, then `ready`.
- fails: `loading` once, then `failed` with a reason.
- slow: like `loads`, but the second answer comes after 300 ms.

In every mode, `rebuild_part` replays nothing but answers as the worker
does: it dies without an answer at a feature named `boom`, as the kernel
can crash, and stops at a feature named `bad` with the error the worker
sends for a kernel failure. Otherwise it describes an empty body, and
echoes the request's `mesh_dir`, if any, so a test sees where meshes go.

A test of several workers (AD-12) adds to the request:

- `sleep_ms`: how long the rebuild takes.
- `once`: a file. The first worker that gets the part makes it and dies, as
  one does that the system ends because the others took the memory.
- `short`: as `once`, but the worker lives and answers that it ran out of
  memory.
- `seen`: a folder that gets a file `<process>-<part>` for each rebuild.
"""

from __future__ import annotations

import json
import os
import sys
import time
from typing import Any, BinaryIO


def read(stream: BinaryIO) -> Any:
    """One message, or None at the end of input."""
    length = None
    while True:
        line = stream.readline()
        if not line:
            return None
        line = line.rstrip(b"\r\n")
        if not line:
            break
        name, _, value = line.partition(b":")
        if name.strip().lower() == b"content-length":
            length = int(value)
    if length is None:
        raise SystemExit("a message without Content-Length")
    return json.loads(stream.read(length))


def write(stream: BinaryIO, message: Any) -> None:
    """One message, flushed."""
    body = json.dumps(message, separators=(",", ":")).encode("utf-8")
    stream.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    stream.flush()


def kernel(mode: str, answer: int) -> dict[str, str]:
    """The kernel's state in the `answer`-th health reply, counted from 1."""
    if mode == "fails":
        if answer == 1:
            return {"kernel": "loading"}
        return {"kernel": "failed", "kernel_error": "ImportError: no OCP"}
    if answer <= 2:
        return {"kernel": "loading"}
    return {"kernel": "ready"}


def first(file: str | None) -> bool:
    """Whether no worker made `file` before. This one makes it."""
    if file is None or os.path.exists(file):
        return False
    with open(file, "w", encoding="utf-8"):
        return True


def rebuild(message: dict[str, Any]) -> dict[str, Any]:
    """The answer to `rebuild_part`, or no answer at all."""
    params = message["params"]
    if "seen" in params:
        with open(os.path.join(params["seen"], f"{os.getpid()}-{params['part']}"), "w", encoding="utf-8"):
            pass
    time.sleep(params.get("sleep_ms", 0) / 1000)
    if first(params.get("once")):
        os._exit(3)
    if first(params.get("short")):
        return {"jsonrpc": "2.0", "id": message["id"],
                "error": {"code": -32000, "message": "the worker ran out of memory",
                          "data": {"code": "WORKER_CRASHED", "feature": None,
                                   "message": "the worker ran out of memory"}}}
    made = []
    for feature in params["features"]:
        if feature["id"] == "boom":
            os._exit(3)
        if feature["id"] == "bad":
            return {"jsonrpc": "2.0", "id": message["id"],
                    "error": {"code": -32000, "message": "KERNEL_FAILED in feature 'bad'",
                              "data": {"code": "KERNEL_FAILED", "feature": "bad",
                                       "message": "the fillet failed in the kernel",
                                       "reference": "plate.end"}}}
        made.append({"id": feature["id"], "faces_made": []})
    result = {"part": params["part"], "bodies": {}, "features": made}
    if "mesh_dir" in params:
        result["mesh_dir"] = params["mesh_dir"]
    return {"jsonrpc": "2.0", "id": message["id"], "result": result}


def main() -> int:
    mode = sys.argv[1]
    inp, out = sys.stdin.buffer, sys.stdout.buffer
    answers = 0
    while (message := read(inp)) is not None:
        if message["method"] == "shutdown":
            write(out, {"jsonrpc": "2.0", "id": message["id"], "result": {}})
            return 0
        if message["method"] == "rebuild_part":
            write(out, rebuild(message))
            continue
        if message["method"] != "health":
            write(out, {"jsonrpc": "2.0", "id": message["id"],
                        "error": {"code": -32601, "message": "method not found"}})
            continue
        answers += 1
        if mode == "slow" and answers == 2:
            time.sleep(0.3)
        result = {"worker": "fake", "python": sys.version.split()[0], "build123d": "0",
                  "ocp": "0", **kernel(mode, answers)}
        write(out, {"jsonrpc": "2.0", "id": message["id"], "result": result})
    return 0


if __name__ == "__main__":
    sys.exit(main())
