# Gateway recordings

The contract tests in `../contract.rs` replay these answers to each adapter on
every commit (docs/architecture.md, "Tests"). One folder per adapter.

- `request.json` is the request body the adapter must send for the test
  conversation. `ACW_BLESS=1 cargo test -p acw-gateway --test contract`
  rewrites it after a deliberate change; review the diff.
- `<case>.sse` is a stream, sent with status 200 as `text/event-stream`.
  `<case>.json` is an error answer, sent as `application/json` with the
  status in the expectation's `http_status`.
- `<case>.expect.json` says what the adapter must make of the answer: the
  `text` it streamed, then the `stop` and `usage` of a reply, or the `error`
  with its `code` and whole `detail`. `usage` names the tokens read from the
  provider's prompt cache and written to it where there are any. A `content` list, where given, is the
  reply's parts in order: `text`, `tool_call` and `opaque` (a thinking block
  the adapter sends back unchanged). `thought`, where given, says whether
  the model reasoned before or between its text (F-302); the adapter must
  also have told the sink so.
- `tools/` holds the cases of a tool loop, with their own `request.json`:
  the conversation of `common::tool_conversation`, with a tool offered, an
  earlier reply that called it, and the results.

## Claude Code

`claude_code/` holds what Claude Code prints on stdout with
`--output-format stream-json`, one JSON frame per line, for the contract
tests in `../claude_code.rs`. A stand-in program, `acw-fake-claude-code`,
replays a file and logs the arguments, environment and input it was given.
Lines that start with `//` are comments the stand-in skips.

`text.jsonl` was recorded from Claude Code 2.1.353 against a fake Messages
API on this computer, so no account was involved. The session id and the
message uuids are replaced with made-up ones, the working folder is `/work`,
and the timing fields and Claude Code's own summary frame are left out.
`tools.jsonl` was recorded the same way from Claude Code 2.1.355 with an MCP
server on this computer: a step that calls two tools, one that calls one, and
the answer. With `--mcp-config`, the stand-in is a client of the server named
there: it lists the server's tools in the `init` frame, and where the
recording gives the model a tool's result, it makes that call and gives the
call's own result.
`not_signed_in.jsonl` keeps the frames Claude Code printed without a
sign-in, with Claude Code's usual message. `max_tokens.jsonl` and
`rate_limited.jsonl` are edited by hand from those, in the shape the Agent
SDK's types give. The first line of each file says which it is.

## Where the answers come from

`live.sse` in each folder is a real answer, recorded by the live check. Its
first line names the model. In the Anthropic recording, the message id and
the thinking signature are replaced with made-up values.

The other cases are written by hand from each provider's
documented format, not recorded from a live server. The first lines of each
stream say so in an SSE comment, which every client skips. They name the
server whose shape they follow, such as Ollama, OpenRouter or vLLM.

A `.json` file holds no comment, so this is where one comes from:
`openai_compatible/tools/broken_call.json` was recorded from Ollama 0.40.26,
whose own parser could not read the tool call a small model wrote (ACW-213).
`broken_call_stream.sse` beside it is the same failure once a piece of the
reply had gone out: the error then comes inside the stream.

The weekly live check can add real recordings:

```text
ACW_LIVE_RECORD=1 ACW_LIVE_ANTHROPIC_KEY=... cargo test -p acw-gateway --test live -- --ignored
```

It writes `live.sse` and `live.expect.json` into the adapter's folder.

## Before committing a recording

The repository is public (`.claude/rules/security.md`).

- No key, token or account data. Search the file for the key you used and for
  `sk-`, `Bearer` and `x-api-key`.
- No organisation or request IDs that tie it to an account. Replace them with
  made-up ones of the same shape.
- No message ids and no thinking signatures. The recorder writes them as they
  came: replace them with made-up ones, and say so in a comment line.
- A comment line names the server, such as Ollama and its version.
- No personal data in the conversation.
