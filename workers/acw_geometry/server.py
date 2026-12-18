"""The worker's message loop: `health` and `shutdown` (Worker API).

The protocol has the pipe to itself. At start the worker keeps a private copy
of standard output for messages and points file descriptor 1 at standard
error, which the supervisor sends to the worker's log file. A `print` in
Python or in the kernel's C++ code then lands in the log and can never
corrupt a reply.

`rebuild_part`, `preview_change`, `query`, `check` and `export` follow with
the feature replay (ACW-24 and later); until then they answer "method not
found".
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import sys
import threading
from importlib import metadata
from typing import Any, BinaryIO

from acw_geometry import __version__, frame

# JSON-RPC 2.0 error codes.
PARSE_ERROR = -32700
INVALID_REQUEST = -32600
METHOD_NOT_FOUND = -32601

# The OpenCascade bindings; their version goes into every cache key (AD-15).
OCP_DISTRIBUTION = "cadquery-ocp-novtk"


class Kernel:
    """build123d and OpenCascade, loaded in the background.

    Loading takes seconds on a cold start. The worker answers `health` while
    it loads, so the supervisor's heartbeat never kills a worker that is
    still warming up.
    """

    def __init__(self) -> None:
        self.state = "loading"
        self.error: str | None = None
        self._ready = threading.Event()

    def start(self) -> None:
        """Load the kernel on a background thread."""
        threading.Thread(target=self._load, name="kernel-load", daemon=True).start()

    def wait(self, seconds: float | None = None) -> bool:
        """Wait until loading has ended, either way."""
        return self._ready.wait(seconds)

    def _load(self) -> None:
        try:
            self_test()
            self.state = "ready"
        except Exception as err:  # noqa: BLE001 - any failure is reported, not raised
            self.state = "failed"
            self.error = f"{type(err).__name__}: {err}"
        finally:
            self._ready.set()


def self_test() -> None:
    """Load the kernel, build a 10 mm cube and check its volume.

    Raises when the kernel cannot load or measures wrong.
    """
    from build123d import Box  # noqa: PLC0415 - loading late is the point

    volume = Box(10, 10, 10).volume
    if abs(volume - 1000.0) > 1e-6:
        raise RuntimeError(f"a 10 mm cube measured {volume} mm³")


def versions() -> dict[str, str]:
    """The worker build and the versions its results depend on."""
    return {
        "worker": __version__,
        "python": platform.python_version(),
        "build123d": metadata.version("build123d"),
        "ocp": metadata.version(OCP_DISTRIBUTION),
    }


def health(kernel: Kernel) -> dict[str, Any]:
    """The `health` result: versions and the kernel's state."""
    result: dict[str, Any] = {**versions(), "kernel": kernel.state}
    if kernel.error is not None:
        result["kernel_error"] = kernel.error
    return result


def error(id_: Any, code: int, message: str) -> dict[str, Any]:
    """A JSON-RPC error reply."""
    return {"jsonrpc": "2.0", "id": id_, "error": {"code": code, "message": message}}


def serve(inp: BinaryIO, out: BinaryIO, kernel: Kernel) -> int:
    """Answer messages until `shutdown` or the end of input. Returns the exit code."""
    while True:
        try:
            body = frame.read_body(inp)
        except frame.FrameError as err:
            print(f"protocol error: {err}", file=sys.stderr, flush=True)
            return 2
        if body is None:
            return 0
        try:
            message = json.loads(body)
        except (UnicodeDecodeError, json.JSONDecodeError) as err:
            frame.write(out, error(None, PARSE_ERROR, f"the body is not JSON: {err}"))
            continue
        if not isinstance(message, dict) or message.get("jsonrpc") != "2.0" \
                or not isinstance(message.get("method"), str):
            id_ = message.get("id") if isinstance(message, dict) else None
            frame.write(out, error(id_, INVALID_REQUEST, "not a JSON-RPC 2.0 request"))
            continue
        if "id" not in message:
            continue  # a notification: no reply
        id_, method = message["id"], message["method"]
        if method == "health":
            frame.write(out, {"jsonrpc": "2.0", "id": id_, "result": health(kernel)})
        elif method == "shutdown":
            frame.write(out, {"jsonrpc": "2.0", "id": id_, "result": {}})
            return 0
        else:
            frame.write(out, error(id_, METHOD_NOT_FOUND, f"method not found: {method}"))


def claim_stdout() -> BinaryIO:
    """Keep standard output for messages and send everything else to the log."""
    sys.stdout.flush()
    protocol = os.fdopen(os.dup(1), "wb", buffering=0)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    return protocol


def main(argv: list[str] | None = None) -> int:
    """Run the worker, or with `--self-test` load the kernel and print versions."""
    parser = argparse.ArgumentParser(prog="python -m acw_geometry")
    parser.add_argument("--self-test", action="store_true",
                        help="load the kernel, build a cube, print versions as JSON and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        self_test()
        print(json.dumps({**versions(), "kernel": "ready"}, sort_keys=True))
        return 0

    protocol = claim_stdout()
    kernel = Kernel()
    kernel.start()
    return serve(sys.stdin.buffer, protocol, kernel)
