# Working with the specification

`docs/pflichtenheft.md` says what to build. `docs/architecture.md` says how. Code follows both.

- Requirement IDs: F functional, NF non-functional, D data, UC use case, AC acceptance criterion. Architecture decisions are AD-xx. Cite IDs in commit messages, PR titles, and in code comments where a requirement explains a choice, for example `// F-503: insert hole size comes from the fit table`.
- Build for the current release only (R0 now). Don't pull a later requirement forward without the owner's go-ahead, but do leave the hooks listed in `docs/architecture.md`, "Hooks R1 must leave for later".
- Priority and release are the owner's call. Don't change them; propose the change and say why.
- Must items never move to a later release. If time runs short, Should and Could items move, together with their acceptance criteria.
- Items marked ★ were added by the architect. They carry the same weight as the rest.
- Open decisions (spec section 11, and ADs with status "Confirm in R0") are not settled. Don't decide them silently in code; raise them.
- If the code has to differ from the spec, stop and say so. Once the owner agrees, update the document in the same PR: bump its version and add a row to its change table.
- Appendix A (tool catalogue) and Appendix B (feature-graph schema) are written in R0 as `docs/appendix-a-tools.md` and `docs/appendix-b-feature-graph.md`. R1 code does not start without them.
- Documents are in English, in the same plain style: short sentences, one idea each, no marketing words.
