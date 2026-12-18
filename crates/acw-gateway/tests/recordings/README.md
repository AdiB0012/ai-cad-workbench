# Gateway recordings

The contract tests in `../contract.rs` replay these answers to each adapter on
every commit (docs/architecture.md, "Tests"). One folder per adapter.

- `request.json` is the request body the adapter must send for the test
  conversation. `ACW_BLESS=1 cargo test -p acw-gateway --test contract`
  rewrites it after a deliberate change; review the diff.
- `<case>.sse` is a streamed answer, and `<case>.json` an error answer.
- `<case>.expect.json` says what the server answers with (`status`, and
  `content_type` when it is not the default) and what the adapter must make
  of it: the `text` and `stop` and `usage` of a reply, or the `error` code and
  part of its detail.

## Where the answers come from

The cases checked in so far are written by hand from each provider's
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
- No personal data in the conversation.
