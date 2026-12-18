"""A fake geometry worker for the core's tests (ACW-71).

It speaks the wire format of `workers/acw_geometry` and answers `health` and
`shutdown` the same way, with the same keys, without loading a kernel.

    python fake_geometry_worker.py MODE

MODE:

- loads: the kernel is `loading` for two answers, then `ready`.
- fails: `loading` once, then `failed` with a reason.
- slow: like `loads`, but the second answer comes after 300 ms.
"""

from __future__ import annotations

import json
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


def main() -> int:
    mode = sys.argv[1]
    inp, out = sys.stdin.buffer, sys.stdout.buffer
    answers = 0
    while (message := read(inp)) is not None:
        if message["method"] == "shutdown":
            write(out, {"jsonrpc": "2.0", "id": message["id"], "result": {}})
            return 0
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
