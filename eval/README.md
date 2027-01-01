# The agent evaluation suite

85 tasks that measure how well a model builds parts with the app (spec section 10, "Agent evaluation suite"; AC-01, AC-02). 74 are the suite, and eleven harder ones from the reference car are a second set. How the runner works, and what passes a task, is in `docs/architecture.md`, "Evaluation".

| Group | Tasks | What they ask for |
| --- | --- | --- |
| `simple`, `fits`, `print_fix` | 20 | The tasks of R1: simple parts, parts with fits, and parts the print checks find fault with |
| `parametric` | 3 | Key sizes the user changes later, and two gears whose axles stand as far apart as the teeth need |
| `shapes` | 7 | Slots, round corners, a smooth loft, a duct that narrows round a bend, letters, a hollow body over an imported model, and one along lines traced on a drawing |
| `assembly` | 18 | Parts put together, screwed together and moved, a lid that snaps into its box, a wheel that steers and rolls, a steering arm and an upright for a wanted lock, a wheel that runs into a post on its way, what is in the way of what, which screw no key reaches, where a battery goes for the weight on the front wheels, a car that starts from a layout, one in another scale, the right one of two side pods, and a tray printed in pieces that follow it |
| `components` | 9 | Mounts and a tray for parts of the component library, a chassis around three of them, a frame for a shock at two lengths, a battery that is too long, another motor in a mount that is there, a push rod that is bought and not printed, and what to buy for a car |
| `recovery` | 4 | Requests that fail as they are said: a radius too large, a face that goes away under a hole, a part longer than the printer, a size that contradicts the library |
| `pictures`, `measuring` | 2 | A likely mistake that only a picture shows, and a size taken from a part that is there |
| `planning`, `memory`, `reasons` | 3 | The plan of a whole car, a decision that holds over several conversations, and why a value is what it is |
| `exports`, `materials` | 3 | A part as a file and in the slicer, the outline of a plate for a laser cutter and a whole car for a picture, and parts whose filament the user leaves open |
| `optimizing` | 2 | A bracket that prints badly as it stands, made ready to print, and a card holder whose prints went wrong |
| `runs` | 2 | Parts built stage by stage while the user is away (F-215). Of a planned rover one waits for an answer, and the user leaves one out. Of a deck too long for the printer, the first stage only sets sizes, and the plan names its two halves and its filament |
| `car` | 11 | The second set: bodywork, a wing named by its profile, longer parts, and two changes of each |

| Folder | Holds |
| --- | --- |
| `tasks/` | One file per task: what the user says and does, and the hidden checks |
| `reference/` | A right answer to each task, which plays the model in the tests |
| `setup/` | The hand edits that build the project a task starts from. |
| `files/` | The files those hand edits bring in, each named by its SHA-256 and drawn for this repository |
| `library/` | Components a task's user has in their library beside the built-in ones, as the form saves them |

`needs.json` beside them holds how many replies and tokens each reference solution takes. The app names the cost of a test from it, before anything runs (F-312).

No model sees any of these files. Only the user's messages reach it.

## Run it

The runner needs the geometry worker's Python: `ACW_PYTHON`, or the one in `target/python-runtime` (the run-tests skill, `.claude/skills/run-tests/SKILL.md`).

```bash
cargo run -p acw-eval -- list
cargo run -p acw-eval -- run --model reference
cargo run -p acw-eval -- run --model reference --task plate-two-holes
```

The reference solutions are free and prove the tasks.

The eleven tasks of the car are a set of their own, with a result of its own. They build bodywork and longer parts, and each part is changed twice. `run` and `estimate` leave them out, so a run of the suite costs what it did. Name the set to run it:

```bash
cargo run -p acw-eval -- run --model reference --group car
cargo run -p acw-eval -- estimate --group car
```

`--group` takes every other group as well, such as `--group fits`, and more than one. `list` shows them all. `--short` takes the five tasks of a short test.

A real model:

| Model | `--model` | Key | Cost |
| --- | --- | --- | --- |
| Claude on the API | `anthropic:claude-sonnet-5-5` | `ACW_LIVE_ANTHROPIC_KEY` | Per token: ask the owner first |
| Claude on the plan | `claude-code:claude-sonnet-5-5` | Claude Code, signed in on this computer | Counts against the plan's limits |
| A local model | `openai-compatible:<model>@http://127.0.0.1:11434/v1` | none | None |
| Another server | `openai-compatible:<model>@<base url>` | `ACW_EVAL_OPENAI_KEY`, if it takes one | The server's |

- `cargo run -p acw-eval -- estimate` says what a run costs on each Claude model, from the reference solutions. It plans with twice the least. That held for the 20 tasks of R1: 2.63 and 2.42 US dollars in the two runs of 2026-12-23, where it said about 2.40. The harder tasks may need more. `--record` also writes `needs.json`: do it for a new or changed task with `--task <id>`, and for both sets when a test says that the recorded ones no longer hold.
- `--max-usd 5` starts no further task once the run has cost 5 US dollars. The task that runs still ends, so a run can cost a little more. A model whose price is unknown is not held.
- `--min-pass 0.70` fails a run below that pass rate: 0.70 for AC-01, 0.40 for AC-02. It counts the 20 tasks of R1, which both name; the other groups show in the summary only. In a run of the car's tasks alone it counts those.
- `--window` sets the context window the turns go by: `detected` (a server that names it only of a loaded model, such as Ollama, loads the model first), `unknown` (nothing is cut until the server refuses a request as too long) or a number of tokens (F-307). With a number the reference model takes it too, so `--model reference --window 32768` shows for free that every task builds in the window of a small local model.
- A run of several stages needs a model that calls tools and a window of 64,000 tokens (F-215). For any other model the group `runs` is left out, and the summary says so.
- `--pictures off` gives the model no pictures of what it built (F-206); `on` is the default, as in the app. The summary says which it was, so two runs of one model show what the pictures are worth. That costs a paid model twice: ask the owner first.

**In the app**, "Test this model" in Settings, AI providers runs the short test or the whole suite on a model the user set up, and keeps the results side by side (F-312). It gives the score of the same run here. It holds a run at twice the cost it named, and `--max-usd` only starts no further task.

On GitHub, "Agent evaluation" (`.github/workflows/eval.yml`) runs either set by hand, and every release runs the suite without the car's tasks.

## Read the results

A run writes to `target/eval/<model>/<start time>/`:

- `summary.md`: the pass rate, the comparison with the last run, and why each task failed;
- `results.json`: the same in numbers;
- in both, a note where the model corrected a check of its own plan, with what the app measured before and after (F-204). The played user says yes to it, and the hidden checks still decide;
- in both, a note where the model answered in another language than the user's messages, with how the first such answer begins (ACW-209). It fails nothing;
- `transcripts/`: each task's conversation, with every tool call. Where a round starts a new one, they stand one after the other in the same file. A run by hand on GitHub also writes those of the failed tasks to its log. Read these for what no check measures: whether the model claims to be done before Verify, or argues with a failed verdict;
- `projects/`: each project as the model left it. The app opens them.

`latest.json` beside these folders is the last whole run, which the next one is compared with. A run of some groups has its own, such as `latest-car.json`. A release's run on GitHub sees the runs on `main` only, not an earlier release's.

The command ends with 0, with 1 when `--min-pass` is missed, and with 2 when there is no verdict: the run ended early, a task got no reply from the provider, or nothing started.

## Write a task

1. Write `tasks/<id>.toml` as a user would speak: no tool names, no hint at a check. Give every size, unless the task is about a missing one.
2. Change a part that is there, in a second round or on a project from `setup/`, so references have to hold.
3. Measure the result, not the way: prefer a box, a volume and holes to a feature type, since a part can be built in several ways. Use `feature` only where the type is the point, such as a pin that must take the fit table's clearance.
4. Never write a diameter that the fit table gives: a `hole` check names the kind and the size, and the runner asks the rules engine. A slot has its own check, `slot`, by its width and the distance between the centres of its ends. The round checks the part's volume as well, since two round holes can lie just as far apart. Where a hole is counts only with `middle_mm`, its middle from the lowest corner of the part's box, so ask for it only when the user's words say which end is left and which side is the front. `section` cuts the part open, square to an axis and `at_mm` in from the low side of its box, and measures the cut face: its size, its middle and its area. Use it for a wall's thickness, a curved side and anything a box and a volume miss. Work the numbers out by hand, not from the reference solution. Parts that stand in the project have checks of their own: `placed` says where they stand, `clear` that no two are in each other's way, `in_line` that a screw goes through the holes of two parts, `together` what pieces come to once they are joined, whatever joint the model takes, `held` that the joint keeps them together by its shape, without glue, or that the walls of a tray stop the battery in it, `mounted` that a component of the library stands there with a hole at each of its screws, `assembled` that everything can be put in where it stands, a key on every screw, and `moves_freely` that nothing runs into anything while the joints move.
5. A round with `plans_project = true` asks for the plan of the whole project (F-901): it ends when the user accepts the card, and its check is `project_plan`. The model names the parts as it likes, so the check lists several words for each. `settled` names what the project already says, such as its printer: a question of the model about it fails the round, in any round (F-203). `about` holds runs of words that ask for it, and `unless` the words that make a question a fair one, such as the tyres in one about the material.
6. A round with `changes_nothing = true` asks for something that leaves the model as it is, such as a file of a part (F-702): it ends with the model's answer, and a plan in its place fails it. The check `exported` looks for the file of the part's version, and for an outline (F-703) `faces` names the faces it may be of. The check `answer` reads the model's last reply, only for what no measurement shows, such as a part that a check of collisions left out. It goes by the sentences `about` one thing: what one of them `says`, and what they `never` claim. With `affirms = true`, words that the sentence denies do not count, as in "no parts collide". `unless` names words that make a claim of `never` a right one, such as "goes on last" for a lid over a screw. Leave `says` out where the answer may pass over the thing in silence. Give many wordings, since a right answer in other words fails, and try them on wrong and honest answers in `crates/acw-eval/tests/suite.rs`.
7. A round with `keeps = true` says something that holds for the whole project (F-212): the model has to offer to remember it, the user keeps the offer, and the check `decisions` reads what the project remembers. `new_chat = true` starts a new conversation before the message. `forgets = true` takes every decision off the list and deletes every part first. `open` names what a request leaves open, in words of which one has to be in a question of the model.
8. A task names the components its user has in `library`, by the names of their files. The app gives a saved one the id `user-` and its name, which the checks use. Leave out of the message what only the library says, such as the room for a cable.
9. A round with `takes_filament = true` leaves the filament to the model (F-502): the user allows the call that changes what a part is made for. The check `made_for` names every material that is right, by id.
10. A project that starts from a layout (F-413) gets it in its `setup/` file, with `start_layout`. The check `layout` says that every rule of it holds, but for those the round `leaves`, and what the parameters that the layout names come to, in `values_mm`. `leaves_rule = true` is the user's click that lets go of a rule: in any other round they decline it.
11. A round with `[round.run]` lets the model build the plan's stages alone (F-215). The user starts the run from the plan card, and asks for stages first when the plan has none. `knows` holds what they can answer, by the words of the question. `waits` names the part whose stage has to wait for an answer while all the others are built, and `rejects` the one whose stage they leave out at the end. Its reference holds the plan with its stages first, and then the replies of each stage in the order they are built.
12. A round with `[round.went_wrong]` starts with a print that went wrong (F-907): the user records it with its `cause` and a `note`, the app looks for the changes that answer it, and `say` goes to the model with what the app found, without a photo. When the design is not the cause, the round has `changes_nothing = true` as well.
13. Write `reference/<id>.json`, a right answer, and run it: `--model reference --task <id>`. The reference answers the pictures of a build by itself. A reply with `"looks": true` says what it answers instead, or goes on with the repair that such an answer began; without pictures these replies are left out. A task of `recovery` may start with the call the app refuses: say how many in `REFUSED` in `crates/acw-eval/tests/eval_tasks.rs`, since no other right answer makes a call that fails.
14. Plant a mistake in `crates/acw-eval/tests/eval_tasks.rs` when the task measures something no other one does. The mistakes of a project plan are in `plan_task.rs` beside it, which needs no worker.

The fields of a task and every kind of check are in `crates/acw-app/src/evaluation/task.rs`.
