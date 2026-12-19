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
  with its `code` and whole `detail`. A `content` list, where given, is the
  reply's parts in order: `text`, `tool_call` and `opaque` (a thinking block
  the adapter sends back unchanged).
- `tools/` holds the cases of a tool loop, with their own `request.json`:
  the conversation of `common::tool_conversation`, with a tool offered, an
  earlier reply that called it, and the results.

## Where the answers come from

`live.sse` in each folder is a real answer, recorded by the live check. Its
first line names the model. In the Anthropic recording, the message id and
the thinking signature are replaced with made-up values.

The other cases are written by hand from each provider's
documented format, not recorded from a live server. The first lines of each
stream say so in an SSE comment, which every client skips. They name the
server whose shape they follow, such as Ollama, OpenRouter or vLLM.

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
