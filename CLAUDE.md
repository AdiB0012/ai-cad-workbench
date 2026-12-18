# AI CAD Workbench — development rules

**AI CAD Workbench** is a desktop app where an AI agent builds parametric CAD models from plain language. The agent changes a model only through typed, validated tools, so every result can be manufactured. Its first target is FDM printing on a Bambu Lab P1; its reference project is a 1:7 RC Formula 1 car.

**Core rule:** the AI decides *what* to build; deterministic tools decide the exact numbers. Fits, wall thickness, gear mesh and layout values come from tools and data, never from a language model.

The detail lives in `.claude/rules/`. A rules file without `paths:` loads in every session; one with `paths:` loads with the files it matches. §2 says how rules change.

## 0. Where the truth lives

| Question | Canonical source |
| --- | --- |
| What must the app do, in which release, and how is it accepted? | `docs/pflichtenheft.md`: requirements by ID (F, NF, D, UC, AC), releases and gates (section 9), acceptance criteria (section 10) |
| How is it built: processes, crates, data, agent, worker? | `docs/architecture.md` |
| Which decisions are settled, and which are open? | `docs/architecture.md`, "Decisions and open questions" (AD-xx with their status); spec section 11, "Open decisions" |
| Where does a crate, worker or file go? | `docs/architecture.md`, "Repository layout" |
| What does a tool take and return? | Appendix A, `docs/appendix-a-tools.md`; the contract in `docs/architecture.md`, "Tool layer contract" |
| What does a feature graph hold, and how are faces named? | Appendix B, `docs/appendix-b-feature-graph.md`; `docs/architecture.md`, "Geometry worker, feature graph and stable references" |
| What does a term mean? | Spec section 12, "Glossary" |
| Which ticket does the work belong to? | Jira project `ACW`. Spike notes, fit-coupon results and logged hours go on their tickets. Branch and pull request names: `.claude/rules/git.md` |
| What exists, and what comes next? | The code and `git log`; where work stands, in `memory.md`. What comes next is the owner's call |
| How does the owner want agents to work, and what waits on the owner? | `memory.md` |

- **Read before you build** every requirement and section the change touches or could contradict, and only those. Both documents are long: search for the ID or heading instead of reading them whole.
- **Code follows the documents.** If code has to differ from them, stop and say so (`.claude/rules/specification.md`).
- **Memory:** read @memory.md at the start of every session. It holds what the documents, the code and Jira do not: the owner's working agreements, decisions not yet in the documents, questions waiting on the owner and where work stands. Update it in the pull request whose work changes it.

## 1. Stack

Rust core (Tauri 2, Tokio) · Svelte and TypeScript UI with Three.js · Python geometry worker (build123d on OpenCascade) over JSON-RPC 2.0 on stdio · TOML and JSON project files · SQLite library.

The reason for each part: spec section 8, "Technology choices". A part is settled only when its AD entry says so.

## 2. Changing these rules

- **Agents propose, the owner decides.** An agent edits this file or `.claude/rules/` only when the owner asks, or to keep a rule true when its change renames or moves what the rule names. Otherwise it proposes the line and where it goes.
- **No status.** Nothing in this file or the rules says which phase the project is in, what exists yet, what is planned or what holds "now": that goes out of date the day it changes. State lives in the code, `git log` and `memory.md`; the release plan lives in the spec.
- **One home per line.** What the app does goes to the Pflichtenheft, how it is built to the architecture, a rule for some paths to the `.claude/rules/` file whose `paths:` cover them, and something that must always hold to a test or check. Only a rule every task needs comes here.
- **Point, don't copy.** Never copy a requirement, table, layout or count from the documents: a copy drifts from the original.
- **Budgets:** this file at most 200 lines, a rules file and `memory.md` at most 100 each. Sections are cited as `CLAUDE.md §N`: keep the numbers.
