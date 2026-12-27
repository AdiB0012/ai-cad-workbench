# Appendix A – Tool catalogue

## Document information

This appendix completes section 5 of the Pflichtenheft ("Specified during R0") and the "Tool layer contract" of the architecture. `git log -p` on this file is its history.

**Basis.** F-201 and F-202, and the R1 requirements the tools serve. Appendix B is the feature graph the tools write. The R0 spike adds two lessons: what an untyped MCP server taught (ACW-13), and how names and references hold (ACW-17, ACW-18).

**Not yet in.** Two inputs named on ACW-20 come later: the spike parts (ACW-14) and the list of tools the test prints show missing (ACW-15). A later version takes them in. The choice of full definitions may change then.

**Files.**

- `docs/appendix-a/tools-v1.json` holds the full definitions and the other catalogue entries. Each full definition has an input schema, its measurements, its errors and an example.
- `spike/appendix-a/check_tools.py` checks every definition against the contract, the tool rules and Appendix B.

From R1, each tool is defined once in Rust, and its schema, documentation and MCP descriptor are generated (NF-24). The generated schemas must accept the examples in this appendix.

## 1. What a tool is

The contract is in `docs/architecture.md`, "Tool layer contract":

- a tool has a `name@version`, a `group`, an `input` schema, an `effect`, a `risk` and an `executor`;
- its result comes in one envelope;
- it fails with one of the fixed error codes.

This appendix adds the rules in section 2 and fills the catalogue in section 3.

## 2. Rules this appendix adds

### 2.1 Inputs

- **Units in field names.** A length field ends in `_mm` and an angle in `_deg`, points included (`from_mm`, `at_mm`). A value is a number in that unit, or an expression with units such as `{"expr": "rail_h"}` (F-102, NF-21). The core writes it into the feature graph as a quantity with units under the name without the suffix: a `6` in `distance_mm` becomes `"distance": "6 mm"` (Appendix B, section 3). An expression without a unit and without a name counts in the unit of its field too, so `{"expr": "30 / 4"}` in `distance_mm` becomes `"(30 / 4) * 1 mm"`. An expression that names a parameter keeps its own meaning. Integer fields are counts and are named as counts. A place on an image ends in `_px`. A scale has no unit: `one_to` is 7 for 1:7 (2.36).
- **Bounds.** A radius, distance, thickness, spacing, diameter or depth is above zero. An angle of a revolve or a polar pattern lies above 0 and at most 360 degrees. A shape's length, width, corner radius and distance between centres are above zero too, and a polygon has 3 to 100 sides. The schema checks numbers, and the core checks an expression's resolved value against the same bounds (`INVALID_INPUT`). A value that is wrong as it was typed, such as one out of its bounds, in the wrong unit or with a name that does not exist, is a slip: its error says what the field takes, and comes without fixes (F-214; `docs/architecture.md`, "Guided recovery").
- **What a feature tool takes.** A tool that adds a feature takes the part, the feature's `id`, and `intent`: one sentence on why the feature exists. The core stores the sentence in `intent.jsonl` and writes its id into the graph (F-207).
  - The new feature goes at the end of its part. A part that already has a feature of that id refuses the call (`INVALID_INPUT`).
  - Its intent record is `feature.<part>.<feature>`. A feature of the same id that was deleted keeps its record, so the new one takes the first free `feature.<part>.<feature>.<n>`, from 2 on.
- **References by name.** A reference is a face name or alias, an edge named by its two faces, a plane or an axis, as in Appendix B, section 5.2. A tool never takes a face index (F-106).
- **No fit-critical numbers.** `add_hole` takes a kind and a size, and the rules engine takes the diameter from the part's fit table in `targets.lock`. For heat inserts, tapped holes, captive nuts and bearing seats it takes the depth too, and the tool refuses a `depth_mm`. Only a `plain` hole takes a diameter, and only `plain` and `clearance` holes take a depth (AD-04, AD-13, F-503). A tool like this is marked `fit_critical`.
- **Edits keep the rules.** `set_feature` merges its `set` into the feature's current inputs and validates the result against the add tool's input schema. Every rule of the add tool holds for edits too.
  - `set` names the add tool's fields, with the units in the names (`distance_mm`). A field the call leaves out keeps its value. A field set to null is left out of the feature, so it takes the add tool's default or goes unused: a plain hole that becomes a heat insert drops its `diameter_mm` and `depth_mm` this way. Null is a value only directly under `set`; anywhere else an input refuses it.
  - The core writes back only the fields `set` names. The rest of the feature stays as the graph holds it, including what the add tool does not take, such as a sketch's constraints.
  - A feature's type, part, id and intent are not inputs, so `set` cannot change them.
  - Lofts, sweeps and booleans have no full definition in this version, so `set` cannot change them. They can still be suppressed and moved.
  - `move_after` names the feature this one follows, or `"start"`. A move that puts a feature before one it uses is refused (Appendix B, section 6).
  - `intent` is the reason for the edit. It goes into a new record, `edit.<part>.<feature>.<n>`. The feature keeps the id of the record of why it exists (F-207).

### 2.2 Results

- **The envelope** is the architecture's: `ok`, `change`, `measure`, `warnings`, `affected`, `moves`.
- **What the model gets.** The envelope without its `change` and its empty fields. A change set holds the whole graph of every part it touches, so a build of many steps would send the part again with each of them (F-307). The staged workspace and the action log keep it. The measurements say what the call made, and `get_model_summary` reads the rest (2.27).
- **An error a model gets** says what is right, not only what is wrong (F-201). Its message names each place with the mistake, such as `missing field `id` in entities[0]`, and how to write an id that breaks the rule for ids. `example` is a right value for what was refused: the whole entity or assertion, the object in a list that lacks a field, or a field of the input. What the call had right stays, and the message names the fields the model fills in itself. A value that only the message can put right comes without one, and so does a hand edit's error. The architecture has the rules, "Error codes".
- **`moves`** lists each place whose part stands elsewhere after the change, with the part (F-119). A part that only moves is not in `affected`: it is not rebuilt and keeps its version (2.22). `affected` lists every part the change rebuilds, also those the call does not name.
- **Measurements.** Each definition fixes its `measure` fields, with their units in their names, so Verify can compare them with the plan's assertions (AD-18). A name that ends in `score` is a number from 0 to 100, 100 the best.
- **Feature tools** report the part's volume and its change, the bounding box, and `faces_made`: the names the feature made. The agent refers to faces by those names in later calls.
- **Edits** report the same fields, measured on the rebuild that checked the edit. The volume and box are the part's, over every body it holds after the edit: a helper body that a `boolean` used up counts in the body it went into. A part with no body left has no measurements, and the edit carries `MEASURE_MISSING`. A part of standard parts alone never had one, so the edit reports `faces_made` only (2.11). `faces_made` lists only the names the edit made: none when an edit keeps the feature's names, all of them when a suppressed feature comes back.
- **Sketches** are measured by the core, from the sketch as the rebuild request resolves it: its closed loops, its open chains, and the area its closed loops bound. The core follows the rebuild's rules: two points closer than 1e-6 mm are one, a circle or a shape is a loop by itself, and a loop inside an odd number of loops is a hole. A sketch whose arc has its three points on one line gets no area; the rebuild refuses it.
- **`edit_sketch`** reports the part's volume and box like an edit. Its `faces_made` lists every name new to the part, because the names an edit of a sketch makes belong to the features that use the sketch: a new entity gives the extrude a new side.
- **Smooth lofts.** `add_loft`, and `set_feature` on a loft, also report `stray_mm`: how far the sides stray from a calm surface through the same profiles, one that swings out beside none of them. `stray_between` names the two profiles between which they do so most for the loft's thickness. A loft with straight sides reports neither, and neither does one where the measure fails: it only warns, so the loft is made all the same. Past 5 % of the thickness, the change that caused it warns with `LOFT_SWINGS`, also when it was a sketch or a parameter that changed. The warning names the two profiles, the number, the limit in mm and what helps: another profile between them, profiles spaced more evenly, or two lofts that meet at the turn. A change that leaves the loft's shape alone does not say it again. How the calm surface and the thickness are measured is in the architecture, "Worker API".
- **Fit-critical tools** report where their numbers came from (`fit_source`). They warn with `FIT_UNCALIBRATED` while the fit table is still a default, or a calibration that has not measured a value they use, whose `fit_source` is `estimated:<printer>/<material>` (F-501).
- **A correction that waits.** A change that gives a feature another size than its correction from a print was made at warns with `CORRECTION_WAITS`, with the part, the feature, both sizes, and what a print of the new size showed, if there is one (2.20). It comes once, with the change that caused it, also when that was a parameter.

### 2.3 Phases and risk

- **By phase.** Clarify offers only tools that leave the model as it is: the `read` tools, `ask_questions`, `submit_plan`, `propose_project_plan` and `propose_decision` among them, and the export tools of 3.6, whose effect is `io`. A file of a part needs no plan (F-509, F-702). Plan offers the same tools but `ask_questions`: the user has answered, so a request gets one round of questions (F-203). Act adds the `propose` tools, and offers none of those four: the user approved the plan, so Act builds it (F-204; architecture, "Agent phases"). Act alone offers `correct_checks`, since only a build under way has a plan whose checks can turn out wrong (2.8). The user's hand edits, a script, an MCP client and the right-click menu have no such plan, so they have no such tool either.
- **In a small window.** A build whose model has too little room for every tool of Act gets the ones that read, `set_feature`, `edit_sketch`, `set_parameter`, `delete_feature`, `create_part`, `add_sketch`, `add_extrude` and those its plan names (F-307; architecture, "Context builder"). It has `use_tool` for the others. `use_tool` is the assistant's own and not in this catalogue: with a tool's name it answers what that tool does and takes, and with an input too it is that tool's call, held to the same gate, click and log. Clarify and Plan leave out `propose_project_plan` and `propose_decision` when their instructions and tools take more than two fifths of the room. Such a window holds no plan of a whole project, and the user can still write a decision in the project panel.
- **`confirm`** tools wait for the user's click.
- **`never_ai`** tools are in no model's list. `measure_cut` measures what the user clicked in a view that no model has (2.30). `record_print` and `report_fit` are the user's own statements about a print (F-900, F-904), `set_project_plan` is their word on the plan (F-901), and `set_decisions` on what holds for the whole project (F-212). The four tools of the build plates are theirs too: they are the last step before a print (F-511, F-810). `start_print` (R2) stays out of reach (F-810).
- **After outside text.** Once a turn has read text from outside, every `io` tool and every settings change needs a click. The tool gate enforces this, not the catalogue (NF-12).

### 2.4 Not tools

Undo, redo, accepting or rejecting a preview, and the stop button act on transactions, not on the model. They are core commands (F-105, F-205, F-209).

### 2.5 What the R0 spike changed

ACW-13 connected Claude to build123d-mcp, an existing MCP server. What went wrong there shaped these rules:

| In ACW-13 | Here |
| --- | --- |
| The server ran free Python, and a failed script came back as text, not as an error | Every input is typed, and every error is one of the fixed codes |
| The model picked a hole's diameter itself | A fit-critical size is never an input |
| Faces had no stable names | Every reference is a name from Appendix B |
| It offered 47 tools at once (spike notes on ACW-13) | Each phase offers only its own tools, of those below |

### 2.6 Finding faces

`find_faces` lists face names, never faces by index (F-106).

- Every filter the call gives must hold. Without filters, it lists every name of the part.
- `feature` is the first identifier of a name. A pattern copy `f[i]/<name>` and a hole `f[<id>].wall` belong to `f` (Appendix B, 5.1). A feature the part does not have is `INVALID_INPUT`.
- `role` is what follows the last `.` outside brackets, without its key: `side` for `plate.side[e_front]`, `inner` for `hollow.inner[floor.end]`.
- `surface` is the kind of every face that carries the name. `other` covers every other kind, and faces of mixed kinds.
- `normal` keeps planar faces whose outward normal lies within 1e-6 rad of that axis.
- `near_mm` keeps the names nearest the point: those whose faces lie within 0.01 mm of the nearest (NF-21). A point on an edge finds the faces on both sides.
- A name that several faces carry, such as a split face, is one entry. Its area is theirs together, and it has a normal only when they all face one way. A face that no feature named is not listed, because no reference can name it.
- The faces of a standard part, a component or an import are listed only when `feature` names the feature that placed it, or the pattern or mirror that copied it. A search for a face to drill or to round then never answers with a screw's.
- A scanned body may have thousands of faces. Of an import, the 60 largest that match are listed, and `FACES_LEFT_OUT` says how many smaller ones match too.
- The list is sorted by name, and each entry carries the aliases that point at its name.

### 2.7 Removing, naming and new parts

- **`delete_feature`** removes the one feature. A later feature that uses its names, its sketch or its body stops the rebuild at that feature, so the deletion is refused with that feature's error, `REF_NOT_FOUND` or `INVALID_INPUT`, and guided recovery starts there (F-214). Change or delete the later feature first.
  - Only what names the feature goes with it. An alias that points at one of its names is removed with an `ALIAS_REMOVED` warning, which names the alias's face. While a later feature still refers to such an alias, the deletion is refused at that feature (`INVALID_INPUT`), naming the alias. A body that no remaining feature works on, makes or uses as a tool leaves `bodies`.
  - Its intent record stays, since it says why the feature existed (F-207). The call's `intent`, when given, is an edit record beside it.
  - It reports like an edit, over the whole part: `faces_made` lists the names the part has again, such as faces a deleted cut had taken away.
- **`delete_part`** removes a part and its file. The places it stood at and its pieces on build plates go with it (F-111, F-511). It is `confirm`, so it waits for the user's click, whoever calls it: the AI's turn asks with an Allow card, and the right-click menu asks in a dialog first (F-209). The call fails with `DENIED` without that click, and with `INVALID_INPUT` for a part that does not exist.
  - Parts meet only through the skeleton and named interfaces, never through each other's faces (architecture rule 9), so no other part stops the deletion.
  - The part's places go with it, and the result lists them (2.22).
  - Its entry in the project plan stays, with the name the part had, and is Planned again (2.32).
  - The intent records of its features stay, as a deleted feature's record does (F-207). The call's `intent`, when given, is a record of its own, `delete.<part>.<n>`, numbered from 1, since a part of the same id may be made and deleted again.
  - It reports the part and the ids of the features it held, in their order. One undo brings the part back whole.
- **`set_alias`** adds an alias, points it at another face name, or removes it when `face` is left out. It reports the face it points at and the one it pointed at before (`was`). An alias points at a face name some feature makes, never at another alias (Appendix B, 5.1). A reference that uses the alias follows it to its new face, so the part rebuilds. An alias a reference still uses cannot be removed (`INVALID_INPUT`).
- **`set_name`** says what a part is called, or a feature of it when `id` names one (D-03). Without `name`, it is called after its id again, so `motor_mount` reads "Motor mount". It reports the name and the one before (`was`).
  - The id never changes, and everything that points at the part or the feature uses the id. So a rename breaks no reference, changes no geometry and no version, and the part keeps its status and its print records (AD-14). It is one undo step.
  - A name is one line of plain text with 1 to 60 characters. Spaces beside each other become one. A character that nobody sees is `INVALID_INPUT`.
  - Two parts never share a name, whether it was given or comes from the id, and capitals do not tell two apart. A name that is taken is `INVALID_INPUT`, and the message names the part that has it. The same holds for the name an id reads as: the call that would bring back a taken one is refused. Two features may share a name.
  - The tools that add a feature take no name, only an id that reads well. A `name` on each of them would cost more of a small window than it is worth (F-307).
- **`create_part`** adds a part with no body and no feature. Its first feature declares its body. A part that exists already refuses the call, and so does a name its file cannot have: one longer than 64 characters, or one Windows keeps for a device, such as `con`. A part gets its own manufacturing target from `set_target`, as every part does (F-800). `create_part` is `safe` and `set_target` is `confirm`, so a new part cannot change a target without the user's click. `name` says what the user calls the part where the id does not say so, by the rules of `set_name`. A part whose id reads as a name that is taken needs another id or a name. Without `name`, the part is called as the project plan calls it (2.32).
- **`add_boolean`** never makes a body, so its `operation` has no `new`, and its `tool` is another body than the one it changes. It names no faces, so `faces_made` is empty.
- **`add_loft`** lists each profile once. Each profile is one loop without holes; the rebuild refuses others. **`add_sweep`** takes another sketch as its path than its profile. A path is open lines, arcs and splines, so a path with a circle, a closed spline or a shape is `INVALID_INPUT`.

### 2.8 Plans and Verify

`submit_plan` gives the core the plan card. Verify measures its assertions after the build, so the model never marks its own work as done (F-204, AD-18).

- **Names resolve later.** An assertion may name a part, a feature and faces that the plan's own steps will make. The call checks only their form, so it fails only with `INVALID_INPUT`. Verify resolves them after the build. A name the build did not make fails its check, and the check says which name.
- **A refused assertion** comes with a right one of its kind to copy, and the message names every assertion with the same mistake (2.2).
- **Each kind takes its own fields.** Every kind names its `part`, and only `no_collisions` and `can_be_assembled` may leave it out. A field that belongs to another kind is `INVALID_INPUT` at that field.
  - `size` takes `axis`, `min_mm` and `max_mm`. The part's bounding box along the axis lies within them.
  - `hole` takes `feature`, and may take `point`, `hole_kind`, `size`, `min_mm` and `max_mm`. The feature is an `add_hole` feature, an `add_extrude` that cuts the circles of its profile, or an `add_pin` or `add_alignment_pin` with `end` `hole`. Every hole of the feature, or its hole at `point`, is built, of the kind and size given, with its diameter within the bounds. A cut of circles makes `plain` holes without a size. A pin's hole has neither a kind nor a size.
  - A `hole` takes `min_mm` and `max_mm` only with `hole_kind` `plain`. The rules engine sizes every other hole (AD-04), so a diameter for it in a plan would be the model's guess. A `plain` hole takes no `size`. Either is `INVALID_INPUT` at that field.
  - `clearance` takes `ref`, `to` and `min_mm`, and may take `max_mm`. The shortest distance between the two faces lies within them. Faces are named as Appendix B, 5.1 names them, or by an alias.
  - A `clearance` takes no `max_mm` when one of its faces belongs to a hole the app sizes and lies where that size puts it. The floor of a hole that a `hole` assertion of the same plan calls `heat_insert`, `tapped`, `captive_nut` or `bearing_seat` is one: the hole's `floor`, its `nut` or its `seat`. The `wall` of a hole of any kind but `plain` is the other. The rules engine decides how deep and how wide these holes are (AD-04), so a largest distance would be the model's guess at that size. It is `INVALID_INPUT` at `max_mm`. A smallest distance alone stays allowed, since a user may ask for material under a hole or beside it. The call reads only the plan: it does not see the kind of a hole the plan has no `hole` assertion for, nor the face an alias points at.
  - `axis_distance` takes `ref`, `to`, and `min_mm`, `max_mm` or both. `ref` is the wall of a hole, and the distance starts at its middle. `to` is a flat face, or the wall of another hole, whose middle counts then. It is the `axis_distance` of `measure` (2.30). Where a hole of any kind sits is a number the plan can give, since no size of the app's changes it.
  - `to_part` says that `to` is a face of another part, for `clearance` and `axis_distance`. The two are measured where they stand in the project (2.22), so both need a place: without one the check waits after a step, and fails in Verify with the name of the part that has none. With several places, the smallest distance over them counts, as for the gap between two wheels and a frame. More than 32 pairs of places are not measured.
  - `position` takes `axis`, and `min_mm`, `max_mm` or both, and may take `place`. It says where a part stands in the project (F-111, 2.22): the middle of the part's bounding box, along the project's axis, lies within them. The middle counts and no side does, since it is one point of the part however the part is turned. The box around a part that leans can reach further out than the part.
  - `place` is the name `place_part` gave the place. Without it, the place named like the part counts, or the only one the part has. A name that is not there, or where another part stands, fails the check, and the check says where the part does stand. So does a place whose element or face is gone, with the missing name (F-106). Nothing is measured at another place instead. After a step, a place that is not there yet waits for Verify.
  - A `position` that fails says where the middle is, and from where to where the box reaches there: a plan that took a side of the part for its middle reads so.
  - A face that is not on its part fails the check. When another part of the project has a face of that name, the check says which, and that such a face needs `to_part`.
  - `checks_pass` and `fits_target` take nothing more.
  - `checks_pass` holds when every print check of the part passes against its target, as `check_printability` checks it (2.12). A warning fails it, with what each check found and on which faces, since a part counts as checked only when its print checks pass. A warning the user accepted before does not, and neither does a note (2.28); the result says either. It is not checked for a part without a target, or with a target that cannot be read, for a check the target cannot measure, or when the worker crashed or ran out of time. After a step it reads only results the core has kept; one still to run waits for Verify.
  - `fits_target` holds when the part's bounding box, as the part lies on the plate (2.24) or turned a quarter turn there, fits the usable volume of the printer its target pins, with a place on the plate clear of every exclusion zone (F-802; architecture, "Checks and targets"). A part that fits only once turned passes with a note that says so. A part that is too big fails, with the excess along each axis of the printer, as the part lies. It is not checked for a part without a target, or with a target that breaks a rule, since a target is the user's choice (2.9). Nor is it for a box that fits the limits but reaches into an exclusion zone wherever it is placed: the box cannot say whether the part's outline clears the zone. The check reads the box of the kept rebuild, so it needs no kernel and runs after each step too.
  - `no_collisions` may take `part` and `min_mm`. No placed part runs into another, or only the named one does not, at all its places. `min_mm` is the clearance to check with where it is more than the project's own. Less changes nothing: the clearance is the user's, and a model that writes a smaller one would pass its own work (AD-18). It is not checked when a pair could not be compared, and it fails when the part, or the project, has no place. Parts without a place are named in its result, also when it passes. When nothing else has a place while some part has none, nothing was compared, so it is not checked. What counts as a finding is in 2.33.
  - `can_be_assembled` may take `part`, and nothing else. A key reaches every screw, a soldering iron every heat insert, and every bought and every placed part has a straight way in (2.33). With `part`, only what the part, its places or the bought things in it have to do with counts. It fails when anything is stuck, and when two parts overlap, since what is in the way of two such parts cannot be said. It is not checked where the core could not look, nor for a part without a place while others have none either. The kernel answers it, so it waits for Verify.
- **The tools it needs.** `tools` names every tool of Act the steps use, since the plan phase offers none of those that change the model. A build in a small window has these at hand (2.3). A name with a version, such as `add_hole@1`, is that tool. A name that is no tool of Act is `INVALID_INPUT` at that entry. A tool that only reads may be named and changes nothing, since every build has those. A plan without `tools` is taken as it is.
- **How long it is.** `call_count` says about how many tool calls the build takes, from 1 to 1,000: one for each sketch, feature, parameter and place. The steps do not say it, since one step may take many calls: the plan of the watering can of 2026-12-23 had 7 steps, and its build took 83 calls. The build's limits follow the count (architecture, "Guardrails"; F-209). A plan without `call_count` takes one call for each step. A count outside the range is `INVALID_INPUT` at `call_count`.
- **Key sizes.** `parameters` names the sizes the user can change later, each with its value, at most 12: the ones the user gave or will want to change (F-102, F-107). A size the rules engine decides is never one (AD-04). A name given twice, a name no parameter may have, or a value that is no expression is `INVALID_INPUT`. The plan card lists them.
- **A key size is a slider that works.** Verify checks each one after the assertions, as `parameters.<name>`. The parameter exists with the planned value. A feature that is not suppressed, the skeleton or a place uses it, directly or through another parameter. And the parts that use it still rebuild, and the places that use it still stand, when it is 5 % larger, or else 5 % smaller; a count goes up or down by one. A size that stands at the end of its range therefore passes. Verify only tries the other value: it changes nothing.
- **Each component is held where it has its holes.** After the assertions, Verify checks every `component` feature of the parts they name and of those the build changed, as `components.<part>.<feature>`, against the spec the project pins (F-404). The model writes no assertion for it, so it cannot leave it out. What passes is in 2.31.
- **Parts that run into each other.** When the build placed or moved a part, or changed one that has a place, Verify compares these places with the others, as `assembly.collisions` (F-112). The model writes no assertion for it, so it cannot leave it out. It also comes when the build made or changed a part without a place while others have one, and names that part. When only one place stands, it passes and says that nothing was compared. An assertion `no_collisions` without a part covers it. A finding that was there before the build, and is no worse now, is noted and does not fail it.
- **What the build left no way to.** Beside the collisions, Verify looks at what cannot be put in (2.33), as `assembly.order`. A screw, a bought part or a part that was not stuck before the build, or that something else is in the way of now, is a warning with its name, what is in its way, and how far the key gets of how much it needs. It is no failure, since only straight ways are looked at: a part that is tilted in has a way the core does not see. Whatever the check says, it names the parts without a place, which nobody looked at. The model hears of a warning and may mend it (architecture, "Agent phases"). An assertion `can_be_assembled` without a part covers it, and there a stuck screw does fail.
- **After each step** of Act, the core checks the assertions about the parts the call changed or moved, from the rebuild the gate kept, and adds the result to the call's result. A moved part is one in `moves` (F-119): a new wheelbase changes no part, and the wheels stand elsewhere. Sizes, positions, the fit in the target's usable volume, and whether a hole is built and of what kind and size, are checked then. Diameters, distances and collisions need the kernel, so they wait for Verify, and so does a hole feature or a place that a later step makes. A failed check after a step may belong to a step still to come: Verify decides. The model reads how each assertion stands the first time and then only what the step changed, with the ids of those that failed before and still do. It reads one in full again when the result that said it was left out to fit the window.
- **Verify** runs when a reply of Act makes no call. It measures every assertion on the staged workspace, with the kernel. A bound holds within 1e-6 mm. The model gets the verdict and cannot overrule it. A failed check sends the model back to fix the build, up to 3 rounds in all. Then the change waits for the user's decision (F-205).
- **Done** means every check passed. A check that could not be measured, or that this version does not check, keeps the work from counting as done.
- **A check can be wrong, not the part.** The model writes the checks before it builds. It may add up a length wrongly or name a face of another part, and a right part then fails its own plan. `correct_checks` proposes what such a check should have been: another range, another face, another part for `to`, or `axis_distance` in place of `clearance`. Each comes with the reason, for the user. What the call leaves out stays as planned, but a range replaces the old one whole.
  - **It corrects and never drops.** The plan keeps every check. `checks_pass` and `fits_target` have no range and no face, so there is nothing to correct in them: a warning is accepted by the user alone (2.28). `no_collisions` and `can_be_assembled` are not corrected either: what collides or is stuck is so whatever the plan says (2.33). A correction follows the rules of `submit_plan`, so it gives no size that the rules engine decides.
  - **The core measures both.** The call measures the check as it was planned and as it would be, on the build as it is. It does not run when the old check does not fail, when the new one does not hold, when it is the correction that waits already, or when any of the checks it names is refused. The model hears why, with what was measured. So it cannot propose a range that the part misses.
  - **The user decides.** The turn goes on after the call. At the end of the build, Verify measures the plan as it was approved, and the corrections beside it. A failed check whose correction holds costs no further round of repairs, since the model has nothing left to do about it; any other failed check still goes back to the model. The plan card then shows the old check, the new one, what the core measured for each and the reason. With the user's yes the check counts as the correction was measured, and they can take the yes back until they accept or reject the change. Without it the check stays failed (AD-18). The model hears which it was at the next message.
  - **One check has one correction.** A later one takes the place of the first. One that no longer holds when the build ends, or whose own check holds by then, is dropped. Once the model has been shown pictures of the build (F-206), the checks are settled, and the call does not run.

### 2.9 Manufacturing targets

`set_target` changes what the project or one part is made for: the printer, its nozzle, its plate and the material (F-800). The fit table follows from the printer and the material, so no call names it.

- **A target holds values, not only ids.** `targets.lock` keeps the whole printer profile, the whole material and the fit table (AD-13). They come from the app's library and built-in data, never from the model (AD-04).
- **A call names only what changes.** The other choices stay as they are. A part without a target of its own starts from the project's default. When the project has no target yet, the call names the printer and the material, and the nozzle and the plate are those the printer ships with.
- **A choice must fit the printer.** A nozzle or a plate the printer does not take is `INVALID_INPUT` at its field, and the message lists the ones it takes. Moving to a printer that does not take the current nozzle or plate is refused at `printer`, so the call names both. Two nozzles of one diameter need `nozzle_material`, unless the current one or the one the printer ships with settles it. An imported printer's nozzle is `unknown` where its slicer does not say what it is made of (F-500).
- **`part`** gives that part a target of its own. Without it the project's default changes, for every part that has no target of its own. `follow_default` drops the part's own target.
- **Values change only when asked.** A target the project has already keeps its values, so using it for one more part changes no other. `refresh` takes them from the library again, such as after a calibration or an edited material, for every part made for this target. It gives a part that follows the default no target of its own.
- **A new target takes the library's values.** A printer or a material the library lacks comes from the project's own targets, as after a project moved to another machine.
- **A target that breaks a rule** can be set again. The call keeps the choices its entry still shows. When none can be read, the call names the printer and the material.
- **Two parts with the same choices share a target.** Its name comes from the choices. A target nothing is made for any more leaves `targets.lock` in the same change, also when `delete_part` takes the last part made for it.
- **The result** gives the "made for" line before and after, where the fit table comes from, and the parts whose target or whose values changed. `sizes` lists each size that moves with it, by part, feature and its name in the rebuild, before and after (F-805): the numbers features take from the fit table, as `apply_calibration` lists them (2.19), and the thickness of a snap-fit hook's arm, which follows the material (2.18). A part the change rebuilds differently rebuilds in the gate, as after any edit. A default fit table carries the `FIT_UNCALIBRATED` warning, and so does a part that uses a value its calibration has not measured (F-501).
- **`get_model_summary`** gives the project's line, and a line for each part with a target of its own. `NO_TARGET` warns of a project without a default, and `TARGET_UNREADABLE` of a target that is missing from `targets.lock` or breaks a rule.
- `set_target` is `confirm`: a model's call waits for the user's click (F-209).

### 2.10 Exporting a part

`export` writes one part, with all its bodies, to the project's `exports/` folder (F-702).

- **Name.** The file is `<name>-<version>.<format>`. `<name>` is what the part is called (D-03), with a hyphen for each character a file name cannot hold on Windows. `<version>` is the first 8 digits of the part's version, its geometry hash (AD-14), in the name and in the answer.
- **No overwriting** (F-209). An export never replaces a file that differs. If such a file has the name, the export takes the next free one, `<name>-<version>-2.<format>`, and `file` says so. Exporting the same version again gives the same bytes and the same file.
- **What is exported.** A call by hand exports the committed model, and so does the assistant's call for a plain request, since no plan is under way. A call in a build exports the turn's workspace, and its file stays when the user rejects the change.
- **Orientation.** The part goes out as modeled, also when it was laid on the plate: another CAD tool wants the model. `best` turns it as 2.24 says, and the file's name then says so: `<name>-<version>-laid<4 digits>.<format>`. The digits stand for the way the part lies.
- **Resolution.** The triangles of a 3MF or STL file follow the surfaces as closely as the project's export resolution says: `fine` within 0.01 mm, `standard` within 0.05 mm, `coarse` within 0.1 mm. A project starts at `fine`. A coarser file says so in its name, `<name>-<version>-coarse.<format>`, after `-laid<4 digits>` if both are there. A STEP file is exact and knows no resolution.
- **`set_export_resolution`** picks it for the whole project, in one undo step. It is `never_ai`: how much a round hole may shrink for a smaller file is the user's choice (AD-04). No part's version changes, so no check, print or status becomes outdated (AD-14), and what was exported before stays.
- **Measurements.** `volume_mm3` is the exact volume of the bodies. `triangles` is there for STL and 3MF only: a STEP file holds exact surfaces.
- **Errors.** A part that does not rebuild is `INVALID_INPUT` and names the feature. A file that cannot be made or written is `CHECK_FAILED`. A failure of the worker itself is `WORKER_CRASHED`.

### 2.11 Standard parts

`add_standard_part` places screws, nuts, heat inserts, ball bearings and shafts (F-401). They are references: they show what is meant to go there, and give clearances and seats something to be measured against. Appendix B, 4.3 says how each kind seats and what its faces are called.

- **The model names a kind and a size**, never a dimension (AD-04). The dimensions come from the app's tables of standard parts, whose values each cite a source. The result gives them (`nominal`), with the size's name in the tables and the standard they come from.
- **A size there is no table for** is `INVALID_INPUT` at `size`, and the message lists the sizes there are. A screw comes in the lengths it is sold in; another length is refused at `length_mm` with those lengths. A shaft is cut to any length. The other kinds have the length their size gives, so they refuse one.
- **The dimensions are nominal.** They carry no fit: the clearance of a hole or a seat comes from the fit table, through `add_hole` (F-503). The tool is therefore not `fit_critical`.
- **It cuts nothing.** A screw through a plate needs its hole from `add_hole`. `at` can name that hole feature, and the parts then stand on the centres of its holes under the ids of its points.
- **It is no part of the print.** Volume, bounding box, mass, checks and exports leave standard parts out. So the result gives no volume, and a part of standard parts only has no body yet. Editing, copying or deleting in such a part gives `faces_made` alone.
- **Measuring against it.** `measure` and a plan's `clearance` take its faces like any other: the distance from `screws[a].head` to a wall, or from `wheel[b].outer` to its seat.

### 2.12 Print checks

`check_printability` checks a part against the target it is made for (F-504, F-802). The limits come from the target and the rules engine, never from the model (AD-04). A finding is a warning or a failure; it never stops a change (AD-17). A note is no finding: the part prints as it is, but could be stronger.

- **Which checks.** Without `checks`, every check that concerns the part. This version runs all eleven that `checks` takes: `overhang`, `horizontal_hole`, `bridge`, `island`, `trapped_volume`, `min_wall`, `smallest_feature`, `text_size`, `tooth_size`, `sharp_corner` and `build_volume`. `sharp_corner` concerns a part once its main load is named, with `load` of `set_orientation` (2.24), `text_size` a part with text (2.29), and `tooth_size` one with a printed gear (2.40).
- **The answer.** `target` names the target, and `version` the version of the part that was checked, its geometry hash (AD-14). `results` holds one result for each check, in the order of the check list above. A result says `pass`, `note`, `warn` or `fail`, with what was measured and its limit, and `faces` lists by name, sorted, the faces a finding is about. `unnamed_count` counts those that no feature named, and is left out when there are none. `accepted` names the checks whose warning the user accepted, and is left out when there is none (2.28). Their results still say `warn`.
- **What hangs over.** The part is checked as it lies on the plate, standing on it at its lowest point. Each connected piece of surface that hangs over past the limit is a roof, and only one of these checks judges it:
  - `island`: it starts in mid-air, with nothing of the part under it. `count` says how many there are. One is a failure, since its first layer has nothing to lie on.
  - `horizontal_hole`: it is the top of a round hole that lies on its side. An arch too flat to come down like one on both hands is a bridge. `value_mm` is the widest such hole, by its diameter, and `limit_mm` the widest that prints without support. A wider one is a warning.
  - `bridge`: it is held on both sides, so its lines are drawn across. `value_mm` is the longest span, in the direction where that is shortest, as a slicer picks it, and `limit_mm` the longest that prints without support. A longer one is a warning.
  - `overhang`: it is none of these. `angle_deg` is the steepest overhang from the vertical, and `limit_deg` the steepest that prints without support. A steeper one is a warning.
- **What prints by itself.** A ledge that juts out by up to two nozzle diameters, 0.8 mm at a 0.4 mm nozzle, is no roof, so none of these checks lists it, however long it is. Where its edge hangs free all round, as round the head of a mushroom, it may jut out by one nozzle diameter. An island and the top of a hole count however narrow they are.
- A hole, a bridge or an overhang exactly at its limit passes. `value_mm` is left out when the part has no such hole or bridge. A face no feature named is not listed.
- **Trapped support.** `trapped_volume` counts the closed hollows of the part whose roof needs support by the checks above, which nothing can take out again. That is a warning. A hollow whose roof prints by itself passes.
- **Sharp corners.** `sharp_corner` counts the pairs of faces that meet at a sharp inside corner across the part's main load. That is a note: a fillet or a chamfer there makes the part stronger. The corners of holes, pins and joints are left out, since rounding them would change how they fit. Asked for by name on a part without a named load, it is `not_checked`.
- **Walls.** `min_wall` and `smallest_feature` measure how thick the part is across faces that stand within 45 degrees of the vertical as the part lies, level, as a nozzle draws a layer. They measure at points at most 0.5 mm apart, along each face's edges too; a large part spreads its points to stay within 20,000. A corner blunter than 45 degrees is not a thin wall, since the part of it under a limit is shorter than the limit; a sharper corner or a gentle taper is. `value_mm` is the thinnest wall found, left out when nothing was measured, such as on a part with no wall, and `limit_mm` the limit. `faces` lists by name, sorted, the faces on both sides of a wall under the limit. A wall exactly at the limit passes.
  - `min_wall` is the material's minimum wall in perimeters times the line width of the target's print settings, such as 2 × 0.42 = 0.84 mm for PLA on a P1S with a 0.4 mm nozzle. A thinner wall is a warning: it prints, but weak.
  - `smallest_feature` is one nozzle diameter. A thinner detail is a failure: the nozzle cannot draw it.
- **Text.** `text_size` checks that the text on a part can be read once printed (2.29). `value_mm` is the height of a capital of the text that misses its smallest height by most, and `limit_mm` that smallest height. `count` says how many texts are too small, and `faces` names the faces they made. That is a warning. The smallest height is the one at which the thinnest stroke or hole of the text's letters is one and a half nozzle diameters wide. So an `e` needs larger text than an `L`. It is rounded up to a hundredth of a millimetre. Asked for by name on a part without text, it passes, without a value or a limit. The check reads the kept rebuild, so it needs no worker.
- **Teeth.** `tooth_size` checks that the nozzle can draw the teeth of the part's printed gears. `value_mm` is the module of the finest gear and `limit_mm` the smallest module that prints well, two and a half nozzle diameters: 1 mm for a 0.4 mm nozzle. `count` says how many gears are finer, and `faces` names their teeth. That is a warning: a 48 pitch gear has a module of 0.53 mm, so it warns on a 0.4 mm nozzle and passes on a 0.2 mm one. The check reads the kept rebuild, so it needs no worker.
- **What of a text the other checks leave out.** The sides of letters on a wall up to two nozzle diameters deep count as no overhang and no bridge, since a ledge that short prints by itself. The strokes of a text's letters, and the gaps between them, are no walls. The corners of letters are no sharp corners.
- **Build volume.** The box around the part's bodies, as the part lies or turned a quarter turn about the vertical, against the usable volume of the target's printer (architecture, "Checks and targets"). `size_mm` is the box and `usable_mm` the usable volume, along X and Y of the plate and Z up. A box past a limit fails, and `excess_mm` gives the excess along each axis as the part lies, 0 where it fits. A box that fits but finds no place on the plate clear of the exclusion zones warns, and `zones` names them: the part fits only if its outline clears them. `turned` is true when the box fits only turned. The check reads the kept rebuild, so it needs no worker.
- **Not checked.** A check the target cannot measure gives no result. `not_checked` names it with the reason, such as a printer imported from a slicer, which holds no line width. It is left out when every check ran.
- **Orientation.** Without `orientation`, the part is checked as it lies: as `set_orientation` laid it down, or as modeled. `as_modeled` checks it as modeled whatever was chosen, and `best` as 2.24 says (F-506). A part that cannot lie on its face is `INVALID_INPUT` at `orientation`.
- **Fixes.** With `fixes`, the answer also lists what would mend each finding (F-505). The app tries every fix on a copy of the part and lists only those that help and after which no check finds anything new (architecture, "Fixes for print findings"). They are at most three for a finding, the best first, and none for a note or an accepted warning. Each names the `check`, says in `label` what it does, and gives the `calls` that make it, in order: ordinary calls of the catalogue. `left` is what the check still finds after it, and is left out when it passes. An empty list means that nothing the app knows helps; when the worker does not let the search finish, the call is an error instead. The call changes nothing: whoever wants a fix makes its calls. `fixes` goes without `orientation`, since a fix is for the part as it lies.
- **Errors.** A part that does not exist, is made for no printer, has a target that cannot be read, has no body, or does not rebuild is `INVALID_INPUT`. A check that could not measure the part is `CHECK_FAILED`. A worker that crashed, whose kernel did not load or that ran out of time is `WORKER_CRASHED` or `LIMIT_EXCEEDED`, and the next call tries again.

### 2.13 Holes by kind

`add_hole` drills holes at named points or at a sketch's points (F-503). The call names the kind and the size; the graph keeps only those, never the numbers (AD-04).

- **Where the numbers come from.** The core resolves each hole when it makes the part's rebuild request. The size names a standard part of the F-401 tables, such as `M3`, `M3x5.7`, `608` or `608ZZ`. The rules engine (`acw-rules`) takes its nominal size and adds the values of the fit table of the part's target in `targets.lock`: the part's own target, or the project's default (AD-13). The worker gets finished numbers. The rules for each kind are in the architecture, "Rules engine".
- **Holes at a component.** `at` can name a component of the part in place of points: `{"component": "motor", "item": "mount.holes"}` drills one hole at each of its mounting holes, and `"item": "shaft"` one round its shaft. The places come from the spec, so nobody types them, and the holes follow the component when it moves (Appendix B, 4.3). Clearance holes go to the mounting holes of their size alone, and a size the component has none of is refused with the sizes it has.
- **A hole by kind needs a target.** A part with no target, or one whose target is missing from `targets.lock` or breaks a rule, refuses the hole with `INVALID_INPUT` at `kind`, and the message names `set_target`. A plain hole needs no target.
- **Sizes the tables lack** are `INVALID_INPUT` at `size`, and the message lists the sizes there are. A bearing seat needs the bearing's shoulder: a bearing the tables give no shoulder for has no seat.
- **The measurements** give the numbers the rebuild drilled: `hole_d_mm`, `hole_depth_mm` for a blind hole, `nut_flats_mm` and `nut_depth_mm` for a captive nut's pocket, `opening_d_mm` for a bearing seat's opening, and `holes`, the ids of the points. `fit_source` says where they came from, such as `default:bambu-lab-p1s/pla`. It is `input` for a plain hole, whose diameter the call gives.
- **A default fit table** gives each hole the `FIT_UNCALIBRATED` warning, with the part and the feature (F-501). `set_feature` on a hole by kind gives it too, and so does a pattern or a mirror that copies one, at the copying feature.
- **The numbers follow the target.** A new target, a `refresh` after a calibration or an edit of a parameter changes them at the next rebuild, with the part's version (AD-14). Nothing in the graph changes.
- **Faces.** Each hole names its faces by its point: `<id>[<point>].wall`, and `.floor` for a blind hole. A captive nut adds `.nut`, the faces of its pocket. A bearing seat names its floor `.seat`, the shoulder the bearing sits on, and the hole through it `.opening` (Appendix B, 5.1).
- **Roofs and bridges** (F-505). `roof` closes a hole that prints on its side with a teardrop or a flat top. `toward_deg` says which way is up as the part prints, from the first axis of the face's frame. The diameter stays the kind's. A `heat_insert`, a `tapped` and a `bearing_seat` hole refuse it. `bridge` closes the narrower hole over a counterbore or a nut's pocket with one layer, to drill out after the print; `bridge_mm` says how thick it is. In a `bearing_seat` it builds the shoulder in steps of that height instead, which print as short, straight bridges and stay. That also helps a seat with another one opposite, whose opening runs through both. A `heat_insert` and a `tapped` hole refuse `bridge`. The flat sides are `.roof`, and the layer's inner side and the steps are `.bridge` (Appendix B, 4.3).

### 2.14 Handing a part to the slicer

`export_slicer_3mf` writes one part as a 3MF for the slicer, on its target's plate, in the project's `exports/` folder (F-509). It names and keeps files as `export` does (2.10), and fails with the same errors.

- **Name.** The file is `<name>-<version>-print.3mf`, with the name as in 2.10, so it never takes the name of the plain 3MF of the same version. A part that was turned has `-laid<4 digits>` before `-print`, as in 2.10: only a file of the part as it lies now makes it Print-ready (F-900). One at a coarser resolution has `-standard` or `-coarse` before `-print`, and counts as Print-ready at every resolution.
- **Target.** The file is made for the target the part is made for (F-800). A part made for no target is `INVALID_INPUT`: the file would have no plate to go on. So is a target that breaks a rule (2.9); setting it again mends it.
- **Plate and orientation.** The part goes out as it lies: as `set_orientation` laid it down, or as modeled with its +Z up (F-506). `orientation` asks for another way, as in 2.12. Its lowest point sits on the plate. Its bodies keep their places to each other. The middle of their box sits over the middle of the printer's printable area, if the box lies there inside the edge margin and clear of every exclusion zone (F-802). Otherwise it sits over the free place nearest the middle, so a part that `fits_target` passes goes where the printer can print it. The export does not turn the part about the vertical. The file holds that one plate.
- **A part that does not fit** goes on the middle of the plate all the same, with the warning `DOES_NOT_FIT` and the reason, as the fit check words it: too big along an axis, no place clear of an exclusion zone, or a fit only once turned a quarter turn about Z. The user can turn, scale or split it in the slicer. A finding never stops the export (AD-17).
- **What the file records.** The file names this app as its maker and what the part is called as its title, so the slicer lists it by that name (D-03). It records the target's printer, nozzle, plate and material, the filament the material is based on, the part's whole version, how it lies (`as_modeled`, `face:` and the face on the plate, or `up:` and the direction that points up), and the suggested settings, each as metadata under the app's own namespace.
- **What the user picks.** Bambu Studio, OrcaSlicer and PrusaSlicer apply a printer, a filament, a plate type and print settings only from project files they wrote themselves. So they open the part where the file puts it, and the user picks the rest in the slicer, if it is not set already. The answer lists it: `made_for` names the printer, nozzle, material and plate, and `settings` the layer height, line width, walls, solid layers and infill.
- **Settings.** They are the slicer's defaults for the target's printer and nozzle, from the printer profile the target pins (AD-13): layer height, line width, wall loops, top and bottom shell layers and sparse infill. A printer without them, such as an imported one, or a target pinned before profiles carried them, gives none, so `settings` is left out; for the latter, `set_target` with `refresh` takes them from the library.
- **Supports.** `supports` is true when the user accepted a warning that support in the slicer answers, and the part still gives it as the file lays it down (2.28). The user then turns supports on in the slicer. Otherwise it is left out. The file itself does not record it.

### 2.15 Pins and dovetails

`add_pin`, `add_dovetail` and `add_alignment_pin` build the two ends of a joint (F-503). Each end is a call of its own, usually on another part: the pins and the holes they go into, a tail and the slot it slides into, alignment pins and their sockets. The graph keeps the layout and the fit class, never the numbers of a female end (AD-04).

- **Both ends take the same layout and fit.** A pin takes its diameter and length, a dovetail its run, depth and width at the face. `fit` is `press`, `sliding` or `loose`, the fit table's three classes. The male end, a pin or a tail, is built to the layout. The rules engine grows the female end by the fit table's clearance for the class, as the calibration coupon measures it: a printed peg of nominal size in a printed hole (F-501). The rules are in the architecture, "Rules engine".
- **The layout is the model's, the fit is the table's.** A pin's nominal diameter is a choice of design, like the size of a screw. No call gives a hole's or a slot's size, or a clearance.
- **Alignment pins** take a dowel pin's diameter (ISO 8734), from 2 to 20 mm. Another diameter is refused when the core builds the feature: `INVALID_INPUT` at the feature's field `diameter`, as the graph names it, and the message lists the sizes. The rules engine adds the size's chamfer at the pin's tip and the socket's mouth, so the parts find each other, and a pin must be longer than its chamfer.
- **An end that leans.** `sloped` names the end of a dovetail's run, `start` at `from_mm` or `end` at `to_mm`, that leans at 45 degrees. The tail gets shorter towards its top there, and the slot towards its floor. Both ends of the joint name the same end. A slot that stops inside its part has a flat roof when that end is up as the part prints, and prints without support once it leans (F-504). The run must be longer than the tail is deep.
- **A female end needs a target.** A part with no usable target refuses a pin's hole or a dovetail's slot with `INVALID_INPUT` at `end`, and the message names `set_target`. A pin and a tail need no target.
- **The measurements** give the numbers built. A pin gives `d_mm`, `length_mm`, `chamfer_mm` for an alignment pin, and `pins`, the ids of the points. A dovetail gives `neck_mm`, the width at the face, `wide_mm`, the width at the far side, `depth_mm`, and `extend_mm`, how far a slot runs past each end of the tail. `fit_source` names the fit table, or is `input` for a male end, whose numbers the call gives.
- **A default fit table** gives a female end the `FIT_UNCALIBRATED` warning, as a hole by kind gets it (2.13), and so do `set_feature` on one and a pattern or a mirror that copies one.
- **Faces.** A pin names `<id>[<point>].outer` and `.top`, its hole `.wall` and `.floor`, and an alignment pin both ends' `.chamfer`. A dovetail names `<id>.side[left]` and `.side[right]`, its flanks on each hand walking from `from_mm` to `to_mm`; `.top` of a tail and `.floor` of a slot; and `.start` and `.end` at its ends. A slot that runs out of the part at an end has no face there (Appendix B, 4.3).

### 2.16 Recording a print

`record_print` is the user's word that a part was printed (F-903). It is `never_ai`: no model sees it or calls it, and the right-click menu does not offer it either, since that menu offers only tools a model may call (F-120, AC-23). The window asks for it from the Prints section of the project panel.

- **What a record holds.** The part, what it is called, its version, the target it is made for, the result, the user's note, and when it was recorded. The version is the whole geometry hash (AD-14); the answer carries its first 8 digits, as an export's file name does (2.10). The target is held by name and with every value `targets.lock` pins, since a target nothing is made for any more leaves that file (AD-13). It also keeps the size each hole, seat and joint was drawn at, so a later report on the print is about what was printed (2.20). The name stays as it was then, also when the part is renamed. A record from before parts had names is called after its part's id.
- **Which version.** The part as the committed model has it when the user records the print. It must rebuild with a body. A part whose features do not resolve has no version. One the kernel cannot make, or one with no body yet, is not what was printed. Each is `INVALID_INPUT` and names why. The core asks the rebuild gate, which answers from the result it keeps where it has one.
- **A target is needed.** A part made for no target, or for one that breaks a rule, is `INVALID_INPUT`: set the target first (2.9).
- **The result** is `ok` or `failed`. A failed print stays as history, but the part does not count as printed (F-900).
- **How many.** `piece_count` says how many pieces of the part the print was, up to 300. Without it, it was all the project needs at that moment (2.35). The record keeps the number, so a part that is needed more often later counts as printed only as often as it was.
- **One record per call.** Each record takes the next whole number from 1 as its id in `prints.jsonl`. Two prints of one version are two records. Recording is one undo step, like any change. A whole build plate is recorded with `record_plate` (2.39).
- **Outdated is derived.** A record is outdated while its part has another version or is gone. Nothing marks it: undoing back to the printed geometry makes it current again (AD-14).

### 2.17 Mass properties

`mass_properties` gives a part's volume, and an estimate of its mass, centre of mass and inertia as printed for the target it is made for (F-600). The numbers come from the kernel, the target and the rules engine, never from the model (AD-04).

- **The estimate.** The mass is an estimate of the printed part, not a solid one. How it is made, from the kernel's measurements of the part's bodies, the pinned material's density and the walls and infill, is in the architecture, "Rules engine", "Mass properties". Standard parts weigh nothing (2.11); a part of standard parts only has no body yet.
- **What it assumed.** The answer names the material and `material_source`: `default:<id>` for a published density, such as `default:petg`, and `edited:<id>` for one the user entered. It gives `wall_count`, `line_width_mm` and `infill_pct`: the print settings of the target's printer for its nozzle, with the profile's sparse infill unless `infill_pct` gives one. A printer whose profile holds no print settings, such as an imported one, takes those of the built-in printer it builds its fits with, for the same nozzle.
- **The volume** is the bodies' volume as modeled, solid, not the plastic printed.
- **Inertia** is about the centre of mass, along the model's axes, in g·mm²: Ixx, Iyy, Izz, then Ixy, Ixz, Iyz with the tensor's sign, Ixy = −∫xy dm.
- **Errors.** A part that does not exist, has no body, is made for no target, has a target that cannot be read, or does not rebuild is `INVALID_INPUT`; the message says which, and names `set_target` where a target is missing. A worker that crashed or ran out of time is `WORKER_CRASHED` or `LIMIT_EXCEEDED`, and the next call tries again.

### 2.18 Snap fits

`add_snap_fit` builds the two ends of a cantilever snap fit (F-503). Each end is a call of its own, usually on another part: the hooks, arms standing out of a face with a barb at the tip, and the catches the barbs spring into, cut into the face the arms slide along. The graph keeps the layout, the use and the fit class, never an arm's thickness or a catch's size (AD-04).

- **Both ends take the same layout and fit.** `length_mm` is how far a barb's square underside stands from the hook's face, `width_mm` the arm's width and `undercut_mm` how far the barb reaches past the arm. `use` is `once` or `repeated`, and `fit` one of the fit table's three classes. `toward_deg` is an angle in the face's frame: the way a hook's barb points, or, for a catch, the way the arm runs along the catch's face, from its root to its tip.
- **A hook's thickness comes from its material.** The rules engine makes the arm as thick as it may be while bending it by the undercut keeps the strain at its root within the material's limit: Bayer's formula for a beam of constant section. The limit is the material's tensile strength over its Young's modulus, the lower of along and across the layers, so it holds however the part is printed. The strength comes from the material in `targets.lock`, the modulus from the rules engine's snap-fit data. A part that comes apart often takes 60 % of the limit. The root gets a fillet of half the thickness, and the barb a 30 degree lead and a square underside. The rules are in the architecture, "Rules engine".
- **A hook needs a target** whose material has a strain limit. A part with no usable target refuses it with `INVALID_INPUT` at `end`, and the message names `set_target`. TPU has no limit: it is an elastomer, and the beam formula does not hold for it. An arm that would come out thicker than it is long is refused at `length`: a shorter arm or a larger undercut mends it. So is one thinner than a micrometre: a longer arm or a smaller undercut mends that. An arm that can be built but is too thin to print is left to the print checks, which flag it (2.12).
- **A catch** is a pocket centred on its point: as wide as the arm and as long as the barb's lead along `toward_deg`, both grown by the fit table's clearance on each side, and as deep as the undercut and the clearance. It needs a target as a pin's hole does, and a default fit table gives it `FIT_UNCALIBRATED`, as a hole by kind gets it (2.13), with `set_feature` on one and a pattern or a mirror that copies one. A catch in a wall thinner than its depth is a window.
- **The measurements** give the numbers built. A hook gives `thickness_mm`, `root_fillet_mm`, `lead_mm` and `strain_pct`, and its `fit_source` is `material:<id>`. A catch gives `width_mm`, `length_mm` and `depth_mm`, and its `fit_source` names the fit table. Both give `snaps`, the ids of the points.
- **Faces.** A hook names `<id>[<point>].side[front]` on the barb's side, `.side[back]`, `.side[left]` and `.side[right]` as seen looking the way the barb points, `.top`, `.chamfer` for the lead, `.under` for the barb's underside, and `.face[front]` and `.face[back]` for the root's fillets. A catch names `.side[front]` and `.side[back]`, its ends toward the arm's tip and its root, so the barb's underside holds against `.side[back]`; `.side[left]` and `.side[right]` as seen looking along `toward_deg`; and `.floor` unless it is a window (Appendix B, 4.3).

### 2.19 Moving to a calibration

`apply_calibration` moves the project to the user's calibration (F-501). A target pins its fit table, so a calibration saved in the library changes no project by itself (AD-13). This call is the explicit step, and the window's one click after a calibration.

- **Which targets.** Without `targets`, every target something is made for whose printer and material the library holds a calibration for, where it differs from the table the target pins. With `targets`, a list of names in `targets.lock`, exactly those. The calibration is found as `set_target` finds a table: by the printer's id and the material's fit key (2.9). The window's button names the targets that take the calibration of the row's printer and material.
- **Only the fit table changes.** The printer profile and the material keep the values they pinned, so a material edited in the library comes along only through `set_target` with `refresh`. A default table is never one to move to, nor is a calibration that lacks a value the pinned one has measured, so a project never gives up a measured value for one that is not. A calibration made again after the last move differs from the pinned one, and the call takes it. A table holds no date: the call knows that two calibrations differ, not which was measured later.
- **One change.** Every target moves in one change and one undo step. The rebuild gate rebuilds each part whose numbers change, as after any edit.
- **The answer** lists each target that moved with where its table came from before and now, the parts whose numbers changed, and each changed number by part, feature and its name in the rebuild, such as `diameter_mm`, before and after. A feature whose numbers stay, such as an insert's depth, is not listed. A part that still takes numbers from a default table carries `FIT_UNCALIBRATED`, which says why: the library has no calibration for its target, the call did not name the target, the target breaks a rule, or the calibration has not measured a value the part uses. The answer quotes each printer's name, so one that moves an imported printer's target marks the turn as having read outside text (NF-12).
- **Refused** with `INVALID_INPUT` at `targets` when no target has a calibration to move to, or when a named target is not in `targets.lock`, nothing is made for it, it breaks a rule, or it has no calibration to move to; then none of them moves. The message says which: to calibrate first where there is no calibration, and to set a target that breaks a rule again.
- `apply_calibration` is `confirm`: a model's call waits for the user's click (F-209). The window's button is that click.

### 2.20 Fit feedback

After a print, the user says how each hole, seat and joint of the part fits, and the app corrects what does not (F-904, AC-17). `report_fit` keeps the user's word; `propose_fit_correction` turns it into a correction. No call takes or picks a number: every one comes from the rules engine (AD-04).

- **What can be reported.** Every hole, bearing seat, and end of a joint that takes the other in: a pin's or an alignment pin's hole, a dovetail's slot, a snap fit's catch, the socket of a split joint. The answer is `fits`, `too_tight` or `too_loose`, with `measured_mm` if the user knows the size: a diameter, a nut pocket's width across flats, a slot's or a socket's width at its face, or a catch's width across the arm. The socket of a lap or a scarf has one wall only, so its report takes no size. A pattern's or a mirror's copies are reported with the feature they copy.
- **On which print.** `report_fit` takes a print's `record`, one that came out, on the printer and in the material the part is made for now: another pair has other fits, so any other print is `INVALID_INPUT` at `record`. A print of the part's version now answers for all its features. An older one answers for a feature as long as the part draws it at the size that was printed, so a report still counts for the holes a later change left alone. A feature drawn at another size now is `INVALID_INPUT`: report on a print of the part as it is. For a feature that several prints show, a report on a print of the version now speaks first, then the newest.
- **Each call adds.** It changes the answer of the features it names and keeps the others. It is one undo step.
- **Fit confirmed** (F-900). The print is of the part as it is now, every hole by kind and every joint is reported, and everything reported fits. A plain hole can be reported and need not be, since the design gives its size, but one that does not fit holds the part back. A part with nothing to report by feature is confirmed with an empty `fits`: the part fits as a whole. That is refused while something reported does not fit.
- `report_fit` is `never_ai`, as `record_print` is, and the right-click menu does not offer it (AC-23). The window asks below the print in the Prints section of the project panel, and a click on a hole in the view finds its answer there.
- **How far a value moves.** What decides a fit is one value in mm per side: a clearance class of the fit table, or the hole shrink for a hole that holds a metal part. Too tight makes it larger, too loose smaller. Without a measured size it moves by one step of the fit coupon, 0.05 mm. With one it moves by what the hole lost beyond what the value assumes, where that is more than a step and speaks for the report. The size measured must be within 0.5 mm per side of the drawn one; anything further is `INVALID_INPUT` at `measured_mm`, as a slip of the caliper or the unit.
- **For this part.** `propose_fit_correction` writes the new value into each feature that does not fit (Appendix B, 4.3, "Fit corrections"). It holds for the printer and the material of the print, and for the size the feature has: the user reported on no other. This is the change the call stages, one undo step.
- **At another size**, printer or material the correction waits: the feature takes the fit table's value, and a plain hole is drawn as designed. Back at the size, by hand, a slider or an undo, it holds again. A feature keeps one correction, so one made at the new size takes the place of the first. The Checks tab lists each correction that waits for its size, as a note that holds no lifecycle status, until the user has reported on a print of the size the feature has now. An edit of a feature's kind, end or fit class removes its correction, since that is another fit.
- **For the fit table.** The answer's `fit_table` says what the same correction does in the table: the values, the parts whose numbers change with each number before and after, and the targets that would move. Many features take one value, so it moves only when the features reported on it agree: one that fits, or that is off the other way, keeps it where it is. It moves by a step, or by the mean of what the measured ones lost where that is more. Press stays below sliding and sliding below loose, checked once every value has moved; a value that cannot keep the order stays, and asks for the coupon. The call only reports it. The table is the user's, kept in the library, so only the user's click in the window writes it, and then moves the project to it as `apply_calibration` does (2.19), in one undo step. An undo takes the project back; the library keeps the corrected table.
- **What the table cannot take.** `leaves` names each feature a table change does not correct, and why: a plain hole, one with a correction of its own already, or one that another reported feature speaks against. `no_fit_table` says why there is no such correction: nothing reported takes its number from the table, or the library holds another table for the printer and the material, which a corrected one would replace. A library table that cannot be read may be a calibration, so the window's click on the correction is refused too, with the reason.
- **Which one.** `recommended` is `fit_table` when two or more features show the same and the table corrects them all, otherwise `this_part`: one hole can be off for a reason of its own.
- **A corrected default is not a calibration.** Its `fit_source` is `corrected:<printer>/<material>`, and `FIT_UNCALIBRATED` stays, since the coupon measures all four values and a print only the ones it shows. A corrected calibration stays a calibration, and a value it had not measured counts as measured once a print corrects it. A hole shrink that rests on the room the peg moves in follows a corrected sliding clearance, and is listed with it.
- **Refused** with `INVALID_INPUT` at `part` when no print of the part on its printer and material was reported too tight or too loose at a feature as it is drawn now, when the part has no usable target, or when a value is at its limit already.
- The answer quotes the printer's name, so a correction on an imported printer marks the turn as having read outside text (NF-12).

### 2.21 Opening a part in the slicer

`open_in_slicer` writes a part's file for the slicer and starts the user's slicer with it (F-509).

- **The file** is the one `export_slicer_3mf` writes, by the same rules (2.14), so the part shows as Print-ready by it once its checks pass. A version that has its file already keeps that one. Three things give it a fresh file beside the old one, which is never replaced: a new target, another way to lie on the plate (2.24), and a file the user saved over in the slicer. The slicer then opens the fresh one.
- **The slicer** is the one the user picked in Settings: Bambu Studio, OrcaSlicer, PrusaSlicer or a program they pointed at. Until they pick one, it is the first of the three that is installed, in that order. No call names a slicer or a program.
- **A program of its own.** The slicer gets the file's path as one argument, and no shell reads it. The app never links or ships a slicer (NF-25). The slicer shows the part on its plate; the user picks the rest there, slices it and prints it. Nothing prints by this call (F-810).
- **Whose click.** The tool is `confirm`: it leaves the project and starts a program. For the user's own call, the button that says "Open in Bambu Studio" is the click. A model's call shows the Allow card first, every time. The card names the part and the slicer, and says that a program starts.
- **Which version.** A model's call opens the part as it is at that moment. For a plain request that is the accepted one. In a build it is the one the build has, which the user has not accepted yet, and the slicer keeps that file if the user rejects the build or a later step changes the part. The card says which of the two it is before the user allows it. The part's status never counts such a file for another version (AD-14).
- **When no slicer opens it.** The file is written all the same. The answer then leaves out `slicer` and carries the warning `SLICER_NOT_OPENED` with the reason: no slicer was found, or it did not start. The user picks one in Settings, or opens the file by hand.
- **What `slicer` says.** It names the slicer that was started with the file. Whether it shows the part, the app cannot see. No answer names a path on the user's computer (NF-13).
- It fails as `export_slicer_3mf` does, and then no slicer starts.

### 2.22 Skeleton and places

`set_skeleton` shapes the layout of the project, and `place_part` puts the parts on it (F-111, F-117). What they write, and how a part comes to stand, is in the architecture, "Skeleton and placed parts".

- **An element** is a plane level with a base plane, an axis along X, Y or Z, or a point. The call gives exactly one of `plane`, `axis` and `point_mm`. Without any, it removes the element. An element of that name is replaced as a whole.
- **Values are expressions** of the project's parameters, such as `{"expr": "wheelbase / 2"}`. Elements never name each other: what two of them share is a parameter. The layout values of F-411, such as the wheelbase and the ride height, are therefore parameters the elements use.
- **A place** holds one part by an anchor on one element, `on`, or on an interface (2.42). The anchor is a flat face, a round face by its axis, or an axis of the part, and the part's origin when left out. `offset_mm` and `turn_deg` go along and about the project's axes, or the interface's own on an interface, and `flip` turns the anchor the other way round.
- **A part may stand in several places,** such as one wheel at four corners. `place` names each one, and is the part's id when left out. A call without `on` takes the part out of the place.
- **Names stay names.** A place on an element or a face that does not exist is `REF_NOT_FOUND`, and a face whose pieces lie on no one plane or axis is `REF_AMBIGUOUS`. A face that is neither flat nor round is `INVALID_INPUT`. A part is never put at the nearest face or element (F-106).
- **A change may not break a place.** A call that takes away an element or a face that a part stands by is refused with `REF_NOT_FOUND`, whichever tool it is. The error names the part, its places and what is gone. A place that was broken before, as after a hand edit of the files, blocks no change elsewhere.
- **The measurements.** `set_skeleton` gives the element's point and direction with every expression resolved, and the places on it. `place_part` gives where the part's origin and its box are in the project. `set_parameter` lists the elements, the interfaces and the places that use the parameter.
- **Before it is applied.** A preview of the call gives the same `moves`, so the window lists the parts a change moves before the user applies it (F-119).
- Their intent records are `skeleton.<name>` and `place.<place>` (F-207).

### 2.23 Joints between two pieces

`suggest_joints` and `add_joint` connect two pieces where they meet, such as the halves of a part split to fit the printer (F-507). A piece is a part, or one body of a part, and the call names it by its flat face that meets the other piece: a face lies on one body, so the call names no body.

- **Twelve kinds.** Their strength ranks them against each other, from 1 to 3; it is no load.

  | Kind | What it is | Strength | Comes apart | Needs |
  | --- | --- | --- | --- | --- |
  | `screw_flange` | Lugs beside the wall with screws and heat inserts, lined up by cones | 3 | yes | screws, heat inserts |
  | `pins` | Loose pins in holes on both sides of the cut | 2 | no | pins to print; glue |
  | `glue_tabs` | Strips behind the seam, for thin bodywork | 2 | no | glue |
  | `lap` | Half the thickness of each piece over the other | 3 | no | glue |
  | `scarf` | A flat slant over the other piece: the least visible seam | 3 | no | glue |
  | `finger` | Straight fingers through a plate | 2 | no | glue |
  | `puzzle` | Rounded heads through a plate, which lift out sideways | 1 | yes | glue, for strength |
  | `bow_tie` | A printed key in a slot on both sides of the seam | 1 | yes | a key to print; glue, for strength |
  | `dovetail` | Tails that slide in across the plate | 2 | yes | nothing |
  | `slide_catch` | A dovetail with a stop and a ridge that clicks in | 2 | yes | nothing |
  | `v_guide` | A V along the seam, which lines the pieces up and holds nothing | 1 | yes | nothing |
  | `tongue_groove` | A tongue in a groove; prints badly, so `avoid` is true | 1 | yes | glue, for strength |

- **`suggest_joints`** looks at the cut and lists every kind with whether it fits. `why_not` says why one does not: the cut is `too_thin` or `too_thick`, with the least or the most thickness it takes; it is `not_a_strip`, one straight strip of even thickness; there is `no_room` along the seam; the pieces have `no_depth` behind the cut; or a screwdriver has `no_access` to the screws. One kind is `recommended`, the first that fits and needs no support, in an order the cut's form and `comes_apart` give (architecture, "Rules engine"). Where every kind that fits needs support, it is the first of them. It looks at the cut with the sliding fit and the M3 screws that `add_joint` takes when its call names none, so `add_joint` can still refuse a looser fit or a larger screw.
- **What needs support.** `needs_support` lists the pieces that a kind gives a face the print checks would warn about, as the two lie on the plate now, or a plug that reaches under it (F-504, F-506). Each entry has the `piece`, `a` or `b`, and `why`: the joint reaches `below` the piece, which would then stand on supports; part of it hangs `over` nothing; a `wide_hole` lies on its side; or there is `no_slope`, since a lower end finds no room to lean at 45 degrees. `turn_over` is true when the piece, laid on the plate the other way up, needs no support for the joint and no more than now for the rest; `set_orientation` lays it that way. `needs_support_flipped` says the same for the other side of the cut, for a kind that has one. `widest_screw` names the largest thread whose holes in a flange's lugs, for the screws and the cones, still print without support, where a larger one's do not. `add_joint` gives `needs_support` for the joint it built. It is a word beforehand and refuses nothing.
- **Slopes.** The app gives the lower end of a lug or a tab on a side wall, and the stop of a `slide_catch`, a slope of 45 degrees, for the way the pieces lie when the joint is added. A piece that is laid another way later can need support again; the print checks then say so.
- **`add_joint`** builds the kind on both pieces in one change, so the two halves always match and one undo takes the whole joint back. It makes ordinary features, whose ids start with the joint's: `split_joint`, `alignment_pin`, `dovetail` and `hole` (Appendix B, 4.3). `set_feature` changes one of them like any other, and `delete_feature` removes it. A bow-tie key and a loose pin are parts of their own, `<id>_key` and `<id>_pin`, drawn beside the two pieces as they print and made for the target of piece `a`.
- **No call gives a size.** The rules engine sizes the joint for the cut's thickness, and the app places it along the seam where both pieces have the material for it (AD-04). `count` asks for another number of places, `screw` for another screw in a flange, and `flip` for the other side of the plate. Both pieces need a target: every clearance is the fit class's, from the fit table of the part whose feature takes it. The room is checked with the larger of the two.
- **Where the pieces lie.** When the two faces lie on each other as drawn, the joint stands where they meet, and `in_place` is true. Otherwise the pieces were drawn apart: the joint lays the middles of the two faces on each other. Nothing moves either piece.
- **What it gives.** `added` lists the features by part, `buy` the screws and heat inserts, `print` the parts of its own, and `adds_mm` how much longer piece `a` got, which counts against the printer's volume (F-802). `adds_b_mm` says the same of piece `b`, where it is not zero. `fit_sources` names the fit tables. A default one gives one `FIT_UNCALIBRATED` for each part, as a hole by kind does (2.13).
- **Refused** with `INVALID_INPUT` at `kind` when the kind does not fit the cut, with the reason; at `a.part` or `b.part` when the part does not exist or has no usable target; at `a.face` or `b.face` when the face is not flat; and at `b.face` when both faces lie on the same body.
- **Which piece is which.** `a` carries the tails and the tongues, `b` takes them. Loose pins are pressed into `a` and take the joint's fit in `b`. A screw flange whose screws only a driver behind `b` reaches has its cones on `b`, beside the screws' heads. A plug makes its piece longer and is best printed on the piece with more room on the plate.
- The sizes, the order and the strengths are agent choices from published practice (ACW-112). The owner can change them, and the first test prints may.

### 2.24 Laying a part on the plate

`score_orientations` finds the ways to lay a part on the plate and scores them. `set_orientation` keeps the one the user picks (F-506). The numbers come from the kernel, the part's target and the rules engine, never from the model (AD-04).

- **The ways.** The part with each of its six axis directions up, and lying on each flat face that carries a name and that nothing of the part reaches past, the largest first, 24 of them at most. A way is told by its `face`, or by `up` when no named face lies on the plate. `up: "+Z"` is the part as modeled.
- **The score** runs from 0 to 100, and so do its four points: `support_score`, `strength_score`, `surface_score` and `bed_score`. 100 is the best: a `support_score` of 100 needs no support. A small hole on its side, a short bridge and a narrow ledge need none, as the print checks say it (2.12). The architecture, "Rules engine", gives the rules and their sources. The strength follows the part's material and its main load: the axis `set_orientation` named as `load`, or the part's own shape, where the longer a side, the more load along it.
- **The order.** First the ways that fit the printer and have something flat on the plate, then those with nothing flat on it, then those that do not fit. Within each, the higher score comes first; between equals the part as modeled, then the lower one, then the first by name. The same part gives the same scores in the same order (NF-09).
- **The answer** holds the best four, the part as modeled and the way it lies now. `chosen` marks the last one.
- **Laying it down.** `set_orientation` takes `face`, a name or an alias, or `up`, and the part's graph keeps it (Appendix B, section 2). It is one undo step like any edit. The model is not turned, and the part's version stays (AD-14): a print of it stays current. `load` alone names the main load and leaves the part as it lies.
- **A face it cannot lie on** is refused at `face`: `REF_NOT_FOUND` when the part has no such face, `INVALID_INPUT` when the face is not flat or the part reaches past it.
- **A face an edit takes away.** The choice is kept by the face's name, so an edit elsewhere leaves it. An edit that takes the face away, bends it or grows the part past it goes through with the warning `ORIENTATION_LOST` (AD-17). The part then has no check results and no file for the slicer until it is laid down again: no other way is taken in its place (F-106). `score_orientations` says so in `lost`.
- **`best`** in `check_printability`, `export` and `export_slicer_3mf` is the way the part was laid down, since the user's pick is the best. While nobody has laid it down, it is the first way of `score_orientations`. It changes nothing in the project.

### 2.25 Named sizes

A parameter is a size with a name, and the window shows each one with a slider. `set_parameter` creates and changes one. Three more tools keep the names in order, for the user and the assistant alike (F-102, F-107, F-902). None of the three changes a size, so the parts keep their versions and their prints (AD-14).

- **`make_parameter`** turns a number of a feature into a parameter. `field` says where the number stands, as the add tool names it, with an entry of a list by its id: `distance_mm`, `at[front].at_mm[0]` or `entities[right].line.from_mm[0]`.
  - Numbers in line stay in line. Every coordinate of the feature along the same axis with the same value takes the parameter too, and so does every number of the same field with the same value, such as four equal circles. Else the outline of a sketch would open as soon as the parameter changes. `fields` lists all of them.
  - A feature that reaches as far to both sides of its origin is centred. The parameter then holds the whole span: an outline from -30 to 30 mm gets `length` = 60 mm, with `length / 2` and `-length / 2` in its place.
  - A number that is zero, that uses a parameter already or that the rules engine decides is none of its own, and the call fails with `INVALID_INPUT` at `field`, naming the ones there are. A `split_joint` has none at all: the rules engine sizes both of its ends, which have to match (2.23). A size that a print's correction was made for can become one, since the correction holds at that size alone (2.20). Only a correction from a file that does not say its size keeps the number: a slider would take it to a size that no print showed (F-904). A name that is taken is refused at `name`.
- **`rename_parameter`** changes the name everywhere it is used: in the features, suppressed ones too, in the other parameters, in the skeleton and in the places of parts. It lists them. The parameter's intent record goes with it.
- **`delete_parameter`** removes a parameter that nothing uses. While something uses it, the call fails with `INVALID_INPUT` and names the users, so a size is never lost. The parameter's intent record goes with it.
- **`set_parameter`** gives a number without a unit the unit the parameter has: `0.3` for a parameter of 2 mm is stored as `0.3 mm`, and `1 / 2` as `(1 / 2) * 1 mm` (NF-21). A new parameter, and one that has been a plain number, takes the value as it is written.
- `through` is no name for a new parameter, in `set_parameter` and in a plan too: it is the word for a hole's depth, or a cut's distance, that goes through.
- The intent record of a parameter is `parameter.<name>` (F-207).

### 2.26 Shapes in a sketch

`add_sketch` and `edit_sketch` take a rectangle, a slot, a regular polygon and a wing as one entity by its sizes, and a smooth curve by its points (F-101). Appendix B, section 4.2 says what each holds and how its sides are named.

- **A shape before its parts.** An outline that is a rectangle, a slot, a regular polygon, a circle or a wing is one entity. Lines and arcs are for the others. So the model never works out a corner, or the middle of an arc (AD-04), and one number changes the shape.
- **A circle's `roof`** makes a round hole that a cut takes from the part print on its side, as `add_hole`'s does (2.13; Appendix B, 4.2). Its `toward_deg` counts from the sketch's first axis.
- **A slot between two things** is given from point to point: `from_mm` and `to_mm` are the middles of its round ends. It is for whatever joins two things that may move, such as the arm of a wishbone between two eyes. When the eyes and the arm take their places from the same parameters, one change moves all of them, and nobody works out a length or an angle (AD-04). A slot that stands by itself, such as one that lets a screw move, is given by `centre_mm`, `between_centres_mm` and, if it is turned, `angle_deg`. A slot that mixes the two ways is `INVALID_INPUT`, and so are two points in one place.
- **Moving one end** is a change of that point: `edit_sketch` gives the slot again with the other point as it was. The faces keep their names either way, also when the slot turns.
- **Sizes** take numbers and expressions like any other. A slot's `between_centres_mm` is how far a screw in it can move. Its `width_mm` is the width as drawn: the rules engine adds no clearance, as it does for a hole by kind (2.13).
- **A change** gives the whole shape again under its id, as for every entity, or changes the parameter the size follows. The faces keep their names, so a fillet on a neighbouring edge stays.
- **A corner radius too large** for its rectangle is `INVALID_INPUT` at `entities[i].rect.corner_radius`, and the message names the largest that fits. So is a parameter that would make one. Guided recovery offers that radius as a fix (F-214).
- **Shapes of one sketch** lie apart, or one inside the other. A feature whose profile has two that touch is `KERNEL_FAILED`, with the two sides as its `reference`, and gets the fixes of two features that meet only along an edge. Two that cross are `INVALID_INPUT`.
- **A polygon** takes exactly one of `across_flats_mm` and `across_corners_mm`.
- **A wing** names a NACA four-digit profile, such as `6412`, and its chord. The core works out the points from the published formula, so the model never gives one (AD-04). A name that is none is `INVALID_INPUT` at `naca`, and the message says what the four digits mean.
- **A wing's tail** is by default as thick as the thinnest wall the part's target prints. One that is thinner, because the call says so or the wing is too small for more, is built with the warning `TRAILING_EDGE_THIN`. `explain_value` says what the default is made of, as `trailing_edge_mm` (2.36). A tail that is thicker than the profile has room for is `INVALID_INPUT` at `trailing_edge`, and the message names the largest that fits.
- **A smooth curve** goes through `points_mm`, for what lines and arcs cannot draw, such as the side of a nose. `closed` makes it an outline by itself. `smooth` names the ends that carry on the one line or arc they meet, so nobody works out an angle. A curve that would cross itself is `INVALID_INPUT` at `points`.
- **Named sizes.** `make_parameter` takes a shape's sizes as well (2.25), such as `entities[left].slot.between_centres_mm`, `entities[arm].slot.to_mm[0]` or `entities[nut].polygon.sides`. Two equal slots of one sketch follow one parameter.
- **Measurements** are those of the lines and arcs the shape draws: one closed loop and its area.
- **A cut from a face** runs into the part: a sketch on a face looks out of it, so `add_extrude` takes `direction` `reverse` with `operation` `cut` (Appendix B, 4.2). With `distance_mm` `through`, the cut runs through the whole body, however thick it is or becomes. Every other operation needs a length, and `through` is `INVALID_INPUT` at `distance_mm` there.

### 2.27 Reading what a feature was made with

A call's result says what the call made. What the part holds is read when it is needed, with `get_model_summary` (F-307).

- **`detail` `inputs`** adds `inputs` to each part: every feature by its id, with its type and its inputs in the form `set_feature` takes them (2.1), and `suppressed` where it is set.
- **Names** (D-03). A part whose name is not the one its id reads as has `name` beside it, and `feature_names` holds those of its features, by their ids. The user speaks of a part by its name, and the calls take the id.
- **`feature`** limits that to one feature. It needs `part`, and a part without that feature is `INVALID_INPUT`. A call that names a feature reads its inputs, so it leaves `detail` out.
- **`plan`** is the project plan, as `plan.json` holds it (2.32). `outline` gives the ids of its entries only, and the summary of one part leaves it out.
- **The summary a turn starts with** stays at `features`: ids and parameters, without inputs.

### 2.28 Accepting a warning

A warning of a print check holds a part at Modeled (AD-17). Some parts are fine as they are: the user prints the overhang with supports, or knows that a thin wall carries nothing. `accept_warning` is how the user says so, with a reason if they like (F-900).

- **Whose word.** The tool is `never_ai`: a model that accepts a warning would pass its own work (AD-18). The window calls it, from the warning's row in the Checks tab. The right-click menu does not offer it (AC-23).
- **What can be accepted.** The warning `check` gives now on the part as it lies, for the target it is made for. The core runs the check if it has no result yet, so what is accepted is what the part measures. A failure is `INVALID_INPUT` at `check`: the part does not print as it is. So is a check that passes, gives a note or cannot run.
- **What is kept.** The part's graph keeps the check, the target, the reason and what the check had found (Appendix B, section 2). It is one undo step. It is no geometry, so the part's version stays (AD-14). There is one entry for each check and target: accepting again takes the old one's place.
- **How long it holds.** For this finding on this target. The warning is back when one of these is so:
  - the part is made for another target, or the check's limit changed;
  - a face or an exclusion zone is named that was not named before, or more faces than before have no name;
  - for `build_volume`, the part changed at all or lies another way: the check sees only the box, and a square in it reaches the corner that a disc clears;
  - the value is worse by more than 0.01 mm or 0.1 degrees, or there are more of what the check counts;
  - the check now fails.
- **What stays accepted.** A finding that got better or lost a face. An edit that makes it worse does not delete the entry, so an undo of that edit covers it again. A check gives its worst value, not one for each face: a face that gets worse, but not worse than the worst one accepted, stays accepted.
- **Taking it back.** `withdraw` removes the entry of the check for the target of now. It takes no `reason`. Without an entry it is `INVALID_INPUT` at `check`.
- **What it changes.** The part can become Checked and Print-ready. `checks_pass` of Verify holds (2.8). An accepted `overhang`, `horizontal_hole` or `bridge` means that the part prints with support, so the export for the slicer says to turn it on (2.14). An accepted `build_volume` does not make `fits_target` hold: the box still cannot say whether the part clears the zone (2.8).
- **The reason** is the user's own text, up to 300 characters. The window shows it as text. No tool gives it to a model.

### 2.29 Text on a face

`add_text` engraves a label, a number or an arrow into a flat face, or raises it on one (ACW-99, F-101). The letters come from the app, so a project rebuilds the same on every computer, whatever fonts it has (AD-04, NF-09).

- **The text** is one line of 1 to 60 characters. The app has the letters of western, central and northern European languages, with umlauts and accents, digits, common signs, and arrows: ← ↑ → ↓ and those to the corners. A character it does not have is `INVALID_INPUT` at `text`, and the message names it; nothing takes its place. There is one lettering, a rounded bold one, whose strokes are about as wide everywhere.
- **It is data.** The text goes into the feature as typed, never into an expression, an id or a file name. An export is named after the part, not after what stands on it.
- **Sizes.** `height_mm` is the height of a capital. `depth_mm` is how deep an `engraved` text is cut, or how far a `raised` one stands out.
- **Where.** `at_mm` is a point in the face's frame (Appendix B, 4.2). `align` says which end of the text it holds, `left`, `center` or `right`, by default the center; up and down it is always at half a capital's height. `angle_deg` turns the text round the point, counter-clockwise as it is read. At 0, text on a wall stands upright, whichever way the wall faces or leans, and on a floor or a roof it runs along the frame's first axis.
- **All of it on the face.** A text that is wider or higher than its face is `INVALID_INPUT` and the message gives both sizes. One that fits but reaches past an edge or over a hole is refused too, with the letters that do. So is an engraved text cut through the part. Guided recovery offers a smaller height or depth.
- **Too small to print** is a finding, not a refusal: `text_size` warns, and the user may accept it (2.12, 2.28).
- **Copies.** A pattern copies text; each copy must lie on a face in the same plane. A mirror refuses it, also inside a pattern, since nobody can read the mirror image: leave it out of the mirror and give the other side a text of its own, such as `R` for `L`.
- **The measurements** add `width_mm`, from the left edge of the first letter to the right edge of the last, and `detail_mm`, the thinnest stroke or hole of the letters.
- **Faces.** An engraved text names `<id>.wall`, the sides of all its letters, and `<id>.floor`. A raised one names `<id>.outer` and `<id>.top`. A letter with a hole in it, such as an `O`, leaves a piece of the face inside, so later references to that face need `expect` `all` (Appendix B, 5.2).

### 2.30 Measuring

`measure` gives the kernel's exact numbers, never the mesh's (F-109). The window and a model call the same tool, so they get the same ones (F-902).

| `what` | References | Gives |
| --- | --- | --- |
| `bbox`, `area`, `thickness` | none for the whole part, or one | `bbox_mm`, `area_mm2`, `thickness_mm` |
| `radius` | one round face or edge | `radius_mm` |
| `length` | one edge | `length_mm`, along the curve |
| `diameter` | one round face or edge | `diameter_mm`, with `depth_mm` for a hole or `length_mm` for a pin |
| `distance` | two, or none between two parts | `distance_mm`, the shortest one |
| `angle` | two flat faces or straight edges | `angle_deg` |
| `axis_distance` | two, one of them round at least | `distance_mm`, and `along_mm`, the same way along X, Y and Z, never below 0 |

- **A diameter** belongs to what goes round by more than half. A fillet or the end of a slot has a radius only, and `diameter` is `INVALID_INPUT`.
- **The depth of a hole** counts the chamfers, the countersinks and the roundings on its axis, at its mouth and round its floor. The cone that a drill leaves at the bottom does not count, nor does one down to a narrower hole. The length of a pin counts its chamfered or rounded tip and foot the same way. The rim of a hole gives the depth of the hole it ends.
- **An axis distance** lies square to the axes. A straight edge counts by its line and a flat face by its plane, so a hole can be measured from its centre to a side of the part. Two axes that slant or cross have no one distance: `INVALID_INPUT`.
- **Where a part stands.** With `place`, the part is measured at that place, along the project's axes (2.22). Without it, it is measured as modeled, along its own.
- **Two parts.** `to_part` says which part the second reference is of, and `to_place` where it stands. `to_place` alone means another place of the same part. `distance` without references is the gap between the two whole parts; it is 0 when they touch or overlap. Only `distance`, `angle` and `axis_distance` take two parts.
- **`AS_MODELED`.** A call about two parts that names no place for a part that has one warns with this code and lists its places. What it measured is then not how the parts are built.
- **Errors.** A place the part does not have is `INVALID_INPUT` at `place` or `to_place`, with the places it has. A reference that does not resolve names its part.
- **On a cut.** `measure_cut` takes the same quantities on the lines around a cut, as the user clicks them in the section view. Such a line has no name: its reference is the face it lies on with `cut`, a point `at_mm` on the plane next to the line that is meant, and `normal_unit`, the way square to the plane. Both are where the part stands, or in the part's own space without a `place`. The worker cuts the face itself, so the number is as exact as any other. A line counts as an edge, and a whole face or edge can be the second reference. From the middle of a round line, an axis distance goes to a straight line within the plane, whichever way its face leans. A plane that goes past the face is `INVALID_INPUT`. The tool is `never_ai`, as only a click says which plane and which line: a model measures named faces.

### 2.31 Components

A component is a bought part to design around: a motor, a servo, a speed controller, a battery (F-400). Its sizes are in the user's component library, and nobody else gives one (AD-04; architecture, "Rules engine").

- **`find_components`** lists the components of the library whose kind, maker or model holds a word of `text`, the best match first, or all of them without `text`. It gives at most 20 and says how many more match. Each comes with the id `add_component` takes, the size of its body, its mounting holes and shaft in words, the sizes nobody has measured on the real part (`not_measured`) and those nobody knows (`not_known`). A component the library lacks cannot be made up: the user adds it in Settings.
- **`add_component`** puts one into the part that holds it, on a plane or a flat face (Appendix B, 4.3). It is a reference like a standard part (2.11): in no volume, check or export, and it cuts nothing. The result gives its body, its mounting holes by id with their thread, and the diameters of its shaft and its boss.
- **The project keeps the sizes** (F-402). The first use copies the whole spec into `components.lock`, so the project rebuilds the same without the library, and an edit in the library changes no project by itself. `set_feature` with `component` takes the library's sizes of now, for every part of the project that holds this component, as one undo step, and `affected` names these parts. The spec goes with the last feature that uses it.
- **Its real size.** The spec holds plain sizes and no scale, so a component stays as it is when the project's scale changes (F-407).
- **`COMPONENT_UNMEASURED`** warns about a component with sizes nobody has checked on the real part, or that nobody knows, and names them (F-414). It comes with `add_component` and with a `set_feature` that names the component, there once for each place whose sizes change.
- **`COMPONENT_OUTDATED`** warns that the library holds other sizes than the project.
- **What Verify asks** (2.8):
  - A hole of the part near a mounting hole counts as made for it, and so does a slot that lets the screw through. It has to let the screw through, or, where the component's own hole is plain, hold it at least one diameter deep. Its axis may be off by what the two holes leave the screw to move, and 0.05 mm.
  - Not every mounting hole needs one: a motor with two hole patterns is held by one of them. The detail says which are used. One screw alone, where the component has several holes, lets it turn, so that fails.
  - A motor and a servo whose mounting holes are known need their screws, so none at all fails. A strap, tape or an axle may hold any other component, so there the detail only says that no hole goes with it.
  - The part may start up to 2 mm below the mounting face, for a washer or a servo's grommet, and the detail says how much. What lies further away holds nothing.
  - At most 0.5 mm³ of the part is where the body, the ears, the boss or the shaft goes, on both sides of the face.
  - What was wrong in the same way before the build is noted and does not fail it. So a build that adds a rib is not asked to mend a motor the user has not screwed on yet.
  - A component that passes with sizes nobody has measured says so in the detail.
- **Outside text.** The name of a component that is not in the user's library came with the project, so a result that quotes it is marked as outside text (NF-12). Warnings and Verify name a component by its id.

### 2.32 The project plan

The project plan lists what a whole project needs: its parts, the tasks between them, their order, and the questions that are still open (F-901, D-16). It is in `plan.json` (architecture, "Project plan"). It is not the plan of one build, which is `submit_plan`'s (2.8).

- **An entry** is a part or a task. A part's `id` is the one it is built under, so the entry and the part find each other, whichever comes first. `needs` names the entries that come before it, and `note` says what to know when it is built. A task, such as a test print, is `done` when the user says so.
- **No status goes in.** A part's status is derived from the model, as everywhere (AD-14, F-900), so no field takes one. A part that does not exist yet is Planned. `done` on a part is `INVALID_INPUT`.
- **A question** has the answer proposed for it, and `blocks` names the entries that wait for it. It is open until it has an `answer`.
- **What a plan cannot be.** At most 200 entries and 50 questions, with ids of their own. `needs` and `blocks` name entries of the plan. Entries that need each other in a circle are refused, with the circle in the message. Each is `INVALID_INPUT`.
- **`propose_project_plan`** is the assistant's. It changes nothing: the proposal waits on a card in the conversation, and the turn ends (UC-10).
  - It proposes a plan or a change to the one there is. It adds an entry or a question whose id is new, and changes the one that has its id. What it does not name stays as it is, and so does a field it leaves out, so a change to one of thirty parts names one part. `after` puts an entry behind another, also one that the same call adds, and several behind one stand in the order of the call. `remove` drops entries and `remove_questions` questions, by their ids: a part and the question about it may have the same one.
  - A new entry without `after` goes to the end, in the order of the call. An entry whose id is there already keeps its place, and a task that was done stays done.
  - An answer the user gave stays, unless the question itself changes.
  - One reply shows the user one thing to answer: a second proposal, or questions or a build plan in the same reply, do not run, and the model hears why.
- **`set_project_plan`** is the user's, and `never_ai`. It gives the whole plan as it is to be, so adding, moving, renaming and removing an entry, answering a question and accepting the assistant's card are one call each and one undo step each. A plan without entries and questions takes it away.
- **Names.** An entry's `name` counts until the part exists. `create_part` without a `name` takes it over, and from then on the part's own name counts (`set_name`).

### 2.33 Collisions

`check_collisions` says which placed parts overlap, which are nearer to each other than a clearance, and which cannot be put together where they stand (F-112). It changes nothing. How the pairs are chosen and measured is in the architecture, "Collisions between placed parts", and how the core looks for an order in "Putting the parts together".

- **What is compared.** Every printed part at each of its places, and each bought part in it: a screw, a bearing, a motor. `places` limits the call to pairs with one of these places. A project without places is `INVALID_INPUT` at `places`.
- **An overlap** is a finding with its volume in `volume_mm3`. Two parts may share several pieces. The largest one gives the middle in `at_mm`, the length, width and height in `size_mm`, and how deep the one part is in the other in `deep_mm`: for a shaft too thick for its bore, the thickness of the ring they share. **`too_close`** is a pair whose gap is smaller than the clearance, with the gap. Two parts that touch are no finding: they stand under `touching`, since a wheel sits on its axle.
- **The clearance** is the project's, set with `set_clearance`. `clearance_mm` of the call takes its place for this call, and 0 asks for overlaps alone. A project without one looks for overlaps alone too.
- **Bought parts in their own holes are no finding.** A screw whose thread bites into its hole, a heat insert that melts into its wall and a bearing in its seat overlap on purpose. The rules engine says by how much each may (AD-04), and only what goes further counts. The hole may be in another part: a screw through a lid holds in the box below. A nut has no such allowance: it lies in its pocket. A gap beside a bought part in its own hole is meant, and so is every other gap between the same two things, such as one under the screw's head. So is the play between the teeth of two gears (2.40).
- **Inside one part.** A bought part that stands in the way of its own part, or of another bought part there, is a finding with the same place on both sides. The part counts once, not at each of its places.
- **Names.** Each side has its place, its part, `item` for a bought part, and its faces there, the one with the most to do with it first (F-106). Each body of a part is compared by itself, so a part with two bodies in the way is in two findings, which name their faces.
- **At most 20** findings, touching pairs and places not compared are listed each, the largest overlap first, then the smallest gap. The counts say how many there are.
- **`not_compared`** names the places whose parts could not be compared, with the reason, such as a part that does not rebuild. They are not free of collisions. Two places are named once, whatever could not be compared between them.
- **`not_placed`** names the parts without a place, at most 20, with their count. Nothing was compared with them, so they are not free of collisions either. The warning `PARTS_NOT_PLACED` says so in a sentence the model can repeat: "nose has no place yet, so nothing was compared with it: whether it runs into another part is not known". `places` changes nothing about it.
- **`stuck`** lists what cannot be put in: a screw no key reaches (`screw`), a heat insert no soldering iron reaches (`insert`), and a bought part (`bought`) or a part (`part`) without a straight way. Each has `what` is stuck, what is in the way in `by`, and for a tool how far it gets in `free_mm` and how much room it needs in `needs_mm`. What comes off first is out of the way by then, so a screw under a loose cover is no finding. With `places`, only what one of them has to do with is listed, while the core still looks at the whole assembly.
- **`not_looked_at`** names the places of which that is not known, with the reason, such as a worker that stopped. A place under `not_compared` is not named again. Two things that overlap stand under `findings` alone: whether they stop each other cannot be said before they are apart.
- **`set_clearance`** is the user's own setting, and `never_ai`: a model that lowers it would pass its own work (AD-18). It goes from above 0 to 100 mm. Without a value, only overlaps count. It is one undo step and stands in `assembly.json`.

### 2.34 What the user decided

The project remembers what the user decided for all of it, such as "always M3" (F-212, D-17). It is in `decisions.json`, and every turn of the assistant starts with it (architecture, "Project memory"). The reason of one feature is not among them: that is its intent record (F-207).

- **A decision** is one line of up to 200 characters, with the user's reason if they gave one, and the time when it was made. At most 20 are kept. Two that say the same, apart from capitals, spaces and a full stop at the end, are one. More, or two of the same, are `INVALID_INPUT`.
- **`propose_decision`** is the assistant's. It changes nothing: a card under the reply offers to remember it, and nothing waits for the answer, so the same reply goes on.
  - It is for what the user decided, in their message or their answers. It is not for a choice the assistant made, nor for what an image or a file says.
  - `replaces` is the number of the decision it changes, as the list at the start of the turn counts them. The kept offer takes its place. A number that is not there is `INVALID_INPUT`.
  - The conversation refuses an offer of what the user has decided already. The tool does not, since it cannot tell whose word an entry is: one that came with the project unconfirmed may be offered. The conversation also refuses what it offered before and the user has not kept, whether the card still waits or was declined: the user is asked once.
  - An offer made after the conversation read text from outside is marked, and the card asks whether the user decided it (NF-12).
- **`set_decisions`** is the user's, and `never_ai`. It gives the whole list as it is to be, so adding, changing and removing a decision and keeping an offer are one call each and one undo step each. One that is worded as before keeps its time, and every other gets the time of the call. An empty list takes them all away.

### 2.35 The shopping list

The shopping list says what the project takes (F-706): the parts to print, the components to buy, and the screws, nuts, inserts, bearings and shafts. How it counts is in the architecture, "Shopping list". The window, the assistant and the file show the same list.

- **`get_shopping_list`** reads it. A part counts once for each place it stands at, and so does what it holds. `printed` gives each part's count, its material and the grams of all its pieces, `to_buy` each thing's count, the parts that need it, and what the user noted about its price.
- **`notes`** says what the list lacks: what has no price, screws whose length nobody chose, threads with more clearance holes than screws, and parts without a mass. It also says where the user types in prices, sees the print times and exports the list. The answer holds no print time: the times are the slicer's, and a tool gives the same answer for the same model (NF-09). So the assistant can answer without making anything up. An answer that quotes a supplier, or a component the user's library does not hold, counts as outside text (NF-12).
- **`set_prices`** is the user's, and `never_ai`: the app looks no price up, and a model that gives one would make it up (AD-04). Each entry takes the place of what was noted for that thing: the price of one pack, `pack_count` for the pieces in it, and who sells it. An entry with nothing but its `item` takes the note away. While a component has no `price` of its own there, the one its spec holds for a piece counts, times the pieces in the pack. `item` is the key the list gives a thing, such as `screw.M3.8`; one that is neither on the list nor noted is `INVALID_INPUT`.
- **`currency`** counts for every price of the project. A new one converts none. The default is EUR.
- **Money** is a number to the hundredth, and its name ends in `price` or `cost`. Whole packs are bought: four screws in packs of three are two packs. `total_cost` adds up what has a price. Filament is not in it.
- **`export_shopping_list`** writes the list to `exports/shopping-list.csv` or `.xlsx`, in the language it is asked for, and never over a file that differs (F-209). It is `never_ai`, as the window's two buttons call it: the assistant tells the user where they are. The file has the print times the window shows (F-510).
- **No text runs as a formula.** Names of parts and suppliers may come with a project from somebody else (NF-12). Every one is a text cell in XLSX. In a CSV it stands in quotes, and one that begins like a formula gets a `'` in front.

### 2.36 Why a value is what it is

`explain_value` answers why a value is what it is (F-208). The core puts the answer together from the project's own records. No model takes part, so the window shows the same answer with no model connected. The answer is data: the window words it in the user's language (NF-19), and the assistant in its reply.

- **What a call asks about** is one of three: a `feature` of a `part`, with the `field` its value stands in; a `check` of a `part`, for the limit it is held to; or a `parameter` alone. Anything else is `INVALID_INPUT` at `part`.
- **A field** is named as in the feature's add tool: `distance_mm`, `entities[outline].rect.length_mm`, or `at[a].at_mm[0]`. An entry of a list goes by its id. It may also be a number the rules engine works out, such as `diameter_mm` of an insert's hole, which no input holds. A name the feature does not have is `INVALID_INPUT`, with the ones it has. Without `field`, the answer gives every number the app worked out for the feature.
- **`written`** is the value as the model holds it, such as `plate_t - 2 mm` or `M3`, and `value_resolved` what it comes to. A value with several parts, such as the face a hole is on, has neither.
- **`reason`** is the intent record of the feature or the parameter (F-207).
- **`numbers`** are the ones the rules engine worked out for the feature, or the limits of the check, each with the terms that add up to it: `times` the value of `what`, with the titles of the sources it was published in. The size, the kind and the fit of a feature decide all its numbers, any other field the one of its own name. `rule`, `standard_part` and `made_for` say what they were worked out for.
- **`fits`** are the rows of the fit table the numbers use: what the row holds, and what the hole takes from it, since the hole shrink depends on the size. `not_measured` says what stands in for a value the user's coupon has not measured: `between_holes`, `peg_room` or `default`. `fit_source` names the table, and `calibrated` is false for a published default and for a calibration that has not measured a value the numbers use. `corrected` says that the user's own print corrected this feature alone (F-904).
- **`parameters`** are the ones the value follows, the nearest first, and those they follow themselves. Each has its own value, reason and `set_by`.
- **`set_by`** says who set the value and when: the user, the assistant, a script or another program, with the reason given for that step where it is another than the feature's. It is the step since which the value has been what it is, as the action logs tell it (F-213). A step that was undone does not count, and a step that only gave a parameter another name set nothing. For a number nobody typed, it is the last step that set one of the inputs or parameters the number follows from: the thickness of a snap fit's arm goes by its length, its undercut and its use, and not by its width. It is left out when the history does not tell, such as for a value from before the first log, or one that was changed outside the app, also when a later step changed something else of the part. The same goes for a number with such an input, since no other step can be called the last. Nobody is named by guess. A replay has no history, so it leaves `set_by` out of the comparison.
- **`NUMBERS_UNKNOWN`** warns that the numbers cannot be worked out, such as for a part without a target. The reason and who set the value still come.
- **A check without a limit**, such as the minimum wall on a printer without print settings, is `INVALID_INPUT` at `check`, with the reason.
- **Outside text.** An answer that names an imported printer is marked as outside text (NF-12). The sources of such a printer are left out.

`get_fit` answers with the same numbers and rows before there is a feature: for a kind of hole with its size, or for a fit class alone. A plain hole is not among the kinds, since it takes its size from the design.

### 2.37 Files the user brings in

A project may hold files from elsewhere: STEP and STL models to design around, and images to design along (F-700, F-704). Only the user brings one in, so the four tools are `never_ai`. A model works with what is there: it measures an import, stands a sketch on it, moves it and deletes it with the tools of any feature.

- **`keep_reference`** keeps what is known of a file: the name it had, its size, where the user got it, its license in their words, and `may_share`, whether the license lets them pass it on (F-709). `file` is the SHA-256 of its bytes with `step`, `stl`, `png`, `jpg` or `webp`. The app has read the file by then, and puts it into `references/` when the call runs. The same call changes the source and the license later. A file has at most 64 MB. An image has at most 16,384 pixels on a side and 100 million in all.
- **`add_import`** puts a model into a part, on a plane or a flat face (Appendix B, 4.3). It is a reference like a component (2.31): in no volume, check or export, and it cuts nothing. The result gives its box where it stands, and how many solids and faces it has.
  - `unit` is what one unit of an STL file is, since the file does not say it. A STEP file says it, so `unit` is `INVALID_INPUT` there.
  - `full_size` says that the model is as large as the real thing, so the project's scale applies to it (F-103). A maker's model of a motor is not: the motor goes into the 1:7 car as it is.
- **`set_blueprint`** lays an image on a base plane, moves it, or takes it away when `blueprint` is left out. It belongs to the project and to no part.
  - Two points on the image and `apart_mm`, their distance, give it its size. With `full_size` that is the distance on the real thing. So a side view with a wheelbase of 3,600 mm shows a 1:7 car.
  - The first point lies at `at_mm` of the plane's frame. `turn_deg` turns the image about it. `reverse` shows it to somebody who looks from behind the plane.
  - The points are kept to a hundredth of a pixel. They lie on the image, at least 10 pixels apart.
- **`set_scale`** sets how large the project is beside the real thing: `one_to` is 7 for 1:7, from 0.01 to 1,000. It applies to the imports and the blueprints at full size, and the result counts them. Parameters, fits and components stay as they are (F-407).
- **One import is one undo step.** The window sends `keep_reference` and the call that uses the file together, with `set_scale` where the user changes it (F-105).
- **What nothing uses any more goes.** The change that takes away a file's last import or blueprint takes out what is known of it too.
- **`REFERENCE_LICENSE`** warns with an export of a part that holds a file the user may not pass on. The export holds nothing of that file. A file nobody said so of counts as one that may not be passed on.
- **Outside text.** A file's name, source and license came from outside. No result, warning or error of these tools holds them, so no model reads them (NF-12).

### 2.38 Ready-made parts

The app comes with parts to start from: a motor mount, a servo mount, a bearing block, a wheel, a tyre for it, a battery tray, an electronics box with its lid and a body post. Each is drawn for this app and kept as data (architecture, "Ready-made parts"). What `add_ready_part` makes is a part like any other, so everything of it can be changed afterwards.

- **`find_ready_parts`** lists them, each with what it is. With `ready_part` it gives the fields of that one: what each is, what it holds now, and what it may hold. `options` are the words it takes, such as `M3`, a component of the user's library or a part of the project. `range_mm` holds the bounds of a length, and `makes` the parts and features the call would make. A bound can depend on the fields before it, so `values` takes the answers so far. A box is never smaller than the component it holds.
- **What the app knows it does not ask.** A field is `known` when the component library or another part gives its value, such as the rim of the wheel a tyre is for. A component the project places already has the sizes in its `components.lock`, as `add_component` takes them. A tyre starts with the newest wheel it can go on. `measure_first` marks one the library should know and does not (F-414): the user measures the real part.
- **`add_ready_part`** makes the part: `ready_part` is which one, `part` the new part's id and `values` the answers. A field left out keeps what `find_ready_parts` shows for it. The electronics box makes a second part, `<part>_lid`.
- **One step.** The call runs the tools the part is made of, such as `create_part`, `set_parameter`, `add_extrude` and `add_hole`, each through the same checks as if it were called by itself. Their changes come back as one, so the part is one preview and one undo step (F-105). `set_target` among them pins TPU for the new tyre alone, without the click it waits for by itself (F-209): a tool that waits for one is refused on any part that was there before. `parts` lists what it made, with the ids of the features.
- **Its sizes are parameters** (F-102), named after the part and the field: `servo_mount_wall`. Each has a reason, in the `language` of the call (F-207). A size that follows from others is an expression, so a wider battery makes the tray wider.
- **No fit from the caller.** No field is the size of a hole for a screw, an insert or a bearing: these come from the fit table (F-501, AD-04).
- **Errors.** An answer that is no option or out of its bounds is `INVALID_INPUT` at `values.<field>`, with what the field takes. So is a component whose sizes the library does not know, or that the part is not made for. An id is refused when the project has a parameter named after it already, unless a deleted part of the same kind left it behind and nothing uses it.

### 2.39 Build plates

A build plate holds several parts that print at once (F-511). `plates.json` holds which piece of which part lies where. How parts are laid out, and what follows from a change of a part, is in the architecture, "Several parts on one plate". All four tools are the user's, and `never_ai`: the window's print preparation calls them.

- **A piece** is a part with a number: `part` and `copy`, from 1. A part needed four times lies there as four pieces. Its place, `at_mm`, is the middle of its box from the plate's front-left corner. `turn_deg` turns it about Z, counter-clockwise from above, by 0, 90, 180 or 270 degrees from the way the part lies (2.24).
- **`arrange_plates`** lays out the parts it gets, each `count` times, on as few plates as it finds. It makes every plate anew that is not locked, so a part the call leaves out leaves its plate. With `keep_plates` it leaves every plate as it is instead: the pieces go where a plate has room, and the rest on new ones. Parts made for different targets never share a plate (F-800). A piece that fits no plate of its printer is in `left`, with a `DOES_NOT_FIT` warning, and the others are laid out.
- **`change_plates`** makes one change: `place`, `take_off` or `lock`.
    - `place` puts a piece at the free place nearest to `at_mm`, clear of the plate's edge, the exclusion zones and the other pieces. Without `copy` it adds one more piece of the part. A `plate` with a number no plate has makes a new one. A piece that finds no room as it lies is tried turned by 90 degrees, unless the call names `turn_deg`. A plate without room for it, or made for another target, is `INVALID_INPUT` at `place.plate`.
    - `take_off` takes pieces off their plates. A plate with nothing on it is gone.
    - `lock` keeps a plate as it is. Arranging leaves it alone, and a piece put on it or taken off it is `INVALID_INPUT` until it is unlocked.
- **`export_plate`** writes the plate as one 3MF for a slicer to `exports/`, named `plate-<number>-<version>-print.3mf`, with `-standard` or `-coarse` before `-print` at a coarser resolution (2.10). Each part is in it once, and each piece where the window shows it. The answer has the settings to pick, as in 2.14. `supports` is true when a piece on it hangs over. With `open` it opens the file in the user's slicer, as `open_in_slicer` does. A plate on which a piece runs into another, or reaches past the usable area, is `INVALID_INPUT` at `plate`: a part grew since it was laid there. Pieces that only lie nearer to each other than a slicer puts them are written with a `PIECES_TOO_NEAR` warning.
- **The version** of a plate is the hash of what lies on it: each piece's part version, the way it lies and its place. It changes with any of them, so a file with the plate's version in its name shows the plate as it is.
- **`record_plate`** records that the plate was printed. Each part on it gets one record with its `piece_count`, and a part of which some pieces are in `failed` gets two. The pieces that came out leave the plate, also a locked one, and the failed ones stay for the next print. A `note` goes with what failed, or with every part when nothing did. It is one change, so one undo step.

### 2.40 Gears

`add_gear` makes a spur gear and `gear_mesh` works out how far apart two of them stand (F-410). A call names the pitch, the teeth and the shaft. The shape of the teeth, the bore and the distance come from the rules engine (AD-04; architecture, "Rules engine").

- **The pitch** is `module_mm`, or `diametral_pitch`, the teeth on each inch of the pitch circle: 48 for the 48P of RC cars. A gear takes one of the two. It has 8 to 200 teeth, a module from 0.2 to 10 mm and a pressure angle from 14.5 to 25 degrees, 20 without one.
- **The bore** names the shaft's own diameter and a fit class, `sliding` by default. The fit table makes the hole from it, as for a joint (2.15), so a default table gives `FIT_UNCALIBRATED`. `across_flat_mm` is for a shaft with a flat: from the flat to the far side. A gear with a bore needs a target.
- **A bought gear**, `bought: true`, is a metal pinion or spur gear. It is a reference like a standard part (2.11): in no volume, check or export, and on the shopping list as "48P 20T 3.17 mm". Its bore is the maker's, so it takes no fit, and no body and no operation either.
- **The measurements** give the circles: `pitch_d_mm`, `tip_d_mm` over the tips and `root_d_mm` over the ground between the teeth. `bore_d_mm` and `across_flat_mm` are the bore as built, and `fit_source` says where it came from.
- **`backlash_mm`** thins the teeth. It is for a gear that has to run at a distance that is given. A pair gets its play from the distance instead.
- **`GEAR_UNDERCUT`** warns that the teeth of a printed gear are cut away at their root, which makes them weak: a gear of 17 teeth or fewer at 20 degrees. The gear still meshes.

**A pair.** `gear_mesh` takes two gears, each by its part and its feature. They need the same pitch and pressure angle.

- **It writes parameters** (F-102), and no feature. `<name>_centre` is the distance between the axes, for a place, a hole or a sketch to use. It is a formula over the teeth of both gears. A gear whose teeth are a plain number gets a parameter for them, `<name>_pinion_teeth` or `<name>_gear_teeth`. So a pinion with other teeth moves whatever stands at that distance, without another call.
- **The name belongs to the two gears.** Another call for them writes the parameters anew, and one without `pinion_teeth` removes the ends of the slots. Another pair needs a name of its own, unless a gear of the first is gone.
- **The play.** The distance is the standard one, half the module times the teeth of both, and a little more, so that the teeth have `backlash_mm` of play. Without the field the rules engine picks it from the pitch and from the fit tables of the printed gears. 0 asks for none.
- **`<name>_turn`** is how far to turn the second gear so that its teeth stand in the gaps of the first, with `toward_deg` the direction from the first to the second. It is for the picture and the check of collisions: a real pair finds its place by itself.
- **The slots.** With `pinion_teeth`, `<name>_centre_min` and `<name>_centre_max` are the shortest and the longest distance the motor's slots have to reach: the smallest pinion without play, and the largest with twice the play. `slot_length_mm` is the way between them.
- **`GEAR_CONTACT_LOW`** warns when fewer than 1.2 pairs of teeth touch on average, since the pair would run unevenly. More teeth, or a smaller pressure angle, mend it.
- **Refused** with `INVALID_INPUT` at the field: a feature that is no gear, a gear with itself, two pitches or two pressure angles that differ, a play larger than the teeth allow, and pinions that no gear can be. A `name` is refused when a parameter of it is the user's or another pair's, or gives a third gear its teeth. A call that would remove slots in use is refused at `pinion_teeth`.

### 2.41 Which filament suits a part

`suggest_material` ranks the materials of the user's library for what a part has to stand, and says why (F-502). It changes nothing: `set_target` makes the part for the one the user picks (2.9). The grades and the order come from the rules engine and its cited values, never from a model (AD-04; architecture, "Rules engine", "Which filament suits").

- **`needs`** names one or more of eight things: `heat`, `knocks`, `load` (weight and pull), `stiff` (it must not bend), `flexible` (it has to), `rubbing`, `sun` and `lightweight`. `temperature_c` is how hot the part gets. It counts as `heat` by itself, and without it heat means a place beside a motor.
- **`materials`** lists every filament the printer prints, the best first. `reasons` has one entry for each need, in the order of the list above: the `grade`, `good`, `fair`, `poor` or `unknown`, and the value it goes by, such as `softens_at_c`. `unknown` means that no maker publishes the value. Rubbing and sun have a grade and no value, since makers compare them in words.
- **`wet_mpa`** is the strength or the stiffness of a filament that took up water, where that costs it a grade, as with nylon.
- **`recommended`** marks the first one when it is known to stand every need: `poor` and `unknown` at nothing. When none is marked, the first comes closest.
- **`flexes`** marks a filament that bends like rubber when nobody asked for that. It is never recommended.
- **`care`** is what to see to before it prints well: `closed_chamber`, `dry` and `hard_nozzle`.
- **`left_out`** lists what the printer cannot print, each with `why`: `hard_nozzle`, `wider_nozzle`, with `least_nozzle_mm`, or `closed_chamber`. The printer and the nozzle are those of the part's target, or of the project's without `part`. Without a target nothing is left out.
- **The target picker** names the `printer`, `nozzle_mm` and `nozzle_material` picked in its form, before they are set. A model does not read these three fields. They are held to the rules of `set_target`.
- **Words.** The answer is data. The window words each reason in the user's language (NF-19), and the assistant words it in its reply.
- **Refused** with `INVALID_INPUT`: no need and no temperature, `stiff` together with `flexible`, a part that does not exist, and a printer or a nozzle that `set_target` would refuse too.

### 2.42 Interfaces between parts

`set_interface` says once what two parts share where they meet, and `apply_interface` gives a part its side of it (F-118). What an interface is, and where it lies in a part, is in the architecture, "Interfaces between parts".

- **`set_interface`** takes the plane of the skeleton it lies `on`, its middle `at_mm` and `turn_deg` in that plane, the `holes`, each with an id, the `joint` and the `outline`. What a call leaves out keeps its value, so one hole moves with `name` and `holes` alone. `"holes": []` takes the holes and the joint away, `"outline": {}` the outline, and `name` alone the whole interface.
- **The joint.** `screws` take a `size`, and `into` says what holds them: `heat_insert`, `tapped`, `captive_nut` or `clearance`. A new joint without it has `heat_insert`, and a new size alone keeps what was there. `pins` take `diameter_mm`, `length_mm` and a `fit`. A size the standard parts lack is refused with the sizes there are. A new size reaches both sides in the same change. Screws become pins only while no part takes a side, since the two are features of different types.
- **`apply_interface`** makes one feature: a `hole` or a `pin` on a face, or with `"item": "outline"` a sketch to extrude or to cut. `side` is `base` or `attached`. Its numbers come from the part's fit table, and `fit_source` says which.
- **A part that stands nowhere** gets its place in the same call: on the interface, with `at_mm`, a point of the part, at the interface's middle. An attached part goes there by its origin when `at_mm` is left out. A base needs `at_mm` or a place first, since its origin is seldom where the other part sits. For a part that stands already, `at_mm` is refused: the call never moves one.
- **Edited like any other.** `set_feature` changes the depth or the face of a feature at an interface. What the joint gives it, only `set_interface` changes. `at` with points of its own takes the feature off the interface.
- **What a call reaches** (F-119). `used_by` names the features that follow the interface, `places` the parts on it, `affected` every part the change rebuilds and `moves` every place it moves. A preview has the same.
- **Refused.** An interface in use is not removed, and neither is the plane it lies on: `REF_NOT_FOUND`, with its users. A face of another part is refused in every tool, and the error offers the interface. So is a face that looks away from the other part, for a pin and for a hole that stops in the part, since neither would get there. The intent record of an interface is `interface.<name>` (F-207).

### 2.43 Test pieces

A test piece is a small block cut out of a part around one hole, seat or joint, to try the fit before the whole part is printed (F-513). How large the block is, and how it is cut, is in the architecture, "Test pieces". Both tools are the user's, and `never_ai`: only who prints it can say how it fits.

- **What it tries.** `part` and `feature` name a hole, a bearing's seat, a nut's pocket, a gear's bore or a side of a joint. `point` picks one place of a feature with several, and the first one is the default. A feature that shows no fit, such as an extrude, is `INVALID_INPUT` at `feature`.
- **Both sides of a joint** go onto one plate. The other side is the one `add_joint` made with it or the one at the same interface, else a feature of the opposite end and the same size. Where several could be it, `with` picks one, and another feature is `INVALID_INPUT` at `with`. A loose pin or a bow-tie key goes with them whole.
- **Another printer or material.** A side made for another target cannot print on the same plate. It is left out with an `OTHER_SIDE_LEFT_OUT` warning, since it needs a test piece of its own. A pin whose hole is left out has nothing to report on and is refused at `feature`.
- **`export_test_piece`** writes the blocks beside each other as one 3MF for a slicer, named `test-<part>-<feature>-<version>-print.3mf`. The version is the hash of what lies on the plate. The answer has the settings to pick as in 2.14, `blocks` with their sizes, and `tries`, what the print is reported on. With `open` it opens the file in the user's slicer.
- **`record_test_piece`** records that it was printed: one print record for each part with something in `tries`, as one undo step. The record says that it is a test piece, and holds the size of those features alone. `report_fit` (2.20) takes a report on them and refuses one on anything else of the part. `propose_fit_correction` then corrects the part or the fit table as after any print.

### 2.44 Versions and variants

A version keeps the design of the whole project, and a variant is another idea that starts from one (F-114). What a version holds and where it lies is in the architecture, "Versions and variants". Keeping, naming, deleting and comparing versions change no model, so they are commands of the window and no tools. The four tools here change the model and are `never_ai`: which design counts is the user's choice.

- **A version's id** is the time it was kept, with `-` for every `:`, such as `2026-12-27T17-20-11Z`. A second one of that second ends in `-2`.
- **`open_version`** goes back to a version: the project's design becomes the one it holds, in one undo step. The open variant stays the open one, so this also takes over what another variant came to. The print records, prices, decisions and the plan stay as they are.
- **`start_variant`** makes a variant and opens it. `from` names the version it starts from, and without it the variant starts from the project as it is. Its id comes from its name. Two variants never share a name, and none is called Original.
- **`open_variant`** changes over to another variant, or without `variant` to the original. It brings back the version that one was left in.
- **`change_variant`** renames a variant or removes it. A removed one leaves its versions. The open one cannot be removed.
- **Nothing is lost** (F-209). `start_variant` and `open_variant` name in `kept` the version that holds the design they leave, and are `DENIED` when no version does. The app keeps one before it calls them.
- **A part that does not rebuild** comes back broken, as it was kept, with a `KEPT_BROKEN` warning. A failure of the worker itself refuses the change (AD-17).
- **Refused** with `INVALID_INPUT`: a version that is not there or cannot be read, a variant that is not there or open already, and a name another variant has.

### 2.45 Optimizing a part for printing

`optimize_part` does in one call what `score_orientations`, `set_orientation` and the fixes of `check_printability` do one by one (F-505, F-506). How it finds the best way and its changes is in the architecture, "Optimize for printing".

- **When to call it.** For a finished part: a feature added later may need the plate or a wall another way. It takes the part alone, since every number comes from the rules engine (AD-04).
- **What changes.** It lays the part the best way and makes every change it needs there, as one change of the turn. The user can leave single ones out in the window, and a model with the tools of each.
- **The answer** says how the part lay and printed `before` and does `after`, each change with the check it is for, what is `left_alone` and why, and the `findings` that no fix takes away.
- **`already_good`** says that the part lies the best way and no check finds anything. Nothing changes then, and what would only be good practice is not made.
- **Refused** with `INVALID_INPUT`: a part that is not there, has no body, does not rebuild or is made for no printer.

### 2.46 Layouts to start from

A layout is a proven arrangement that a new project starts from (F-413). What one holds, and how its rules are checked, is in the architecture, "Layouts to start from". A layout brings no part, so no geometry is built.

- **`start_layout`** gives an empty project its parameters, its skeleton, the slots, the interfaces, the rules, the scale and the project plan with its open questions, as one undo step. It is `never_ai`: what a project starts from is the user's choice, in "New project". `language` picks the language of the names, reasons and questions, which are the user's to edit from then on. A project that holds anything already is `INVALID_INPUT` at `layout`, and so is one without a manufacturing target, since the fits come from it.
- **The assistant reads it** in `get_model_summary`, as `layout`: each slot with its place and the component in it, or the one that is proposed, and each rule in a sentence. A broken rule says what is wrong, and one that was let go of says why. The rest is in the parameters, the skeleton, the interfaces and the plan. `place_part` fills a slot when its place is named like the slot (F-404).
- **Every change is held against the rules** (F-411), whichever tool makes it. A model's change that breaks one is refused with `CHECK_FAILED` and `reference` naming the rule. The user's own goes through with a `LAYOUT_RULE` warning for each. A rule that was broken before counts for neither.
- **`set_layout_rule`** lets go of a rule or keeps it again. It is `confirm`, so the user clicks before the assistant leaves a rule. To let go takes `why`, which stays with the rule.
- **`gear_mesh`** (2.40) takes over the parameters of a pair that the layout has planned, when the call uses that pair's name, such as `drive`.

## 3. Catalogue

"Full" marks the 91 tools defined in full in `tools-v1.json`. They were chosen as the ones an R1 session calls most: reading the model, the clarify and plan steps, every F-101 feature, removing and naming, a new part, its target and removing it, the skeleton and the parts' places on it, what two parts share, naming the sizes, text, holes, pins, dovetails and snap fits, gears and their pairs, joints between two pieces, checks, collisions, how a part lies on the plate, making it ready to print, standard parts, the components of the library, export, the file for the slicer and opening it there. The plan of a project, the offer to remember a decision, and what to print and what to buy are among them too. So are why a value is what it is, what a fit comes to, which filament suits a part, the ready-made parts, and letting go of a rule of the layout. `measure_cut`, `record_print`, `accept_warning`, `set_clearance`, `set_project_plan`, `set_decisions`, `set_prices`, `set_export_resolution`, `export_shopping_list`, `start_layout`, the four tools that bring files in, the four of the build plates, the two of the test pieces and the four of versions and variants join them because the window calls them, and `apply_calibration` because the window's one click after a calibration calls it. A tool that comes later may have a one-line entry until it gets its full definition.

### 3.1 Query

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `get_model_summary@1` | yes | read | safe | The model as it is now, in the detail asked for (F-307). | F-307, F-110, F-117, F-413, F-901 |
| `measure@1` | yes | read | safe | Exact measurements of faces, edges, a part or two parts (F-109). diameter also gives a hole's depth or a pin's length; axis_distance is between two holes' centres, or one and a side. | F-109, F-201 |
| `measure_cut@1` | yes | read | never_ai | Exact measurements on the lines that a cutting plane leaves on faces, as the user clicks them in the section view: a wall between two of them, a hole's depth or width. | F-109 |
| `find_faces@1` | yes | read | safe | Names of faces (F-106), by feature, role, surface, normal or position. Those of a bought or imported part only with the feature that placed it. | F-106, F-110 |
| `find_ready_parts@1` | yes | read | safe | The app's ready-made parts to start from (F-100): motor mount, servo mount, bearing block, wheel, tyre, battery tray, electronics box, body post. Look here before you plan one, and say in the plan that it starts from it. With ready_part, what that asks: ask the user only for measure_first. | F-100 |
| `explain_value@1` | yes | read | safe | Why a value or a check's limit is what it is (F-208): its reason, the rule or fit table behind it, who set it when. Call it before you answer such a question. | F-208, F-207, F-501 |
| `get_shopping_list@1` | yes | read | safe | What to print and buy, with counts and prices (F-706). | F-706, F-409 |

### 3.2 Analysis

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `mass_properties@1` | yes | read | safe | Volume, and estimated mass, centre of mass and inertia for the part's material, walls and infill (F-600). | F-600, F-502 |
| `check_collisions@1` | yes | read | safe | Which placed parts overlap, are too close, fill a keep-out zone, do not fit their space or cannot be assembled (F-112, F-407). | F-112, F-404, F-407 |

### 3.3 Modeling

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `add_ready_part@1` | yes | propose | safe | A whole part from one of the app's ready-made ones (F-100), with parameters, to change as any other. | F-100, F-101, F-102, F-404, F-503 |
| `set_parameter@1` | yes | propose | safe | Create or change a named parameter with units, as a value or an expression (F-102). Every feature that uses it rebuilds, and every part placed by it moves. | F-102, F-107, F-119 |
| `make_parameter@1` | yes | propose | safe | Turn a number of a feature into a named parameter. Its numbers in line follow; nothing moves. | F-102, F-107 |
| `rename_parameter@1` | yes | propose | safe | Rename a parameter everywhere it is used. | F-102, F-107, F-117 |
| `delete_parameter@1` | yes | propose | safe | Remove a parameter that nothing uses. | F-102, F-107 |
| `set_feature@1` | yes | propose | safe | Change inputs of an existing feature, suppress it or move it (F-107). Fields the call leaves out keep their value. | F-107 |
| `add_sketch@1` | yes | propose | safe | A sketch on a base plane or a planar face. Draw a rect, slot, polygon, circle, wing or closed spline as one entity, and other outlines from lines and arcs (Appendix B, 4.2). | F-101, F-106 |
| `edit_sketch@1` | yes | propose | safe | Add, change or delete entities of a sketch. A changed entity keeps its id; a new one needs a new id (Appendix B, 5.1 rule 1). | F-101, F-106, F-107 |
| `add_extrude@1` | yes | propose | safe | Extrude a sketch's closed loops: a new body, or add, cut or intersect. | F-101 |
| `add_revolve@1` | yes | propose | safe | Revolve a sketch's closed loops about an axis with a sense (Appendix B, 5.2). | F-101 |
| `add_fillet@1` | yes | propose | safe | Round edges named by the two faces they lie between. Each edge reference has an id that names its faces (Appendix B, 4.3). | F-101, F-106 |
| `add_chamfer@1` | yes | propose | safe | Bevel edges named by their two faces, by one or two distances. On FDM parts a chamfer often replaces an overhanging fillet (F-505). | F-101, F-106 |
| `add_shell@1` | yes | propose | safe | Hollow a body to a wall thickness, opening the named faces. Inner faces are named after the outer faces they offset. | F-101, F-504 |
| `add_pattern@1` | yes | propose | safe | Repeat earlier features along a direction or around an axis. Copy i is named f[i]/<name> (Appendix B, 4.3). | F-101 |
| `add_mirror@1` | yes | propose | safe | Mirror earlier features across a plane. The copy's names are f[1]/<name>. | F-101 |
| `add_loft@1` | yes | propose | safe | Loft through two or more sketches; sides are named after the first sketch's entities. | F-101 |
| `add_sweep@1` | yes | propose | safe | Sweep a sketch along a path sketch. | F-101 |
| `add_boolean@1` | yes | propose | safe | Add, cut or intersect a helper body into a body; the helper body is used up. | F-101 |
| `add_text@1` | yes | propose | safe | Engraves or raises a label, a number or an arrow on a flat face. All of it must lie on the face. A mirror refuses text: give the other side its own. | F-101, F-902 |
| `delete_feature@1` | yes | propose | safe | Remove a feature. References to its names fail loudly and start guided recovery. | F-107 |
| `set_name@1` | yes | propose | safe | Say what a part or a feature is called. Its id and its shape stay. | D-03, F-107 |
| `set_alias@1` | yes | propose | safe | Give a face name a short alias, such as top. | F-106, F-110 |
| `set_skeleton@1` | yes | propose | safe | Create or change a named plane, axis, point or space of the project's skeleton, or remove it when no kind is given (F-117). Parts stand on it with place_part, and move with it. | F-117, F-119, F-407, F-411 |
| `place_part@1` | yes | propose | safe | Put a part in its place in the project, on an element of the skeleton or an interface, or take it out (F-111). A part may stand in several places, such as one wheel at four corners. | F-111, F-117, F-119, F-404, F-407 |
| `set_interface@1` | yes | propose | safe | What two parts share where they meet, defined once (F-118): holes, joint and outline, on a plane of the skeleton. A change reaches both parts. What a call leaves out stays; the name alone removes it. | F-118, F-119 |
| `apply_interface@1` | yes | propose | safe | Give a part its side of an interface (F-118): the holes or pins of its joint, sized by the part's fit table, or its outline as a sketch. The app works out where they lie, and both parts then follow set_interface. | F-118, F-503 |
| `set_clearance@1` | yes | propose | never_ai | The user sets how much air the project wants between any two placed parts, or that only an overlap counts. | F-112 |

### 3.4 Manufacturing

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `add_hole@1` | yes | propose | safe | Holes by kind (F-503). The rules engine takes the diameter from the part's fit table, and for inserts, tapped holes, captive nuts and bearing seats the depth too (AD-04, AD-13). Only a plain hole takes a diameter. | F-503, F-501, F-101, F-505 |
| `check_printability@1` | yes | read | safe | Print checks of a part for its target, as it lies on the plate (F-504, F-505, F-802). | F-504, F-802, F-801, F-506, F-505 |
| `score_orientations@1` | yes | read | safe | The best ways to lay a part on the plate, scored (F-506), for set_orientation: by face, else up. | F-506 |
| `set_orientation@1` | yes | propose | safe | Lay a part on the plate for printing: on a flat face, or with a direction of the model up (F-506). It turns the finished part, not the model: the print checks, the fit in the printer and export_slicer_3mf use it. score_orientations says which way is best. | F-506 |
| `optimize_part@1` | yes | propose | safe | Optimize a finished part for printing: lay it the best way, then make every print fix it still needs (F-505, F-506). | F-505, F-506 |
| `accept_warning@1` | yes | propose | never_ai | The user accepts a warning of a print check, such as an overhang to print with supports, so it no longer holds the part back; or takes that back. It holds for this finding on this target. A failure cannot be accepted. | F-900, F-504 |
| `add_pin@1` | yes | propose | safe | Pin joints by size and fit class (F-503). Each end is a call on its own part, with the same diameter, length and fit: end pin builds the pins as given; end hole cuts the holes they go into, wider and deeper by the fit. | F-503, F-501, F-101 |
| `add_snap_fit@1` | yes | propose | safe | Cantilever snap fits by size, use and fit class (F-503). Each end is a call on its own part, with the same length, width, undercut and fit: end hook builds arms with a barb, as thick as the part's material lets them bend; end catch cuts the pockets the barbs drop into, larger by the fit. | F-503, F-501, F-101 |
| `add_gear@1` | yes | propose | safe | A spur gear from its pitch and teeth (F-410): printed, or bought:true for a metal one such as a motor's pinion, a reference. Give the shaft's own diameter; the app adds the fit. gear_mesh places two that run together. | F-410, F-101, F-501 |
| `gear_mesh@1` | yes | propose | safe | How far apart the axes of two add_gear gears stand to run free (F-410). Writes parameters that follow the teeth: <name>_centre, to place them at; <name>_turn, the second gear's turn_deg; with pinion_teeth also <name>_centre_min and <name>_centre_max, the ends of the motor's slots. Use these, never a distance of your own. | F-410, F-102 |
| `suggest_joints@1` | yes | read | safe | Joints that fit where two pieces meet (F-507), with their strength and needs. One is recommended. | F-507, F-503 |
| `add_joint@1` | yes | propose | safe | Joins two pieces where they meet, such as the halves of a split part (F-507): one call builds both sides. The app places the joint along the cut and sizes it, with its clearance. Ask suggest_joints first which kinds fit. | F-507, F-503, F-501 |
| `add_dovetail@1` | yes | propose | safe | A dovetail joint by size and fit class (F-503). Each end is a call on its own part, with the same run, depth, width and fit: end tail builds a rail standing on the face, widening along 60 degree flanks; end slot cuts the slot it slides into, larger by the fit. | F-503, F-501, F-101 |
| `add_alignment_pin@1` | yes | propose | safe | Alignment pin and socket pair by size and fit class (F-503). Each end is a call on its own part, with the same diameter, length and fit: end pin builds the pins, end hole the sockets, larger by the fit, both with the chamfer of a dowel pin (ISO 8734), so in its sizes: 2, 2.5, 3, 4, 5, 6, 8, 10, 12, 16 or 20 mm. | F-503, F-501, F-101 |
| `get_fit@1` | yes | read | safe | What a hole kind and size, or a fit class, comes to in the part's fit table, before it is used (F-501). | F-501, F-503, F-208 |
| `propose_fit_correction@1` | yes | propose | safe | From the user's fit reports on a part's prints, correct this part's holes, seats and joints that do not fit, and report the same correction in the fit table with the parts it affects. | F-904, F-501 |
| `suggest_material@1` | yes | read | safe | Which filament suits a part, best first, and why (F-502). Ask it before you plan a part that has something to stand, such as a motor's heat, if the user named no filament. Plan set_target for the one it recommends, and say why. | F-502, F-800 |

### 3.5 Components

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `add_standard_part@1` | yes | propose | safe | Screws, nuts, heat inserts, ball bearings and shafts from the built-in generators, at points, a sketch's points or earlier holes (F-401). They are references, in no volume, check or export, and cut nothing: measure clearances and seats against their faces f[<point>].<role>. | F-401 |
| `find_components@1` | yes | read | safe | Bought parts in the user's library, with their sizes (F-400). | F-400, F-402 |
| `add_component@1` | yes | propose | safe | A bought component at its real size, to design around (F-404, F-407). It is a reference: in no volume, check or export, and it cuts nothing. add_hole at its feature drills its mounting holes, and Verify checks that they meet. | F-404, F-407, F-402 |
| `keep_reference@1` | yes | propose | never_ai | The user brings a file into the project, or says more of one it holds: its source, its license, and whether it may be passed on. | F-700, F-709 |
| `add_import@1` | yes | propose | never_ai | The user puts a STEP or STL file of the project into a part, to design around. It is a reference: in no volume, check or export, and it cuts nothing. | F-700, F-704, F-103 |
| `set_blueprint@1` | yes | propose | never_ai | The user lays an image of the project on a plane at true scale, moves it, or takes it away. It is a picture to design along, and in no part. | F-700, F-704, F-103 |

### 3.6 Export

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `export@1` | yes | io | safe | Writes a part as STEP, STL or 3MF to exports/ (F-702), never over another version of it (AD-14, F-209). | F-702, F-509, F-506 |
| `export_slicer_3mf@1` | yes | io | safe | A 3MF for a slicer in exports/: the part as it lies on its plate (F-509). The answer lists the settings to pick. | F-509, F-800, F-506 |
| `open_in_slicer@1` | yes | io | confirm | Opens a part in the user's slicer, such as Bambu Studio, as export_slicer_3mf writes it (F-509). The user prints there. | F-509, section 4.8, F-800 |
| `export_shopping_list@1` | yes | io | never_ai | Writes the shopping list as CSV or XLSX to exports/, never over a file that differs (F-706, F-209). | F-706, F-409 |
| `export_plate@1` | yes | io | never_ai | A 3MF for a slicer in exports/ with every piece of a build plate where it lies, opened in the slicer when asked (F-511). | F-511, F-509, F-800 |
| `export_test_piece@1` | yes | io | never_ai | A 3MF for a slicer in exports/ with a small block round one hole, seat or joint, as it prints in the part, to try the fit first (F-513). | F-513, F-509, F-800 |

### 3.7 Project and agent flow

| Tool | Full | Effect | Risk | Does | Requirements |
| --- | --- | --- | --- | --- | --- |
| `ask_questions@1` | yes | read | safe | Asks the user (F-203). The turn ends and waits for the answers. | F-203 |
| `submit_plan@1` | yes | read | safe | The plan card. The core measures its assertions (F-204, AD-18), and refuses components that do not fit (F-407). | F-204, F-404, F-407 |
| `correct_checks@1` | yes | read | safe | Another range or face for a check of the plan that fails though the part is right (F-204, AD-18). It has to hold on the build as it is, and the user decides. | F-204 |
| `propose_project_plan@1` | yes | read | safe | Proposes the plan of a whole project (F-901), or a change to it: what you leave out stays as it is. Give the parts to print, the tasks, and each open point as a question with your answer. The turn ends and waits for the user. | F-901, UC-10 |
| `set_project_plan@1` | yes | propose | never_ai | Sets the project plan: parts, tasks, their order and open questions. The user's edit, or the plan card they accepted. | F-901, D-16 |
| `propose_decision@1` | yes | read | safe | Offers to remember what the user decided for the whole project, such as "always M3" (F-212). They keep it with a click: go on in the same reply. Not for your own choices, nor for what a picture or a file says. | F-212 |
| `set_decisions@1` | yes | propose | never_ai | Sets what the user decided for the whole project. The user's edit, or the offer of the assistant they clicked. | F-212, D-17 |
| `set_prices@1` | yes | propose | never_ai | The user types in what things on the shopping list cost and who sells them, or the currency. | F-409 |
| `start_layout@1` | yes | propose | never_ai | The user starts an empty project from a proven layout: its sizes, its skeleton, the slots for bought components, the interfaces, the rules and the open questions. | F-413, F-411 |
| `set_layout_rule@1` | yes | propose | confirm | Let go of a layout rule, with why, or keep it again. | F-413 |
| `set_scale@1` | yes | propose | never_ai | The user sets the project's scale beside the real thing, such as 1:7. It applies to imports and blueprints at full size, never to parameters, fits or bought components. | F-103 |
| `set_export_resolution@1` | yes | propose | never_ai | The user sets how closely the triangles of the project's 3MF and STL files follow the true surfaces. STEP is exact, and no part's version changes. | F-702, NF-09 |
| `open_version@1` | yes | propose | never_ai | The user goes back to a kept version: the project's design becomes the one it holds, as a new step. Prints, prices, decisions and the plan stay. | F-114, F-209 |
| `start_variant@1` | yes | propose | never_ai | The user starts a variant from a kept version and opens it. The design that was open before stays in a version of its own. | F-114 |
| `open_variant@1` | yes | propose | never_ai | The user changes over to another variant, or to the original. The design that was open before stays in a version of its own. | F-114 |
| `change_variant@1` | yes | propose | never_ai | The user gives a variant another name, or takes it off the list. No design changes, and the variant's versions stay. | F-114 |
| `create_part@1` | yes | propose | safe | Add an empty part file. Its own manufacturing target, if it needs one, comes from set_target. | F-100, D-03 |
| `set_target@1` | yes | propose | confirm | Change the project's or a part's manufacturing target: printer, nozzle, plate and material. The fit table follows from the printer and the material. Lists the parts it changes and the hole and fit sizes that move. | F-800, F-805 |
| `apply_calibration@1` | yes | propose | confirm | Move the project to the user's calibration: each target takes the library's calibrated fit table for its printer and material. Lists the parts and the numbers it changes. | F-501, AD-13 |
| `record_print@1` | yes | propose | never_ai | The user marks a part version as printed, with target, material and result. | F-903, F-900 |
| `report_fit@1` | yes | propose | never_ai | The user reports for each hole, seat or joint of a print: fits, too tight or too loose, with the measured size if known. | F-904, F-900 |
| `arrange_plates@1` | yes | propose | never_ai | Lays parts out on as few build plates as it finds, one printer and material per plate, as each part prints (F-511). | F-511, F-506, F-802 |
| `change_plates@1` | yes | propose | never_ai | The user moves, turns or takes a piece off a build plate, or locks the plate (F-511). | F-511, F-802 |
| `record_plate@1` | yes | propose | never_ai | The user marks a build plate as printed, with the pieces that failed (F-511). | F-511, F-903, F-900 |
| `record_test_piece@1` | yes | propose | never_ai | The user marks a test piece as printed, to report how it fits. It is no part of the project (F-513). | F-513, F-904, F-900 |
| `delete_part@1` | yes | propose | confirm | Remove a part file, and the part's places in the project. | F-209 |

## 4. Open points for the owner

1. **Spike inputs.** ACW-14 and ACW-15 will show which tools are missing and which are used most. A later version revisits the catalogue and its full definitions.
2. **Pins, snap fits, dovetails and alignment pins** (F-503). They are defined now, from published design rules, together with their feature types in Appendix B (ACW-56). This was an agent decision, not the owner's, made on 2026-12-22 so the work need not wait for the first prints. The ACW-15 prints can still change them, and the owner can reverse the decision. All four have full definitions (2.15, 2.18). Their numbers are agent choices from published practice: a female end grows by the fit on every side and at its floor, a dovetail's flanks stand at 60 degrees and its width is 4 times its depth, as the cut tools of PrusaSlicer and Bambu Studio start them, and an alignment pin follows ISO 8734. A snap fit's arm follows Bayer's snap-fit design guide: its strain limit is the material's tensile strength over its modulus, 60 % of it for repeated use, with a 30 degree lead; its root fillet is half its thickness, as Protolabs Network's guide for printed snap fits gives.
3. **Clarify and plan as tools.** This draft makes `ask_questions` and `submit_plan` tool calls, so every model reports them the same way, and Verify reads the plan's assertions as data. The assertion kinds follow the architecture's open question: size, hole, clearance, position, passed checks, fit in the build volume. The R1 evaluation tasks will show which are missing.
4. **Export file names.** A file takes the part's name and the first digits of its version, so it never overwrites another version (F-209). The digits are not easy to read. A name without them would need a confirmation before it overwrites.
5. **Standard parts in R1** (F-401). They are references inside a part (section 2.11; Appendix B, 4.3), so a hole or a seat can be checked in R1. An agent chose this for ACW-50, and the owner has not confirmed it. The other choice is to let them wait for assemblies in R2. Assemblies can still place them as parts of their own.
6. **Joints between two pieces** (F-507). The kinds, their sizes, their strengths and the order they are recommended in are agent choices from published practice (ACW-112, ACW-219, section 2.23). The owner can change them.
7. **Components inside a part** (F-400, F-404). A component is a reference in the part that holds it, as a standard part is, and not a part of the project (2.31). A component that two parts share, such as a servo on a tray under a lid, stands in one of them, and the other meets that part at an interface (F-118). An agent chose this for ACW-106. The owner can change it.
