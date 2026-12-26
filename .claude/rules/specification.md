---
paths:
  - "docs/**"
---

# Changing the documents

`docs/pflichtenheft.md` says what to build, `docs/architecture.md` says how. Appendix A is the tool catalogue, Appendix B the feature-graph schema.

- Requirement IDs: F functional, NF non-functional, D data, UC use case, AC acceptance criterion. Architecture decisions are AD-xx.
- Don't pull a requirement from a later release forward without the owner's go-ahead. Don't change a priority or a release; propose the change and say why.
- Must items never move to a later release. If time runs short, Should and Could items move, together with their acceptance criteria.
- A document says what holds, not what changed: no version, no date and no change table. The commit and the pull request say what changed and why.
- **Edit the section that has the subject** instead of adding a paragraph beside it, and keep a paragraph or table row under about 600 characters, so that `tools/spec.py` can print the part a task needs.
- Documents are in English, in the same plain style: short sentences, one idea each, no marketing words.
