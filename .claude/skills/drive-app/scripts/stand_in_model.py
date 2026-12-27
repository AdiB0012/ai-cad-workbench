#!/usr/bin/env python3
"""A stand-in for Ollama on port 11434, so that the real app runs a whole
turn without a model and without cost: it gives the replies of a file, one
for each request, and the last one again when they run out.

    python3 stand_in_model.py replies.json requests/

replies.json: {"replies": [{"text": "...", "calls": [{"tool": "create_part", "input": {...}}]}]}
Each request the app sends is kept in requests/ as <n>.json.
"""

from __future__ import annotations

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

WINDOW = 65_536
MODEL = "stand-in:8b"
SHOW = {
    "capabilities": ["completion", "tools"],
    "parameters": f"num_ctx {WINDOW}",
    "model_info": {"general.architecture": "stand-in", "stand-in.context_length": WINDOW},
}


class Handler(BaseHTTPRequestHandler):
    replies: list[dict] = []
    requests = Path()
    asked = 0

    def log_message(self, *args: object) -> None:
        pass

    def answer(self, body: object) -> None:
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def event(self, delta: dict, finish: str | None = None) -> None:
        chunk = {
            "id": "stand-in",
            "object": "chat.completion.chunk",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
        }
        self.wfile.write(b"data: " + json.dumps(chunk).encode() + b"\n\n")

    def do_GET(self) -> None:
        self.answer({"object": "list", "data": [{"id": MODEL, "object": "model"}]})

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers["content-length"]))
        if self.path == "/api/show":
            self.answer(SHOW)
            return
        number = Handler.asked
        Handler.asked += 1
        (self.requests / f"{number + 1}.json").write_bytes(body)
        reply = self.replies[min(number, len(self.replies) - 1)]
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        self.event({"role": "assistant", "content": reply["text"]})
        calls = reply.get("calls", [])
        for index, call in enumerate(calls):
            function = {"name": call["tool"], "arguments": json.dumps(call["input"])}
            self.event({"tool_calls": [{"index": index, "id": f"call_{number}_{index}", "type": "function", "function": function}]})
        self.event({}, "tool_calls" if calls else "stop")
        self.wfile.write(b"data: [DONE]\n\n")


def main() -> int:
    Handler.replies = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))["replies"]
    Handler.requests = Path(sys.argv[2])
    Handler.requests.mkdir(parents=True, exist_ok=True)
    ThreadingHTTPServer(("127.0.0.1", 11434), Handler).serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main())
