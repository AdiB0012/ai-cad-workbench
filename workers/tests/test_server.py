"""The worker's message loop, and the real worker in its own process."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

import pytest

from acw_geometry import frame, server

WORKERS = Path(__file__).resolve().parents[1]


def requests(*messages: Any) -> io.BytesIO:
    data = io.BytesIO()
    for message in messages:
        if isinstance(message, bytes):
            data.write(b"Content-Length: %d\r\n\r\n" % len(message) + message)
        else:
            frame.write(data, message)
    data.seek(0)
    return data


def replies(out: io.BytesIO) -> list[dict[str, Any]]:
    stream = io.BytesIO(out.getvalue())
    found = []
    while (body := frame.read_body(stream)) is not None:
        found.append(json.loads(body))
    return found


def call(id_: int, method: str) -> dict[str, Any]:
    return {"jsonrpc": "2.0", "id": id_, "method": method, "params": {}}


def kernel(state: str, error: str | None = None) -> server.Kernel:
    k = server.Kernel()
    k._status = (state, error)
    return k


def test_health_answers_while_the_kernel_loads() -> None:
    out = io.BytesIO()
    code = server.serve(requests(call(1, "health")), out, kernel("loading"))
    assert code == 0
    [reply] = replies(out)
    assert reply["id"] == 1
    result = reply["result"]
    assert result["kernel"] == "loading"
    assert set(result) == {"worker", "python", "build123d", "ocp", "kernel"}


def test_a_failed_kernel_says_why() -> None:
    out = io.BytesIO()
    server.serve(requests(call(1, "health")), out, kernel("failed", "ImportError: OCP"))
    [reply] = replies(out)
    assert reply["result"]["kernel"] == "failed"
    assert reply["result"]["kernel_error"] == "ImportError: OCP"


def test_shutdown_answers_and_ends_the_loop() -> None:
    out = io.BytesIO()
    code = server.serve(requests(call(1, "shutdown"), call(2, "health")), out, kernel("ready"))
    assert code == 0
    assert replies(out) == [{"jsonrpc": "2.0", "id": 1, "result": {}}]


def test_unknown_methods_bad_json_and_notifications() -> None:
    out = io.BytesIO()
    server.serve(
        requests(
            call(1, "rebuild_part"),
            b"{not json",
            {"jsonrpc": "2.0", "method": "health"},  # a notification: no reply
            {"id": 4, "method": "health"},  # not JSON-RPC 2.0
            call(5, "health"),
        ),
        out,
        kernel("ready"),
    )
    got = replies(out)
    assert [r.get("id") for r in got] == [1, None, 4, 5]
    assert got[0]["error"]["code"] == server.METHOD_NOT_FOUND
    assert got[1]["error"]["code"] == server.PARSE_ERROR
    assert got[2]["error"]["code"] == server.INVALID_REQUEST
    assert got[3]["result"]["kernel"] == "ready"


def test_a_broken_frame_stops_the_worker() -> None:
    out = io.BytesIO()
    assert server.serve(io.BytesIO(b"garbage\r\n\r\n"), out, kernel("ready")) == 2
    assert out.getvalue() == b""


def test_a_kernel_that_fails_to_load_reports_state_and_reason_together(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def broken() -> None:
        raise ImportError("no OCP")

    monkeypatch.setattr(server, "self_test", broken)
    k = server.Kernel()
    assert k.status() == ("loading", None)
    k.start()
    assert k.wait(10)
    assert k.status() == ("failed", "ImportError: no OCP")
    assert server.health(k)["kernel_error"] == "ImportError: no OCP"


def test_a_large_message_crosses_a_pipe_whole() -> None:
    # Far more than a pipe holds: the writer blocks and goes on until every
    # byte is out, and the reader gets the whole body.
    read_end, write_end = os.pipe()
    message = {"jsonrpc": "2.0", "id": 1, "result": {"data": "x" * (8 * 1024 * 1024)}}
    got: list[bytes | None] = []
    with os.fdopen(read_end, "rb") as reader:
        thread = threading.Thread(target=lambda: got.append(frame.read_body(reader)))
        thread.start()
        with os.fdopen(write_end, "wb") as writer:
            frame.write(writer, message)
        thread.join(30)
    assert got and got[0] is not None
    assert json.loads(got[0]) == message


def run_python(code: str) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        [sys.executable, "-c", code], cwd=WORKERS, capture_output=True, timeout=60, check=True
    )


def test_printed_output_goes_to_the_log_never_to_the_pipe() -> None:
    # Python's print, a write to file descriptor 1 as C++ code does, and the
    # protocol's own message: only the message reaches standard output.
    done = run_python(
        "import io, os\n"
        "from acw_geometry.server import claim_stdout\n"
        "from acw_geometry import frame\n"
        "pipe = claim_stdout()\n"
        "assert isinstance(pipe, io.BufferedWriter), type(pipe)\n"
        "print('from python')\n"
        "os.write(1, b'from the kernel')\n"
        "frame.write(pipe, {'ok': True})\n"
    )
    assert done.stdout == b'Content-Length: 11\r\n\r\n{"ok":true}'
    assert b"from python" in done.stderr
    assert b"from the kernel" in done.stderr


@pytest.mark.skipif(sys.platform != "win32", reason="the standard output handle is Windows'")
def test_native_writes_to_the_windows_output_handle_go_to_the_log() -> None:
    # What a DLL with its own C runtime does: WriteFile on the handle that
    # GetStdHandle(STD_OUTPUT_HANDLE) gives.
    done = run_python(
        "import ctypes\n"
        "from ctypes import wintypes\n"
        "from acw_geometry.server import claim_stdout, STD_OUTPUT_HANDLE\n"
        "from acw_geometry import frame\n"
        "pipe = claim_stdout()\n"
        "k32 = ctypes.WinDLL('kernel32', use_last_error=True)\n"
        "k32.GetStdHandle.argtypes = (wintypes.DWORD,)\n"
        "k32.GetStdHandle.restype = wintypes.HANDLE\n"
        "k32.WriteFile.argtypes = (wintypes.HANDLE, ctypes.c_char_p, wintypes.DWORD,\n"
        "                          ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p)\n"
        "k32.WriteFile.restype = wintypes.BOOL\n"
        "text = b'from native code'\n"
        "n = wintypes.DWORD()\n"
        "assert k32.WriteFile(k32.GetStdHandle(STD_OUTPUT_HANDLE), text, len(text),\n"
        "                     ctypes.byref(n), None), ctypes.get_last_error()\n"
        "frame.write(pipe, {'ok': True})\n"
    )
    assert done.stdout == b'Content-Length: 11\r\n\r\n{"ok":true}'
    assert b"from native code" in done.stderr


def test_the_real_worker_loads_the_kernel_and_stops_cleanly() -> None:
    worker = subprocess.Popen(
        [sys.executable, "-m", "acw_geometry"],
        cwd=WORKERS,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env={**os.environ, "PYTHONPATH": str(WORKERS)},
    )
    assert worker.stdin is not None and worker.stdout is not None
    try:
        deadline = time.monotonic() + 120
        state = "loading"
        n = 0
        while state == "loading" and time.monotonic() < deadline:
            n += 1
            frame.write(worker.stdin, call(n, "health"))
            body = frame.read_body(worker.stdout)
            assert body is not None
            reply = json.loads(body)
            assert reply["id"] == n
            state = reply["result"]["kernel"]
            if state == "loading":
                time.sleep(0.05)
        assert state == "ready", reply
        frame.write(worker.stdin, call(n + 1, "shutdown"))
        assert json.loads(frame.read_body(worker.stdout) or b"null")["result"] == {}
        assert worker.wait(timeout=30) == 0
    finally:
        worker.kill()
        worker.wait()


def test_self_test_prints_versions() -> None:
    done = subprocess.run(
        [sys.executable, "-m", "acw_geometry", "--self-test"],
        cwd=WORKERS, capture_output=True, timeout=120, check=True,
    )
    report = json.loads(done.stdout)
    assert report["kernel"] == "ready"
    assert report["python"].startswith("3.12.")
