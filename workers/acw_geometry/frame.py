"""The wire format: JSON-RPC 2.0 messages with a length prefix.

The same form as `crates/acw-workers/src/frame.rs`:

    Content-Length: 54\\r\\n
    \\r\\n
    {"jsonrpc":"2.0","id":1,"method":"health","params":{}}

The length counts the body's bytes.
"""

from __future__ import annotations

import json
from typing import Any, BinaryIO

# The largest message body, as in the core: meshes travel by handle (AD-05).
MAX_BODY = 64 * 1024 * 1024
# The longest header line.
MAX_HEADER_LINE = 128


class FrameError(Exception):
    """A message that does not follow the wire format."""


def write(stream: BinaryIO, message: Any) -> None:
    """Write one message and flush it."""
    body = json.dumps(message, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    if len(body) > MAX_BODY:
        raise FrameError(f"a message of {len(body)} bytes is over the limit")
    stream.write(b"Content-Length: %d\r\n\r\n" % len(body))
    stream.write(body)
    stream.flush()


def read_body(stream: BinaryIO) -> bytes | None:
    """Read one message body. None means the stream ended before a message began.

    Like the core's reader, it takes LF or CRLF line ends and skips header
    fields other than Content-Length.
    """
    length: int | None = None
    first = True
    while True:
        line = stream.readline(MAX_HEADER_LINE + 1)
        if not line:
            if first:
                return None
            raise FrameError("the stream ended inside a header")
        first = False
        if len(line) > MAX_HEADER_LINE or not line.endswith(b"\n"):
            raise FrameError("a header line is too long")
        text = line.rstrip(b"\r\n")
        if not text:
            break
        name, sep, value = text.partition(b":")
        if not sep:
            raise FrameError(f"not a header line: {text!r}")
        if name.strip().lower() == b"content-length":
            try:
                length = int(value.strip())
            except ValueError:
                raise FrameError(f"not a length: {value.strip()!r}") from None
            if length < 0 or length > MAX_BODY:
                raise FrameError(f"a message of {length} bytes is over the limit")
    if length is None:
        raise FrameError("a message without Content-Length")
    body = stream.read(length)
    if len(body) != length:
        raise FrameError("the stream ended inside a message")
    return body
