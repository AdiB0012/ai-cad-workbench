# Appendix A checker

Ticket ACW-20. Spike code only: never shipped. In R1 the tools are defined in Rust, and these checks become its tests (NF-24).

`check_tools.py` checks `docs/appendix-a/tools-v1.json`:

- **The contract.** Every tool has `name@version`, group, effect, risk, executor, input, measurements and errors from the fixed list (`docs/architecture.md`, "Tool layer contract").
- **The tool rules** (`.claude/rules/tools.md`). Every numeric field, in any form and behind any `$ref`, carries its unit in its name. Sizes are bounded above zero. A fit-critical tool refuses every diameter or depth field the fit table sets, wherever it sits in the input.
- **The examples.** Each one fits its schemas.
- **Edits.** A `set_feature` edit, merged into the feature, must pass the add tool's schema (`validate_edit`).
- **Requirements.** Every cited ID exists in the Pflichtenheft or the architecture.
- **Appendix B.** Every feature type has an add tool, and every feature tool's example becomes a valid feature-graph entry.
- **The appendix text.** Its catalogue table matches the JSON.

From the repository root:

```bash
uv sync --frozen --project spike/appendix-a
```

```bash
uv run --frozen --project spike/appendix-a python spike/appendix-a/check_tools.py
```

```bash
uv run --frozen --project spike/appendix-a pytest spike/appendix-a
```

The tests prove that the catalogue passes, and that each check refuses a catalogue that breaks it.

Versions: jsonschema 4.26.0 (MIT) and pytest 9.2.0 (MIT), locked with hashes in `uv.lock`.
