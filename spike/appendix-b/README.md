# Appendix B checker

Ticket ACW-21. Spike code only: never shipped. In R1 the core does these checks in Rust.

`check_graph.py` checks a part file against Appendix B (`docs/appendix-b-feature-graph.md`). It runs the JSON Schema first, then the rules of section 6 that a schema cannot express. It does not check rule 5, intent ids, because that needs the project's `intent.jsonl`.

From the repository root:

```bash
uv sync --frozen --project spike/appendix-b
```

```bash
uv run --frozen --project spike/appendix-b python spike/appendix-b/check_graph.py docs/appendix-b/chassis.feat.json
```

```bash
uv run --frozen --project spike/appendix-b pytest spike/appendix-b
```

Add `--release R1` to refuse the cross-part references that R1 reserves. The tests prove that the sample is valid, and that each rule refuses a file that breaks it.

Versions: jsonschema 4.26.0 (MIT) and pytest 9.2.0 (MIT), locked with hashes in `uv.lock`.
