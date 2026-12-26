# AI CAD Workbench — rules every task needs

**AI CAD Workbench** is a desktop app where an AI agent builds parametric CAD models from plain language. The agent changes a model only through typed, validated tools, so every result can be manufactured. Its first target is FDM printing on a Bambu Lab P1; its reference project is a 1:7 RC Formula 1 car.

**Core rule:** the AI decides *what* to build; deterministic tools decide the exact numbers. Fits, wall thickness, gear mesh and layout values come from tools and data, never from a language model.

A rule for one area is in `.claude/rules/` and loads with the files it covers. A procedure is a skill in `.claude/skills/` and loads when it is used. §2 says how both change.

## Workflow

How the owner wants agents to work. Only the owner changes this list.

- Work through the Jira board `ACW`. When a ticket is done, take the next one and keep going until the owner says stop.
- Every ticket that touches code gets a pull request. Notify the owner when it opens.
- A separate review agent reviews each pull request and posts one review with inline comments. It writes the review to a new file named after the pull request and checks that the commit is the pull request's head.
- Fix every finding, reply to each comment, resolve its thread, then merge. Fixes do not get a second review unless the owner asks.
- Move the ticket from In Progress to In Review to Done, with a comment at each step.
- Owner decisions often arrive in chat. Record each on its Jira ticket, and in the documents with the next pull request that touches them (architecture AD table, spec section 11).
- When the owner says stop, commit and push the work in progress to its branch, comment on the ticket and stop.
- The UI mockups set the direction, not the rules: [mockups](https://claude.ai/artifact/DrU5sC6wtKvjRiVRybpWGB) (public link). Where they conflict with the documents, the documents win. Record each difference on the ticket and in the pull request.

| To do this | Use the skill |
| --- | --- |
| Take a ticket from the board to the merge, or resume one | `.claude/skills/ticket/SKILL.md` |
| Review a pull request | `.claude/skills/review-pr/SKILL.md` |
| Build, and run checks and tests | `.claude/skills/run-tests/SKILL.md` |
| Start the real app, click through it, take pictures, slice a part | `.claude/skills/drive-app/SKILL.md` |

**Names.** One ticket per branch and pull request.

| | For a ticket | Setup that belongs to no ticket: documents, rules, tooling |
| --- | --- | --- |
| Branch | `ACW-<n>-<short-description>`, lowercase words with hyphens. Also in a cloud session: a `claude/...` name it was given is not used | `setup/<short-description>` |
| Pull request | `ACW-<n>: <what changes>`, with the requirement IDs, such as `ACW-25: named parameters with units (F-102)` | `Setup: <what changes>` |

Commits cite the requirement IDs they implement. Product code always has a ticket.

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
| What belongs to a ticket, what waits on the owner, and what did an agent choose for them? | The ticket in the Jira project `ACW`. Its closing comment has a part "For the owner". Spike notes, fit-coupon results and logged hours go on their tickets |
| What exists, and what comes next? | The code and `git log`. What comes next is the owner's call |

- **Read before you build** every requirement and section the change touches or could contradict, and only those. The documents are far too long to read or grep whole, so ask for the part: `python3 tools/spec.py F-109 AD-17` prints the rows of these IDs and names the sections about them, and `section "<heading>"`, `find "<words>"` and `toc` do the rest. Ask for every ID in one call.
- **Code follows the documents.** If code has to differ from them, stop and say so. Once the owner agrees, change the document in the same pull request.
- **Priority and release are the owner's call.** Build for the release a ticket belongs to. Open decisions (spec section 11, and ADs with the status "Proposed" or "Confirm in R0") are not settled: raise them, don't decide them silently in code.

## 1. Stack

Rust core (Tauri 2, Tokio) · Svelte and TypeScript UI with Three.js · Python geometry worker (build123d on OpenCascade) over JSON-RPC 2.0 on stdio · TOML and JSON project files · SQLite library.

The reason for each part: spec section 8, "Technology choices". A part is settled only when its AD entry says so.

## 2. Changing these rules

- **Agents propose, the owner decides.** An agent edits this file, the rules or the skills only when the owner asks, or to keep a line true when its change renames or moves what the line names. Otherwise it proposes the line and where it goes.
- **One home per line.** What the app does goes to the Pflichtenheft and how it is built to the architecture. A rule for some paths goes to the `.claude/rules/` file whose `paths:` cover them, a procedure to a skill, and something that must always hold to a test or a check. Only a rule every task needs comes here.
- **What goes nowhere.** Not a list or layout the code can show, not a copy of the documents, not status, and not a story of how something was found. Notes, open checks and agent choices go on the ticket, never in a file here. A document has no version and no change table, since git keeps both.
- **Edit, don't append.** A new line replaces or sharpens the one it refines, for a mistake that happened, not for one that might.
- **Budgets** and names are checked by `python3 tools/check_rules.py`, which the lint layer runs. Sections are cited as `CLAUDE.md §N`: keep the numbers.

## 3. This repository is public

Treat every commit as published: no key, token or other secret; no personal data, printer serial number, IP address or local path with a user name; and no file whose licence forbids passing it on, such as a manufacturer's STEP file, a datasheet or a commercial RC kit. The rest: `.claude/rules/security.md`.
