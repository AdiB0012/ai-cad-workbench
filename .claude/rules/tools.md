---
paths:
  - "crates/acw-tools/**"
  - "crates/acw-core/**"
  - "crates/acw-agent/**"
  - "crates/acw-gateway/**"
  - "crates/acw-mcp/**"
  - "workers/**"
  - "schemas/**"
  - "eval/**"
  - "docs/appendix-a-tools.md"
---

# Tool contract

Full contract: `docs/architecture.md`, "Tool layer contract". Catalogue: Appendix A.

- A tool is defined once, in Rust. Its JSON Schema, documentation and MCP descriptor are generated from that definition (NF-24). Never hand-edit files in `schemas/`.
- Every tool has `name@version`, `group`, an `input` schema, `effect` (`read`, `propose`, `io`), `risk` (`safe`, `confirm`, `never_ai`), an `executor`, a `result` schema and its list of `errors`.
- A released tool version never changes. A change is a new version (`add_hole@2`). Old projects open through file migrations; an action log replays only on the tool versions that wrote it (NF-22).
- Inputs are validated in Rust before dispatch. Every length and angle carries its unit; internally lengths are `f64` millimetres (NF-21). Numeric fields carry their unit in the name: `hole_d_mm`, `angle_deg`.
- Every tool returns the same envelope: `ok`, `change`, `measure`, `warnings`, `affected`.
- Errors use the fixed codes `INVALID_INPUT`, `REF_NOT_FOUND`, `REF_AMBIGUOUS`, `KERNEL_FAILED`, `CHECK_FAILED`, `LIMIT_EXCEEDED`, `WORKER_CRASHED`, `DENIED`. Each names where it happened (part, feature, reference) and carries up to three fixes (F-214).
- The AI names the intent; the tool computes the number. `add_hole(kind="heat_insert", size="M3")` is right. A fit-critical tool that takes a raw diameter from the model is wrong (spec section 4.5).
- Results say where a number came from, for example `"fit_source": "default:P1S/PETG"`, and warn while the fit table is uncalibrated.
- A new or changed tool comes with unit tests and at least one evaluation task in `eval/tasks/`.
