"""The wire format matches the core's (crates/acw-workers/src/frame.rs)."""

from __future__ import annotations

import io

import pytest

from acw_geometry import frame


def test_a_message_round_trips() -> None:
    out = io.BytesIO()
    frame.write(out, {"jsonrpc": "2.0", "id": 1, "method": "health", "params": {}})
    data = out.getvalue()
    assert data.startswith(b"Content-Length: 54\r\n\r\n")
    assert frame.read_body(io.BytesIO(data)) == data.split(b"\r\n\r\n", 1)[1]


def test_lengths_count_bytes_not_characters() -> None:
    out = io.BytesIO()
    frame.write(out, {"unit": "mm³"})
    header, body = out.getvalue().split(b"\r\n\r\n", 1)
    assert header == b"Content-Length: %d" % len(body)
    assert len(body) > len('{"unit":"mm³"}')


def test_lf_line_ends_and_other_headers_are_read_like_the_core() -> None:
    data = b"Content-Type: x\nContent-Length: 2\n\n{}"
    assert frame.read_body(io.BytesIO(data)) == b"{}"


def test_a_clean_end_before_a_message_is_none() -> None:
    assert frame.read_body(io.BytesIO(b"")) is None


@pytest.mark.parametrize(
    "data",
    [
        b"Content-Length: 5\r\n\r\n{}",  # ends inside the body
        b"Content-Length: 2\r\n",  # ends inside the header
        b"\r\n{}",  # no length
        b"Content-Length: two\r\n\r\n{}",
        b"Content-Length: -1\r\n\r\n",
        b"no colon here\r\n\r\n",
        b"X-Long: " + b"x" * 200 + b"\r\n\r\n",
        b"Content-Length: %d\r\n\r\n" % (frame.MAX_BODY + 1),
    ],
)
def test_broken_frames_are_refused(data: bytes) -> None:
    with pytest.raises(frame.FrameError):
        frame.read_body(io.BytesIO(data))
