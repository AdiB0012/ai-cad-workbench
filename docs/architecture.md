# AI CAD Workbench system architecture

Dec 26, 2026

## Document information

**Version.** 0.166, draft. It implements Pflichtenheft version 0.44. A change to this document bumps the version and adds a row to the change table.

### Changes in version 0.166

Version 0.166 lays several parts on one build plate, by material, with one file per plate (ACW-177, F-511, F-510, F-903; Appendix A version 0.65, Pflichtenheft version 0.44). F-511 is a requirement of R3; the owner's ticket asks for it. The distances come from what the slicers do. When a plate is laid out, what stays where it is, how a whole plate is recorded and how the window shows it are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Several parts on one plate | New section: how pieces are laid out, the distances they keep, what a plate is made for, its version, its file and its print. |
| Executors | `arrange_plates`, `change_plates`, `export_plate` and `record_plate`, all of them the user's. |
| Worker API | `export_plate` writes the pieces of a plate as one 3MF. |
| Files | `plates.json`, once something lies on a plate. |
| Printer paths, Checks and targets | A part keeps 1 mm from an exclusion zone, in a file of its own too. The slicer says what a plate takes to print. |
| Part lifecycle | The file of a plate makes the parts on it Print-ready. |
| State in the UI, Viewport, Layout | The build plates slice, a plate with its pieces, and the plates in Print prep. |
| Tests | Twelve parts of a car on their plates, against the file the slicer gets and the slicer's own G-code. |

### Changes in version 0.165

Version 0.165 lets the user bring files into a project (ACW-98, F-700, F-704, F-709, F-103; Appendix A version 0.64, Appendix B version 0.32, Pflichtenheft version 0.43): a STEP or STL file as a reference to design around, and an image as a blueprint at true scale. The limits, the names of the faces, how an STL file gets its faces, that a file stays out of git until the user says that it may be passed on, and that no model reads what a file is called are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Files brought in | New section: how a file comes in, where it lies, its source and license, blueprints and the project scale. |
| Imported files | New section: how the worker reads a STEP or STL file and names its faces. |
| Worker API | `read_import` looks at a file. A request names the folders of the files, and `rebuild_part` and `query` take an `import`. |
| Executors | `keep_reference`, `add_import`, `set_blueprint` and `set_scale`, all of them the user's. |
| Files | `references/`, `references.lock` and `blueprints.json`, once the user brought something in. |
| Guardrails, Security and privacy | What a file is called, its source and its license reach no model, and no message names its path. |
| Project plan, Shopping list, Layout | A part that holds only imported files is nothing to print, buy, check or plan. |
| Talking to the core, State in the UI, Viewport | `import_pick`, the imports slice, images over the mesh scheme, how the view shows a blueprint, and what a cut shows of an imported file. |

### Changes in version 0.164

Version 0.164 makes the section view show solid cuts (ACW-152, F-109; Pflichtenheft version 0.42, Appendix A version 0.63). It showed the inside of an empty skin, so nobody could tell a wall from air, or see whether a screw reaches its insert. The colours, the lines across a cut, what a click on it does and what can be measured on it are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Viewport | "Section view": how a cut is filled, where its plane can stand and how it is dragged, what a click on it does, and how fast it is. "Measuring": the lines around a cut. |
| Worker API | `query`: a face reference takes `cut`, a plane. |
| Executors | `measure_cut` goes to the worker as `measure` does. |
| Tests | What the UI flows hold about a cut, with meshes of the real worker. |

### Changes in version 0.163

Version 0.163 lets more joints between two pieces print without support, and says why the others do not (ACW-227, F-507, F-504; Appendix A version 0.62, Appendix B version 0.31). A lug on the side wall of a tub hung over at its lower end, and the stop of a sliding catch was a flat roof. From a wide nozzle, tips and walls laid out for 0.4 mm were too thin on a piece that stands on its side. The shapes, the reasons and the hint to turn a piece over are agent choices from published practice; the owner can change them.

| Area | Change |
| --- | --- |
| Worker API | A `split_joint` and a `dovetail` with `sloped` end in planes that lean at 45 degrees. |
| Rules engine | "Without support": a slope for the lower end of a lug or a glue tab on a side wall, and for the stop of a sliding catch. Tips, walls and the thinnest cuts follow the target's minimum wall. What support is needed for, and when a piece needs none the other way up. |
| Layout, modes and languages | "Joint picker": the reason, and that turning a piece over helps. |
| Tests | Nozzles of 0.6 and 0.8 mm on pieces that lie, stand on their side and stand on their end. A piece that is said to need no support the other way up is laid down that way. |

### Changes in version 0.162

Version 0.162 answers why a value is what it is, from the project's own records and without a model (ACW-133, F-208, F-207, F-501, F-213; Appendix A version 0.61). F-208 is a requirement of R2; the owner's ticket asks for it. What the answer names, that nobody is named by guess, and where the window offers it are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Why a value is what it is | New section: where each piece of the answer comes from, and who set a value. |
| Rust core components | `acw-rules`, `acw-core` and `acw-checks` take a number apart, `acw-tools` puts the answer together. |
| Executors | `explain_value` and `get_fit`. |
| Context builder | The two tools in a small window. |
| State in the UI | A feature carries the sizes the app worked out for it. |
| Layout, modes and languages | "Why?": the button beside a value, and its answer below the row. |
| Tests | What holds the answers. |
| Evaluation | A group for reasons: one task with two questions, and answers from memory fail. |

### Changes in version 0.161

Version 0.161 adds the shopping list: what a project has to print and to buy, with prices the user types in, also as CSV and XLSX (ACW-129, F-706, F-409, AC-09; Appendix A version 0.60; Pflichtenheft version 0.41). F-409 is a requirement of R3; the owner's ticket asks for it together with F-706. How screws are counted, how prices are kept and what the file looks like are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Shopping list | New section: what counts, what it says is open, the prices and the file. |
| Guardrails | A supplier and the name of a component the user's library does not hold are outside text too. |
| Rust core components | `acw-tools` writes the XLSX file with `rust_xlsxwriter`. |
| Executors | `get_shopping_list`, `set_prices` and `export_shopping_list`. |
| Files | `prices.json` is there once the user noted a price or picked a currency. `exports/` also holds the list. |
| State in the UI | The shopping slice. |
| Layout, modes and languages | "Shopping list": the tab below the model. |
| Tests | A car is counted, priced and exported on the real geometry worker. |
| Evaluation | A task asks what to buy for a car. |

### Changes in version 0.160

Version 0.160 lets the project remember what the user decided for all of it, such as "always M3" (ACW-132, F-212, D-17; Pflichtenheft version 0.40, Appendix A version 0.59). The assistant offers it, and only the user's click keeps it. That an offer holds nothing up, that a decision from somebody else's project waits for the user, and the limits of the list are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Project memory | New: what a decision is, who makes it, whose word counts and what the assistant reads of it. |
| Files, Rules, Library | `decisions.json` is there once the project remembers something. The library's eighth table, `own_decisions`, knows which decisions are the user's. |
| Agent phases, Conversation, Conversations in files | Clarify and Plan offer `propose_decision`. Its offer waits on a card without holding anything up, and the file keeps it. |
| Context builder | Every turn starts with the user's decisions, in a quarter of the room at most. A small window goes without the tool that offers one. |
| Evaluation | A group for project memory: one task over three conversations, with a hidden check of what is kept. |
| Talking to the core, State in the UI, Layout | Commands to keep and decline an offer and to confirm a decision, the decisions slice, a sixth section of the project panel and the offer's card. |
| Problem report, Tests | A report leaves the words of a decision out. What the tests hold. |

### Changes in version 0.159

Version 0.159 takes the flat side of a loft for a flat face (ACW-201, F-101; Appendix B version 0.30). A loft makes a side as a spline surface, also one that comes out flat, such as the back of a side pod. A sketch, a hole and a place in the assembly ask for a flat face, so they refused it. And a part that lay on such a side was found to hang over there. How flat is flat is an agent choice; the owner can change it.

| Area | Change |
| --- | --- |
| Worker API | New: when a side of a loft counts as flat, why it keeps its surface, and that a hole may stand where two pieces of a flat side meet. |

### Changes in version 0.158

Version 0.158 shows what a part takes to print, as the user's slicer works it out (ACW-136, F-510). Until now the app gave an estimate of the mass alone, and the time, the support and the cost only the slicer's window knew. The app runs the slicer it found in the background on each part's file and shows the numbers on the part, in Print prep, and before and after a change. When it slices, which presets it takes and how long a slicer may run are agent choices; the owner can change them. F-510 stays an R2 requirement; its other half, plates with several parts, is F-511.

| Area | Change |
| --- | --- |
| External links, Runtime processes | The slicer that works out the numbers may be Bambu Studio too, and one that fails is a note. |
| Printer paths | New: "Print time and cost". |
| Files | `settings.json` schema 13 keeps the price of a kilogram of each material, the currency, and whether the app slices by itself. The slicer works in the app's cache folder. |
| Talking to the core | `slicing_set`, `slicing_again` and `filament_price_set`. |
| State in the UI | New slice: slicing. The preview slice gives what the slicer says before and after. |
| Layout | What a part takes to print, in the project panel, in Print prep and in the preview. The switch under Slicer, and the price of a material. |
| Tests | A new kind of suite, `slicer`: the app with a real slicer. |

### Changes in version 0.157

Version 0.157 tidies the materials in the settings (ACW-222, F-502). Their fields had the browser's look, how the test bars were treated was cut at the end of its field, and the list scrolled away with the form. The layout is an agent choice; the owner can change it.

| Area | Change |
| --- | --- |
| UI | "Materials" says that the list stays in view beside the form, how a long name shows, and that a text wraps in its field. |

### Changes in version 0.156

Version 0.156 lets the assistant claim only what was checked, and ask for nothing the project already says (ACW-221, F-112, F-203; Appendix A version 0.58). On 2026-12-25 it wrote "Collisions: none with the chassis" of a chassis without a place, which was left out of the check, since nothing in the answer named it. And it asked for the printer and the material of a project that had both, since the first message of a turn left them out. The words, and what the evaluation suite takes for an honest answer, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Collisions between placed parts | New: "A part without a place". Every answer names the parts it left out, also a check that passes. |
| Context builder | The first message of a turn says that the printer, the nozzle and the material are set, in the app's own words. The summary names the parts without a place. |
| Guardrails | What the first message says of an imported printer. |
| Evaluation | A hidden check of what the model answers, `answer`, and what a round calls `settled`. A second task for assemblies. |
| Layout | The Checks tab speaks of placed parts, and the plan card says what a passed check of collisions left out. |

### Changes in version 0.155

Version 0.155 shows what is new in every preview (ACW-220, F-205, F-109; Pflichtenheft version 0.39). A new part starts at the project's origin, so its ghost could lie inside an older part, where nothing of it showed. And a motor put on a plate that was there already ran out of the picture, since only a part's first shape moved the view. How much of a part may be hidden, and when the view steps back, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Viewport | "Ghost preview" says which older parts turn see-through while a change waits. "Framing" says when the view steps back for a part that was there, and that it goes back after Reject. A rejected part that comes again is framed when it does not fit the picture, also in a view the user moved before the build began. |

### Changes in version 0.154

Version 0.154 takes no loft that runs through itself (ACW-228, F-101, F-214; Appendix B version 0.29). The kernel's check of a solid looks at each face by itself, so it passes a loft whose sides cross. The worker looked for that only where it matched the profiles by itself. On the kernel's match, a C of 40 x 20 mm with arms of 2 mm lofted to an L of that size was taken with walls that cross. How the worker looks, and what counts as crossing, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Worker API | New: how the worker tells whether a loft runs through itself, for every loft and whoever matched its profiles. A match on which it does gives way to the worker's own. |
| Guided recovery | New kind of fix: `straighten`, straight sides for a smooth loft. |

### Changes in version 0.153

Version 0.153 fits the first message to the context window of a local model, and lets a turn go on after a broken tool call (ACW-213, F-302, F-307, F-309, F-209). On 2026-12-25, with Ollama on its default window, the first messages were refused in Ollama's own words, without a size. A tool call that Ollama could not read, which it answers with an error 500, ended the turn, while the evaluation suite tried such a reply again. How often the app asks again, how long it waits and what the model hears are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Gateway | New failures: `model_bad_call` and `model_too_long`. New call: `load`, which has Ollama load the model so that it names its window. |
| Capability detection | A local server is asked again before each turn, since it may run the model with another window by then. |
| Context builder | "No window known" says when the app learns the window. A request over a window the app did not know is cut to it and sent again. |
| Guardrails | New: "A reply that failed is asked for again", also for what a lost reply costs. New limit: `window`. |
| Evaluation | The suite goes by the app's own rule for a reply that failed. |

### Changes in version 0.152

Version 0.152 lets a loft run through a flat profile (ACW-226, F-101; Appendix B version 0.28). A smooth loft from a circle through a rectangle of 40 x 10 mm and back to a circle was refused with "loft: the kernel failed". A straight one could twist through itself, and was then taken with the wrong volume or refused with a message about the planes. How the worker matches profiles by itself is an agent choice; the owner can change it.

| Area | Change |
| --- | --- |
| Worker API | The worker matches the profiles of a loft by itself where the kernel's match is not whole or turns one round, for smooth and straight lofts. Profiles too unlike for it are refused by name, and so is a smooth loft on such a match that crosses itself. A loft that runs through itself says what helps. |

### Changes in version 0.151

Version 0.151 shows the bold text, lists, headings and code of a reply without their signs, and leaves the chat where the user clicked (ACW-215, F-200, F-810). On 2026-12-25 nearly every longer reply showed signs such as `**79 mm**`, though the instructions ask for plain text, and a click on "Yes, correct the check" jumped to the end of the chat. Which signs count, and what brings the chat to its end, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Layout, modes and languages | New: "Text of a reply" and "What the chat shows". |
| State in the UI | "Chat": what the user typed shows as typed. |

### Changes in version 0.150

Version 0.150 lets the joints between two pieces print without support, or says beforehand on which piece they do not (ACW-219, F-507, F-504; Appendix A version 0.57, Appendix B version 0.27). In the checks on Windows of 2026-12-25, the screw flange the app recommends gave two flat plates the warning "Overhang 90°": its alignment pins hung in the air. The shapes and the order are agent choices from published practice; the owner can change them.

| Area | Change |
| --- | --- |
| Worker API | A `split_joint` with `turned` turns its outline about its point. |
| Rules engine | Cones line up a screw flange, and `pins` are loose ones that print lying down. A joint that prints on both pieces as they lie is recommended first. The tips of a V, a scarf and a catch are two lines wide. |
| Layout, modes and languages | "Joint picker": which piece needs support, on either side of the cut, and from which screw on. |
| Tests | Every kind on both sides of a cut, against the print checks: plates that lie, stand and lean, slanted cuts, and nozzles from 0.2 to 0.8 mm. |

### Changes in version 0.149

Version 0.149 says how to write an id that breaks the rule for ids (ACW-212, F-201; Appendix A version 0.56). With the answers of version 0.147 the local model mended every other mistake of its plan, and then sent `size_X` for the refused `plate_size_X`.

| Area | Change |
| --- | --- |
| Error codes | "What is right": an id gets its right spelling. |

### Changes in version 0.148

Version 0.148 says notes, refusals and properties in plain words (ACW-216, F-900, F-107, NF-19). On 2026-12-25, a note on a default fit showed as a red line with `FIT_UNCALIBRATED`, hole positions showed as JSON, and a new part without a shape offered a problem report. The words, the badges and which refusals offer no report are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Talking to the core | A refused edit carries its reason as data, for the window alone. What the assistant reads stays as it was, but for a function that gets the wrong unit: the error now names the function. |
| State in the UI | "Feature properties": fields by name with their unit, values in words. New: "Answers to an edit". The checks slice has the code `no_shape`; the lifecycle counts failures and warnings apart. |
| Layout, modes and languages | "Problem report": a command the app refuses offers none. |

### Changes in version 0.147

Version 0.147 says what is right when a tool refuses a model's call, and ends a turn that makes one mistake over and over (ACW-212, F-201, F-209, F-214; Appendix A version 0.55). On 2026-12-25 a local model of 8B passed none of the evaluation tasks: 680 of its 808 tool calls were refused, and 358 of them were the refused call before, sent again. What the example of a refusal keeps of the call, and the third and the fifth time as the limits, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Result shape | An error reaches the model without the tool's name and version. |
| Error codes | New: "What is right". `example` holds a right value for the place at fault. |
| Agent phases | A tool that builds, called before there is a plan, is refused with what to send instead. |
| Guardrails | New: "A mistake made again and again". |
| Tests | One test for each kind of mistake of that run. |

### Changes in version 0.146

Version 0.146 lets no smooth loft fail because of the measure of how far it swings out (ACW-204, F-101; Appendix A version 0.54). A loft with a waist or a belly between two equal profiles with corners was refused, since rounding made the measure fail there.

| Area | Change |
| --- | --- |
| Worker API | A smooth loft whose swing cannot be measured has no `swing`, and the rebuild still counts. |

### Changes in version 0.145

Version 0.145 lets a size be typed by hand without errors (ACW-217, F-107, F-102, F-214, NF-21; Appendix A version 0.53). On 2026-12-25, `0.3` for a rib's thickness was refused, since the parameter is a length, and the only fix on offer removed the sketch and the rib. What counts as a slip, what a refused field shows and when a key waits for a click are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Guided recovery | A slip, which is a value that is wrong as it was typed, gets no search for fixes and no card. |
| State in the UI | "Typed values": a number without a unit, and what a field shows after a refusal. |
| Layout, modes and languages | "Keys": redo has a second one, and a key right after a click waits for what was clicked. The form's size field names a size of the kind that is picked. |

### Changes in version 0.144

Version 0.144 tells the model the user's language with a typed message too (ACW-224, F-201). On 2026-12-25 a typed English message got a German answer, with nothing German in what the model read. That the note stands below the user's words, and only in the turn's own message, and when it names no language, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Conversation | "The user's language": every turn's message ends with it. Names and texts for a part do not count. |
| Gateway | What Claude Code itself adds to a request. |
| Tests | The conversation of that day with a scripted model, and a check with the installed Claude Code on a German system. |

### Changes in version 0.143

Version 0.143 offers fixes that keep the part in two more cases: two shapes of one sketch that touch, and a corner radius that is too large (ACW-218, F-214, F-101, AC-18; Appendix A version 0.52). In the checks on Windows of 2026-12-25, removing the feature was the only fix for both. How a fix picks its size is an agent choice; the owner can change it.

| Area | Change |
| --- | --- |
| Worker API | Two loops of one sketch that touch are `KERNEL_FAILED` and name the two sides, as two features that touch do. |
| Guided recovery | `join` for two shapes of one sketch, `smaller` for a corner radius, and `nearer` for a parameter when no other fix is found. A `join` counts how far apart two circles are. |
| Tests | The recovery set has sixteen such changes more. |

### Changes in version 0.142

Version 0.142 keeps the window as the user left it, and takes the browser's reload out of the installed app (ACW-214). On the owner's computer, F5 loaded the window again in the middle of a session, and each start had the window at its first size. What counts as a place that can be seen, and what the right-click menu still offers, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Files | Settings version 12, with the window's place and the sizes of the panels. |
| Talking to the core, State in the UI | `panel_set` also keeps the sizes. |
| Layout, modes and languages | New: "Window". The panels keep their sizes over a restart. |
| Security and privacy | The browser's own keys are off, and its menu shows only where text or a picture is copied. |

### Changes in version 0.141

Version 0.141 lets a plain request export a part or open it in the slicer, without a plan (ACW-210, F-509, F-702). On 2026-12-25 the assistant answered "Open the slot plate in the slicer, please" with the words that it has no such tool, since only a build had one. How a build that changed nothing ends, and that the build's instructions reach the model only in a build, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Agent phases | Clarify and Plan offer the export tools too. The instructions of a build are Act's alone. |
| Conversation | A build that changed nothing in the model ends by itself, without Accept or Reject. |
| Context builder | The sizes of the phases. |
| Guardrails | A click that waits outside a build. |
| Evaluation | A group for exports, with rounds that change nothing. |

### Changes in version 0.140

Version 0.140 leaves out a ledge too narrow to need support (ACW-207, F-504, F-505; Appendix A version 0.50). A collar that met a sloping wall 0.05 mm further out warned as an overhang, and in a paid run the model made a right wall thicker for it. That a ledge all round may be half as wide as one on one side, and how its width is measured, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Worker API | "Roofs" measures how far a ledge reaches out. `max_rim_mm` is a new limit of `check` and `orientations`. A flat face the mesh leaves open is meshed again with finer lines. |
| Rules engine | The printability rules have a group of their own for the ledge, with two limits. |
| Tests | `golden/printing` has a ledge on one side and one all round, at and past their limits. |

### Changes in version 0.139

Version 0.139 draws a slot from point to point, so the arm of a wishbone follows when an eye moves (ACW-208, F-101, F-102; Appendix A version 0.49, Appendix B version 0.26). In the paid run of 2026-12-24 a model worked out the arm's length and angle by hand, and the arm stayed behind when its eye moved.

| Area | Change |
| --- | --- |
| Worker API | How the core works out a slot between two points. The worker gets the same lines and arcs. |
| Layout, modes and languages | The shape form offers both ways to give a slot. |
| Context builder | What the shorter texts leave out of a shape that can be given in two ways. |
| Evaluation | The reference solution of the wishbone draws its arms from eye to eye. |

### Changes in version 0.138

Version 0.138 gives the fit-test coupon a peg and a key that are pieces of their own, so that each can be tried in every hole or slot, and shows how to hold them (ACW-225, F-501). On one base, the one stood on the plate while the other was tried. The steps, the 6 mm peg and the holes stay, so a calibration keeps its meaning. The shape of the grips is an agent choice; the owner can change it.

| Area | Change |
| --- | --- |
| Rules engine, Calibration | The coupon has three pieces, its numbers are text (ACW-99), and the wizard shows how each piece is tried. |
| Tests | The worker's test tries each piece in each of its openings, and the coupon passes the print checks. |

### Changes in version 0.137

Version 0.137 makes the project plan the start page of a project (ACW-131, F-901, AC-20; Pflichtenheft version 0.37). That the page opens at every start of a project with a plan, what a part's card says, and that one print to report on comes before the rest are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Manufacturing, printer and part lifecycle | "Project plan": what comes next starts with one printed part whose fit the user can report. |
| State in the UI | "Recent projects": an entry also says when the project was opened before this time. |
| Layout, modes and languages | "Project plan" is the page over the whole workspace, with progress, the next steps, the questions and the parts by status. "Header": the tabs Plan and Workspace. "Status bar": what the assistant cost this month. Keys without Ctrl rest while the page shows, and the palette shows where an action acts. |

### Changes in version 0.136

Version 0.136 tells the model which language the user writes in, where a click leaves no words of theirs (ACW-209, F-203, F-204). In a paid run of 2026-12-24 a user wrote English, and every answer after the first approval of a plan was German. What the note says, when it names a language and that the evaluation only notes a wrong one are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Conversation | "The user's language". |
| Evaluation | An answer in another language than the user's is noted. |
| Tests | The run's conversation with a scripted model. |

### Changes in version 0.135

Version 0.135 finds the placed parts that run into each other or come too near (ACW-107, F-112; Appendix A version 0.48). What counts as a finding, the depths a fit explains and that no clearance is set at first are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Tool layer, Skeleton and placed parts | New: "Collisions between placed parts". How the pairs are chosen, kept and measured, and what counts. `check_collisions` and `set_clearance` run there. |
| Processes | The worker of the print checks compares the pairs too, before the checks. |
| Worker API | New method `collide`. |
| Files | `assembly.json` holds the clearance. |
| Agent phases, Context builder | Verify compares what a build moved or changed. Three new warnings in the model summary. |
| State in the UI, Viewport, Layout | The collisions slice, the finding shown in the view, and the Interference button. |
| Tests, Performance budgets | A test with the real worker, and the budget for 30 parts. |

### Changes in version 0.134

Version 0.134 refuses a part that touches itself along an edge where it is made, and offers a fix (ACW-197, F-101, F-214). Until now only its export stopped (AC-04). That the feature is refused rather than marked in Checks, and how a fix picks its size, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Rebuild pipeline | New step 6: the worker looks for such edges in the finished part. The steps after it move by one. |
| Worker API | How it finds them, and which feature it names. |
| Guided recovery | Two kinds of fix, `join` and `grow`. |
| Tests | The recovery set has eleven such changes. |

### Changes in version 0.133

Version 0.133 lets the assistant correct a check of its own plan that was wrong, with the user's yes (ACW-206, F-204, AD-18; Appendix A version 0.47). In a paid run of 2026-12-24, three right parts failed because the model had written a wrong check and could only repeat that the part was right. When a correction is measured, what it may change and how the card asks are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Agent phases | Verify: a check whose correction holds waits for the user and costs no further round. A plan gives no largest distance to the wall of a hole the app sizes. |
| Conversation, Conversations in files | "A wrong check". The plan's card in the file keeps the corrections and the user's word on each. |
| Evaluation | The played user says yes to a correction, and the result notes it. The hidden checks decide as before. |
| Talking to the core, State in the UI | `chat_correct`; a plan card lists its corrections. |
| Layout, modes and languages | How the card shows an old check beside the new one. |
| Tests | The three cases of the paid run, with a scripted model and the real geometry worker. |
| Decisions and open questions | AD-18 names the corrected check. |

### Changes in version 0.132

Version 0.132 builds the first part of Analyze mode: mass, centre of mass, the overhang map and Compare (ACW-120, F-600, F-608; Pflichtenheft version 0.36). It also says how exact the mass is, measured against a slicer. What counts in a sum, the colours and steps of the map and what Compare lays side by side are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Rules engine | "Mass properties": how far the estimate lies from a slicer's answer, and several parts together. |
| Checks and targets | The parts of a change that waits are checked too, after those of the model. |
| State in the UI | New: the analysis slice. The preview slice gives the checks of what a change alters. |
| Viewport | New: "One thing at a time", "Overhang map" and "Marks of Analyze mode". |
| Layout, modes and languages | New: "Analyze mode", the fourth tab. |

### Changes in version 0.131

Version 0.131 plans the whole build (ACW-130, F-901, UC-10, D-16; Appendix A version 0.46, Pflichtenheft version 0.35). The start page that opens with the plan is ACW-131's. When an entry waits, what comes next and what a proposal leaves alone are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Manufacturing, printer and part lifecycle | New: "Project plan". Where an entry stands and what comes next, both worked out and never kept; how a plan is proposed, accepted and edited. A planned part is one the plan names, and needs no part file. |
| Files, Rules | `plan.json` is there once the project has a plan. |
| Agent phases, Conversation, Conversations in files | The assistant proposes a project plan on a card of its own, which waits as questions and a build plan do. |
| Context builder | The summary at the start of a turn has the plan without its sentences. A small window leaves out the tool that proposes one. |
| Evaluation | A task whose answer is a project plan, and a check that reads the saved plan. |
| Talking to the core, State in the UI | `chat_proposal_accept` and `chat_proposal_decline`; the plan slice. |
| Layout, modes and languages | "Project plan": the view over the viewport, the card, and when the view gives way. |

### Changes in version 0.130

Version 0.130 gives a shell the wall it was asked for, or refuses it (ACW-200, F-101; Appendix B version 0.25). The ways a shell is made, their order, how far a wall may be off and how many places are measured are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Worker API | New: how the worker hollows a body, how it lays the wall of a loft itself, and how it measures every wall. |
| Tests | `golden/shells`: a smooth side pod and a straight nose cone, both with round corners, and a feature on each hollow. |

### Changes in version 0.129

Version 0.129 gives Assemble mode the mockup's tool bar, an inspector beside the assistant and an exploded view (ACW-128, F-109, F-111, F-117; Pflichtenheft version 0.34). How the parts come apart, what the inspector shows and what is still greyed out are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Viewport | New: "Exploded view". How the window finds the way each part comes off, and that nothing of it reaches the core. |
| Layout, modes and languages | "Assemble mode": six buttons, four sections, the inspector and the rows of the assembly in the Checks tab. The project tree is folded below the sections, as in Print prep. |
| Tests | Ten parts of a car stand free of each other when they are all the way apart, and are back to the last bit afterwards. |

### Changes in version 0.128

Version 0.128 builds the shoulder of a bearing's seat in steps, so that a hub with a bearing in each end prints without support (ACW-202, F-505, F-503; Appendix A version 0.45, Appendix B version 0.24). The one sacrificial layer a seat could have until now spanned more than prints, and a second seat's opening ran through it. The steps in its place, and how many, are agent choices after published practice; the owner can change them.

| Area | Change |
| --- | --- |
| Fixes for print findings | `bridge` offers the steps for a seat. |
| Rules engine | "Holes that print on their side": the steps, with their sources. |
| Worker API | A seat with a bridge sends `bridge_steps`. |
| Evaluation | The car's front wheel gets a second bearing in its last round. |

### Changes in version 0.127

Version 0.127 makes the History tab a timeline of the whole project: every change, print and export, also those of earlier sessions (ACW-135, F-213, F-205, AC-05). What counts as an entry, that undo ends at a restart as before, and how the tab lists and filters are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Layers | Undo and redo can go over several steps at once. |
| Files | A line of the action log names the conversation a build or an export came from, and the log says when the user left the edits after a crash out. |
| Talking to the core | `history_read` answers with the timeline. `edit_undo` and `edit_redo` take the step to go to, `selection_set` what a step changed. |
| State in the UI | The history slice carries the timeline's stamp; the window asks for the entries. |
| Layout, modes and languages | "Timeline": what the History tab shows, where it comes from, and what a click does. |
| Tests | The timeline of a restarted project, of a log with gaps and of a crash; the tab with ten thousand entries. |

### Changes in version 0.126

Version 0.126 keeps the page answering while it draws the picture of a project (ACW-203, NF-05, F-309). The page used to wait until the graphics card had drawn it: 124 to 1,170 ms on GitHub's machines, and a click on Stop waited that long. The picture is the same, and it waits until a reply has ended.

| Area | Change |
| --- | --- |
| Viewport | "Picture of the project". The graphics card draws it on its own time, and the page fetches it when it is done. It is not drawn while a reply streams. |
| Tests | A browser test with a graphics card that is never done shows that the page does not wait for it, and another that the picture waits for the end of a reply. |

### Changes in version 0.125

Version 0.125 lets no message and no edit wait for the print checks (ACW-191, NF-05). On a large part they take up to a minute, and until now they ran inside a command. The second worker process, its time limit and how long an outdated check may go on are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Runtime processes | A geometry worker of its own for the print checks after a commit, and why. A call the core cancels is no failure of the worker. |
| Rebuild pipeline | The gate keeps the rebuilds of every part it shows, so a project with more than 64 parts is built once and not over and over. |
| Checks and targets | The checks and the comparison of orientations run outside the command queue. What happens to them when the part changes, the project closes or the app ends. |
| The agent | The summary names the parts whose checks still run. |
| Talking to the core, State in the UI | What a message still waits for, and how the assistant panel says so. |
| Files, Problem report, Tests | The second worker has a log of its own, and both are in the report. A test holds the checks for a minute while a message is sent. |

### Changes in version 0.124

Version 0.124 turns the project panel into sections with one line per part (ACW-117, F-102, F-107, F-110, F-900; Pflichtenheft version 0.33). The sections, what a line says, the section for prints and that the app remembers what is folded are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Layout, modes and languages | New: "Project panel". Where each thing a part's row offered is now. |
| State in the UI | Each feature carries its gist: what it is and its main size. The bought slice counts what the project buys. The panel slice holds what is folded. |
| Talking to the core | `selection_set` takes features. `panel_set` keeps what is folded. |
| Files | `settings.json` schema 11 keeps the folded sections. |
| Viewport | The eye stands before a part's name. The button for "show only" stands with the selected part. |

### Changes in version 0.123

Version 0.123 gives the component library a large view of its own instead of a section in the settings, shows a component to be read and opens the form only to edit (ACW-199, F-400, F-402, F-404; Pflichtenheft version 0.32). The owner asked for more room or another structure. How the view is laid out and where it opens from are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Layout, modes and languages | "Component library", "Header" and "Search". What the note on a component nobody has measured opens. |

### Changes in version 0.122

Version 0.122 adds a second, harder set of tasks to the evaluation suite: ten parts of the reference car (ACW-111, spec section 10). That a run leaves the set out until it is named, and what its tasks ask for, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Evaluation | The set of the car, its results and why it runs by itself. A hidden check cuts a part open and measures the cut. |

### Changes in version 0.121

Version 0.121 keeps a fit correction to the size that was printed (ACW-194, F-904; Appendix A version 0.44, Appendix B version 0.23). That a correction waits instead of going, that sizes must be equal to the micrometre, and that a feature keeps one correction are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Checks and targets | A correction holds the size it was made at. At another one the feature takes the fit table's value again. |
| Tool layer contract | The warning `CORRECTION_WAITS`. A size with a correction may become a parameter. |
| State in the UI | The checks slice lists the corrections that wait, and the Checks tab shows each as "Correction not in use". |
| Tests | The print feedback flow moves a corrected hole to another size and back. |

### Changes in version 0.120

Version 0.120 gives parts and features names that read well, and lets the user and a model change them (ACW-116, D-03, F-107; Pflichtenheft version 0.31, Appendix A version 0.43, Appendix B version 0.22). What a name may hold, that only parts' names are unique, and where a name shows are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Feature graph | New: "Names". Where a name comes from, and what it never changes. |
| Tool layer contract | `set_name` runs in the core. An exported file takes the part's name. |
| Manufacturing, printer and part lifecycle | A print record keeps the part's name. The digits of a file for the slicer make a part Print-ready, whatever it was called then. |
| State in the UI, Layout, modes and languages | Each part and feature carries its name, and the window shows it wherever it showed the id. "Rename" in the project tree. Search finds names and ids. A new part takes the name as typed. |
| Context builder, Problem report | The summary holds the given names. The report leaves them out. |

### Changes in version 0.119

Version 0.119 puts a component of the library into a part, and drills the part's holes where the component has its own (ACW-106, F-400, F-402, F-404, F-407; Appendix A version 0.42, Appendix B version 0.21). That a component stands inside the part that holds it, that the project pins its sizes, what Verify asks of its holes and the ninth button of the Design tool bar are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Executors | `find_components`, `add_component`, and holes at a component. |
| Worker API | `rebuild_part` takes the `component` feature. `query` measures how a part meets the component it holds. |
| Files | `components.lock` pins the components a project uses. |
| Agent phases, Rules engine | Verify checks each component on its own. Where the pinned sizes come from. |
| State in the UI; Layout, modes and languages | The checks slice names the components of a part that nobody has measured. The Component button, holes at a component's mounting holes, and the note in the Checks tab. |
| Evaluation, Tests | A group for mounts of a component. `golden/components`. |

### Changes in version 0.118

Version 0.118 builds only what an edit changed (ACW-115, NF-02, NF-09; Pflichtenheft version 0.30). The kept solids lie in the app's own cache folder instead of the project's, so a project from elsewhere cannot bring solids its features do not make. That place, the limits of memory and disk, and which solids reach the disk are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Rebuild pipeline | The worker goes on after the last feature whose result it kept, and why the result is that of a full rebuild. The worker makes the keys itself instead of taking the core's hashes. |
| Caches and meshes | "Kept solids": what is kept, under which key, where, how much, and what a damaged file does. |
| Runtime processes, Files | The app's own cache folder holds the kept solids. A project's `.cache/` holds none. |
| Performance budgets, Tests | An edit to the last of 50 features takes less than a third of a full rebuild. |

### Changes in version 0.117

Version 0.117 offers fixes for what the print checks find, each tried before it is offered (ACW-108, F-505; Pflichtenheft version 0.29, Appendix A version 0.41, Appendix B version 0.20). Which fixes there are, their order and what makes one worth offering are agent choices, made from published practice; the owner can change them.

| Area | Change |
| --- | --- |
| Fixes for print findings | New section: the six kinds of fix, when one is offered, and how the user and a model use them. |
| Tool layer contract | `add_hole` takes a roof and a sacrificial bridge. `check_printability` lists fixes when asked. |
| Geometry worker, feature graph and stable references | The worker cuts a hole along the outline the core draws, and leaves a layer over a counterbore. New query: `beside`. |
| Rules engine | New: "Holes that print on their side", with the sources of the roof's lean and the bridge's thickness. |
| Talking to the core, State in the UI | `fix_finding`, and a finding in the fixes slice. "Fix…" stands beside a finding in the Checks tab. |
| Tests | The fixes run on the parts of `golden/printing` and on the motor bracket. |

### Changes in version 0.116

Version 0.116 measures edges, holes and what lies between two parts (ACW-109, F-109, F-902; Pflichtenheft version 0.28, Appendix A version 0.40). Which values a pick shows, and how each mode measures two parts, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Tool layer contract | Executors: where `measure` takes the place of a part from. |
| Worker API | `query` measures a length, a diameter with its depth, and the distance between two axes. `at` and `to` stand the part, and a second one, where the core says. |
| Viewport | Measuring picks edges too, and two parts. Each value has a button that copies it. |
| Layout, modes and languages | The right-click menu's measurement shows the same values, with their buttons. |
| Evaluation | An eighth group, with a task whose size a part that is there holds. |

### Changes in version 0.115

Version 0.115 puts text on a part: a label, a number or an arrow, engraved or raised (ACW-99, F-101, F-120, F-504, F-902; Appendix A version 0.39, Appendix B version 0.19). The spec has no requirement for text yet. The font, that a text off its face and a mirrored text are refused, and the smallest size are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Rules engine | "Text": the app's letters, where they come from and how they stand apart. The printability rules hold the smallest text. |
| Executors, Guided recovery | `add_text` runs in the core. A text that does not fit gets a smaller height or depth as a fix. |
| Worker API | `rebuild_part` takes the `text` feature, with each letter as its outlines. The checks leave out what of a letter is no wall, no overhang and no sharp corner. |
| Checks and targets | New core check for the size of a text. |
| Layout, modes and languages | "Text…" in the right-click menu of a face, with a position and buttons for arrows. |
| Evaluation, Tests | A fourth task for shapes. `golden/text`. |
| The app's license | The letters come from a font under the SIL Open Font License. |

### Changes in version 0.114

Version 0.114 adds the component library: motors, servos, batteries and other bought parts to design around, as typed specs the user can edit (ACW-106, F-400, F-402). Which components ship, how a spec is laid out, and that a size counts as confirmed only once the user measured it are agent choices; the owner can change them. A component in a project follows on the same ticket.

| Area | Change |
| --- | --- |
| Rules engine | Component specs: how one is laid out, what each value rests on, and which ship with the app. |
| Library database | A seventh table, `components`. |
| Talking to the core, State in the UI | `components_save` and `components_remove`; a components slice. |
| Layout, modes and languages | Settings, Component library: the list, the form and two drawings. |

### Changes in version 0.113

Version 0.113 lets the view write on the model: the name of what is picked, how much a waiting change alters each size, and a sign at each open finding (ACW-118, F-109; Pflichtenheft version 0.27). Where a label stands, what hides it and which signs are one are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| State in the UI | The preview slice lists the sizes the change alters, each with the faces it acts at. |
| Viewport | New: "Labels". The view menu has a switch for them. |

### Changes in version 0.112

Version 0.112 lets the assistant look at pictures of what it built before it says that it is done (ACW-110, F-206; Pflichtenheft version 0.26). Which pictures there are and how large, how often it looks, what happens to a build that a look made worse, and that the switch is on by default are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Rust core components | New crate `acw-picture`, which draws a part's mesh into pictures. |
| Agent phases | New phase Look, after Verify. |
| Conversation, Conversations in files | A look shows at most three parts and stays within its turn. The file keeps only which parts it showed. |
| Context builder | The instructions for a look come with its pictures, so no phase grew. |
| Guardrails | A look takes from the turn's limits, happens twice at most, and never costs a build that Verify passed. |
| Evaluation | A group for mistakes that only a picture shows, and a run without pictures to compare with. |
| Files, Talking to the core, Layout | Settings version 10 with the switch; `looks_set` and `build_pictures`; the pictures on the preview card. |

### Changes in version 0.111

Version 0.111 adds the search and the selected part to the header, and the rebuild time, the model and the open connections to the status bar (ACW-119; Pflichtenheft version 0.25). What counts as a rebuild and as an open connection, and the order of the search's results, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Conversations in files | A reply keeps the id of its model. |
| State in the UI | New slice: how long the last rebuild took. A connection says whether it is under way, and a reply names its model. |
| Viewport | The search turns the view to a part. |
| Layout, modes and languages | New: "Header", "Search" and "Status bar". |
| Security and privacy | When a connection counts as open. |

### Changes in version 0.110

Version 0.110 refuses a fillet or a chamfer that could not be exported when it is made, and exports the ones whose mesh only had triangles lying flat on each other (ACW-196, F-101, F-702, AC-04).

| Area | Change |
| --- | --- |
| Rebuild pipeline | After the last feature, the worker asks whether the export mesh would close at the free-form faces that fillets and chamfers made or trimmed. |
| Worker API | `rebuild_part` refuses such a fillet or chamfer with `KERNEL_FAILED`. An export leaves out pairs of triangles with nothing between them. |

### Changes in version 0.109

Version 0.109 lets the view frame a new part, and each part of a project that opens, by itself (ACW-190, F-109; Pflichtenheft version 0.24). When it does so, and what ends it, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Viewport | New: "Framing" says when the view moves by itself. Another project starts from the isometric direction. |

### Changes in version 0.108

Version 0.108 lets the user save a problem report: one file with what a developer needs to find a bug, which the user reads first and which the app never sends (ACW-158, NF-13, NF-16). What goes into it, the size limits and where the window offers it are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Runtime processes | The geometry worker says where in its code it crashed. |
| Files | New: the app's own logs, outside any project. |
| Talking to the core | New: `problem_note`, `problem_report`, `problem_report_save`, `problem_report_show` and `problem_dismiss`. |
| State in the UI | New slice: how the last run of the app ended. |
| Layout, modes and languages | The dialog of the report, and the places that offer it. |
| Security and privacy | New: "Problem report" says what is in it and what is taken out. |
| Tests | Planted keys, names and codes stay out of a report; a crash of the app and one of the worker are in it. |

### Changes in version 0.107

Version 0.107 lets a large part be built in one request: the limits on tool calls and tokens follow the plan the user approves (ACW-193, F-209; Appendix A version 0.38). How much room a build gets, that the tokens follow too, and when a build goes in circles are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Agent phases | A plan says about how many tool calls its build takes. |
| Guardrails | A plan beyond the user's limits raises them for its own build, and its card says so before the approval. A build whose calls get it no further stops at a limit of its own. |

### Changes in version 0.106

Version 0.106 draws the lines between smoothly joined faces lighter than sharp edges, or hides them (ACW-195, F-109; Pflichtenheft version 0.23). How smoothness is measured, its limit of 1 degree and the setting a project opens with are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Caches and meshes | The mesh file says for each edge whether its two faces meet smoothly. Its layout version is 2. |
| Viewport | Smooth edges have a setting of their own in the view menu: like sharp edges, lighter or hidden. |

### Changes in version 0.105

Version 0.105 adds the list of recent projects: a start page, and a menu behind the project's name (ACW-96, NF-05, NF-06, NF-20; Pflichtenheft version 0.22). What the list keeps, when a click is refused and what the picture shows are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Data and storage | The library's sixth table, `recent_projects`, with a small picture of each model. |
| Talking to the core, State in the UI | `recent_open`, `recent_moved`, `recent_remove`, `recent_look`, `recent_picture` and `project_picture`, and the recent slice. |
| Viewport | The window draws the picture of a project's model. |

### Changes in version 0.104

Version 0.104 measures how far a smooth loft swings out between its profiles and warns when that is too far (ACW-188, F-101, F-201; Appendix A version 0.37). The measure and its limit are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Worker API | The result says where a smooth loft swings out most and how far. How far apart the sections of a loft lie is measured at points spread evenly on them, so that a loft keeps its shape at any size. |
| State in the UI | The preview slice lists the lofts that swing out too far with the change. |
| Evaluation | A third task for shapes: a bottle whose belly must stay straight. |

### Changes in version 0.103

Version 0.103 starts a part by hand: a new part, a flat shape on a plane or a face, and its extrusion or cut (ACW-104, F-107, F-902; Appendix A version 0.36, Appendix B version 0.18). What the form asks for, the names it gives and where it opens are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Transactions and undo | Several calls can be one hand edit, and one undo step. |
| Talking to the core | New: `edit_calls` and `edit_calls_preview`. |
| Right-click menu | A flat face and a part offer "Add a shape…". A form takes several positions. |
| Design tool bar | Sketch has its form, which shows the shape in the view before it is added. "New part" stands in the project panel. |

### Changes in version 0.102

Version 0.102 lets the user accept a warning of a print check (ACW-101, F-900, F-504, AD-17; Pflichtenheft version 0.21, Appendix A version 0.35, Appendix B version 0.17). That the user may do so, for warnings alone, is the owner's decision of 2026-12-23. When a finding counts as the same one, which checks ask for supports and where the window says so are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Tool layer contract | `accept_warning` runs on the rebuild gate and is `never_ai`. |
| Manufacturing, printer and part lifecycle | An accepted warning does not hold a part at Modeled. "Checks and targets" says when it still counts. |
| State in the UI | The checks slice gives the accepted warnings, and the lifecycle counts them. |
| Layout, modes and languages | The printer card of Print prep says when to turn supports on. |
| Decisions and open questions | AD-17 and AD-18 name the user's acceptance. |

### Changes in version 0.101

Version 0.101 tells the assistant, before it asks or plans, that the app also decides how deep a hole goes and can correct a fit after a print (ACW-185, F-203, F-204, F-904, AD-04; Appendix A version 0.34). An evaluation run on a real model had asked for such a depth, and had offered another screw size instead of the correction.

| Area | Change |
| --- | --- |
| Agent phases | What the instructions say of a hole's depth and of `propose_fit_correction`. A plan that guesses such a depth is refused; a question about one is not. |

### Changes in version 0.100

Version 0.100 fits a build into the 32,768 tokens of a small local model again (ACW-114, ACW-192, F-307; Appendix A version 0.33). Which tools a build always has, when the list is cut and the room it leaves are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Result shape | The model gets a result without its `change`. |
| Agent phases | A build in a small window gets the tools its plan names, and `use_tool` for the others. |
| Conversation | A plan names the tools its steps need. A step's check says what changed. |
| Context builder | The tools' texts are shorter, a build's list is cut to its plan where the window is small, and one cut within a turn makes room for several calls. Tests hold a budget for each phase and for a build of 80 steps. |
| Evaluation | The reference model can run in a window of a given size. |

### Changes in version 0.99

Version 0.99 builds Print prep mode (ACW-102, F-905, F-506, F-801, F-903, F-904, F-906; Pflichtenheft version 0.20). The order of its list, what the mode shows beyond the mockup and what it leaves out are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Manufacturing, printer and part lifecycle | A print record keeps the name of the edit that made it outdated. |
| Talking to the core, State in the UI | The plates slice says how each part lies on its plate. The preview slice gives the same for a waiting change. A print names the edit that made it outdated. |
| Viewport | In Print prep one part shows alone, on the plate it prints on, with the plate's size and exclusion zones. |
| Layout, modes and languages | The Print prep tab: its list of parts by what they need, its printer card, its tool bar, the fit report beside the assistant and the print records below the model. |

### Changes in version 0.98

Version 0.98 lays a smooth loft as a cubic spline surface, so a section out of line no longer makes the loft swing at its far end (ACW-187, F-101; Appendix B version 0.16). The method, and the slope at the two ends, are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Worker API | The worker makes the surface of a smooth loft itself. Two profiles in a row in one place, and profiles out of order, are refused by name. |

### Changes in version 0.97

Version 0.97 adds the other print checks of F-504 (ACW-100; Pflichtenheft version 0.19, Appendix A version 0.32, Appendix B version 0.15): horizontal holes, bridges, islands, trapped support and sharp corners. The limits are published ones, with their sources. What counts as which, and what warns, fails or is a note, are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Worker API | `check` measures five more things, and says of each roof what it is: an island, the top of a hole, a bridge or an overhang. `orientations` takes the same limits, so what prints by itself takes no support. |
| Rules engine | The printability rules add the widest hole on its side, the longest bridge and the ledge beside it, the gap that makes an island, and the turn that makes a corner sharp. |
| Checks and targets | The five checks, and the note, a result that holds nothing. |
| State in the UI | Checks that found nothing to measure share one row. Show goes below an underside. |
| Tests | `golden/printing` holds a part at each limit and one just past it, and the motor bracket of the app's review. |

### Changes in version 0.96

Version 0.96 draws a rectangle, a slot and a regular polygon from their sizes (ACW-93, F-101; Appendix A version 0.31, Appendix B version 0.14). The names of their sides are an agent choice the owner can change.

| Area | Change |
| --- | --- |
| Stable naming | A side of a shape has a fixed name. |
| Worker API | The core sends a shape as its lines and arcs, so the worker knows no shapes. |
| Context builder | The model reads the tools' schemas in a shorter form, which makes up for part of the new shapes: a build needs a window of about 41,000 tokens. |
| Evaluation | The hidden checks measure slots, and a sixth group with two tasks for shapes stands beside the 20 of R1. |

### Changes in version 0.95

Version 0.95 gives a part's key sizes names, so the user changes them with a slider (ACW-91, F-102, F-107, F-203, F-204, AD-18; Appendix A version 0.30). How the sizes of a feature that lie in line move together, how Verify tries a key size, the most a plan names, and the steps of a slider are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Tool layer contract | `rename_parameter`, `delete_parameter` and `make_parameter` run in the core. |
| Agent phases, Conversation | A plan names the key sizes, and Verify tries each one. |
| Context builder | Three more tools and the key sizes: a build needs a window of about 40,000 tokens. |
| UI architecture | The parameter list adds, renames and deletes. The properties name a feature's sizes and make a parameter of one. The plan card shows the key sizes. A slider has about 120 steps, and the value lies on one. |
| Layout, modes and languages | The first-run guide's request says which sizes the user wants to change later. |
| Evaluation | A check that changes a parameter, a check of holes near the corners, and a fifth group with two tasks. |

### Changes in version 0.94

Version 0.94 records the app's license, which the owner chose on 2026-12-23, and what checking the parts the app ships with against it found (ACW-181, NF-25; Pflichtenheft version 0.18).

| Area | Change |
| --- | --- |
| Decisions | AD-24: Apache 2.0 with the Commons Clause. |
| The app's license | New: where the license is named, what the check of the shipped parts covered, and what it found. |
| Build and packaging | The installers carry `LICENSE`, `NOTICE` and the license texts it names. The Linux runtime ships without Berkeley DB. The AppImage is built and tested, but not handed out. |

### Changes in version 0.93

Version 0.93 adds the window's part of the joints between the pieces of a split part (ACW-112, F-507): the user picks the kind from pictures.

| Area | Change |
| --- | --- |
| UI | "Joint picker": how the user starts a joint, how the window finds the two faces, what each card shows and what happens once the joint is added. The right-click menu names it. |

### Changes in version 0.92

Version 0.92 adds the Design tool bar of the mockups above the model (ACW-113, F-101, F-902; spec section 7, "Modes"). What its forms ask for, and when it is locked, are agent choices the owner can change.

| Area | Change |
| --- | --- |
| UI | The Design tool bar: its eight buttons, their forms beside the view, how a pick fills them, and when the bar is locked. |
| Right-click menu | Which part of its form the tool bar shares. |

### Changes in version 0.91

Version 0.91 builds Assemble mode (ACW-94, F-109, F-111, F-117, F-119). The owner asked for the window to follow the mockups on 2026-12-23. What the mode shows and leaves out is an agent choice the owner can change.

| Area | Change |
| --- | --- |
| Talking to the core, State in the UI | The skeleton and the places slices. The preview slice gives both before and after, and `edit_call` and `edit_preview` answer with the places a change moves. |
| Viewport | In Assemble mode each part is drawn at every place it stands at, with the skeleton. |
| Layout, modes and languages | The Assemble tab, its section of the left panel, its forms and its tool bar. The key of a mode is its tab's place. The right-click menu places a part. |
| Context builder | The summary's warnings name a place whose face is gone. |

### Changes in version 0.90

Version 0.90 finds the best way to lay each part on the plate and uses the one the user picks (ACW-88, F-506; Pflichtenheft version 0.17, Appendix A version 0.29, Appendix B version 0.13). The weights of the score, the main load taken from the part's shape, and a way counting as better from 1 point on are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Executors | `set_orientation` and `score_orientations`. The checks and the file for the slicer take the part as it lies, and `best` works. |
| Worker API | A request's `orientation` turns the finished part for `check` and `export`; `rebuild_part` answers with the box of the turned part, or with why it cannot lie that way. `query` measures the ways to lie. |
| Rules engine | The rules that turn those measurements into a score, with their sources. |
| Checks and targets | When the ways are scored, their order, what happens when the face is gone, and the best way on a new target. |
| Manufacturing, printer and part lifecycle | A slicer 3MF counts only for the way the part lies in it. |
| Context builder | Shorter tool descriptions make up for the two new tools, so a window of 8,192 tokens still holds a question that reads the model. |
| State in the UI, Layout, modes and languages | The row "Print orientation" in the Checks tab, "Lay on the plate" in the right-click menu, and the way a part lies in the preview. |

### Changes in version 0.89

Version 0.89 keeps Sonnet 5.5 as the default Claude model, after an evaluation run on Sonnet 5.6 (ACW-95, F-300). The owner set the bar for a switch before the run: 19 of the 20 tasks.

| Area | Change |
| --- | --- |
| Gateway | Why the default is Sonnet 5.5 and not Sonnet 5.6. |

### Changes in version 0.88

Version 0.88 connects the pieces of a split part with a joint the user picks (ACW-112, F-507; Pflichtenheft version 0.16, Appendix A version 0.28, Appendix B version 0.12). The kinds, their sizes and the order they are recommended in are agent choices from published practice; the owner can change them.

| Area | Change |
| --- | --- |
| Executors | `suggest_joints` and `add_joint` measure the cut with the worker, plan each kind on it, and write the features of both pieces in one change. |
| Worker API | `rebuild_part` takes the `split_joint` feature. `query` gives a face's `outline` and body, and says which points lie `inside` the material behind it and which lines `onward` from a point meet it. |
| Rules engine | The profiles of the joints between split parts, what each kind takes from the cut, and which one is recommended. |
| Context builder | The descriptions that many tools share are shorter, which makes up for the two new tools: a build still needs a window of about 38,000 tokens. |
| Tests | A new kernel target builds every joint on cuts of six forms and checks that the two halves go together. |

### Changes in version 0.87

Version 0.87 lets the window hear of a step before the conversation's file is written, so what a command changed, such as a stop, shows without a wait for its own write (ACW-90, D-11, NF-05, NF-08).

| Area | Change |
| --- | --- |
| Conversations in files | When a line is written, and what a crash in that moment loses. |

### Changes in version 0.86

Version 0.86 describes the project's skeleton and the parts placed on it (ACW-94, F-111, F-117, F-119; Appendix A version 0.27, Appendix B version 0.11). The owner asked for work beyond R1 on 2026-12-23. What a place can hold a part by, and how the part turns, are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Skeleton and placed parts | New: the elements, the places, how a part comes to stand, and what a change that moves parts does. |
| Tool layer contract | A result lists the places it moves in `moves`. `set_skeleton` and `place_part` run in the core. |
| Rebuild pipeline | The gate refuses a change that leaves a place without its element or face. |
| Worker API | `rebuild_part` gives the plane or the axis of each named face. |
| Files | `skeleton.json` and `assembly.json`, each with schema version 1. |
| Context builder | The summary holds the skeleton and the places. The size of Act's tool list, and the window a build needs, are measured again: the tools added since version 0.61 had made both larger than written. |
| Evaluation, Tests | A fourth group of tasks, for assemblies, with its first task. |

### Changes in version 0.85

Version 0.85 adds Claude Opus 5.6 and Sonnet 5.6 (ACW-95, F-300, F-302, F-305, F-313). The default stays Sonnet 5.5. The order of the menu, the note on data retention on both Claude cards and sending no effort setting are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Gateway | Both models with their limits and prices, and the order of the menu. What no effort setting means for a model. A reply that stops because it missed its schema fails, and none of its calls runs. A turn, not only a reply, ends on the model it started on. Which models Anthropic serves only while it may keep the requests. |
| Layout, modes and languages | The Claude cards in Settings name the models whose requests Anthropic keeps. |

### Changes in version 0.84

Version 0.84 keeps the assistant's conversations with the project (ACW-90, D-11; F-307, NF-08, NF-12, NF-13). Where the files are, what is left out of them and what waits when a project opens again are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Conversation | A new section, "Conversations in files": what a file holds, how it is read back, the new conversation and the way back to an earlier one. |
| Data and storage | `logs/agent/chats/` holds one file per conversation. The library's fifth table, `chat_files`, knows the files this app wrote. |
| Guardrails | The marks on outside text survive a restart. A conversation this app did not write counts as outside text as a whole. |
| Talking to the core, State in the UI | `chat_new` and `chat_open`, the conversations slice, and the menu in the assistant panel's head. The session's cost is the conversation's, and goes on when it is opened again. |
| Security and privacy | The redaction filter also finds a key right before or after a period, such as at the end of a sentence. |

### Changes in version 0.83

Version 0.83 opens a part in the user's slicer with one click (ACW-92, F-509, F-702; Appendix A version 0.26). The order in which the slicers found are used, and what happens when a picked one is gone, are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Executors, Evaluation | `open_in_slicer@1` writes the file of `export_slicer_3mf` and hands it to the slicer. An evaluation run has a stand-in for the slicer. |
| Printer paths | How the app finds a slicer and starts it, and what it knows of it afterwards. |
| Talking to the core, State in the UI | `export_call` takes the user's click. `export_show`, `slicer_look`, `slicer_use` and `slicer_pick`, and the slicer slice. |
| Layout, modes and languages | The button in the part's row, the next step's button, "Show in folder", and the slicer in the settings. |
| Files | `settings.json` schema 9 keeps the slicer the user picked. |

### Changes in version 0.82

Version 0.82 hides parts in the viewport and adds the standard views (ACW-89, F-109; Pflichtenheft version 0.15). Fit view keeping the direction, the keys, and what shows a hidden part again beyond a finding, a next step and a plan are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| Talking to the core | `selection_set` may name the part of a face or an edge, since two parts of one shape share a mesh. |
| Viewport | Hidden parts: the eye, "Show only this part", what a hidden part no longer takes and what shows it again. The standard views, their menu and keys. Fit view keeps the direction the camera looks in. |
| Layout, modes and languages | The right-click menu can show only the selected parts, or hide them, and names the key of an entry that has one. |

### Changes in version 0.81

Version 0.81 wins back time in two paths with a budget, and measures the rebuild through the core on its own (ACW-87, NF-02, NF-05).

| Area | Change |
| --- | --- |
| Rebuild pipeline | The kernel checks a body after each feature that changed it, no longer after one that did not, such as a sketch. |
| Layout, modes and languages | A message's text shows in blocks, so a reply that streams in lays out only its last block again. |
| Performance budgets, Tests | The time of `golden/fifty` through the core has a test target of its own, so no other rebuild runs beside it. |

### Changes in version 0.80

Version 0.80 keeps guessed fit numbers out of the assistant's plans, after the first evaluation run on a real model (ACW-86, F-203, F-204, AD-04; Appendix A version 0.25).

| Area | Change |
| --- | --- |
| Agent phases | The instructions tell the model, before it asks or plans, which features exist for fits and that the rules engine decides their numbers. A plan that gives the diameter of such a hole is refused. |
| Tests | An evaluation run by hand on GitHub writes the conversations of the failed tasks to its log. |

### Changes in version 0.79

Version 0.79 lists what a change of target does to the parts (ACW-62, F-805; Appendix A version 0.24).

| Area | Change |
| --- | --- |
| Checks and targets | A part made for something else is checked again, also where a stopped worker had left a check or a rebuild waiting. What a change of target compares, what it lists and how long the list stays. `set_target` answers with the sizes that move. |
| Talking to the core, State in the UI | `target_change_dismiss`, the target change slice, and the list the Checks tab shows of it. It replaces the lines that followed a move to a calibration. |

### Changes in version 0.78

Version 0.78 describes the first-run guide as built (ACW-68, spec section 7, "First run"; NF-18, AC-16). When the guide opens by itself, the size of the first part and what stops the clock are agent choices; the owner can change them.

| Area | Change |
| --- | --- |
| UI | The guide's four steps, where it shows, and the first part it asks for. |
| Talking to the core | `first_run_set` opens and closes the guide. |
| State in the UI | A new first-run slice: whether the guide is open, whether a printer is picked, and how long the first printable part took. |
| Data and storage | `settings.json` schema 8 keeps the guide's state and the time of the first start. |
| Tests | The workflow layer runs the guide's path, from the first start to the calibrated part, with the real geometry worker. |

### Changes in version 0.77

Version 0.77 closes the loop from a print back to the fits (ACW-66, F-904, F-900, AC-17; Appendix A version 0.23, Appendix B version 0.10). Its rules are agent choices the owner can change.

| Area | Change |
| --- | --- |
| Manufacturing, printer and part lifecycle | A print record keeps the size of each hole, seat and joint as printed, and what the user said of it. What confirms a part's fit. |
| Rules engine | Fit feedback: how far a report moves a fit value, and the two places a correction can go. A default table corrected from prints is a source of its own, `corrected`, which the library keeps like a calibration. |
| Checks and targets | A part on a corrected default table is flagged as "Corrected fits". |
| Talking to the core | `fit_table_correct` saves a corrected fit table and moves the project to it. |
| State in the UI | "Did it fit?" on one print of the part, the correction card, and "Corrected fits" in the checks. |
| Tests | The Print feedback flow is built: `crates/acw-app/tests/feedback.rs`. An evaluation task corrects holes from the user's report on a print. |

### Changes in version 0.76

Version 0.76 describes the prompt cache for Claude on the API (ACW-85, F-305). The owner asked for it before the first paid run of the evaluation suite.

| Area | Change |
| --- | --- |
| Gateway | The Anthropic adapter asks the API to cache the tools, the instructions and the conversation. A reply's usage says how much of its input was read from the cache and written to it. |
| Cost | Cached tokens cost their own prices. A price the user sets for a Claude model gives them the same share of the input price as the list price does. |
| Evaluation | A run counts the cached tokens, and the estimate of its cost does too. |

### Changes in version 0.75

Version 0.75 describes the agent evaluation suite as built (ACW-74, spec section 10, AC-01, AC-02, NF-23). The choices in it are an agent's; the owner can change them.

| Area | Change |
| --- | --- |
| Rust core components | `acw-eval` drives the app itself without its window, `acw-app`'s workbench, not `acw-agent` and `acw-tools` alone. So the suite tests what a user of the app gets. |
| Data and storage | Evaluation results are files of a run, not rows of the library, until the model benchmark shows them in the app (F-312, R2). |
| Evaluation | What a task holds, how the runner plays the user, what the hidden checks measure, what passes a task and how a run ends. |
| Repository layout | `eval/` holds the reference solutions and the start projects beside the tasks. |
| Tests | The tasks run on every commit with their reference solutions as the model. A real model runs before each release and by hand; the nightly run of section 10 waits for the owner's decision on its cost. |
| Runtime processes | A worker does not inherit the variables its spec hides, such as the key of an evaluation run (NF-13). |
| Open questions | What the plan card's assertions cannot say yet, from writing the tasks. |

### Changes in version 0.74

Version 0.74 flags parts built on default fits and moves them to the user's calibration in one click (ACW-82, F-501, AD-13; Appendix A version 0.22).

| Area | Change |
| --- | --- |
| Checks and targets | A part whose hole by kind, pin hole, dovetail slot or snap-fit catch takes its numbers from a default fit table, or from another calibration than the library's, carries a note in the checks slice. `apply_calibration@1` moves the targets in use, or the ones it names, to the library's calibration: only the fit table changes, in one undo step, and the answer lists each number that changed. `acw_core::fits` lists a model's fit-table numbers and compares two models, for ACW-62 and ACW-66 too. The note holds no status, and only the fit table moves (working choices on ACW-82 that the owner can change). |
| State in the UI | The checks slice carries each part's note on default fits. The issues panel shows it as "Default fits" or "Different calibration", with a button to the calibration or "Use calibrated fits", which sends `apply_calibration` confirmed for the targets of that calibration. |

### Changes in version 0.73

Version 0.73 names each part's next step in the lifecycle and what blocks it (ACW-67, F-906).

| Area | Change |
| --- | --- |
| Manufacturing, printer and part lifecycle | The rules for the next step and its blockers, each with its cause. |
| Checks and targets | The checks of a part whose rebuild the worker stopped say so (`rebuild_stopped`), and no longer that the part does not rebuild. |
| State in the UI | The bottom panel names the next step of the part in view, and a click on a blocker jumps to its cause. |

### Changes in version 0.72

Version 0.72 sizes cantilever snap fits (ACW-56, F-503; Appendix A version 0.21, Appendix B version 0.9). Their rules are agent choices from published practice, made before the first prints; the owner can change them.

| Area | Change |
| --- | --- |
| Rules engine | The rules for a snap fit's two ends. A hook's arm is as thick as Bayer's beam formula allows within the material's strain limit: its tensile strength over its Young's modulus, the lower of along and across the layers, and 60 % of that for repeated use. The moduli are a new data file, `crates/acw-rules/data/snap_fit.toml`. The root fillet is half the thickness, the lead rises at 30 degrees. A catch is the barb grown by the fit class's clearance. |
| Executors | `add_snap_fit` runs in the core, like `add_pin`. A hook's `fit_source` names the material. |
| Worker API | `rebuild_part` takes the `snap_fit` feature. |

### Changes in version 0.71

Version 0.71 runs every test layer with one command, in CI on each commit and before each release (ACW-75, NF-23).

| Area | Change |
| --- | --- |
| Repository layout | `tools/run_tests.py` runs each test layer with one command. |
| Tests | A layer runs with `python tools/run_tests.py <layer>`, and CI's jobs call the same command. The workflow layer drives the Single part flow through the app with a scripted model and the real geometry worker; the Print feedback flow with its round of fit feedback is a pending layer until ACW-66 builds it. The injection set and the secret scan run as test targets of their names. Injection, recovery and workflow tests need no model, so they run on every commit. A release first checks that every layer is built and that its tag is the app's version, then runs every layer on Windows and Linux and the evaluation suite with the model's key, and only then makes its draft. Pull requests leave the installers to main, to a manual run and to releases (working choices on ACW-75 that the owner can change). |

### Changes in version 0.70

Version 0.70 sets the security and privacy baseline of R1 (ACW-76, NF-12, NF-13, NF-14, NF-16, NF-17).

| Area | Change |
| --- | --- |
| Guardrails | A tool result that quotes outside text marks the turn as one that has read it, as an image does, and the conversation keeps the mark for its later turns. In R1 that is an imported printer's name and vendor, which come from a slicer's file. |
| Checks and targets | An imported printer's name and vendor are cleaned on import and when read back: one line of at most 64 characters of letters, digits and punctuation. A new imported printer's id names its slicer, never its preset. A reason or verdict for the model calls an imported printer "imported printer". |
| Security and privacy | What the app writes to its standard streams, panics included, passes the action log's redaction filter. The window shows only the app's own page and opens no other window. Release signing is prepared; the certificates wait on the owner. |
| Tests | The injection set, the secret scan and the dependency checks are test targets of their own, each run by one command. |

### Changes in version 0.69

Version 0.69 weighs a part for its target: volume, and an estimate of mass, centre of mass and inertia (ACW-51, F-600, F-502; Appendix A version 0.20).

| Area | Change |
| --- | --- |
| Overview | `acw-rules` holds the mass estimate, and `acw-tools` calls it. |
| Executors | `mass_properties` runs on the rebuild gate and reads the part's kept rebuild. |
| Worker API | Each body of a rebuild gives the centre and the inertia of its volume and of its surface. `query` no longer waits for mass properties. |
| Rules engine | The mass estimate: a solid skin as thick as the walls over the infill. |
| Checks and targets | A printer profile without print settings takes those of the built-in printer it builds its fits with, for the mass estimate. |
| State in the UI | Each part carries its estimated mass, and the preview slice gives it before and after, also for a part whose mass alone changes. |

### Changes in version 0.68

Version 0.68 records each print of a part version (ACW-65, F-903; Appendix A version 0.19).

| Area | Change |
| --- | --- |
| Executors | `record_print@1` runs in the core, after the rebuild gate checks that the part rebuilds with a body. It keeps the part's version, the target's pinned values, the result and a note; the command path stamps the time. |
| Manufacturing, printer and part lifecycle | What a print record holds and who makes it. |
| State in the UI | Each part carries its print records, newest first, each marked outdated or not. The project panel shows those of the part in view and marks a part as printed. |

### Changes in version 0.67

Version 0.67 sizes pins, alignment pins and dovetails (ACW-56, F-503; Appendix A version 0.18). Their rules are agent choices from published practice, made before the first prints; the owner can change them.

| Area | Change |
| --- | --- |
| Rules engine | The rules for a joint's two ends. A pin and a tail are built to the call's layout. A pin's hole grows by the fit class's clearance on each side and at its floor. A dovetail's flanks stand at 60 degrees, its width at the face is 4 times its depth unless the call gives one, and its slot keeps the clearance on every side and runs it past each end. An alignment pin takes an ISO 8734 diameter and chamfer. |
| Executors | `add_pin`, `add_alignment_pin` and `add_dovetail` run in the core, like `add_hole`. |
| Worker API | `rebuild_part` takes the `pin`, `alignment_pin` and `dovetail` features. |

### Changes in version 0.66

Version 0.66 derives each part's lifecycle status and shows it in the project tree (ACW-63, F-900).

| Area | Change |
| --- | --- |
| Part lifecycle | The rule for each step, from what the core knows of the part: its version, its rebuild, its checks, its slicer 3MFs and its prints. A part with no body, or one that does not rebuild, is Planned (a working choice on ACW-63 that the owner can change). |
| Talking to the core | The status travels with the parts slice in `state:patch`, not as an event of its own. |
| State in the UI | Each part carries its lifecycle. The project tree words it as the mockups do. |

### Changes in version 0.65

Version 0.65 adds the minimum wall and the smallest feature to the print checks, and lets Verify measure `checks_pass` (ACW-57, F-504, AD-18; Appendix A version 0.17).

| Area | Change |
| --- | --- |
| Worker API | `check` measures the thinnest wall and the thinnest detail: level, across faces that stand like walls, on the exact shape. |
| Rules engine | The printability rules add the steepest lean a wall may have and the smallest feature in nozzle diameters, each with its source. |
| Checks and targets | The minimum wall is the material's perimeters times the line width of the target's print settings, and a wall under it is a warning. The smallest feature is one nozzle diameter, and a detail under it is a failure. A check the target cannot measure, such as the minimum wall of an imported printer, gives no result but a reason. Verify's `checks_pass` holds only when every print check passes (working choices on ACW-57 that the owner can change). |
| Executors | `check_printability` lists a check the target cannot measure under `not_checked`. |
| State in the UI | The checks slice carries the checks that could not run. The issues panel shows them with an empty badge and why. |

### Changes in version 0.64

Version 0.64 makes the fit in the usable volume a core check, so the issues panel flags a part that grows too big at once (ACW-61, F-802, AC-14; Appendix A version 0.16).

| Area | Change |
| --- | --- |
| Checks and targets | The fit is the first core check: what it reads, what its result holds, and that a part with no body is not checked. Exclusion zones that share a name are named once. |
| State in the UI | The checks slice gives the fit's excess per axis, the part's box, the usable volume and the zones in its way. |

### Changes in version 0.63

Version 0.63 hands a part to the slicer as a 3MF on its target's plate (ACW-58, F-509, AC-04).

| Area | Change |
| --- | --- |
| Executors | `export_slicer_3mf@1` runs as `export` does, with the part's target: the core places the part on the plate clear of the exclusion zones, warns when it does not fit, and gives the worker that point and what the file records. |
| Geometry worker | `export` takes `print` for a 3MF: the part moves onto the plate, and the file records the target and the settings. |
| Printer paths | What the file handoff writes, and what the user still picks in the slicer. |
| Layout, modes and languages | The export menu offers the file for the slicer first. Its line names the target and the suggested settings. |

### Changes in version 0.62

Version 0.62 records three owner decisions: a bearing seat follows published practice, which sizes each hole by the hole shrink at its own size (ACW-56, F-503), a slicer import brings in no filaments (ACW-53, F-500), and the owner's printer is a P1S.

| Area | Change |
| --- | --- |
| Rules engine | A bearing seat is the outer diameter plus the hole shrink, less a press interference of 0.05 mm per side from published practice. It no longer uses the press value. Every hole that takes the hole shrink takes it at its own size: the table holds it at the coupon's 6 mm, and other sizes follow Bambu Studio's curve, scaled to it. Sizes are kept to the micrometre. |
| Checks and targets | A printer profile's materials are the library's: an import brings in none of a slicer's filaments. |
| Open questions | The questions on bearing seats, on what F-500 means by materials, and on P1P or P1S are answered. Whether an AMS is attached is still open. |

### Changes in version 0.61

Version 0.61 sizes each request to the model's context window and starts each turn with the core's summary of the model (ACW-48, F-307, F-302).

| Area | Change |
| --- | --- |
| Context builder | The summary at the start of each turn, with the print checks' open findings and without what may quote outside text; the token estimate and its correction from what replies report; the room for the reply; the cuts and their order; the refusal `context_too_small`; no sizing while the window is unknown. |
| Conversation | The approval of a plan as it is carries the plan too. After a cut within a turn, the turn's opaque pieces stay behind. |
| Guardrails | A turn that outgrows the model's context window ends at it, as at a limit. |

### Changes in version 0.60

Version 0.60 lets the stop button reach a turn at once, also behind a command that waits in the core (ACW-49, F-309, NF-05).

| Area | Change |
| --- | --- |
| Talking to the core | The window sends `chat_stop` at once, not after the commands it sent before. The core updates the turn's record before it sends the patch that shows the turn. |
| Layout, modes and languages | A click on Stop shows "Stopping…" at once, until the core has answered. The conversation follows a growing reply at most once a frame. |
| Tests | A stop in the middle of a tool call, with the real worker, keeps the model as it was. NF-05 is measured while a reply streams and while a command waits in the core. |

### Changes in version 0.59

Version 0.59 turns holes by kind into numbers and drills them (ACW-56, F-503, F-501).

| Area | Change |
| --- | --- |
| Rules engine | The rule for each hole kind: which standard part's size it starts from, which fit-table value it adds, and how deep it goes. Which bearings have a seat. |
| Executors | `add_hole` runs in the core. Its measurements add the numbers the rebuild request resolved and where they came from, and warn on a default fit table. |
| Worker API | The core reads the fit table of each part's target from `targets.lock` while it builds the request, and uses it only when it belongs to the target's printer and material. A hole sends its kind, a captive nut's pocket and a bearing seat's opening. What the worker builds for each kind, and what it refuses. A hole may start over a coaxial round hole that it covers, so a part can hold a bearing seat on each side. |
| Open questions | Whether a bearing seat should take the hole shrink into account. |
| Overview | `acw-core` takes the numbers of holes by kind from `acw-rules` too. |

### Changes in version 0.58

Version 0.58 shows the printers in the window and imports, picks and removes them there (ACW-53, F-500, F-501).

| Area | Change |
| --- | --- |
| Rules engine | The wizard takes imported printers too. A report for a printer that is not there is refused. |
| Checks and targets | A preset name counts once in a slicer, and the user's own preset goes first. |
| Layout, modes and languages | What Settings, Printers and calibration shows, how the import panel works, and when the wizard closes on its own. |
| State in the UI | The fits slice covers every readable printer and names the built-in printer whose defaults an imported one shows. |

### Changes in version 0.57

Version 0.57 adds the print checks' results, the issues panel and the overhang check (ACW-57, F-504).

| Area | Change |
| --- | --- |
| Rust core components | `acw-checks` holds the check result, the limits from the target and the rules, and reads the worker's answer. The rebuild gate runs the checks and keeps their results. |
| Worker API | The `check` method and its overhang map. |
| Rules engine | The printability rules: the steepest overhang that prints without support, with its source. |
| Checks and targets | When the checks run, how their results are kept, and how a part is measured: as modeled, against 45 degrees from the vertical, as a warning (working choices on ACW-57 that the owner can change). |
| State in the UI | The checks slice. The issues panel shows each part's results with green, yellow and red badges; a finding's Show button selects its faces and frames them. |

### Changes in version 0.56

Version 0.56 gives each built-in printer profile the slicer's default print settings for every nozzle it takes (ACW-51, F-600, F-509).

| Area | Change |
| --- | --- |
| Checks and targets | A built-in printer profile holds Bambu Studio's default print settings for each nozzle diameter: layer height, line width, wall loops, top and bottom shell layers and sparse infill. An imported printer has none. |

### Changes in version 0.55

Version 0.55 places standard parts in a part (ACW-50, F-401). They are references beside its bodies, as Appendix B, 4.3 says.

| Area | Change |
| --- | --- |
| Overview | `acw-core` takes the sizes of standard parts from `acw-rules`. |
| Executors | `add_standard_part` runs in the core, like the feature tools, and gives no volume. |
| Worker API | `rebuild_part` takes the `standard_part` feature, and lists what it made under `standard_parts`, apart from the bodies. `query` marks the names of standard parts and leaves them out of the measurements of a whole part. |
| Part lifecycle | A standard part that no other feature uses does not count in the part's version. |
| Viewport | Standard parts are drawn in a grey of their own. |
| Layout, modes and languages | The right-click menu offers no tool that works on a body for a standard part's face. A form offers a choice only the words its rules leave. |

### Changes in version 0.54

Version 0.54 adds guided recovery: the fixes for a failed rebuild, tried before they are offered (ACW-42, F-214, UC-11, AC-18).

| Area | Change |
| --- | --- |
| Error codes | Says which failures carry fixes, and the shape of a fix. |
| Guided recovery | New section: the fixes, how the core finds them, and how the user and a model use them. |
| Rebuild pipeline, Staging and concurrency | A part that was broken when its project opened gets its fixes on request. A previewed fix is staged like a build's change. |
| Agent phases | Recover: the model gets the fixes with the failed call and picks one with calls of its own. |
| Talking to the core, State in the UI, Viewport | The `fix_` commands, the fixes slice and the card that shows it. A failed call of the assistant names its place and the fixes it was offered. |
| Tests | The recovery set runs on the real kernel. |

### Changes in version 0.53

Version 0.53 says how a part's fit in its target's usable volume is measured, and lets Verify measure `fits_target` (ACW-61, F-802; Appendix A version 0.11).

| Area | Change |
| --- | --- |
| Checks and targets | The fit check puts the part's box, as modeled or turned a quarter turn about Z, in the usable volume: the excess along each axis, and the exclusion zones that leave the box no place on the plate. |

### Changes in version 0.52

Version 0.52 gives Claude on the user's plan the app's tools, over the app's own MCP server (ACW-83, F-313, F-310, NF-15).

| Area | Change |
| --- | --- |
| Decisions | AD-23: the app's agent loop drives Claude Code step by step, over an MCP server that each run of Claude Code gets for itself. AD-22 no longer says that Claude on the plan only chats. The open question on how the tools reach it is answered. |
| Runtime processes, system context | Claude Code runs for the steps of one stretch of a turn. The app's own Claude Code uses the MCP server in R1; outside clients stay in R3. |
| Rust core components | `acw-mcp` starts in R1 with the server for the app's own Claude Code. Its outside clients and the MCP client stay in R3. |
| Gateway | The Claude Code adapter offers a request's tools and nothing else, returns each step that calls tools as a reply, and hands Claude Code the results with the next request. A provider hears when its turn ends. Claude on the plan calls tools, so the adapter no longer decides that value (F-302). |
| Security and privacy | Who the MCP server answers, how its token travels, and that the connection log gets one entry for each reply. |
| Tests | The stand-in for Claude Code calls the tools of the server it is given. Two checks for the owner's computer build a part with the real Claude Code. |

### Changes in version 0.51

Version 0.51 shows what each part is made for, and changes it in the window (ACW-59, F-800).

| Area | Change |
| --- | --- |
| Talking to the core | The target picker's Change button is the click that `set_target` waits for (F-209). |
| State in the UI | A targets slice with the picker's choices. The project slice and each part carry what they are made for. The "made for" line, and the picker beside it. |

### Changes in version 0.50

Version 0.50 says how the built right-click menu fills its forms and what it leaves out (ACW-78, F-120, AC-23).

| Area | Change |
| --- | --- |
| Layout, modes and languages | Which tools the menu offers a form for, and which it leaves out. When a reference counts as selected, and which body a form names. Where the result of a measurement and the answer to a form show. What a form offers of the part, and that a call under way cannot be taken back. |
| State in the UI | Each part carries its aliases. |

### Changes in version 0.49

Version 0.49 imports printer profiles from OrcaSlicer and PrusaSlicer (ACW-53, F-500).

| Area | Change |
| --- | --- |
| Checks and targets | What the import reads in each slicer's files, how a preset becomes a profile, and which presets are refused. A profile holds the layer heights of each nozzle. What a slicer does not say stays unknown. A target pinned with a version 1 profile takes the layer heights when it is read. |
| Rules engine | An imported printer builds with the default fit tables of a built-in one until it is calibrated (a working choice on ACW-53 that the owner can change). |
| Data and storage | The library's fourth table holds the imported printers. |
| Files | `settings.json` schema 7 keeps the printer new projects start with. |
| UI architecture | The printer commands and the printers slice. |

### Changes in version 0.48

Version 0.48 adds the cost ledger, prices the user can set, and monthly budgets (ACW-46, F-305, F-209).

| Area | Change |
| --- | --- |
| Gateway | What a reply costs, whose price goes first, and what the ledger does and does not count. |
| Guardrails | A budget per provider and calendar month. The turn warns at 80% of its cost limit, its token limit and the budget. At the budget it stops, and no new turn starts. |
| Data and storage | A third library table, `ledger`, holds one row per reply. The session's log holds a `usage` event per reply. `settings.json` schema 6 keeps the prices and budgets the user set. |
| Talking to the core | `price_set` and `budget_set`. |
| State in the UI | A costs slice. The chat slice says what the turn and the session have used and which limits the turn comes near. |

### Changes in version 0.47

Version 0.47 exports a part to the project as STEP, STL or 3MF (ACW-52, F-702, AC-04).

| Area | Change |
| --- | --- |
| Executors | `export@1` runs on the geometry worker, on the part as the caller sees it. The core copies the file to `exports/` and never replaces one that differs. |
| Geometry worker | `export` writes STEP too: named bodies in millimetres, the same bytes for the same part. An error of the export itself names no feature. |
| Part lifecycle | What a part's version is hashed from, and that a file name carries its first 8 digits. |
| Talking to the core | `export_call` runs an export tool for the window. |
| Layout, modes and languages | Each part's row in the project tree has an Export menu. |

### Changes in version 0.46

Version 0.46 builds the manufacturing targets: the project's default, a part's own, and the values `targets.lock` pins (ACW-59, F-800, AD-13).

| Area | Change |
| --- | --- |
| Data and storage | What `targets.lock` holds: one entry per target in use, with the whole printer profile, the whole material and the fit table. `project.toml` names the default. |
| Executors | `set_target` runs in the core, on a catalog the app keeps from the library. |
| Checks and targets | How a target is chosen, named, read back and refreshed, and what a new project starts with. |
| UI | The preview of a change lists the targets it alters. |

### Changes in version 0.45

Version 0.45 follows Appendix A version 0.7, which defines `delete_part` in full (ACW-78, F-120, F-209).

| Area | Change |
| --- | --- |
| Executors | `delete_part` runs in the core and needs no rebuild. |
| Talking to the core | The core makes a hand edit's confirmation only for a call that waits for one, so the action log says `confirmed` only where the user was asked. `tools_list` needs no open project, and leaves out the two tools only an AI turn can use and every tool without an executor. |
| Layout, modes and languages | The menu may offer `delete_part@1`: its full definition is in Appendix A. |

### Changes in version 0.44

Version 0.44 says what the tables of standard parts hold (ACW-50, F-401).

| Area | Change |
| --- | --- |
| Rules engine | Screws, nuts, heat inserts, ball bearings and shafts are cited tables in `acw-rules`. How a size is named, and which names stand for another size. |

### Changes in version 0.43

Version 0.43 decides which fit tables a material the user adds builds with (ACW-54, F-501, F-502).

| Area | Change |
| --- | --- |
| Rules engine | A material the user adds builds with the fit tables of the built-in material it was copied from, default or calibrated, and names it in `fit_material` (owner decision on ACW-54). |
| Data and storage | The library's row of an added material holds its `fit_material`. |
| State in the UI | The materials slice gives an added material's `fit_material`, and Settings, Materials names it. |

### Changes in version 0.42

Version 0.42 answers the open question on fit tables for materials the user adds (ACW-54, F-501, F-502).

| Area | Change |
| --- | --- |
| Rules engine | A material the user adds gets no fit table of its own, and the wizard takes only the built-in materials (owner decision on ACW-54). Which table a part on such a material builds with is a new open question. |

### Changes in version 0.41

Version 0.41 adds the calibration wizard: the worker's `export`, the fit-test coupon built in the app, and calibrated fit tables kept in the library (ACW-54, F-501, F-702).

| Area | Change |
| --- | --- |
| Geometry worker | `export` writes a part as 3MF or STL into a `.cache/export` folder and returns the file's handle, with fixed tolerances of its own. Outside a project the folder lies in the app's cache folder, which the core names when it starts the worker. |
| Rules engine | The wizard builds the coupon from the rules engine's steps as a feature graph, and the worker exports it as one 3MF. A calibrated table is kept as TOML, and `acw-rules` checks a kept row before it is used. |
| Data and storage | The library's second table holds the calibrated fit tables, one per printer and material. |
| UI | Settings, Printers and calibration shows each table with its sources and runs the wizard through `calibration_save_coupon`, `calibration_preview` and `calibration_save`. A new fits slice carries the tables. |

### Changes in version 0.40

Version 0.40 adds the library database and lets the user edit and add materials (ACW-55, F-502).

| Area | Change |
| --- | --- |
| Data and storage | The library database is `library.sqlite3` in the app-data folder. Its schema version is SQLite's `user_version`, and ordered steps bring an older file up to date in one transaction. A newer file is refused and left as it is. Its first table holds the materials the user edited or added. |
| Rules engine | An edited material keeps a group's sources only while its values and its filament are the published ones. Values the user entered cite nothing. A material the user adds starts as a copy, with an id that starts with `user-`. |
| UI | Settings, Materials lists the materials, shows where each group of values comes from, and edits, adds, restores and deletes them through `materials_save`, `materials_add` and `materials_remove`. A new materials slice carries them. |

### Changes in version 0.39

Version 0.39 adds the default fit tables and the calibration math (ACW-54, F-501).

| Area | Change |
| --- | --- |
| Rules engine | A fit table holds press, sliding and loose and the hole shrink, in mm per side (owner decision on ACW-54). The default tables are cited TOML data per built-in printer, with a table for each built-in material. Calibration turns a coupon report into a calibrated table. |

### Changes in version 0.38

Version 0.38 follows Pflichtenheft version 0.10 and adds the built-in materials (ACW-55, F-502, D-08).

| Area | Change |
| --- | --- |
| Rules engine | The seven materials of F-502 are TOML files in `acw-rules`: density, tensile strength along and across the layers, heat limit, shrinkage and minimum wall, each from one filament's datasheet. Strength and heat limit say how the test bars were treated. Shrinkage and the heat limit ship only where a maker publishes them, and a check never guesses a missing value. The minimum wall is two perimeters for every material (owner decisions). |
| Checks and targets | The checks on cited sources move to `acw-rules`, so printer profiles, materials and fit tables keep the same ones. |

### Changes in version 0.37

Version 0.37 adds the guardrails of an AI turn: its limits, a stop that reaches a running tool call, and the user's click on a call that needs one (ACW-40, F-209, NF-12, NF-05).

| Area | Change |
| --- | --- |
| Guardrails | Each turn has limits on tool calls, time, tokens and cost, with defaults and ranges. A turn at a limit stops cleanly and says which. The cost limit prices Claude through an API key from a built-in table; Claude on the plan and a server on this computer cost nothing. A call that needs a click pauses the turn until the user allows or declines it. |
| Runtime processes | The stop reaches a rebuild without the command queue: it kills the worker's running call, and the stopped turn keeps nothing. |
| AI agent and model gateway | The turn's limits replace the 20 replies of `step_limit`. A failed Verify at a limit waits for the user as it is. |
| Files | `settings.json` schema 5 keeps the limits. |
| Talking to the core | `chat_stop` also ends a turn that waits for a click; `chat_confirm` and `limits_set`. |
| State in the UI | The chat slice holds the call that waits for a click, the limits of the next turn, and the limit a reply reached. |

### Changes in version 0.36

Version 0.36 adds capability detection per model, with values set by hand (ACW-44, F-302).

| Area | Change |
| --- | --- |
| Gateway | Each adapter detects what its model can do: the Anthropic adapter from the Models API, Claude on the plan from the app's list, the OpenAI-compatible adapter from the server's list and from Ollama's, LM Studio's or llama.cpp server's own endpoints. A sink also hears when a model starts to reason, and a reply says whether it did. The OpenAI-compatible adapter reads reasoning in `reasoning` and `reasoning_content`, and can ask without streaming. |
| Conversation | Without image input no image goes, with a note in its place, and the paperclip refuses one. Without tool calling no tool is offered. A thinking model gets a larger reply limit. A turn goes by what its model could do when it started. |
| Files | `settings.json` schema 4 keeps the values the user set by hand, per adapter and model. |
| Talking to the core | `models_detect` and `model_set_capability`. Each piece of `agent:stream` says whether the model reasons. A turn's first request waits up to 2 seconds for detection of its model. |
| State in the UI | The models slice lists each named model's capabilities with where each value comes from. The chat slice says what the model in use can do; a reply says whether its model thought. |
| Layout, modes and languages | Each settings card has a table of its model's capabilities. The AI panel says when the model in use reads no images or calls no tools, and when it thinks. |
| Decisions | New open questions: where detection results are kept, and the values an adapter decides itself. |

### Changes in version 0.35

Version 0.35 lets the Anthropic adapter send the build tools, and makes the panels resizable (ACW-37, owner request).

| Area | Change |
| --- | --- |
| Gateway | The Anthropic adapter moves a schema rule the API refuses at the top of a tool's input schema into the tool's description. |
| Tests | The weekly live check also sends Act's tool list to Anthropic. |
| Layout, modes and languages | The side and bottom panels are resized by dragging their edge or with the arrow keys. The app's word on a build shows as its own box below the reply. |

### Changes in version 0.34

Version 0.34 adds the built-in printer profiles (ACW-60, F-801).

| Area | Change |
| --- | --- |
| Checks and targets | The P1P and P1S profiles are TOML files in `acw-print`: build volume, usable area with its edge margin and exclusion zones, enclosure, nozzles and plates. Every group of values cites where the vendor published it, and a profile that cites nothing is refused. |

### Changes in version 0.33

Version 0.33 shows why each feature exists (ACW-39, F-207).

| Area | Change |
| --- | --- |
| State in the UI | Each feature in the parts slice carries its intent record. The project tree shows the reason under the feature's name; the properties show it whole, with who wrote it and when. |

### Changes in version 0.32

Version 0.32 makes Sonnet the default Claude model, in place of Opus (ACW-81, F-300, F-313).

| Area | Change |
| --- | --- |
| Model access | `claude-sonnet-5-5` is the default for both Claude adapters, and the live checks use it. Sonnet comes first in the model menu. |
| Model menu | The button's example names Sonnet. |

### Changes in version 0.31

Version 0.31 adds the preview of a build's change: the ghost and the list of what it changes (ACW-38, F-205).

| Area | Change |
| --- | --- |
| State in the UI | The preview slice: what a waiting change alters, value by value, with each altered part's size and volume, and the ghost's meshes. |
| Viewport | How the ghost is drawn over the saved model, and the parts it replaces. |
| Layout, modes and languages | A preview brings the AI panel to the front. |

### Changes in version 0.30

Version 0.30 adds the plan card's approval, the build in Act and Verify (ACW-37, F-204, AD-18).

| Area | Change |
| --- | --- |
| Agent phases | Act offers neither `ask_questions` nor `submit_plan`. |
| AI agent and model gateway | Conversation: the user approves the plan card, edited or not, and the turn builds it in Act. Each step that changes the model gets a plan check; a reply without a call ends the build, and Verify measures every assertion. A failed check goes back to the model, up to 3 rounds. The change then waits in the staged workspace for the user's Accept or Reject. A build that ends before Verify keeps nothing. |
| Rust core components | `acw-tools` measures a plan's assertions for Verify, beside the rebuild gate it reads. |
| UI architecture | `chat_approve`, `chat_accept` and `chat_reject`; the chat slice holds the plan cards and what the conversation waits for. |

### Changes in version 0.29

Version 0.29 follows Pflichtenheft version 0.8: Claude on the user's own plan, through their Claude Code, and the model menu in the chat (ACW-80, F-313).

| Area | Change |
| --- | --- |
| Gateway | The Claude Code adapter: how it runs the user's Claude Code, what it sends and reads, its failures, and how it stops the program with what it started. Claude on the plan only chats until the app's tools reach it. The OpenAI-compatible adapter lists a server's models, with the total; the saved key goes only to the saved address. |
| Files | `settings.json` schema 3 keeps the model for Claude on the plan. |
| Talking to the core | `model_set` takes `claude_code`; `claude_code_check` and `models_discover`. |
| State in the UI | The models slice says what the app knows of Claude Code and what the local server offered. |
| Layout, modes and languages | The model menu: a small menu above the button beside Send, with a submenu for each other source. The settings have one card for each way to reach a model. |
| Security and privacy | Claude Code connects on its own; the guard refuses it in local-only mode before it starts, and logs its main host once it runs. |
| Tests | The adapter runs against a stand-in program that replays recordings. |
| Decisions | AD-22: Claude on the user's plan runs through their own Claude Code (owner decision on ACW-80). New open question: how the app's tools reach it. |

### Changes in version 0.28

Version 0.28 adds the clarify phase's questions and answers (ACW-36, F-203).

| Area | Change |
| --- | --- |
| Agent phases | Plan does not offer `ask_questions`: a request gets one round of questions. |
| AI agent and model gateway | Conversation: the questions wait in a card with their defaults. The answers, or the defaults, go to the model after the questions' result, and the turn plans. |
| Tests | The weekly live check runs Clarify and Plan in the app with Anthropic. |

### Changes in version 0.27

Version 0.27 adds tool calling to the gateway and the agent's turn loop with its first two phases (ACW-36, F-202, F-203).

| Area | Change |
| --- | --- |
| AI agent and model gateway | Gateway: both adapters offer tools and read the model's tool calls. The Anthropic adapter keeps thinking blocks and sends them back unchanged. |
| AI agent and model gateway | Conversation: a turn opens the staged workspace, runs each tool call through the command path in it, and goes on until the model ends, asks questions or submits a plan. A new message starts in Clarify; the answer to the questions goes to Plan. |

### Changes in version 0.26

Version 0.26 adds the executors of the tools Appendix A version 0.4 defines in full (ACW-35, F-202).

| Area | Change |
| --- | --- |
| Tool layer contract | Executors: deleting a feature, setting an alias and creating a part run in the core, and the rebuild gate checks the part they change. |
| Layout, modes and languages | `delete_feature@1` is defined in full, so only `delete_part@1` waits for its definition before the right-click menu offers it. |

### Changes in version 0.25

Version 0.25 says where the modeling and query tools run (ACW-35, F-202).

| Area | Change |
| --- | --- |
| Tool layer contract | Executors: the core runs the feature tools and measures sketches; `measure` and `find_faces` go to the geometry worker for every caller; a tool without an executor is `DENIED`. |
| Worker API | `query` lists the part's face names for `find_faces@1`. |

### Changes in version 0.24

Version 0.24 turns off the background traffic of the Windows webview, which local-only mode cannot guard (ACW-45, AC-06).

| Area | Change |
| --- | --- |
| Security and privacy | The arguments the window starts WebView2 with, and why. |

### Changes in version 0.23

Version 0.23 follows Pflichtenheft version 0.7, which adds the right-click menu (F-120, ACW-79).

| Area | Change |
| --- | --- |
| Talking to the core | `edit_call` takes `confirmed`, the user's click on a `confirm` tool's dialog. `tools_list` gives the window the tools the menu may offer, with their input schemas. |
| Layout, modes and languages | The right-click menu: which entries it offers for a selection, how an entry reaches the core through `edit_call` or `read_call` like every other hand action, and the form a feature tool opens. |

### Changes in version 0.22

Version 0.22 adds the two R1 provider adapters and the choice of model (ACW-43).

| Area | Change |
| --- | --- |
| Gateway | What each adapter sends and reads, the `model_setup` failure, and the choice of model. |
| Files | `settings.json` schema 2 keeps the picked model. A file the app cannot read is set aside before the next save. |
| Talking to the core | `model_set`. |
| State in the UI | The models slice. |
| Security and privacy | An OpenAI-compatible server gets a key only over https or on this computer. |
| Tests | The gateway contract cases and the weekly live check. |

### Changes in version 0.21

Version 0.21 keeps the providers' API keys in the OS keychain (ACW-47).

| Area | Change |
| --- | --- |
| Decisions | AD-21: the keychain is reached through keyring-core, with Windows Credential Manager and the Secret Service over zbus (owner decision on ACW-47). |
| Talking to the core | `keys_save` and `keys_remove`. |
| State in the UI | The keys slice: which providers have a key, never the key. |
| Security and privacy | How a key reaches the keychain, and what happens without one. |

### Changes in version 0.20

Version 0.20 adds local-only mode and the connection log (ACW-45).

| Area | Change |
| --- | --- |
| Decisions | AD-20: HTTPS in `acw-net` is reqwest on rustls with the aws-lc-rs provider. |
| Files | `settings.json`, the app's own settings outside any project. |
| Talking to the core | `privacy_set_local_only`. |
| State in the UI | The privacy slice: local-only mode and the connection log. |
| Security and privacy | How `acw-net` keeps a request on this computer in local-only mode. |

### Changes in version 0.19

Version 0.19 adds the assistant panel's conversation (ACW-33).

| Area | Change |
| --- | --- |
| AI agent and model gateway | The gateway's `chat` call as built: it streams to a sink, and dropping its future cancels the reply. A new "Conversation" section: what a message sends, image limits, how a reply ends. |
| Talking to the core | `chat_send`, `chat_stop`, `chat_attach_image` and `chat_detach_image`, and the pieces of `agent:stream`. |
| State in the UI | The chat slice, and how the window shows a reply as it streams. |
| Layout, modes and languages | The AI panel's message box. A failed command shows over the viewport, so it never covers a side panel. |

### Changes in version 0.18

Version 0.18 adds the selection (ACW-31).

| Area | Change |
| --- | --- |
| Talking to the core | `selection_set` and `selection_clear`. |
| State in the UI | The selection slice: named references the core keeps. |
| Viewport | Picking faces and edges for the selection, and a part from the project tree. |
| Worker API | Each body's `mesh` gains `edges`, the pair of faces each edge of the mesh lies between. |
| Open questions | Whether an edge reference takes `expect`: Appendix B says so, the tool type has none. |

### Changes in version 0.17

Version 0.17 adds measuring (ACW-30).

| Area | Change |
| --- | --- |
| Worker API | The `query` request, its result and its errors. |
| Talking to the core | `read_call` runs a read tool, such as `measure@1`, on the committed model. The action log keeps it as a `read` event. |
| Viewport | Measuring: picking faces, and the measurements shown for one or two. |

### Changes in version 0.16

Version 0.16 adds the section view and transparency (ACW-30).

| Area | Change |
| --- | --- |
| Viewport | The section view and transparency, as view settings of the window. |

### Changes in version 0.15

Version 0.15 brings meshes to the window (ACW-30).

| Area | Change |
| --- | --- |
| Rebuild pipeline | The viewport shows each part from the rebuilds the core kept. Parts without one are rebuilt in the background, one queued command per part, after the window's commands. A part whose mesh files were deleted is rebuilt once. |
| Talking to the core | The `mesh://` scheme serves only a handle of 64 hex digits from the open project's cache, up to 256 MiB, to the app's own page. |
| State in the UI | A meshes slice lists each part's state, meshes and face names. |
| Viewport | How the viewport draws meshes, and what it says about parts it cannot show. |

### Changes in version 0.14

Version 0.14 writes down the display meshes the worker writes (ACW-30).

| Area | Change |
| --- | --- |
| Caches and meshes | The mesh file's layout and its fixed tolerances. A face is a range of triangles, not a face id on each triangle, and an edge is the pair of faces it lies between, not an edge id of its own. |
| Worker API | The `rebuild_part` request gains `mesh_dir`, and each body of the result gains `mesh`, or `mesh_error` when the mesh could not be made or written. |

### Changes in version 0.13

Version 0.13 says how a hand edit and its live preview reach the core (ACW-29).

| Area | Change |
| --- | --- |
| Staging and concurrency | A live preview runs the tool up to the commit and answers its result. It changes nothing, and the commit after it costs no second rebuild. The UI sends the next value only once the last has answered. |
| UI architecture | A hand edit is the command `edit_call`; its preview is `edit_preview`. Both take only a tool that proposes a change. A slider's range is a view choice. |

### Changes in version 0.12

Version 0.12 says where an edit's measurements come from (ACW-29).

| Area | Change |
| --- | --- |
| Rebuild pipeline | An edit is measured on the rebuild that checked it, so measuring costs no second rebuild. |

### Changes in version 0.11

Version 0.11 adds the reference check after each rebuild (ACW-28).

| Area | Change |
| --- | --- |
| Rebuild pipeline | The worker reports what each reference resolved to. The core compares the report with the part's last good rebuild and warns with `REF_MOVED`, as Appendix B, section 5.4 says. |
| Worker API | The `rebuild_part` result gains `references`. |
| Result shape | A warning names its part, feature and reference where they apply, as an error does. |
| Tool layer rules | A replay compares rebuild errors and reference warnings too, so it reproduces them only on the worker build that wrote the log. |
| Tests | The geometry golden tests compare the reference report, and `golden/references` checks hole positions after upstream edits. |

### Changes in version 0.10

Version 0.10 says how a change reaches the model only if its parts still rebuild (ACW-26).

| Area | Change |
| --- | --- |
| Runtime processes | A second crash is found at its feature by rebuilding shorter prefixes of the feature list. A call that runs out of time twice is `LIMIT_EXCEEDED` at the part. A rebuild holds the command queue; to stop one, the core must run it outside the queue. |
| Rebuild pipeline | Step 7 says when the core rebuilds: before a hand edit commits and before a call of a turn is staged. A change that breaks a part is refused; a part that failed already does not block a change. Undo and redo are not rebuilt. |
| Performance budgets | `golden/fifty` is the NF-02 worst case. CI measures it in the worker on every run, and through the core on Linux. |

### Changes in version 0.9

Version 0.9 adds the boolean, pattern, mirror and hole to the `rebuild_part` request (ACW-24).

| Area | Change |
| --- | --- |
| Worker API | A boolean sends its `tool` body. A pattern sends `count` and `spacing_mm`, or `count`, `angle_deg` and `step_deg`. A mirror sends its plane. A hole sends `diameter_mm`, `through`, `depth_mm` when blind, and its `points` or `sketch`. The worker refuses a hole centre or a copied hole off its face, a copy that adds apart from the body or cuts nothing, and a blind hole that runs out of the part. |

### Changes in version 0.8

Version 0.8 adds the revolve, loft and sweep to the `rebuild_part` request (ACW-24).

| Area | Change |
| --- | --- |
| Worker API | An axis is sent in one of three forms, each with its `reverse` flag. A revolve sends `angle_deg`, 360 when the graph gives none, and an angle within 1e-9 deg of 360 goes out as 360, so the core and the worker agree on whether it has caps. A loft sends `ruled`. A sweep moves its profile from where it lies. The worker refuses a revolve profile across its axis, and a loft, sweep or body without volume. |

### Changes in version 0.7

Version 0.7 writes down the `rebuild_part` call that ACW-24 builds.

| Area | Change |
| --- | --- |
| Worker API | The `rebuild_part` request, result and error are specified: resolved numbers under unit-suffixed keys, face names with aliases replaced, suppressed features left out, and a hash per feature over its canonical JSON. |
| Tests | Golden projects hold the project folder, the requests the core makes from it and the solids the worker makes from those. A Rust test keeps the requests current; pytest rebuilds them. |

### Changes in version 0.6

Version 0.6 records the owner's choice of the bundled Python and closes that open question (ACW-71).

| Area | Change |
| --- | --- |
| Decisions | New AD-19: CPython 3.12 from python-build-standalone, pinned by SHA-256, with the worker packages locked by uv with hashes and installed as wheels only. |
| Packaging | The installer job stages the runtime and checks the installed geometry worker with `acw-app --check-geometry`. The stage script removes Tk, IDLE and turtle, and its licence audit also fails on a package that names no licence, unless it was checked by hand. A release build runs only its bundled Python. The geometry worker's heartbeat allows 10 s, since loading OCP holds the interpreter. The repository layout names the runtime pin, the stage script and the pinned build tool. |

### Changes in version 0.5

Version 0.5 follows Pflichtenheft version 0.6, whose settings gain a general section with the theme and the language.

| Area | Change |
| --- | --- |
| UI | The window starts in the system language and theme. The status bar and the general settings switch the language; the general settings switch the theme (NF-19, ACW-73). |

### Changes in version 0.4

Version 0.4 follows Pflichtenheft version 0.5 and records the owner's go-ahead for the UI.

| Area | Change |
| --- | --- |
| Decisions | The owner confirmed AD-09: Tauri 2, Svelte and Three.js (ACW-19). Its status moves from Confirm in R0 to Accepted. |
| Build | CI installs each installer and starts the app with `--smoke`, which measures the warm start (NF-06). |

### Changes in version 0.3

Version 0.3 follows Pflichtenheft version 0.4.

| Area | Change |
| --- | --- |
| UI | A mode also changes what the side panels show. The project tree and the AI panel stay in every mode. |

### Changes in version 0.2

Version 0.2 takes in the review of version 0.1 and closes the gaps found when the repository was checked against both documents.

| Area | Change |
| --- | --- |
| Storage | The journal moves from `.cache/` to `.acw/`, with a project lock and safe saves. Each project pins its fit table, material and printer profile in `targets.lock` (AD-13). |
| Lifecycle | A part’s version is its geometry hash, and status and outdated prints are derived from it (AD-14). Only a failed rebuild blocks a commit (AD-17). |
| Geometry worker | The worker is stateless (AD-15). Names follow the kernel’s history (AD-06). Its output goes to a log file, and every message is length-prefixed. |
| Concurrency | One writer, one staged workspace and a savepoint before every tool call (AD-16). |
| Agent | Verify runs in the core on the plan’s assertions (AD-18). The tool list enforces the phases, and every call carries its actor. |
| Network and UI | `acw-net` guards every socket. Bambu Connect, Claude Code, the webview and the workers sit outside the guard and are measured by packet capture. The UI shows model output as text only. |
| Tests | A crash test level. UI flows run against a mocked core; smoke flows run in the real app through WebdriverIO. |
| Decisions | New status Accepted. The owner accepted every decision that was Proposed. |
| Traceability | Homes for F-102, F-401, F-500, F-801, F-904, F-906 and NF-18. The R0 reference tests are named by their Jira keys. The repository layout adds `docs/` and `spike/`. Python packaging is an open question for R0. |

## Purpose, drivers and constraints

This architecture turns Pflichtenheft v0.3 into a buildable system. A Rust core owns all state, typed tools are the only way to change a model, and geometry and analysis run in isolated worker processes. It covers R0 to R3; R4 items appear only where they need a hook.

### Drivers

| Driver | What it forces in the architecture | Source |
| --- | --- | --- |
| The AI decides what, tools decide the numbers | A typed tool registry and a rules engine; the language model never writes a dimension | Core rule, sections 1 and 4.5 |
| One command path | Hand edits, chat, scripts and MCP clients share one registry, one undo history and one log | F-201, F-902 |
| Reproducible geometry | A JSON feature graph as source of truth; rebuild with no clock or randomness; fit data pinned in the project | F-104, NF-09 |
| Crash isolation | Geometry, analysis and scripts run in separate processes | NF-08, architecture rule 3 |
| Offline and private | One egress-guarded network client, keychain secrets, no telemetry | F-304, NF-13, NF-16 |
| Stable references | Faces named at creation and checked after every rebuild | F-106, top risk in section 11 |
| One developer, 10–15 h a week | Few moving parts, no own kernel, no server | Sections 9 and 11 |

### Quality goals, in priority order

1. **Parts fit when printed.** Sizes, fits and clearances come from calibrated data and are checked before a result counts as done.
2. **Nothing is lost and there is always a way back.** Zero lost edits after a crash; every failure offers fixes and the last good state.
3. **The app stays responsive.** UI reacts within 100 ms; a 50-feature part rebuilds in under 2 s.
4. **The user stays in control.** Previews before changes, budgets per AI turn, and no print starts without a click.
5. **The geometry engine can be replaced.** A Rust worker can take over from Python later without touching the core or the project format.

### Constraints

- OpenCascade through build123d; no own geometry kernel.
- Single-user desktop app with no server; Windows and Linux in R1, macOS in R2.
- GPL and AGPL tools (slicers, Gmsh, CalculiX) run only as separate programs, never linked (NF-25).
- Current Bambu Lab firmware accepts outside jobs only through Bambu Connect or in Developer Mode.

## System context

*Diagram: A single-user desktop app: every outside link is optional or local (system context · one app, eight outside links)*

With a local model and file handoff, the app runs fully offline; cloud AI, Bambu Connect and MCP clients are opt-in (F-304).

| Link | Protocol | Release |
| --- | --- | --- |
| Cloud AI providers | HTTPS, each provider’s API | R1 |
| Local model runtimes | OpenAI-compatible HTTP on localhost | R1 |
| Slicers: Bambu Studio, OrcaSlicer, PrusaSlicer | Command line plus 3MF | R1 open file, R2 print time and filament |
| Bambu Connect | `bambu-connect://import-file` | R2 |
| Printer over LAN | MQTT status and FTP upload in Developer Mode | R3 |
| MCP clients | MCP over stdio and local HTTP, per-session token | R1 for the Claude Code the app starts itself, over local HTTP (AD-23); R3 for outside clients |
| Project folder | TOML, JSON and JSON Lines on disk, git | R1 |
| OS keychain | Platform keychain API | R1 |

## Runtime processes

*Diagram: Only the Rust core holds state; every worker can crash and restart (runtime processes · 1 core, 4 kinds of worker)*

The UI and every worker can be restarted at any time, because the core holds the only copy of the project state.

| Process | Language | Lifetime | When it crashes | Release |
| --- | --- | --- | --- | --- |
| Rust core | Rust | Whole session | Next start replays the journal over the last saved files | R1 |
| Webview UI | TypeScript, Svelte | Whole session | View reloads and asks the core for the current state | R1 |
| Geometry worker | Python, pinned | Started on first use, kept warm | Supervisor restarts it and replays the last committed state | R1; a pool of workers in R2 |
| Geometry worker of the print checks | The same program | Started with the first print check after a commit, kept warm | Supervisor restarts it and asks once more; a second crash is why the check has no result | R1 |
| Slicer the user opens a part in | The user's own install | Its own: it outlives the app | The app does not notice | R1 |
| Slicer for print time and filament | The slicer the user has: Bambu Studio, OrcaSlicer or PrusaSlicer, on its command line ("Print time and cost") | One part | A note beside the part with the slicer's message; nothing waits for it | R2 |
| Claude Code, for Claude on the user's plan | The user's own install | One reply, or the steps of a turn up to its end or its next wait for the user (AD-23) | The reply fails with what the program said, and the turn ends | R1 |
| Analysis worker | Python with Gmsh and CalculiX | On demand | Analysis fails and can be rerun | R3 |
| Script sandbox | Python, no network, temp folder only | One script run | Killed at its CPU, memory or time limit; the script feature fails | R3 |

The supervisor in the core sends a heartbeat to each worker, puts a time limit on every call and restarts a dead worker with back-off. A worker never writes project files; it writes only to `.cache/` and returns handles. Work that belongs to no project, such as the fit-test coupon and the solids a rebuild keeps ("Kept solids"), uses the `.cache/` folder in the app's own cache folder, which the core names with `--app-cache` when it starts the worker. A worker inherits this process's environment except the variables its spec hides: an evaluation run hides the keys it was given there (NF-13).

The print checks, the comparison of orientations and the search for parts that collide have a worker of their own (ACW-191, ACW-107, `crates/acw-app/src/checker.rs`). They run after a commit and nobody waits for them, but on a large part they take up to a minute (measured on ACW-191). A worker takes one call at a time, so on the only one they would hold up the next rebuild, a tool call of the assistant, or the export the user asks for. Stopping that worker for each of these would cost the next call the start of the kernel, 3.5 to 4 seconds. A second process of the same program needs no new code in the worker (AD-15): it finds the part's solids where the first one kept them ("Kept solids"). It costs about 390 MB of memory once it has started. The checks a command asks for itself, such as `check_printability` or Verify, stay with the first worker, since the command needs their answer. On either worker the checks of a part may take 180 seconds, three times as long as any other call.

What a worker writes to its standard error goes into a log file ("Files"). A worker that dies, also in a call that is retried and then works, is an entry in the app's error log, with the end of what the worker wrote. For the geometry worker that names the place in the code: Python's `faulthandler` writes the stack when the kernel crashes the process, and an error of the worker's own code writes its traceback (NF-16).

A running kernel call cannot be stopped reliably from outside, so the stop button and a newer edit cancel it by killing the worker; the solids kept on disk keep the restart cheap ("Kept solids"). A worker the core stopped on purpose has not failed: its next start waits for nothing, and no error is noted. Rebuilds are deterministic, so a call that crashed or ran out of time is retried once. A second crash is found at its feature: the core rebuilds ever shorter prefixes of the feature list, about log2(n) rebuilds for n features, and reports `KERNEL_FAILED` at the feature that kills the worker. Guided recovery takes over from there (F-214). A call that runs out of time twice is `LIMIT_EXCEEDED` at the part, as the error codes say: finding its feature would cost a full time limit for each try.

A rebuild runs inside the command that asked for it, and that command holds the queue (AD-16). Commands behind it wait, at most two time limits plus the search for a crash. After a failed call of a model they also wait for the search for its fixes, which is part of that call ("Guided recovery"). The window keeps answering from the last state it was sent, which never waits for a command (NF-05). The stop button does not wait for the queue (F-209). An AI turn's stop lives outside it: a stop marks the turn stopped and, while one of the turn's calls or its Verify runs, kills the worker's running call. That call ends at once with `LIMIT_EXCEEDED`, and the stopped turn's staged change is dropped, so nothing it began is committed. Until the call has ended, every other call fails at once instead of starting the worker again. The worker of the print checks goes on, since what it checks is committed. A rebuild for the viewport that is already running is not cancelled; the stop's answer waits for it. To stop a rebuild with a newer hand edit, the core must still run it outside the queue, and commit the change afterwards only if the model has not changed in between.

## Rust core components

*Diagram: Every entry point changes a part through one tool registry (Rust core · 13 crates in 3 layers)*

The UI, the agent and later MCP clients all reach parts through `acw-tools`. That single gate is what makes undo, the action log and the intent record work the same for every source of change (F-902).

| Crate | Responsibility | Requirements | Release |
| --- | --- | --- | --- |
| `acw-app` | Tauri shell; maps UI commands to tool calls and pushes state patches as events | F-107, F-109, NF-05 | R1 |
| `acw-agent` | Agent phases, context builder, per-turn budgets, stop button | F-203 to F-205, F-209, F-214 | R1 |
| `acw-gateway` | Provider adapters, capability detection, cost ledger, streaming | F-300 to F-309 | R1 |
| `acw-mcp` | MCP server for the app's tools; it hands each call to its caller and decides nothing. MCP client for outside servers | F-310, F-311, NF-15 | R1 server for the app's own Claude Code; R3 outside clients and the MCP client |
| `acw-tools` | Tool registry, schema validation, risk policy, dispatch to executors, action log and the timeline read from it; the measurements Verify makes of a plan's assertions; the search for fixes of a failure or a print finding; why a value is what it is | F-201, F-202, F-204, F-208, F-213, F-214, F-505 | R1 |
| `acw-core` | Project state, parameters and unit-aware expressions, transactions, undo and redo, journal, autosave, lifecycle status, what each feature is in one line and the count of bought parts | F-102, F-104, F-105, F-115, F-407, F-900, F-906 | R1 |
| `acw-rules` | Fit tables, materials, hole and insert sizes, standard-part dimensions, the mass estimate, fit-feedback corrections; gear mesh and layout math from R2 | F-401, F-501 to F-503, F-600, F-904, F-410, F-411 | R1 |
| `acw-checks` | The check result, the limits from the target and the rules, and the reading of the worker's measurements; the rebuild gate runs the checks after each rebuild and target change and keeps the results per part version and limits | F-504, F-802, F-805 | R1 |
| `acw-picture` | Pictures of a part from its mesh, without a window: the same mesh gives the same pixels on every computer | F-206, NF-09 | R1 |
| `acw-print` | Manufacturing targets, printer profiles, 3MF handoff, slicer CLI, Bambu Connect, LAN in R3 | F-500, F-509, F-800, F-801, F-807, F-808 | R1 |
| `acw-workers` | Starts, watches and restarts worker processes; JSON-RPC client | NF-04, NF-08 | R1 |
| `acw-store` | Project files, schema migrations, SQLite library, file watcher | F-100, NF-22 | R1 |
| `acw-net` | The one place that opens sockets: HTTP for models, and MQTT and FTP for the printer in R3; loopback-only mode, connection log, keychain access | F-304, F-306, NF-17 | R1 |

`acw-core` depends on `acw-rules`: it turns the size of a standard part, and a hole's kind and size with the part's fit table, into finished numbers when it builds a rebuild request (F-401, F-503, AD-04). `acw-tools` depends on `acw-rules` for the mass estimate (F-600). `acw-rules` depends on no other crate of the app.

`acw-picture` is a crate of its own because it is arithmetic alone. It reads no file and depends on no other crate of the app, and a debug build can optimize it by itself, without which a picture takes seconds. The pictures are drawn in the core and not in the window: the window's come from the graphics card, so they differ between computers, and the evaluation suite has no window. The `png` crate, MIT or Apache 2.0, writes the files; Tauri brought it already.

`acw-tools` writes the XLSX file of the shopping list with `rust_xlsxwriter`, MIT or Apache 2.0, which writes files and reads none (F-706). It brings one package the tree did not have, `zopfli`, Apache 2.0.

`acw-eval` sits beside these as a headless entry point: it drives `acw-app`'s workbench, the part of the app behind its commands, for the evaluation suite without a window ("Evaluation").

## The life of an AI turn

*Diagram: Nothing reaches the saved model until the user accepts the preview (one AI turn · clarify, plan, act, verify, preview, commit)*

Every tool call inside the loop works on a copy; only Accept commits, as a single undo step. Dashed arrows are replies.

What the commit does, in order:

1. Writes the transaction to the journal and fsyncs it.
2. Applies the change set to the project state and bumps the revision.
3. Pushes one undo entry for the whole turn and appends the tool calls to the action log (F-105, F-213).
4. Stores the intent records the turn created (F-207).
5. Recomputes the geometry hash of each changed part. Lifecycle status and the outdated mark on a print are derived from that hash and never stored (F-900, F-903).
6. Sends a state patch to the UI and schedules the checks and autosave (NF-10).

A hand edit takes the same path from step 1, without the model and without a preview: the user’s own click is the approval (F-902).

## Tool layer contract

A tool is a versioned, deterministic function from typed inputs and the current model to a proposed change plus measurements. Tools propose; only the transaction manager commits. A preview is simply a change set that has not been committed yet (F-205).

### Tool definition

Each tool is defined once in Rust. Its JSON Schema, its documentation and its MCP descriptor are generated from that definition (NF-24).

| Field | Purpose |
| --- | --- |
| `name@version`, e.g. `add_hole@1` | Stable id in the action log, MCP and the evaluation suite |
| `group` | modeling, query, component, manufacturing, analysis, export, project |
| `input` schema | Validated in Rust before dispatch; every length and angle carries its unit |
| `effect` | `read` (no change), `propose` (returns a change set), `io` (export, slicer, printer) |
| `risk` | `safe`, `confirm` (delete, overwrite, leave the project) or `never_ai` (start a print) |
| `executor` | rules engine in the core, geometry worker, analysis worker or an outside program |
| `result` schema | The measurements and warnings the agent must check against its plan |
| `errors` | The failure codes this tool can return, each with suggested fixes |

### Result shape

Every tool returns the same envelope. The values below are illustrative only.

```json
{
  "ok": true,
  "change": {
    "part": "motor_mount",
    "ops": [{ "add_feature": { "id": "f12", "type": "hole", "kind": "heat_insert", "size": "M3", "on": "motor_mount.top" } }]
  },
  "measure": { "hole_d_mm": 4.404, "hole_depth_mm": 6.7, "fit_source": "default:bambu-lab-p1s/petg" },
  "warnings": [{ "code": "FIT_UNCALIBRATED", "part": "motor_mount" }],
  "affected": ["motor_mount"]
}
```

A change that moves placed parts also has `moves`, such as `[{ "place": "wheel_fl", "part": "wheel" }]` (F-119; "Skeleton and placed parts"). `affected` lists only the parts that were rebuilt or changed in the graph.

The model gets the envelope without `change` and without its empty fields. A change set holds the whole graph of every part it touches, so a build of many steps would send the part again with each of them (F-307). The staged workspace and the action log keep it, the conversation does not. The measurements say what the call made, and `get_model_summary` says what a feature was made with (Appendix A, 2.2 and 2.27). An error goes to the model without the tool's name and version: it knows what it called, and a small model that reads `add_hole@1` writes the version into its next plan.

A warning names its part, feature and reference where they apply, as an error does, and may carry a message: for example `REF_MOVED` with the reference that moved and what changed (Appendix B, 5.4), or `CORRECTION_WAITS` with the feature whose correction from a print does not hold at its new size (Appendix A, 2.20).

### Error codes

| Code | Meaning | Recovery offered |
| --- | --- | --- |
| `INVALID_INPUT` | Schema, range or unit check failed before dispatch | For a model, a right value to copy ("What is right" below) |
| `REF_NOT_FOUND`, `REF_AMBIGUOUS` | A named face or edge resolves to none or several | Re-pick the face, or remove the feature |
| `KERNEL_FAILED` | An OpenCascade operation failed at a named feature, or left a body that cannot be made | Another size, other feature order, remove the feature |
| `CHECK_FAILED` | The rebuild worked but a size, clearance or print check failed | Fix suggestions or accept with a warning |
| `LIMIT_EXCEEDED` | A turn budget or a worker time limit was reached | Stop, or raise the limit |
| `WORKER_CRASHED` | The worker died; it restarts with the last committed state | One automatic retry; after a second crash at the same feature, the fixes for `KERNEL_FAILED` |
| `DENIED` | Policy refused the call, e.g. an AI asking to start a print | None; the user acts. Before there is a plan, the message says to submit one |

Every error names where it happened (part, feature, reference). An error of a part that does not rebuild carries up to three fixes for guided recovery when it answers a model; a hand edit's fixes follow in the fixes slice (F-214, "Guided recovery"). A fix looks like this:

```json
{
  "label": "Set rounds's radius to 11.5 mm instead of 20 mm",
  "kind": "smaller",
  "sizes": [{ "part": "box", "feature": "rounds", "field": "radius", "was_mm": 20, "value_mm": 11.5 }],
  "change": "corrected",
  "calls": [{ "tool": "set_feature", "input": { "part": "box", "id": "rounds", "set": { "radius_mm": 11.5 } } }]
}
```

`label` says in English what the fix does. `kind` and its fields say the same as data, so the window words it in the user's language (NF-19). `change` says what becomes of the refused call. `calls` are the tool calls that make the fix.

**What is right.** A small model that reads only what is wrong sends the same call again. So the refusal of a model's call says what is right as well (F-201). The command path adds it to an `INVALID_INPUT` or a face that is not found, from the call, the tool's types and the model as it stands, by rules (`crates/acw-tools/src/advice.rs`). It changes nothing about what is refused. A hand edit gets none of it.

- **Every place at once.** The message names each place that has the mistake, such as `missing field `id` in entities[0] and entities[2]`: at most four one by one, and how many more.
- **An id that breaks the rule for ids** gets its right spelling, such as `plate_size_x` for `plate_size_X`, unless something else has that id already: another item of the list, or a part, feature or entity of the model where the call makes a new one. The other items of the list that break the rule are named.
- **`example`** is a right value for what was refused: the whole entity or assertion, the object in a list that lacks a field, or the field of the input alone. It keeps what the call had right and fills in the rest: the sent entity with an id that is still free, or the sent assertion with a part, an id of its own and its length as a range. For a field that lacks anywhere else, it has the value of the tool's own example.
  - A number or a name that the call does not say is made up, so the message names those fields as the model's to fill in.
  - Only what reads is shown. A call that reads and is refused for a value, such as a corner radius too large for its shape, gets no example: its message says what would do.
- **A face in a part without a body** cannot be right, whatever its name. The message says that the first sketch goes on a base plane, and `example` holds one. In a part with a body, it names the two ends of the last extrusion that added to the part, unless the refused face is one of them, and `find_faces`.

### Rules

1. Same inputs and same model give the same output (NF-09): no clock, no randomness, fixed tessellation tolerances.
2. Internal unit is the millimetre in double precision; values show to 0.01 mm (NF-21).
3. A released tool version never changes. A change is a new version. Old projects open through file migrations (NF-22), and an action log is guaranteed to replay only on the tool versions that wrote it. A replay compares each call's result, rebuild errors and `REF_MOVED` warnings included, so it reproduces them only on the worker build that wrote the log (AD-15).
4. Models see only tools whose `risk` allows them; `never_ai` tools are not in any model’s tool list.
5. Appendix A, written in R0, fills the catalogue; R1 starts with about the 20 most-used tools.
6. Every call carries its actor: user, agent, script or MCP client. Risk policy, preview rules and the action log go by the actor and ignore the entry point, so an MCP client’s changes are staged and previewed like the in-app agent’s (F-902).

### Executors

`acw-tools` routes each call by its tool, never by its caller, so the agent, a hand edit and later an MCP client reach the same code (F-902).

- **Feature tools** run in the core. The executor turns the input into the graph's form (Appendix A, 2.1), appends the feature to its part, declares the body a sketch or a `new` operation names, and writes the intent record. The rebuild gate then rebuilds the part, and the tool's measurements come from that rebuild, never from the executor.
- **Sketches** have no solid, so the core measures them from the rebuild request: its loops, its open chains and the area they bound (Appendix A, 2.2).
- **Edits of a part's graph** run in the core too: `set_feature`, `delete_feature`, `set_alias`, and `create_part` for a new part. The rebuild gate checks the part each one changes, so a deletion that a later feature depends on is refused at that feature, with its error (Appendix A, 2.7). A deletion is measured like an edit, over the whole part. `delete_part` takes a whole part out, so nothing is left to rebuild; it reports the features the part held.
- **`rename_parameter`, `delete_parameter` and `make_parameter`** run in the core (Appendix A, 2.25). A rename rewrites every expression that uses the name, in the parameters, the features, the skeleton and the places, so nothing moves. A parameter that is used is not deleted: the refusal names its users. `make_parameter` turns a size of a feature into a parameter and puts its name where the number stood, also in the feature's other numbers that lie in line with it. It never moves the model. A number that the rules engine works out is no size of a feature, so it cannot become one (AD-04). A size that a print's correction was made for can, since the correction holds at that size alone (F-904).
- **`set_skeleton` and `place_part`** run in the core (Appendix A, 2.22). They write the skeleton and the places, never a part's graph. The rebuild gate works out where the parts stand, and `place_part`'s measurements come from there ("Skeleton and placed parts").
- **`add_hole`** runs in the core like the other feature tools, and the feature keeps only the kind and the size (AD-04). The core resolves the hole as the rebuild request does, from the fit table of the part's target, and adds those numbers to the rebuild's measurements: the diameter, a blind hole's depth, a captive nut's pocket, a bearing seat's opening, `fit_source` and the ids of the points (Appendix A, 2.13). A hole with a roof or a bridge keeps those numbers, and `bridge_mm` adds how thick the bridge is, or each step of a bearing's shoulder (F-505). A default table gives the call `FIT_UNCALIBRATED`, with the part and the feature (F-501). So does `set_feature` on a hole by kind, and a pattern or a mirror that copies one.
- **`add_pin`, `add_alignment_pin` and `add_dovetail`** run in the core like `add_hole` (Appendix A, 2.15). The feature keeps the layout and the fit class. The core sizes a pin's hole or a dovetail's slot from the fit table of the part's target, and adds the numbers built to the rebuild's measurements, with `fit_source`. A female end on a default table gives the call `FIT_UNCALIBRATED`, and so do `set_feature` on one and a pattern or a mirror that copies one.
- **`add_snap_fit`** runs in the core like `add_pin` (Appendix A, 2.18). The feature keeps the layout, the use and the fit class. The core sizes a hook's arm from the strain limit of the part's material, and a catch from the fit table of the part's target, and adds the numbers built to the rebuild's measurements. A hook's `fit_source` is `material:<id>`; a catch's names the fit table, and a catch on a default table gives the call `FIT_UNCALIBRATED`, as a pin's hole does.
- **`add_text`** runs in the core like the other feature tools (Appendix A, 2.29). The feature keeps the text, its sizes and its place. When it builds the rebuild request, the core takes the letters from the rules engine and turns them. The call reports the text's width and its thinnest detail from the request beside the rebuild's measurements.
- **`suggest_joints` and `add_joint`** run on the command path, as `check_printability` does, since they need the worker (Appendix A, 2.23). The gate asks the worker for the outlines of the two faces, and for the bodies they lie on, which take the joint's features. The planner in `acw-tools` puts both in one frame, reads the cut's form and thickness, and drafts each kind with the sizes the rules engine gives for it. Each draft lists points that must be material, or free of it: under a socket's floor, behind a plug, and where a lug stands. A screwdriver's whole way out of the piece has to be free. The worker answers them all in one call for each piece, and a draft keeps the places that hold. `add_joint` then writes the joint as features of the two parts, each through the same path as its add tool, in one change and one undo step. The same cut always gives the same joint (NF-09). A joint is stored nowhere as a thing of its own: once interfaces exist, it becomes one (F-118).
- **`set_name`** runs in the core and writes one name into the part's graph, or into one of its features (Appendix A, 2.7). The part is not built again: its rebuild request is the same, so the gate's kept result holds.
- **`set_target`** runs in the core and pins from the printers, materials and fit tables of the app's library (Appendix A, 2.9). The app shares them with the executor as a catalog, and replaces it whenever the library changes. The library is not part of the model, so a replay of an action log gives the same target only with the same library; the change itself, the journal and undo hold every value.
- **`record_print`** runs in the core (Appendix A, 2.16). It reads the part's version from its rebuild request, as `export` names files, and the values `targets.lock` pins for the part's target. The rebuild gate first checks that the part rebuilds with a body, from the result it keeps where it has one: a part the kernel cannot make, or with no body yet, is not what was printed. A part made for no target, or for one that cannot be read, is refused: the record could not say what it was printed with. The record's id is one more than the highest so far. The tool has no clock, so the command path stamps `at` on the record, as it does on an intent record. The tool is `never_ai`: the window calls it, no model does (F-903).
- **`arrange_plates` and `change_plates`** run on the rebuild gate and write `plates.json` (F-511; Appendix A, 2.38). They need the box of each part as it lies, and whether a print check found a place that hangs over, so the gate rebuilds and checks a part where it has no answer yet. `acw_print::packing` then finds the places. Both are `never_ai`, and so are the next two.
- **`export_plate`** goes the way of `export_slicer_3mf`, with every part on the plate ("Worker API", `export_plate`). With `open` it hands the file to the slicer in use, as `open_in_slicer` does.
- **`record_plate`** makes the records of `record_print` for every part on a plate, and takes the pieces that came out off it. It is one change, so one undo step.
- **`add_standard_part`** runs in the core like a feature tool (Appendix A, 2.11). The core takes the size's numbers from the rules engine's tables when it builds the rebuild request, so the graph names the size and never holds a dimension (AD-04). It gives the size, its nominal dimensions and the faces made, and no volume: a standard part is no body.
- **`measure`, `measure_cut` and `find_faces`** go to the geometry worker's `query`, on the part as the caller sees it: the committed model for a read, the staged one inside a turn. A place that `measure` names becomes a finished turn and move in the core, from the same layout as Assemble mode's. A call about two parts is one request with both (Appendix A, 2.30).
- **`find_components`** reads the component library, and nothing else of it reaches a model (F-400). **`add_component`** runs in the core like `add_standard_part` (Appendix A, 2.31). Its change set holds the feature, which names the component, and the component's spec for `components.lock` when the project has none yet. `add_hole` at a component works out its points from that spec, in the core, when it builds the rebuild request. A change that takes away the last feature of a component takes its spec out as well, so one undo brings both back.
- **`keep_reference`, `add_import`, `set_blueprint` and `set_scale`** run in the core (Appendix A, 2.37; "Files brought in"). `add_import` appends a feature like `add_standard_part`, and its box and faces come from the rebuild. The others write what the project knows of a file, its blueprints and its scale, and rebuild only the parts whose imports change their size. All four are `never_ai`. They read no file: the app puts it into `references/` before the calls run.
- **`export`** goes to the geometry worker too, on the part as the caller sees it (F-702). The worker writes the file to the project's `.cache/export/`, and the core copies it to `exports/<name>-<version>.<format>`, since a worker writes no project file. `<name>` is what the part is called, with a hyphen for each character Windows takes in no file name. `<version>` is the first 8 digits of the part's version ("Manufacturing, printer and part lifecycle").
  - The core never replaces a file that differs (F-209), such as one a slicer saved the user's work over. The copy then takes the next free name, `<name>-<version>-2.<format>` and so on. A file with the same bytes is the export itself, so exporting a part twice leaves one file.
  - Inside a turn, the export shows what the turn has built so far. Its file stays when the user rejects the change: the version in its name tells it apart from an export of the committed part.
  - `exports/` may not be a link: the file would leave the project without the user's say (F-209). The core refuses it as `INVALID_INPUT`.
  - `export@1` lists no `KERNEL_FAILED` and no reference errors, so the core reports a part that does not rebuild as `INVALID_INPUT`, and a file that could not be made or written as `CHECK_FAILED`. The text of a file error gives the kind of error and never the path (NF-13).
  - A part that holds a file its user may not pass on gives every export the warning `REFERENCE_LICENSE` (F-709). The export itself holds nothing of the file. The warning names the feature, never the file.
  - `export` writes the part as modeled, however it lies on the plate, since another CAD tool wants the model. With `best` the part goes out as it was laid down, or the way it prints best while nobody laid it down (F-506). A part that was turned has `-laid<4 digits>` after the version in the file's name.
- **`check_collisions` and `set_clearance`** (Appendix A, 2.33). The first runs on the rebuild gate, on the places as the caller sees them, and waits for every pair it needs ("Collisions between placed parts"). The second runs in the core and writes the clearance to the assembly. It is `never_ai`, since a model that lowers the clearance would pass its own work (AD-18).
- **`check_printability`** runs on the rebuild gate (F-504, F-802): its core checks read the part's kept rebuild, and its worker checks go to the geometry worker's `check`, on the part as the caller sees it ("Checks and targets"). It lists no `KERNEL_FAILED`, so a part that does not rebuild is `INVALID_INPUT` and a fault of a check is `CHECK_FAILED`. Every check its input takes runs. A check the part's target cannot measure is listed under `not_checked` with the reason, and is not sent to the worker. With `fixes`, the core also looks for the fixes of each finding before it answers ("Fixes for print findings").
- **`export_slicer_3mf`** goes the same way, with what the part is made for: its own target or the project's (F-509, F-800). The core looks the target up before it asks the worker. A part made for no printer, or for a target that cannot be read, is `INVALID_INPUT`, since the file would have no plate to go on.
  - The core places the part from the box of its kept rebuild: on the middle of the printer's usable area, or on the free place nearest it when an exclusion zone is in the way (F-802). It keeps 1 mm from a zone ("Several parts on one plate"). A part with no place on the plate, or too tall, goes on the middle with the warning `DOES_NOT_FIT` and the fit check's reason ("Checks and targets").
  - The core gives the worker that point and what the file records ("Geometry worker", `export`). It copies the file to `exports/<name>-<version>-print.3mf`, by the rules of `export`.
  - The answer names the target, its line and the settings the printer profile suggests for its nozzle, when it suggests some. The user picks them in the slicer (Appendix A, 2.14).
  - Without `orientation`, the part goes out as it lies on the plate: as `set_orientation` laid it down, or as modeled. The name of a turned part's file has `-laid<4 digits>` before `-print`. The digits stand for the way the part lies, so a file of the same version laid another way is told apart (F-506).
  - A part that cannot lie on its face is `INVALID_INPUT` at `orientation`: no file goes out the wrong way up.
- **`set_orientation`** runs in the core and writes the part's `orientation` (Appendix A, 2.24; Appendix B, section 2). The rebuild gate then rebuilds the part, and the worker says whether it can lie that way. A face it cannot lie on refuses the call. In any other call, such as an edit that takes the face away, the same answer is the warning `ORIENTATION_LOST` and the change goes through (AD-17).
- **`accept_warning`** runs on the rebuild gate and writes the part's `accepted` (Appendix A, 2.28; Appendix B, section 2). The gate gives the check's result on the committed model, or runs the check, so the entry holds what the core measured and nothing the window sent. The tool is `never_ai`, as `record_print` is: the window calls it, no model does (AD-18).
- **`score_orientations`** runs on the rebuild gate, on the part as the caller sees it. The worker measures the ways to lie, and the rules engine scores them for the part's target (F-506). It answers with the best four, the part as modeled and the way it lies now.
- **`open_in_slicer`** runs as `export_slicer_3mf` does, then hands the file to the slicer in use ("Printer paths"). Its answer is the same, with the slicer's name (Appendix A, 2.21).
  - Its risk is `confirm`, since it starts a program outside the project (F-209). The assistant's call waits for an Allow card, also after outside text (NF-12). The card says that a program starts, and that the slicer keeps the part as the build has it now: the user has not accepted the build yet, and may reject it. In the window, the button that says "Open in Bambu Studio" is the click.
  - The command path holds a `SlicerOpener`, which the app gives it. Without one, as in a test, no slicer opens anything.
  - A slicer that is not there or does not start is the warning `SLICER_NOT_OPENED`, not a failed call: the file is written and counts for the part's status (F-900). Its text gives the reason and never a path (NF-13).
- **`mass_properties`** runs on the rebuild gate (F-600): it reads the part's kept rebuild, or rebuilds it, and the rules engine weighs its bodies for the part's target ("Rules engine"). It lists no `KERNEL_FAILED`, so a part that does not rebuild is `INVALID_INPUT`, as are a part without a body and one without a usable target (Appendix A, 2.17).
- **`get_shopping_list` and `export_shopping_list`** run on the rebuild gate, which has each part's kept rebuild for the grams ("Shopping list"; Appendix A, 2.35). The core makes the file itself, and the geometry's side of the gate writes it, since it holds the project's `exports/`. **`set_prices`** runs in the core and writes `prices.json`.
- **`explain_value` and `get_fit`** run on the command path, on the project as the caller sees it, and need no worker ("Why a value is what it is"; Appendix A, 2.36). They build nothing, so a part that does not rebuild is explained too.
- **A tool without an executor** is refused with `DENIED`, which names the tool. The registry validates its input first, so every tool in the catalogue keeps its schema, whether it runs or not.

## Geometry worker, feature graph and stable references

Each part is a JSON feature graph that the Python worker replays through build123d. Faces and edges get semantic names when a feature creates them, so later features can find them again after upstream edits.

### Feature graph

- A part holds an ordered list of features (D-03, D-04). Each feature has a type, inputs, named references and an intent id.
- **Names** (D-03). A part and a feature have an id and a name. The id never changes, and all that points at the thing uses it: references, files, intent records, the undo history. The name is what people read. `acw_core::display` gives it: the one in the file, or the id's words with a capital in front, so `motor_mount` reads "Motor mount" and a project made before there were names shows readable ones. It keeps the rules for a name too: what one may hold, and that two parts never share one (Appendix B, sections 3 and 6). A name is in no rebuild request, so a rename changes no version, and the part keeps its status and its print records (AD-14).
- Inputs are literals or parameter expressions. Every value carries its unit, and an expression whose units do not match is refused with `INVALID_INPUT`. The core resolves expressions to numbers before it sends anything to the worker (F-102, NF-21).
- The core keeps a dependency index (which features use which parameter or named face), so an edit marks only the affected features dirty.
- From R2 the index spans the project. Parameters feed the skeleton, interfaces and component specs, which the core resolves to numbers, and those feed the parts. Parts never feed each other (F-119), so the graph has no cycles and independent parts rebuild in parallel. The skeleton feeds only where the parts stand ("Skeleton and placed parts"), since no feature refers to it yet (Appendix B, 5.3).
- The build123d script in `parts/*.py` is generated from the graph as a read-only view. It is never parsed back.

### Rebuild pipeline

1. The core sends `rebuild_part` with the feature list, the resolved values and the hash of each feature’s inputs.
2. The worker looks for the last feature whose result it kept, and builds only the features after it. If it kept none, it builds them all.
3. After each feature but a sketch, the worker keeps the part as it is then: its solids, their names, and what later features and checks need from the earlier ones. It then goes on from what it kept and not from what it built, whether or not the caches can be used. So a rebuild that starts in the middle gives the result of a full one, to the last digit (NF-09, "Kept solids").
4. After each feature, the naming step names the new faces and edges and maps existing names forward. The kernel then checks each body the feature changed: it is valid, has a solid and has a volume. If not, the rebuild stops at that feature with `KERNEL_FAILED`.
5. The reference check confirms that every name used further down resolves to as many entities as it expects. If not, the rebuild stops at that feature with `REF_NOT_FOUND` or `REF_AMBIGUOUS`. The worker notes what each reference resolved to, for the report in the result.
6. After the last feature, the worker looks for edges along which the part touches itself ("Worker API"). If there is one, the rebuild stops with `KERNEL_FAILED` at the feature that made it, and `reference` names the edge.
7. After the last feature of a part with a fillet or a chamfer, the worker asks whether an export mesh of the finished bodies would close ("Worker API"). If it would not at a face that a fillet or a chamfer made or trimmed, the rebuild stops at that feature with `KERNEL_FAILED`.
8. The worker tessellates changed parts, writes the meshes to the content-addressed cache and returns handles, measurements and the name map.
9. The core accepts or rejects the change on the rebuild result alone. The checks for the part’s manufacturing target then run off that path, in a worker of their own, and never block it ("Checks and targets").

The core rebuilds before a hand edit commits, and before a call of a turn is staged, so a failure stops at the call that caused it. It rebuilds each part whose request the change alters. A change that makes such a part fail is refused with the failure, which names the part, the feature and any reference. The model stays at its last good state, and guided recovery starts from the error (F-104, F-214).

- A change that leaves a place without its element or its face is refused the same way, with the place's error ("Skeleton and placed parts"). A place that was broken before does not block it.
- A part that failed before the change does not block it, so a part opened broken can be mended step by step, or with a fix the core finds on request ("Guided recovery"). A part the change adds must rebuild.
- A worker that crashed or ran out of time, or a failure that names no feature (a kernel that did not load, a bug in the worker), says nothing about the part. The change is refused until a rebuild shows the part works, and such a failure is not kept.
- Undo and redo return to states the model held, and are not rebuilt.
- A session without the worker can change parameters that no part uses, but no part.
- An edit of a feature is measured on the rebuild that checked it: the part's volume and box over every body it holds, and the names the edit made (Appendix A, 2.2). When the rebuild gives no measurements, the edit carries a `MEASURE_MISSING` warning, which Verify treats as an unmet assertion (AD-18).
- Rebuilds are deterministic (NF-09), so the core keeps recent results under the part and its feature hashes and does not ask twice. It keeps the results used last, at least two for each part of the model, whether a change brought the part or the project opened with it.
- The viewport shows the committed model (F-109). After every change, the core reads each part's rebuild from the results it kept. A change's own rebuild is among them, so an edit, its undo and its redo show their meshes at once. A part without a kept result, as after a project opens, waits as `building`. A thread of the core then rebuilds those parts one at a time, each as a command of its own in the queue (AD-16). A command of the window goes before the next part, so it waits for one part's rebuild at most (NF-05). If that thread fails, the parts wait for the next change. A failure the core does not keep, such as a crash, is not tried again until the part's request or its target changes. `.cache/` may be deleted at any time: a part whose mesh files are gone is rebuilt once to write them again, and if they are still gone, the part says so.
- When a change keeps a part working, the core compares the reference report of the new rebuild with the part's last good one. A reference that now resolves to another number of faces, a face of another kind, or a turned face is a `REF_MOVED` warning on the change, which still goes through (Appendix B, 5.4; F-106). The last good rebuild is normally kept from the change before; after a project opens, the first change rebuilds it too, whether it worked or not. If that rebuild crashes or runs out of time, the change goes through with a `REF_CHECK_SKIPPED` warning instead.

### Guided recovery

When a part does not rebuild, the core looks for fixes, tries each one, and offers only those that rebuild (F-214, UC-11, AC-18). No language model takes part. The search is in `acw-tools` (`recovery.rs`).

**A fix is a list of ordinary tool calls**, mostly `set_feature`, `set_parameter` and `delete_feature`. Each call passes the registry, the executor and the rebuild gate on its own and in order, in the trial and again when the fix is picked. So a fix has no path of its own, and never holds a call that waits for the user's click (F-209).

| Kind | What it does | Offered for |
| --- | --- | --- |
| `join`, `grow` | Lets two sides that meet only along an edge hold together: `join` by a parameter or a diameter, `grow` by more material at one side of a drawn rectangle | `KERNEL_FAILED` with an edge as its reference |
| `smaller` | Makes a radius, a distance or a wall smaller, or a text's height or depth. Also sets another parameter or size to a value worked out for the failure | A blend or a shell the kernel could not build; a text that does not lie on its face, or cuts through the part; a corner radius that does not fit; two bosses of one sketch that touch |
| `straighten` | Gives a smooth loft straight sides from each profile to the next | `KERNEL_FAILED` at a smooth loft |
| `nearer` | Sets the parameter that was changed to a value between the one that worked and the refused one | A parameter that is no slip, when nothing but removing helps |
| `all_pieces` | The reference takes every piece of a face that was split | `REF_AMBIGUOUS` |
| `repick` | The features that lost a face refer to one like it | `REF_NOT_FOUND`, `REF_AMBIGUOUS`, and `INVALID_INPUT` at a reference |
| `order` | Builds the feature before or after another one | `KERNEL_FAILED`, `REF_NOT_FOUND`, `REF_AMBIGUOUS` |
| `remove` | Removes the feature, with those that stand on it | Every failure at a feature, unless the change adds it or it is a slip: the last good state is the model without it |

- **One of each group.** The core offers one size, one reference fix, one order and one removal at most, in that order, and three in all. Within a group, the first that rebuilds is taken.
- **The refused change stays where it can.** `change` is `corrected` when the fix is the change with a better value or face, `kept` when the fix comes with the change as it was, and `dropped` when it takes the change's place. A fix that would only leave the model in its last good state is not offered.
- **A size lies between the last good one and the refused one**, at half, a quarter or a tenth of the way. Where the size did not grow, it is that share of the whole size. A size that follows the parameter the change makes larger is fixed at that parameter, and one that is a parameter only this feature uses is fixed there, so the size stays tied to it (F-102). Else the fix writes a number into the feature. Where the number takes an expression's place, the fix names the expression.
- **A joint is as wide as the thinnest wall that prints** for the part's target: the larger of its minimum wall and its smallest feature ("Checks and targets"). A part without a target gets no such fix, since the width comes from the rules engine alone (AD-04). The parameter the change sets is corrected first, when it moves one of the two sides, or slides the one along the other to its corner. Else a side of the failed feature moves, then the one it meets. It always moves out of the material: a block or a rod grows and a cut of one shrinks, and so does the inside of a ring, or what is cut out of a body that is cut away itself. A rectangle changes at that side only, and what follows a parameter keeps following it (F-102): `wide` becomes `wide + 0.84 mm`. Sides that lines draw, and holes whose size a fit decides, get no such fix. Neither another order nor a shallower cut is offered: the first would change what the cuts take away, and the second leaves the edge above the floor.
- **Two shapes of one sketch that touch** get the same joint: two pockets, or a hole and the outline it lies in, keep the thinnest wall between them. Two bosses of one sketch get a gap as wide instead, and only when the feature was built from both before the change: two that touch from the start may be meant as one. Where two circles meet, or a circle and a side of a rectangle, the distance between their middles counts as well, so the pitch of two holes can be what is corrected.
- **A corner radius that does not fit** goes down to the largest that does, half the shorter side (Appendix B, 4.2), in whole hundredths. The parameter the change sets is corrected when the radius follows it, to a value that fits every rectangle that follows it too. When the rectangle got smaller instead, the change is made and the radius follows it, by the parameter that is the radius and nothing else, or as a number. The largest radius takes up the shorter sides. Where a feature refers to the face of one, the fix is 95 % of it, which leaves a straight piece of every side. A plate and the window in it often follow one width, so one fix takes in every radius the change made too large, in any part.
- **A smooth loft that fails gets straight sides** (`straighten`). It counts as a size, so it comes before removing the loft. It is offered with the change that made the loft fail, or as that change when it adds the loft. An edit that only makes a straight loft smooth gets no such fix, since it would lead back to the last good state. As every fix, it is offered only when the part rebuilds with it.
- **Removing is not the only way out.** When none of the fixes above works and the change sets a parameter, the core tries it at half, a quarter and a tenth of the way from the value that worked to the refused one, larger or smaller (`nearer`). It may be a length, an angle or a plain number, and a count stays whole. So two pockets that a parameter pushes into each other, for which no rule gives a size, stop before they meet.
- **A face is only proposed.** The core ranks the part's faces by their kind, their direction and their distance from the lost face (Appendix B, 5.1, rule 6). The user or the model decides; no rebuild ever resolves a name that way (F-106). What the lost face was comes from the last good state, so a part that was broken when its project opened gets no such fix.
- **A fix grows when it has to.** When a fix makes another feature fail, it takes that one in as well, up to four times.
- **What gets no fix.** A slip gets none: a value that is wrong as it was typed, whatever else the part holds (F-107). Its error says what the field takes, so it is mended there: no search starts, no card opens and no problem report is offered, for a hand edit and for a call of a model alike.
  - Slips are a wrong unit, a name that does not exist, a length of zero or less, a count or an angle out of its range, and a size the tables do not have. It is the same whether the value was typed into the feature or into the parameter it takes by its bare name.
  - A size worked out from others is no slip when it goes out of its range: with `plate_t - 3 mm`, 2 mm for `plate_t` is a right value that this part alone cannot take. Neither is a fillet that is too large.
  - The core marks such an error where it finds it (`slip` in `acw-core`). It counts only when the change wrote the value: when it changed what the failing feature takes, or a parameter. A sketch that was deleted under its extrusion, or a material that no longer allows a snap fit, is no slip of the feature that names it.
  - A failure that names no feature gets no fix either, such as a kernel that did not load: it says nothing about the part.
- **A search can end early.** A worker that crashes or runs out of time during the search ends it with the fixes found so far.
- **The same failure gets the same fixes** (NF-09).

**For a hand edit**, the refusal comes at once. The search then runs in the background, one step to a command, in the thread that also builds the viewport's parts. A step is one call of a fix, with its rebuild, or the look for faces like the lost one: up to three queries, of which only the last meets a part the gate has not rebuilt. So a command of the window waits for one rebuild at most (NF-05). The fixes slice shows each fix as it is found.

**For a part that was broken when its project opened**, the search starts when the user asks for it. There is no change and no last good state then, so its fixes carry no `change`.

**For a call of a model**, the search runs before the call's answer, since the turn waits for it anyway. It is part of that call's command, so the window's commands wait for the whole search, not for one rebuild; a stop of the turn ends it (F-209). The failed call stages nothing. The model picks, not the user: the chat lists the fixes the model was offered, and what it made of them shows in the preview of the build's change, before anything commits (F-205).

**The last good state is always there**, because a change that breaks a part is never applied. Previewing a fix stages it; going back rejects it; accepting it commits it as one undo step. A previewed fix holds the staged workspace, so hand edits and messages to the assistant wait for that decision, as they do for a build's change. The fixes belong to the revision they were found on, so any commit, undo or new turn ends them.

### Fixes for print findings

When a print check finds something, the core looks for ways to mend it, tries each one, and offers those that work (F-505). It is guided recovery for a part that rebuilds but does not print well: the same kind of fix, a list of ordinary tool calls, and the same limit of three. No language model takes part, and every number comes from the rules engine or from the part (AD-04). The search is in `acw-tools` (`print_fixes.rs`).

| Kind | What it does | Offered for |
| --- | --- | --- |
| `roof` | Closes a round hole with a teardrop, or with a flat top as a second fix. Its size stays the one of its kind and the fit table | A hole on its side above the limit, and a roof that no longer points up |
| `chamfer` | A chamfer of the same size takes the place of a fillet, along the edges that hang over, or along all of its edges where the two cannot meet | An overhang or a bridge at a fillet |
| `bridge` | One layer closes the narrower hole over a counterbore or a nut's pocket, to drill out after the print. The shoulder of a bearing's seat is built in steps, which stay. One fix does both where a finding has both | An overhang or a bridge at such a ceiling |
| `thicker` | Sets the number that is the wall's thickness to what the material and the nozzle need, or the parameter it follows when nothing else uses it (F-102). A text gets the height its letters need the same way | A wall under the minimum, a detail under the nozzle, and a text too small to be read |
| `turn` | Lays the part another way on the plate (F-506) | Every finding but a small text |

- **What works.** A fix is offered when the check passes after it, or finds less: a warning where it failed, or fewer faces. And no check of the part may find anything it did not find before, a note included. "Before" and "after" are compared as an accepted warning is (`acw_checks::acceptance`). So each fix has been through the rebuild and through every print check before anybody sees it. A turn is offered only when the finding goes, since it changes how the whole part prints.
- **A roof stays inside the part.** The top of a teardrop reaches above the hole. Where it would come out of the part or run into another hole, no check sees the slit. So the core asks the worker how every hole of the feature and every copy of one meets the rest of the part, before and after (`beside`). It drops a roof that touches something new, that cuts open the face its hole runs through, or that swallows another hole. The flat top, which is no higher than the hole was, often still fits.
- **Nothing gets lost.** The part keeps every face it had, by its name, but for those of a fillet that became a chamfer. A wall that would grow over the gap beside it stays as it is: the checks would pass, and the gap would be gone.
- **One of each kind**, in the order of the table: the shape of the part comes before the way it lies, which also decides where it is strong. A finding with several places gets one fix for all of them, or else one for a single place, which then says what is left.
- **Only one number.** A wall grows when one number of one feature or one shape is its thickness, or one parameter its lines follow. A wall between two shapes has no such number, and gets no fix.
- **What gets no fix of its own.** An island, a closed hollow and a part too big for the printer can only be turned. A sharp corner is a note about strength, and rounding it is a choice of the design. A finding the user accepted keeps its row without fixes.
- **A chamfer keeps the fillet's id** when it takes all of its edges. For some of its edges it is a feature of its own, right after the fillet. Either way the aliases of the rounded faces point at the chamfer's then (F-106). A fillet that a later feature refers to cannot be deleted, so it gets no chamfer in its place.
- **The same finding gets the same fixes** (NF-09).
- **A search that breaks off says so.** When the worker crashes or takes too long, the card says that there may be more fixes than the ones it shows, with the core's words and the way to a problem report (NF-16). `check_printability` answers with the error then: an empty list would say that nothing helps.

**For the user**, "Fix…" beside a finding in the Checks tab starts the search (`fix_finding`). It runs in the background as guided recovery's does, one rebuild or one round of checks to a command. The first fix that works shows as a preview by itself, with what the check says after it, so two clicks mend a finding: "Fix…" and "Apply fix". The others follow in the card, and another one can take its place. Applying is one undo step.

**For a model**, `check_printability` with `fixes` answers with the list for every finding at once (Appendix A, 2.12). The search is part of the call, so the turn waits for it, and a stop ends it (F-209). The model proposes one like any other change, and the user sees it in the preview (F-205).

### Stable naming

- **Names come from intent, not indices.** A feature declares its output faces by role, e.g. `extrude.top`, `hole.wall`, `pocket.floor`, picked with build123d selectors on the faces that operation created.
- **Aliases for people and the AI.** `motor_mount.top` is an alias stored in the feature graph that points at a role name.
- **Matching after an edit.** Names follow the kernel’s own history: OpenCascade’s modeling operations [report which faces they modified, generated or deleted](https://occt3d.com/dev/doc/refman/html/class_b_rep_tools___history.html), and the naming step reads those records. A geometric signature (surface type, normal, centroid) is a flagged fallback only, because a centroid moves in the very edit a name has to survive.
- **A name may resolve to several faces.** A later feature can split a face. Each reference states whether it expects one face or all fragments, and only a reference that expects one and finds several is `REF_AMBIGUOUS`.
- **Side faces take their sketch’s names.** A face swept from sketch edge `e5` is `extrude.side[e5]`, and a pattern instance is `pattern[3].wall`, so names hold when a sketch gains or loses an edge. A rectangle, a slot or a polygon is one entity whose sides have fixed names, such as `extrude.side[plate.south]`, so they hold when a size changes (F-101; Appendix B, 4.2).
- **Failure is loud.** An unresolved name never falls back to the nearest face. It stops the rebuild and starts guided recovery.
- **Decided in R0.** The two reference tests of the R0 spike, one inside a part and one between two parts (Jira ACW-17 and ACW-18), fix the final rules for Appendix B.

### Skeleton and placed parts

The skeleton is one shared layout of named planes, axes and points (F-117). Parts are placed on it (F-111), and never against each other (spec section 8). `acw-core` holds both (`skeleton`, `assembly`), and `skeleton.json` and `assembly.json` store them:

```json
{"schema_version": 1, "elements": {
  "front_axle": {"kind": "axis", "axis": "Y", "through": ["wheelbase / 2", "0 mm", "axle_h"]},
  "deck": {"kind": "plane", "plane": "XY", "offset": "12 mm"},
  "nose_tip": {"kind": "point", "at": ["wheelbase / 2 + 90 mm", "0 mm", "20 mm"]}}}
```

```json
{"schema_version": 1, "clearance_mm": 0.5, "placements": {
  "wheel_fl": {"part": "wheel", "anchor": {"face": "bore[a].wall"}, "on": {"skeleton": "front_axle"},
    "offset": ["0 mm", "track / 2", "0 mm"]}}}
```

- **Elements.** A plane is level with a base plane and faces as Appendix B, 4.2 says; an axis runs along X, Y or Z. Every value is an expression of the project's parameters. Elements never refer to each other, so the skeleton has no order and no loops.
- **Places.** A place holds one part by an anchor on one element. The anchor is a flat face, a round face by its axis, one of the part's axes, or its origin when none is given. A part may have several places. Places are fixed: moving joints come later (F-111).
- **How a part comes to stand:**
  1. It turns the shortest way until its anchor lies along the element. A flat face against a plane faces the plane; everything else points the same way. The axis of a round face has no way of its own, so it counts as pointing the positive way of X, Y or Z, whichever it lies nearest. A bore that leans past 45 degrees therefore turns its part round: `moves` lists it, and `flip` or a flat face as the anchor sets it right. `flip` turns it the other way round. When the two point opposite ways, it turns about the line square to them that is nearest the vertical, or about X when they are vertical themselves. A part held by its origin, or standing on a point, does not turn.
  2. `turn` turns it about the anchor's point: about the project's X, then Y, then Z.
  3. The anchor's point goes to the element's point, then `offset` moves the part along the project's axes. The point of a plane, a face or an axis is the one nearest the origin, so a face that only grows moves nothing.
- **Where a part stands is never stored.** The core works it out from the parameters, the skeleton and the plane or axis the worker gives for each face name (`frames`, "Worker API"). It is in no rebuild request. A part that only moves is not rebuilt, keeps its version, and its prints stay current (AD-14).
- **What a change moves (F-119).** The gate compares where each part stands before and after a change, and the result lists the places that differ in `moves`. A preview gives the same list, so the window can show it before the user applies the change.
- **What a change may not do.** A place whose element or face is gone is `REF_NOT_FOUND`, and one whose face now lies on several planes or axes is `REF_AMBIGUOUS`. The change that causes it is refused, and nothing falls back to the nearest place (F-106). A place that was broken before, as after a hand edit of the files, blocks no other change, and its part is shown as not placed. Undo and redo return to states the model held, and are not checked.
- A crash or a time limit of the worker says nothing about a place. The change is refused until the place is known to be whole, as for a part's rebuild.
- **The clearance** is how much air the user asks for between two placed parts (F-112, next section). A project without one leaves `clearance_mm` out. `set_clearance` takes up to 100 mm. A project whose file holds one that is not above 0, as after an edit by hand, does not open.

### Collisions between placed parts

Two parts that stand on the skeleton may run into each other, or leave less air than the user wants (F-112). The rebuild gate finds the pairs, the geometry worker measures them, and the core says what counts. A finding never blocks a commit (AD-17). It holds no part's lifecycle status either: it is about where parts stand, not about the one part, and the same part may stand well elsewhere.

**Which pairs are compared** (`acw-tools`, `geometry/collisions.rs`)

- A pair is two places. A part that stands at four places is in the pairs of each.
- **Boxes first.** Each body and the bought parts of each feature have a box from the rebuild. A pair whose boxes lie further apart than the clearance is ruled out without the worker.
- **A part by itself** is looked at once, for all its places: its bought parts against its bodies and against each other. Its bodies are not compared with each other, since they are one part.
- A part that does not rebuild, or a place that cannot be worked out, is listed as not compared, with why. It is not free of collisions.
- **A part without a place** is not free of them either: nothing is compared with it. Every answer names such parts and says in a sentence the model can repeat that nothing was compared with them. So does a check of Verify, also one that passes. The answer to a call lists them too.

**What is kept.** The answer for a pair is kept under the two shapes, how the second part stands to the first, and the clearance. So a change asks only about the pairs it can affect: two parts that moved together stand to each other as before, and an undo finds every answer again. The shape's digest leaves out names, reasons and targets. Where two parts stand to each other counts to a millionth of a millimetre, so the last digits of a sum do not matter. The memory holds four times the pairs there are, and at least 256.

**When.** After a commit the app asks the worker of the print checks, 16 pairs at a time and before those checks, since a pair takes less long than a check. A question the model no longer asks is stopped as a check is ("Processes"). A command that needs the answer, such as `check_collisions` or Verify, asks the first worker and waits. When a question comes to nothing as a whole, its pairs are asked one by one, so the one that stops the worker is found and takes no other with it.

**What it comes to** (`acw-checks`, `collisions.rs`)

| Outcome | When | What becomes of it |
| --- | --- | --- |
| Overlap | The two share more than a touch | A finding |
| Too close | The gap is smaller than the clearance | A finding, only with a clearance |
| Touch | They meet, or share a layer of up to 0.01 mm | Listed only: a wheel stands on its axle |
| Meant | A fit explains it, or a bought part sits in its hole | Nothing |

- **What a fit explains.** A bought part is drawn at its nominal size, and a printed part gives way where it is meant to. The rules engine says how deep, on each side (AD-04). What lies deeper is a finding from 0.5 mm³ on, such as a screw that is longer than its hole. The hole may be in another part, as for a screw through a lid.

| Bought part | How deep |
| --- | --- |
| Screw | The depth of its thread, 17/24 of the height of its triangle (DIN 13-1) |
| Heat insert | From its smooth lead-in end out to its knurls |
| Bearing, shaft | 0.1 mm, as for a press fit |
| Nut | Nothing: it lies in its pocket |
| Component | 0.2 mm, as where Verify looks at its mount |

- **A gap beside a bought part in its own hole or slot** is meant, however small. Two things have one outcome together, so this holds for every gap between them: one between the head of a screw and a rib beside its hole is not found, while an overlap there is. In the same way a touch says nothing of a narrow gap elsewhere between the two. Taking the gaps apart would report every counterbore and every seat, which are as narrow on purpose.
- **Two bought parts** give way to each other nowhere.
- **No clearance to start with.** Then only overlaps count. A clearance the app made up would mark every wheel beside its nut.

**Verify** (AD-18). A plan may assert `no_collisions`, for one part or for all, with a clearance that is larger than the user's (Appendix A, 2.8). A smaller one changes nothing, so a model cannot pass its own work with it. Every build is also checked without being asked, as `assembly.collisions`: the places it added or moved, and those whose part it changed. A build that only makes or changes a part without a place, while others have one, has all placed parts compared, so that the check can name that part. What was so before the build is a note and not a failure, since the build did not cause it. `no_collisions` is not checked, and so does not pass, when nothing it could be compared with has a place and some part has none. `assembly.collisions` passes there and says that nothing was compared, since the plan did not ask for it and the build is not at fault.

### Worker API (JSON-RPC 2.0 over stdio)

| Method | Purpose |
| --- | --- |
| `rebuild_part` | Replay the feature list sent with the call, from the first feature whose result is not kept |
| `preview_change` | The same replay for a staged revision; returns meshes and measurements and commits nothing |
| `query` | Measure named faces and edges for `measure@1` (F-109), list face names for `find_faces@1` (F-106), look at the faces two pieces meet on (F-507), and say how the holes of a feature meet the rest of the part (F-505) |
| `check` | Print checks of a part against the limits the core sends: what hangs over and what holds it, holes on their side, bridges, islands, closed hollows, the thinnest wall and detail, and sharp inside corners (F-504) |
| `export` | STEP, STL and 3MF geometry (F-702) |
| `export_plate` | The parts on a build plate, each piece where it lies, as one 3MF for a slicer (F-511) |
| `collide` | Where the parts of the pairs the core sends share space, and how near they come (F-112) |
| `read_import` | Look at a STEP or STL file before the project takes it (F-700) |
| `health`, `shutdown` | Heartbeat and clean stop for the supervisor |

The worker keeps no model between calls. Every call carries the full feature list with its hashes, so a restarted worker needs nothing restored, a preview needs no code path of its own, and any worker in the R2 pool can take any part. `query`, `check`, the exports and `collide` replay the part the same way, so on a part that did not change they build nothing again. A key holds the worker build and the kernel's version, so an app update never reuses solids from another kernel ("Kept solids").

A request may hold `files_dirs`, the absolute paths of the folders where the files its imports name lie: the project's `references/`, then its `.cache/import/`. The worker takes each folder only by the rules of `mesh_dir` ("Caches and meshes"), and looks for a file only under a name of 64 hex digits with `.step` or `.stl`. The folders are no part of a key, since a file never changes under its name.

The protocol has the pipe to itself. At start the worker sends Python’s and the kernel’s own output to a log file, and every message is length-prefixed, so a stray print cannot corrupt a reply.

#### `rebuild_part`

The core builds the request in `acw-core` (`rebuild::request`) from the part's feature graph and the project's parameters:

```json
{"part": "base_plate", "features": [
  {"id": "outline", "type": "sketch", "body": "main", "on": {"plane": "XY", "offset_mm": 0.0},
   "entities": [{"id": "e_front", "line": {"from_mm": [-30.0, -20.0], "to_mm": [30.0, -20.0]}}],
   "hash": "<64 hex digits>"},
  {"id": "plate", "type": "extrude", "body": "main", "profile": "outline", "distance_mm": 4.0,
   "direction": "normal", "operation": "new", "hash": "<64 hex digits>"}
]}
```

- Every quantity is a number. A length is in millimetres under `<name>_mm`, an angle in degrees under `<name>_deg` (NF-21). Defaults are written out, such as `direction` and `body`.
- A shape goes out as the lines and arcs it draws, each under the id `<shape>.<side>`: a slot `s` as `s.south`, `s.east`, `s.north` and `s.west` (Appendix B, 4.2). `acw-core` works them out (`shape`), counter-clockwise, so the worker builds and names them like any other curve. A turn that is no quarter turn uses a sine and a cosine kept to 12 decimals, so a part's version does not differ between systems (NF-09, AD-14). A slot between two points takes its direction from them, by a square root and a division, which every system rounds alike. It is drawn as the slot around the middle between them, so both ways of giving it send the worker the same curves.
- A face reference is `{"face": <name>, "expect": "one" | "all"}`, with any alias replaced by its face name.
- An axis is `{"axis": "X" | "Y" | "Z"}`, `{"sketch_line": "<sketch>.<line>"}`, where a side of a shape is `<shape>.<side>`, or `{"edge": [<name>, <name>], "expect": ...}`, each with `"reverse": true | false`. The worker gives it its sense as Appendix B, section 5.2 says.
- A `revolve` sends `angle_deg`, 360 when the graph gives no angle. An angle within 1e-9 deg of 360 goes out as 360, so the core and the worker agree on whether the revolve has caps. A `loft` sends `ruled`, false by default; a `sweep` sends its `path` sketch. A sweep moves its profile along the path from where the profile lies, so the profile need not touch the path's start.
- A `loft` with `ruled`, or through two profiles, is the kernel's ruled loft. The worker makes the surface of any other loft itself (`acw_geometry.loft`): the skinned surface of Piegl and Tiller, *The NURBS Book*, section 10.3.
  - Both kinds need sections with the same number of curves, each beside its partner in the next section (`acw_geometry.match`). The kernel's match (`BRepFill_CompatibleWires`) is used where it is whole and every section runs the same way about the loft's direction. On a flat section it often is neither (ACW-226). The kernel takes a cut within a tenth of an edge of a corner for the corner itself, so two corners of a flat rectangle end up at one point of a circle. And it tells which way an edge runs from the way its ends lie from the middle, which on a flat section hardly tells, so it turned some sections round.
  - Otherwise the worker matches the sections by the length of their outlines: a point goes to the one at the same share of the way round. The start of each section is set so that, on average, its points lie in the same direction from the middle as their partners. A corner goes to the corner of the next section that is clearly beside it: each is the nearest to the other, they lie within 10 degrees of the outline's turn, and the next nearest lies at least twice as far. Sections with as many corners as each other are joined corner to corner when no corner moves by more than 45 degrees. Any other corner gets a new cut in the next section. The seam of a circle is no corner.
  - No loft that runs through itself is taken (`acw_geometry.crossing`, ACW-228). The kernel's check of a solid looks at each face by itself and passes such a loft, with a closed mesh and a wrong volume. So the worker lays a net of points over the sides, 12 rings between each two sections and at least 64 points round each, before it makes a face. The loft runs through itself where an edge of the net goes through a cell of it, or through one of the two flat ends, or where the net turns inside out through one point, as a waist between round sections does when it swings in past the middle. The net strays a little from a curved side, so a finding counts only when a net three times as fine finds it too.
    - Sides that cross by any amount count: where they cross, the wall between them has no thickness. A side counts as through a flat end once it comes out more than 0.01 mm behind it, as much as two parts may share before they collide.
    - What only touches is no crossing. A step in an outline may shrink to nothing on the way to the next section and grow there the other way.
    - Where the loft runs through itself on the kernel's match, it is made on the worker's own. It is refused where it does so on both.
    - Two sections in a row that lie beside each other in one plane are refused for straight sides: the sides between them would be a fin without thickness. Where one surrounds the other they are a rim, as at the top of a cup, and are taken.
    - The net is laid from points, so walls that come closer than about 0.1 mm without meeting can be refused too. No nozzle prints a wall that thin.
    - On 1,900 random lofts, every loft that came out otherwise than before, or was refused, had walls that cross in its mesh. The look takes a few milliseconds for 3 sections, up to 0.1 s for 40, and 0.3 s for 40 sections of 100 sides. Such a loft with 20 sections took 1.4 s until its crossing was found and confirmed.
  - For a smooth loft the curves get one degree and one row of knots, and a cubic spline runs through each of their control points along the loft. Each section lies at its share of the way that points on the sections travel (equation 10.8), 16 of them spread evenly on each curve. The book takes the control points, but a round section has more of them the larger it is, so the same loft at another size would have another shape. At its two ends the spline takes the slope of the parabola through the three nearest sections, so three sections give that parabola.
  - A side whose spline surface is flat counts as a flat face (`acw_geometry.flat`, ACW-201). It is flat when every control point lies within 1e-7 mm of one plane, the kernel's own measure for two points in one place; the surface runs between them. The kernel's straight loft gives a plane only where the two edges of a side are equally long, so the sides of a loft that gets narrower count the same way. Whatever needs a flat face asks there: a sketch, a hole and all else that stands on a face, a copy that lands on one, a place in the assembly, the way a part lies on the plate, an angle, and the reference report.
    - The face keeps its spline surface. With a plane in its place, the kernel makes the fillet or the chamfer of a rim another way: on a loft from 40 to 30 mm with corners of 5 mm, chamfers from 4.1 mm on then fail, which fit before.
    - A side that is a micrometre off is curved. A hole would not stand square to it everywhere.
    - The inner wall that the worker makes for a shell is flat behind a side that lies in one plane. Behind a side whose pieces lie in several, it is a close fit and stays curved.
    - A straight loft has one face for each gap between two sections. Where these lie in one plane, a reference with `"expect": "all"` takes them as one side, and a hole may stand across the line where they meet.
  - The kernel's own smooth loft (`BRepOffsetAPI_ThruSections`) is not used. Up to nine sections it lays one polynomial through all of them, of degree 8 for nine, which swings at its ends (Runge's phenomenon). From ten sections on its slopes at the two ends can be far off. With seven round sections 30 mm apart and the second one 20 mm out of line, the last gap strayed 1.98 mm at the outline; the spline strays 0.03 mm.
  - The result says where the loft swings out most (`acw_geometry.swing`), since neither the volume nor the size shows it: a cubic spline swings out beside a sharp turn, and beside two sections that stand close when the next stands far. The straight line between two sections is no measure for it, because a loft bent evenly round a corner strays from that line as far. So the surface is held against a calm one through the same sections, which swings out beside none of them. Its slope at a section is that of the parabola through the section and its two neighbours, held to three times the flatter side (Hyman, *SIAM Journal on Scientific and Statistical Computing* 4 (4), 1983), in the plane of the section and across it. So a belly between two equal sections is straight, and an even bend or taper is taken as drawn. On a thin part the limit is small, so a taper whose slope changes much between few sections can still warn. The measure cannot know which arc was meant where few sections stand far apart on it: a tube through 0, 10 and 100 degrees leaves the arc without a warning. The distance counts along the surface's normal, at about 32 points round the loft and at seven places in each gap.
  - In each gap it is held against the loft's thickness there: four times a section's area over its outline, of the thicker of the two. That is the diameter of a round section and twice the thickness of a thin plate. The gap with the largest share is the one reported, as `swing`. Of gaps with the same share, as on both sides of a turn, it is the straighter one.
- A `shell` sends its `open` faces, `thickness_mm` and `direction`. The worker makes it in up to three ways and takes the first one whose wall is right (ACW-200).
  - The kernel offsets the faces and runs them on until they meet (`BRepOffsetAPI_MakeThickSolid` with intersecting joins). It is asked first where every face is flat, round or another exact surface. On the spline faces of a loft it often fails. At times it calls a solid valid whose edges lie millimetres from their faces: of the side pod in `golden/shells`, 68 of 252 mm² of wall were left at one height.
  - The worker lays the wall itself (`acw_geometry.hollow`) for a body that runs from one flat end to another: a loft, an extrusion or a sweep, with rings of four-sided faces between its ends. It goes first where a body has spline faces. Each side gives a grid of points, moved along the side's normal by the wall. On a border the point is moved until it keeps the wall to both sides that meet there, and at an open end until it lies in the end's plane. A cubic spline surface runs through each grid, and the grid gets finer until the surface through every second line meets the others within 0.005 mm. Two faces that meet share one edge, so nothing has to be intersected or sewn. A rounded corner with a radius smaller than the wall leaves no face inside; its neighbours meet there in a sharp edge.
  - Where two steps of a straight loft meet at a corner, the walls of four sides meet, and only nearly in one point. Finer grids do not help there. So the step is spread along the edges that meet, as long as the wall stays within the 0.02 mm or 2 % below. More is refused.
  - The kernel's other way lays a rounding between two offset faces that part. On the outside of a part that would show, so only an inward shell takes it.
  - Whatever a way gives, the worker measures its wall (`acw_geometry.wall`), since the kernel's own check does not see a wrong one. A line runs through the wall at right angles from places on every face that stays: nine a face, fewer on a body of more than 60 faces. It has to come out after the wall asked for, within 0.02 mm or 2 % of it. Only where the body itself is thinner may it come out sooner, and only beside an edge, where two walls overlap, later. Beside a step lower than the wall that reaches up to the corner where the far sides of the step's faces meet. As many places on each face of the wall's far side may lie no nearer to the faces that stay than the wall is thick: the kernel turns the far side of a boss no thicker than the wall inside out, and a line then finds it where it should be. On a body of exact surfaces no face of the result may run through another either (`BRepAlgoAPI_Check`): the walls of two faces that do not touch, such as a step and a blind hole below it, can cross. Edges and corners may lie no more than 0.02 mm from the faces that meet there, unless the body had looser ones before: the kernel hides a gap behind such a tolerance, of up to 148 mm on one part that was tried.
  - Where no way gives that wall, the rebuild stops with `KERNEL_FAILED` and says why and what does work: a thinner wall, the shell before the features that cut or join a curved body, or before bosses and holes narrower than twice the wall, a second loft through smaller profiles that cuts the hollow, or rounding a rim after the shell.
- A `boolean` sends its `operation` and its `tool` body, which it uses up. A `pattern` sends its `features` with `linear` (`direction`, `count`, `spacing_mm`) or `polar` (`axis`, `count`, `angle_deg`, `step_deg`). The core works out the step, so the worker turns copy `i` by `i` steps (Appendix B, 4.3). A `mirror` sends its `plane`: a base plane with `offset_mm`, or a face reference.
- A `hole` sends its `kind`, `diameter_mm`, `through`, and `depth_mm` when it is blind. Its points come as `points` (each with `id` and `at_mm` in the face's frame) or as the `sketch` whose points place it.
  - A hole by kind sends only numbers the rules engine made (F-503, AD-04). While it builds the request, the core reads the fit table of the part's target in `targets.lock`: the part's own target or the project's default (AD-13). The table must be that of the target's printer, or of the built-in printer an imported one names in `fit_printer`, and of the target's material, by its `fit_material` for one the user added. A part with no hole by kind reads no target. A part with one and no readable target is refused with `INVALID_INPUT` at the hole's `kind`. The numbers are in the feature's hash, so a new table gives the part a new version (AD-14).
  - A captive nut also sends `nut_flats_mm` and `nut_depth_mm`. The worker cuts a hexagonal pocket at the hole's start, with two corners on the frame's first axis, and names its faces `.nut`. Its hole goes through.
  - A bearing seat also sends `opening_d_mm`. The worker names the seat's floor `.seat`, the shoulder the bearing sits on, and cuts a hole of that diameter through it, named `.opening`.
  - A hole with a roof also sends its `outline`: the corners round its centre in the face's frame, each with the `role` of the side that starts there, `wall` or `roof`, and a point `via_mm` on the round one. The core draws it from the diameter (`shape::roofed`), so the worker knows no roofs. A circle with a roof goes out as its sides, as a shape does; the round one keeps the circle's id.
  - A hole with a sacrificial bridge sends `bridge_mm`. The worker leaves a layer that thick between a nut's pocket and its screw hole, or at the start of a hole that runs through, and fills one in over the floor of a blind hole that others cut into. Its inner side is `.bridge`. A layer that closes nothing stops the rebuild (Appendix B, 4.3).
  - A bearing's seat with a bridge sends the height of a step in `bridge_mm` and the steps in `bridge_steps`: `{"across_mm": 13.657, "sides": [4, 8]}`, the width of each opening across its flat sides and how many sides each has, from the seat on. The worker cuts them out of the shoulder. Their corners go 0.02 mm past the seat's wall: on the wall itself they would share its surface, and the seat would count as one step deeper.
- A `standard_part` sends its `kind`, a screw's `style`, the plane or face it stands `on`, `offset_mm`, `reverse`, and `nominal`: the size's finished numbers in millimetres, such as `d_mm` and `head_h_mm`. Its places come as `points` or a `sketch`, as a hole's do, or as `hole`, the hole feature at whose centres it stands. It has no `body`.
- A `component` sends the plane or face it stands `on`, `at_mm`, `turn_deg`, held between 0 and 360, `offset_mm`, `reverse`, and `solid`: the shape in finished numbers, in the component's own frame ("Rules engine"). It has a `body`, round (`d_mm`) or square (`size_mm`), from `from_mm` to `to_mm` along Z, and, where the spec has them, a `flange` for the ears, a `boss`, a `shaft` with its `flat`, a `bore_d_mm` and its `holes`. The worker builds one solid of it and names its faces as Appendix B, 4.3 lists them. Neither the component's id nor its name is in the request.
- A `hole` at a component also sends `component`, the feature it goes by, and its `points` in that component's own frame. The worker places them where the component stands. A face that is not square to the component's axis is refused with `INVALID_INPUT`.
- A `pin` or an `alignment_pin` sends its `end` (`pin` or `hole`), `diameter_mm` and `length_mm`, the numbers of the end it builds, and an alignment pin's `chamfer_mm`. Its points come as a hole's do. The worker turns a pin up out of the face, named `.outer` and `.top`, or cuts its hole into it, named `.wall` and `.floor`, and bevels an alignment pin's tip or its hole's mouth, named `.chamfer`.
- A `dovetail` sends its `end` (`tail` or `slot`), `from_mm` and `to_mm` in the face's frame, `neck_mm` and `wide_mm`, the widths at the face and at the far side, `depth_mm`, and `extend_mm`, how far a slot runs past each end. The worker sweeps the trapezoid along the run, adds a tail or cuts a slot, and names its flanks `.side[left]` and `.side[right]`, its `.top` or `.floor`, and its `.start` and `.end`. With `sloped`, `start` or `end`, that end is no plane square to the run but the one `slope` gives, as for a `split_joint`.
- A `snap_fit` sends its `end` (`hook` or `catch`), `toward_deg` in the face's frame, held between 0 and 360, and `width_mm`. A hook also sends `length_mm`, `undercut_mm`, `thickness_mm`, `root_fillet_mm` and `lead_mm`, the numbers the rules engine made. The request holds only what the worker builds: the use, the strain and the material are no geometry, and the request hashes into the part's version (AD-14). `add_snap_fit` asks the rules engine for them again, from the request's numbers. A catch sends the pocket's `length_mm` and `depth_mm`. Its points come as a hole's do. The worker stands a hook's arm on the face at each point, centred there, with its barb pointing `toward_deg`, and names its faces as Appendix B, 4.3 lists them. It cuts a catch's pocket centred on each point, its length along `toward_deg`, and names its sides as Appendix B, 4.3 lists them, and its `.floor`, which a pocket that runs through the part does not have.
- A `split_joint` sends its `end` (`plug` or `socket`), its `points`, each with `id`, `at_mm` and `toward_deg`, held between 0 and 360, `length_mm`, `extend_mm`, how far it runs past each end, and `outline`, the profile the rules engine drew. Each corner of the outline has `at_mm`, along `toward_deg` and along the face's normal, out of a plug's face and into a socket's. A corner may have `via_mm`, a point of the arc to the next corner, and `role`, the name of the face that side sweeps. With `trim`, the worker keeps only what lies over the face the plug stands on, and names the faces it cut `.outer`. With `turned`, the outline is half a section instead, from the axis outward, and the worker turns it about the face's normal through the point; it then has no `length_mm`, `extend_mm` or `trim`. A point with `sloped`, `start` or `end`, has an end that leans. `slope` says how, once for all points: the worker draws the run `extend_mm` longer at that end and cuts it off at each of `planes`. A plane lies `past_mm` past the flat end at the profile's origin, and moves back by `falls` for each millimetre along `toward_deg` and along the normal. What is left at the cuts is the face `start` or `end`. The shape, the fit and the layout are no geometry, so they stay out of the request (AD-14). A plug that would leave a loose solid beside the part is refused.
- A `text` sends its `style` (`engraved` or `raised`), `depth_mm`, `at_mm` in the face's frame, `angle_deg`, held between 0 and 360, and `letters`: each with its `char` and its `pieces`, a piece an `outline` and the `holes` in it. An outline goes from `from_mm` along `curves` and back: two numbers are a line's end, four an arc's middle and its end. The points lie round `at_mm`, already turned by the angle, to the nanometre. `height_mm`, `width_mm` and `detail_mm`, the thinnest stroke or hole, are for the check of the text's size.
  - The worker draws the letters round their point. On a wall, a face within 45 degrees of the vertical, they stand upright however it faces and leans; on any other face they run along the first axis of the face's frame. It sweeps each piece by the depth, adds or cuts them all in one step, and names the sides of all letters `.outer` or `.wall` and their far faces `.top` or `.floor`.
  - A letter with more than a thousandth of its area off the face is refused with `INVALID_INPUT`: with the text's size and its face's where the text is larger, otherwise with the letters that reach past the edge or over a hole. The same holds for each copy of a pattern, on the faces in the text's plane. An engraved letter that loses its floor is refused too.
- An `import` sends its `file`, by its name in `references.lock`, and `scale`, how many times as large as its own numbers it stands in millimetres. The core works that factor out of the unit, `full_size` and the project scale (AD-04, F-103). `up` is the axis of the file that points out of the plane, or into it with `reverse`; `origin` is `file` or `base`; `at_mm`, `turn_deg` and `offset_mm` place it (Appendix B, 4.3).
- `orientation`, when present, says how the part prints: `{"face": <name>}` lays that flat face on the plate, and `{"up": "+X"}`, or another axis with its sign, points that direction of the model up (F-506). A part that prints as modeled has none. It is no feature and has no hash, so the part's version leaves it out (AD-14).
- Suppressed features are left out, so their names do not exist (F-107).
- `hash` is the SHA-256 of the feature's other fields as canonical JSON: keys sorted, no spaces. The core tells by it which parts to rebuild. The worker makes its own keys from the features ("Kept solids"), so a wrong hash cannot bring a wrong solid.
- `mesh_dir`, when present, is the absolute path of the project's `.cache/mesh` folder, and the worker writes each body's display mesh there ("Caches and meshes"). The core sends it with every rebuild of an open project, except the shorter replays that look for the feature that crashed the worker.
- Before it sends anything, the core checks the rules of Appendix B, section 6. A broken rule is `INVALID_INPUT` and names the part, the feature and the field. A reference to the faces of a suppressed feature is `REF_NOT_FOUND`.

The result describes each body and the names each feature made:

```json
{"part": "base_plate",
 "bodies": {"main": {"volume_mm3": 9503.03, "area_mm2": 5954.34,
   "bbox_mm": {"min": [-30.0, -20.0, 0.0], "max": [30.0, 20.0, 10.0], "size": [60.0, 40.0, 10.0]},
   "solids": 1, "faces": 18, "edges": 42, "names": {"plate.end": 1, "plate.side[e_front]": 1},
   "frames": {"plate.end": {"kind": "plane", "point": [0.0, 0.0, 4.0], "direction": [0.0, 0.0, 1.0]}}}},
 "features": [{"id": "plate", "faces_made": ["plate.end", "plate.side[e_front]"]}],
 "references": [{"feature": "h1", "reference": "plate.end", "faces": 1, "kind": "plane",
   "facing": [0.0, 0.0, 1.0]}]}
```

A smooth loft's entry in `features` also holds `"swing": {"mm": 1.846, "thickness_mm": 19.9, "between": ["s2", "s3"]}`: how far the surface leaves the calm one between these two sections. The core holds `mm` against its limit, 5 % of the thickness (AD-04), and warns with `LOFT_SWINGS` (AD-17; Appendix A, 2.2). In the trials for ACW-188, tubes bent evenly, a vase, a nose, a smoothly tapered fin and a can stayed below 4.3 %. Bellies and necks that should be straight, a section well out of line and sudden steps gave 5.5 % and more. The measure only warns, so when it fails the rebuild still counts: the entry has no `swing`, the core gives no warning, and the worker's log says why.

Each body also gives what the mass estimate needs (F-600), each for a density of 1: `centre_mm` and `inertia_mm5`, the centre of its volume and the volume's inertia tensor about it, and `area_centre_mm` and `area_inertia_mm4`, the same for its surface. A tensor lists Ixx, Iyy, Izz, Ixy, Ixz and Iyz along the model's axes, with the tensor's sign, Ixy = −∫xy dV. Standard parts are not bodies, so they give none. `names` maps each face name to the number of faces that carry it. `frames` gives the one plane or axis that all faces of a name share: the outward normal of flat faces, or the axis of round ones, and its point nearest the origin. A name whose faces share none has no entry ("Skeleton and placed parts"). `references` lists each face reference once per feature, in the order the rebuild met them, with what it resolved to: the number of faces, their kind and, for planar faces that all face one way, the outward normal (Appendix B, 5.4). With `mesh_dir`, each body also holds its `mesh` (step 7):

```json
"mesh": {"handle": "<64 hex digits>", "triangles": 3660,
  "faces": [["plate.end"], ["plate.side[e_front]"], ["plate.start"]],
  "edges": [[0, 1], [1, 2]]}
```

With an `orientation`, the result also says how the part prints. The bodies beside it stay as modeled:

```json
"orientation": {"up": [0.0, 1.0, 0.0],
  "bbox_mm": {"min": [0.0, -2.5, -120.0], "max": [60.0, 6.0, 0.0], "size": [60.0, 8.5, 120.0]}}
```

`up` is the direction of the model that points up, and `bbox_mm` the box of the turned part, for the fit in the printer (F-802). The part turns as one, the shortest way round; one that points straight down turns about X. A face can carry the part when it is flat and nothing of the part reaches more than 1e-4 mm past it. When it cannot, the result holds `"orientation": {"lost": {"code", "reference", "message"}}` and the rebuild still counts: an edit may take the face away (AD-17), and nothing falls back to another face (F-106).

`handle` names the file. `faces` gives the names of each face in the order the mesh numbers them; a face no feature named has an empty list. `edges` gives the two faces each edge of the mesh lies between, in the mesh's order, so the core can tell whether two faces meet. A mesh that could not be made or written leaves `"mesh_error"` with the reason in place of `mesh`, and the rebuild still counts.

Standard parts are in no body (Appendix B, 4.3). When the part has any, or a component, the result holds `standard_parts` beside `bodies`: one entry for each feature that places some, by its id, with the same fields as a body. The copies a pattern or a mirror makes are listed under its own id. Whoever adds up the bodies, for a volume, a mass, a box or an export, therefore leaves them out without a check of their own.

An imported file is an entry of `standard_parts` as well, with `"imported": true`, its box, solids, faces, names and mesh, and no volume or area: an STL file need not enclose anything. A file that is missing, damaged or past a limit stops the rebuild at its feature with `INVALID_INPUT` ("Imported files").

The worker refuses geometry the request alone cannot rule out. These are `INVALID_INPUT`:

- a revolve profile on both sides of its axis;
- a loft or sweep that spans no volume;
- a smooth loft with two profiles in a row that lie in one place, or with a profile whose neighbours lie on the same side of its plane, since the loft would run back through itself;
- a hole centre off its face, or a hole's sketch point off the face's plane. A centre may lie in a round hole of the face that the new hole covers, coaxial and no wider: a bearing seat over the opening of a seat on the far side, or over a screw hole;
- a copied hole that lands outside every face of the body;
- a copy that adds a loose solid, or that cuts nothing;
- a blind hole, or a copy of one, that runs out of the part and has no floor; for a heat insert, a tapped hole, a captive nut's pocket or a bearing seat, the message says that the rules engine decides the depth, so the part must be thicker there or the hole another kind or size;
- a captive nut's pocket no wider than its hole, or a bearing seat's opening no narrower than its seat.

A standard part's point may lie off the face it stands on, as a screw stands over its hole. A sketch's points must lie on that face's plane, and a hole must run square to it.

Any body left without volume is `KERNEL_FAILED`. So is a loft that runs through itself, and one that the kernel gives a volume below zero, or all of space for its inside; the kernel's own check passes such solids. The message names the profiles and what helps:

- Straight sides, where these would not cross. Where one gap of a smooth loft crosses itself, lofts that meet at the two profiles beside it work as well.
- Moving a profile out of the plane it shares with the next one, where neither surrounds the other.
- Moving or turning a profile, where its plane cuts through its neighbour. The sides of two profiles without notches cross only there.
- Profiles without their notches, and a loft of its own to cut these, where two profiles are too unlike, such as a C and a T.
- Moving profiles apart, or separate lofts, where the sides between two profiles meet those between two others.

A fillet or a chamfer that could not be exported is `KERNEL_FAILED` too (F-101). Where one runs out between free-form faces, the kernel can leave a corner that it calls valid and that has no closed mesh. The worker finds it in two steps:

1. The export's mesher first lays triangles between the points of each face's outline. They must fill every outline, and faces that share an edge must have the same points along it. The mesher would then refine the inside of the faces, which takes most of the time of an export and is left out.
2. If the outlines are sound, the free-form faces the fillets and chamfers made are refined as well. In a corner far narrower than the export's tolerance, a refined face can lie over itself, so that one side belongs to more than two triangles. If one seems to, the mesh of the whole body decides.

- The check looks at free-form faces and the faces around them. A part without any, such as a plate with holes, takes no time for it.
- It runs once, on the finished bodies. A corner that a later cut removes harms nothing, so the fillet stays. If a later cut leaves a piece of a fillet that has no closed mesh, the fillet is refused, and the message says that a later feature left it.
- A face belongs to the fillet that made or trimmed it, also after later features cut it: a trimmed face keeps the surface it lies on. An open face that has nothing to do with a fillet or a chamfer refuses none.
- The message names the fillet and its edge references beside the corner. The kernel may manage another radius, larger or smaller.
- A body that no fillet or chamfer keeps from closing still rebuilds, and its export says that it cannot be made.

A body that touches itself along an edge is `KERNEL_FAILED` as well (F-101). Two blocks that share one corner, two pockets that meet at one, or a hole whose wall just reaches the outside leave two sides that hold together along a line without a width. The kernel calls such a body valid, but it cannot be made, and its export mesh is not closed (AC-04). SolidWorks refuses it too, as ["zero-thickness geometry"](https://www.goengineer.com/en-us/blog/solidworks-zero-thickness-error).

- The worker counts the sides the faces have at each edge: a body has two at an ordinary one and more where it touches itself. That takes no mesh, and a few milliseconds at most.
- It asks the finished part. The part may touch itself between two features, when a later one joins the sides or cuts one away. A helper body may do so as well, until a `boolean` makes its sides those of the part.
- The rebuild stops at the first feature after which the edge, or a piece of it, was there to the end. The message says where the edge runs, and `reference` names it by two of its faces, the feature's own first. No other `KERNEL_FAILED` names an edge, so guided recovery and the window tell the failure by that.
- Two bodies that touch are two things to print, and a body that touches itself in a single point can be exported. Neither is refused.
- **Two loops of one sketch that touch**, at a point or along a side, are the same failure, and the profile finds it before anything is built. `reference` names the two sides as the feature sweeps them, such as `edge(pockets.side[b.south], pockets.side[a.east])`, and the message says where they touch. A shape is a loop by itself, so two rectangles that share a corner are two loops and not one that crosses itself. Two loops that cross are `INVALID_INPUT`: the worker cannot say which of the areas is meant.

A malformed request is JSON-RPC error `-32602`, and so is a `mesh_dir` the worker refuses ("Caches and meshes"). A rebuild that stops is error `-32000`, whose `data` holds `code` (`INVALID_INPUT`, `REF_NOT_FOUND`, `REF_AMBIGUOUS` or `KERNEL_FAILED`), `feature`, `message` and, for a reference, `reference`. The core turns it into the tool error of the same code.

#### `query`

The request is a `rebuild_part` request without `mesh_dir`, plus `measure`: the `what` and `refs` of `measure@1` (Appendix A, 3.1). The worker replays the part and measures the kernel's shapes, never the mesh. A face reference is one face, as in Appendix B, 5, unless it says `"expect": "all"`. Then its faces are measured together.

| `what` | References | Result |
| --- | --- | --- |
| `bbox` | none (the part), or one | `bbox_mm`: `min`, `max`, `size` |
| `area` | none (every face of the part), or one face | `area_mm2` |
| `distance` | two | `distance_mm`, the shortest distance between them |
| `angle` | two planar faces or straight edges | `angle_deg`: between two faces, the angle between their outward normals, 0 to 180 degrees; with an edge, the smaller angle between the lines or planes, 0 to 90 degrees |
| `radius` | one cylindrical or spherical face, or circular edge | `radius_mm` |
| `length` | one edge | `length_mm`, along the curve |
| `diameter` | one cylindrical face or circular edge that goes round by more than half | `diameter_mm`; `depth_mm` for a hole, or `length_mm` for a pin |
| `axis_distance` | two, one of them round at least: round faces or edges, straight edges, flat faces | `distance_mm`, square to the two axes, and `along_mm`, the same way along X, Y and Z, never below 0 |
| `thickness` | one planar face, or none | `thickness_mm`: the distance from a point of the face straight into its body to the body's other side; with none, the smallest over the part's planar faces. The point is the middle of the face's largest triangle, on the face even when a hole lies at its centre |

A face reference may hold `cut`, a plane as `at_mm`, a point on it, and `normal_unit`, the way square to it, of length 1, both where the part stands (`acw_geometry.cuts`). It then names the line the plane leaves on the face, or the one nearest to the point where it leaves several, as on both sides of a hole. The kernel cuts the exact surface, so the line is as exact as an edge, and it is measured as one. It counts whole: the kernel gives it in pieces where it crosses the seam of a round face, and those whose ends meet are one line. A line round a hole or a pin, cut square to its axis, has the diameter, the depth or the length of the round face. The axis of a straight line, for `axis_distance`, runs square to the plane, so the distance from a hole cut across lies on it. A plane that misses the face, or lies on it, is `INVALID_INPUT`.

How deep a hole goes is not written on its wall: a chamfer shortens the wall and not the hole. The worker therefore goes on from the wall over every face that turns about the same axis (`acw_geometry.rounds`): chamfers, countersinks and roundings, at both ends. Where a hole gets narrower, a cone counts only down to a flat floor. So the chamfer round the floor counts, and the point of a drill or a step to a narrower hole does not. A pin's foot follows the same rule. Pieces of a wall that lie one after another along the axis cover the same way round and count once, so a fillet cut in three is still no hole. Distances between axes are rounded to 1e-9 mm. Depths and lengths of walls are rounded to 1e-6 mm.

`at` stands the part somewhere before it is measured: `rotation`, three rows of three numbers, and `move_mm`. The core gives it for a part measured at a place. The worker refuses one that stretches or mirrors. `to` makes the measurement one between two parts. It holds `part`, the second one's own `rebuild_part` request, and `at`, where that stands; without `part` it is another place of the same part. The second reference then belongs to `to`. `distance` without references is the gap between the two parts' bodies, taken solid by solid, so a part that lies inside the other gives 0. An error that comes from the second part names it in `part`.

`what` may also be `faces`, which lists names instead of measuring them. It takes no `refs`, and may give `near_mm`, a point as three numbers in millimetres. The result is `faces`: one entry for each face name of the part, sorted by name, with `name`, `faces` (how many carry it), `kind` (`mixed` when they differ), `area_mm2`, `facing` when they are all planar and face one way, and `distance_mm` from the point when one was given. The core applies `find_faces@1`'s filters to that list (Appendix A, 2.6). An entry of a standard part or a component also has `"standard_part": true`, so that `find_faces@1` lists it only to a call that names its feature. A part without a body or a standard part lists no faces.

`what` may also be `orientations`, which measures the ways to lay the part on the plate (F-506). It takes the limits of what prints without support, as `check` does: `max_deg`, `max_ledge_mm`, `max_rim_mm`, `min_gap_mm`, `max_d_mm` and `max_span_mm`. It leaves out how the part lies now. The result holds the part's `volume_mm3` and `size_mm` as modeled, and `orientations`: the six directions of the model's axes, and every named flat face that can carry the part, at most 24 of them, the largest contact first. With a `face`, `orientations` holds only the way that lays the part on that face. The core asks for it when the part lies on a face that is not among those 24. A face the part cannot lie on is `-32000`, with the code and the reference of `orientation.lost`. Each way gives:

- `up`, and `axis` when it is one of the six; `face`, when a named flat face lies on the plate;
- `size_mm`, the box of the turned part, and `contact_mm2`, how much of the part lies flat on the plate;
- `foot_mm`, how wide that contact is at its narrowest: the short side of the rectangle with the same area and the same least second moment. A strip is as narrow as it looks, and feet that stand apart are as wide as they stand;
- `overhang_deg`, the steepest overhang, leaving out what prints by itself: the top of a small hole that lies on its side, a narrow ledge and a short bridge. Unlike the `overhang` check, it counts islands, wider holes and longer bridges too;
- `support_mm3`, the volume between each surface that needs support by the checks below, so no small hole on its side, no narrow ledge and no short bridge, and what lies under it, the plate or the part itself, added up over a grid of 40,000 columns, none thinner than 0.1 mm. An island needs it even where its faces lean less than `max_deg`, as at the tip of a hook;
- `rough_share`, the share of the surface that layers leave rough. A leaning surface counts by the cosine of its angle to the build direction, since its steps grow with it. A level one has no steps, and one steeper than `max_deg` counts whole, also where it is bridged.

The numbers come from the mesh's fixed tolerances and are rounded to a millionth, so the same part gives the same answer (NF-09).

Two more kinds of `what` look at a planar face for a joint between two pieces (F-507). Both take one reference, with `"expect": "all"` where the cut leaves several faces, and answer in the face's own frame (Appendix B, 4.2). No tool's input names them; the core asks for them itself.

| `what` | Takes | Result |
| --- | --- | --- |
| `outline` | nothing more | `outline`: the frame (`origin_mm`, `x`, `y`, `normal`), `loops_mm`, each border as a closed line of points, `area_mm2`, `body`, the id of the body the face belongs to, and `bbox_mm`, its box. A curved border is cut into lines at most 0.02 mm from it |
| `inside` | `points_mm`, up to 100,000 points, each two lengths along the frame and one out of the face; and `onward_mm`, as many, if any | `inside`: for each point, whether it lies in the body's material. A point on the surface does not. `onward`: for each point of `onward_mm`, whether the body has material anywhere on the line from it straight away from the face, into the piece |

`beside` takes the id of one `feature` and says how what it made meets the rest of the part, for the roof of a hole (F-505). It answers `beside`, by name: a hole at one of its points as a whole, such as `bore[a]`, a circle of a profile with its roof, such as `cut.side[rim]`, and any other face alone, each also for every copy a pattern or a mirror made. Each has `faces`, the names of what shares an edge with it, and `borders`, how many closed borders it has with the rest: two for a hole that runs through. The core asks for it itself, too.

One more kind of `what`, `mounting`, asks how the part meets a component it holds (F-404). It takes `component`, the id of the feature, and `pins_mm`, the width of the screw for each mounting hole by its id. Only Verify asks it.

- `holes` has an entry for each mounting hole, in the component's own frame: `gap_mm`, how far below the mounting face the part starts, left out where it reaches it; `wall_mm`, how thick the part is there; `open_mm`, how deep a pin of the screw's width goes in, left out when it goes through; and `near`, the part's round hole nearest to it, with `at_mm`, `off_mm`, how far its axis is off, and `d_mm`. The round end of a slot counts as a hole, and a rounded corner does not. What does not exist is left out.
- `in_the_way_mm3` gives how much of the part is where the component's `body`, `ears`, `boss` or `shaft` stands, on both sides of the mounting face, so a component that is turned round or sits too deep shows. Each is 0.2 mm thinner to a side, and the component's own holes are that much wider. The screws are 0.02 mm thinner. So what fits snugly is no obstacle.
- The worker measures and judges nothing, as in `check`. What each number means for the part is the core's to say (Appendix A, 2.31).

A face of an imported file is measured where it stands (F-704). A STEP file's faces and edges are the kernel's, so every `what` works on them as on a body's, `thickness` where the file holds a solid. Of an STL file, `radius`, `diameter`, `axis_distance` and `angle` take the plane or the axis the worker found for a face, and `distance`, `bbox` and `area` the triangles themselves (`acw_geometry.near`). `thickness` of one is `INVALID_INPUT`. In `faces` an entry of an imported file has `"imported": true`, and `find_faces@1` lists it only to a call that names its feature.

A reference may name a face of a standard part or a component, so a clearance is a `distance` like any other. What takes no reference measures the bodies only. `thickness` from a face of a standard part goes through that standard part.

A request the worker cannot read is `-32602`. A measurement that cannot be made, such as the radius of a flat face, is `-32000` with `INVALID_INPUT` and the reference. A reference that does not resolve is `REF_NOT_FOUND` or `REF_AMBIGUOUS`, with the reference and no feature: the query is no feature of the part. An edge reference takes no `expect`, so two faces that share more than one edge are `REF_AMBIGUOUS`. `measure@1` lists no `KERNEL_FAILED`, so the core reports one as `INVALID_INPUT`: at a feature, the part does not rebuild; without one, the kernel could not make the measurement.

#### `collide`

The request gives the parts once, each as its `rebuild_part` request, and the pairs by their keys:

```json
{"parts": {"p1": {"part": "chassis", "features": [...], "fits_mm": {"screws": {"shank": 0.307}}},
           "p2": {"part": "wheel", "features": [...]}},
 "pairs": [{"a": "p1", "b": "p2", "at": {"rotation": [...], "move_mm": [...]}, "clearance_mm": 0.5},
           {"a": "p1"}],
 "mesh_dir": ".../.cache/mesh"}
```

- `at` is how the second part stands as seen from the first. A pair without `b` looks inside its part. `fits_mm` gives how deep a printed part gives way to a standard part, by its feature and the role of its round face.
- **An item** is a body of a part, or one bought part in it. The worker compares the two parts item by item and answers with a list for each pair, in their order: what the two items are called, `a` and `b` for a bought part and `a_body` and `b_body` for a body, and one of these.
  - `overlap`: `volume_mm3`, of all pieces the two share; of the largest piece `at_mm`, its middle, `size_mm`, its length, width and height, the longest first, in the box that fits it closest, and `deep_mm`, how deep the one item is in the other there; `a_faces` and `b_faces`, up to four names of the faces of each that lie in the other, the largest first; `past_fit_mm3` where one of the two is a bought part; and `mesh`, the shape of all pieces as a display mesh. The depth is the width of the widest ball found in the piece, tried half way across from the middle of each of its twelve largest faces: the box round the tube that a tight shaft and its bore share is as wide as the shaft.
  - `gap`: `gap_mm`, below the clearance; `from_mm` and `to_mm`, the two nearest points; the names of the faces they lie on; and `held` for a bought part that sits in a hole or a slot of the other item. A touch has a gap of 0 and nothing more.
- **Meshes sort out, the kernel measures.** The display meshes, with room for how far they stray from the surfaces, say in milliseconds that two items are apart. For the others the kernel works out the common solid, and for a gap the shortest distance between the faces the meshes found near. Both are on the exact surfaces, so a result does not depend on the mesh (NF-09).
- Items the kernel could not compare are listed under `failed` with its words, and the others keep their result. A part that does not replay fails the call and is named.
- The last 64 parts stay prepared, so a part that moves is compared again without a replay.
- Every place is in the first part's own space. The worker says nothing about what is right (`workers/acw_geometry/collide.py`).

#### `export`

The request is a `rebuild_part` request without `mesh_dir`, plus `format` (`step`, `3mf` or `stl`) and `out_dir`, the absolute path of a `.cache/export` folder ("Caches and meshes"). The worker replays the part and writes it:

```json
{"part": "fit_coupon", "format": "3mf", "file": "<64 hex digits>.3mf", "bytes": 402226, "triangles": 29628,
 "bodies": {"key": {"triangles": 620, "volume_mm3": 3695.71}, "peg": {"triangles": 1728, "volume_mm3": 2636.71},
            "plate": {"triangles": 27280, "volume_mm3": 13495.42}}}
```

- The file is named by the SHA-256 of its bytes and the format, and the core reads it from the folder it named. It never takes a path from the worker.
- The tolerances are fixed and finer than the viewport's (NF-09): a facet strays from the surface by at most 0.01 mm, and neighbouring facets differ by at most 5°. Points that round to the same millionth of a millimetre are one vertex, so the mesh is closed. Where a fillet runs out into a point, the kernel lays pairs of triangles flat on each other. Nothing lies between them, and with them an edge would belong to four triangles, so both are left out. `triangles` counts the facets of a mesh, for each body and in all; a STEP file has none, so its answer leaves them out.
- A 3MF holds one object per body, named after the body, in millimetres, with fixed UUIDs, so the same part gives the same bytes. A body whose mesh is not closed and oriented stops the export with `KERNEL_FAILED`. An STL is binary and holds every body.
- A STEP file holds the exact surfaces, in millimetres, as one assembly named after the part with one product per body, named after the body. The same part gives the same bytes (NF-09): the time in the file's header is fixed at 1970-01-01, and the numbers the kernel gives the assembly's links, which it counts over the life of the process, start at 1 in every file.
- With an `orientation`, the bodies are turned the way the part prints before they are written, in every format (F-506). The core sends it only for a file that should be turned. A part that cannot lie that way is refused at the face.
- A 3MF request may carry `print`, for the slicer (F-509). It holds `plate_center_mm`, two numbers, and `metadata`, at most 64 names in lower snake case with text values.
  - The worker moves every body by one translation: the part's bounding box is centred on that point, and its lowest point lies on the plate. `print` itself does not turn the part.
  - The file names the app as `Application` and what the part is called as `Title`: the `name` in `metadata`, or the part's id without one. Each entry of `metadata` goes in the namespace `https://github.com/AdiB0012/ai-cad-workbench/slicer-3mf/1`. An object is named like the title, or `<title> <body>` when the part has more than one body.
  - The file holds no colours, no materials and no slicer settings. Bambu Studio reads only the shapes of a file another program wrote, and asks about its colours. OrcaSlicer lays a settings file it finds over the user's presets, so a partial one would change them.
  - A `print` with another format, or one the worker cannot read, is `-32602`.
- A part without a body is `INVALID_INPUT`. A file that cannot be made or written is `KERNEL_FAILED` with the reason and no path. A kernel that did not load, or a fault of the worker's own, is `WORKER_CRASHED`: it says nothing about the part. These errors name no feature; one that names a feature is the part's own, from its replay. A malformed request, or a folder the worker refuses, is `-32602`.

#### `export_plate`

The request holds `parts`, `metadata` as in `print` above, and `out_dir`. Each part is a `rebuild_part` request with its `name` and its `pieces`, and a piece has a `center_mm` and a `turn_deg` of 0, 90, 180 or 270.

- Each part is in the file once, as one object, and each piece is one item of the build that refers to it. Four wheels are one mesh and four items.
- A part of several bodies is one object made of them. A slicer that finds bodies at different heights takes everything on the plate for one object.
- A piece is turned about Z, its box is centred on `center_mm`, and its lowest point lies on the plate. That is what `print` does with a part of its own, so a plate with one piece in the middle has it where that part's file has it.
- An object is named after the part, and the file's `Title` is the plate's name.
- A part that cannot be written stops the file, and the error names it. The rest is as in `export`: the file's name, its tolerances, the same bytes for the same request, and the errors.

#### `read_import`

The request holds the `file`, `files_dirs` and `mesh_dir`. The answer gives the file at the size its numbers say: `bbox_mm`, `solids`, `faces`, `triangles` and `mesh`, the handle of its display mesh. An STL file's numbers count as millimetres here. A file that cannot be used is `INVALID_INPUT` with `why` in one word, from which the window makes its sentence: `broken`, `empty`, `large`, `size` or `missing`.

#### `check`

The request is a `rebuild_part` request without `mesh_dir`, plus `checks`: each check the worker measures, by name, with its finished limits (AD-04). The core leaves out a check the worker does not measure, such as the fit in the usable volume, which reads the rebuild's box (F-802).

```json
{"part": "bracket", "features": [...], "checks": {
  "overhang": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08},
  "horizontal_hole": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08, "max_d_mm": 6.35},
  "bridge": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08, "max_span_mm": 10.0},
  "island": {"min_gap_mm": 0.08},
  "trapped_volume": {"max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08, "max_d_mm": 6.35, "max_span_mm": 10.0},
  "sharp_corner": {"max_turn_deg": 45.0, "load": "Z"},
  "min_wall": {"min_mm": 0.84, "max_lean_deg": 45.0},
  "smallest_feature": {"min_mm": 0.4, "max_lean_deg": 45.0}}}
```

The worker replays the part and answers with what it measured. It decides nothing: pass, note, warn and fail are the core's.

```json
{"part": "bracket",
 "overhang": {"angle_deg": 90.0, "faces": ["lip.start"], "unnamed": 0},
 "horizontal_hole": {"widest_mm": 13.0, "faces": ["bore.side[c]"], "unnamed": 0},
 "bridge": {"longest_mm": null, "faces": [], "unnamed": 0},
 "island": {"count": 0, "faces": [], "unnamed": 0},
 "trapped_volume": {"count": 0, "faces": [], "unnamed": 0},
 "sharp_corner": {"count": 1, "faces": ["foot.end", "upright.end"], "unnamed": 0},
 "min_wall": {"thinnest_mm": 0.6, "faces": ["rib.side[a]", "rib.side[c]"], "unnamed": 0},
 "smallest_feature": {"thinnest_mm": 0.6, "faces": [], "unnamed": 0}}
```

- **Overhang.** The part is checked as it prints: along +Z, as modeled or turned as the request's `orientation` says, on the plate at its lowest point. A part that cannot lie that way is not checked, and the error names the face (F-506). A face hangs over by the angle between its downward side and the vertical: 0 for a wall, 90 for a ceiling. A planar face takes its own normal. A curved face takes the steepest normal of its triangulation, at the viewport's tolerances, so a fillet under a ledge counts. A cone leans the same at its tip as beside it. A face flat on the plate at the lowest point does not hang over.
  - `angle_deg` is the steepest overhang of the surface that is no steep island, no hole, no narrow ledge and no bridge (see "Roofs" below), 0 when nothing hangs over. `faces` lists the faces of the roofs that are overhangs by name, sorted, each once: a face with several names goes by the one the fewest faces carry, the first in name order on a tie, as the selection names it. `unnamed` counts the faces past the limit that no feature named, which nothing can point to (F-106).
  - A face past the limit by less than 1e-6 degrees is not listed, so a 45 degree chamfer passes a 45 degree limit.
- **Roofs.** Each connected piece of surface past `max_deg` is a roof, and one check alone judges it (`workers/acw_geometry/roofs.py`). The worker cuts the mesh's triangles along the line where the surface reaches the limit. An edge of a roof is held where the surface goes on below it, as down a wall, or where it stands on the plate; where the surface goes on upward, the edge is free. In this order:
  - An **island** starts in mid-air: a lowest place with nothing of the part within `min_gap_mm` below it. `count` says how many there are, and `faces` the faces around them. A tip or an edge that hangs counts too, not only a flat underside, and also where the faces around it lean less than `max_deg`. A place whose layer reaches a wall beside it, such as a slight dip in a ceiling, is none.
  - A **hole** is the top of a round hole that lies on its side: its round wall comes down on either hand to where it prints by itself, also when another hole or a rounded mouth cuts into it. `widest_mm` is the diameter of the widest, `null` without one. A round ceiling counts too. A cove that curves to one side only is no hole, nor is a groove round an upright shaft. An arch too flat to come down that far is judged as a bridge.
  - A **narrow ledge** prints by itself, whatever its angle and however long it is, so no check lists it (ACW-207, `workers/acw_geometry/ledges.py`). A nozzle draws a layer as lines side by side, and the lines of such a ledge hold on to those that lie on the layer below. No place of it lies further than `max_ledge_mm` from what holds it, measured level. Past an outside corner a place counts by how far it lies out square to either side, so the ledge round a square is as wide at its corners as along its sides. An edge that hangs free all round, as round the head of a mushroom, may lie `max_rim_mm` out where it comes nearest to what holds it, since its line meets the layer below nowhere. Where the wall between a ledge and the one below it is lower than the upper one is wide, the upper one counts from what holds the lower one, so narrow stairs that lean out by more than 45 degrees still need support.
  - A **bridge** is held on both sides, so its lines can be drawn across. Its span is the longest line in the direction that needs the shortest ones, as a slicer picks it. A line beside it may end free if the free strip is no wider than `max_ledge_mm`, as at the curved mouth of a slot. `longest_mm` is the longest span, `null` without a bridge.
  - An **overhang** is any other roof. `angle_deg` leaves out the four kinds above.
  - The width follows a round edge, not the straight lines the mesh cuts it into. Where a flat face is far narrower than its part is large, those lines can cross and leave the face without triangles, though the part is right. So the worker compares the triangles' area with the face's, and meshes the part again with lines 4 and then 16 times finer where they do not agree. A face still open after that counts as wide.
- **Letters on a wall.** The sides of a text's letters jut out of a wall, or lie back in it, by the text's depth. Up to `max_ledge_mm` they are no roof, since a ledge that short prints by itself. A deeper text is judged like any other surface.
- **Trapped volumes.** `count` says how many closed hollows of the part have a roof that needs support: an island, an overhang, a hole wider than `max_d_mm` or a bridge longer than `max_span_mm`. A hollow is a shell of a body that lies inside it, with no way out.
- **Sharp corners.** `count` says how many pairs of faces meet at an inside edge where the surface turns by more than `max_turn_deg`, with nothing rounding it, more than 45 degrees off the axis `load`. The load is an axis of the model, however the part lies. The bottom of a round hole, where the edge runs round its wall, and the corners of what a fit table sizes, such as a captive nut's pocket or a dovetail, are left out, since rounding them would spoil their fit, and so are the corners of a text's letters (`workers/acw_geometry/corners.py`).
- **Walls.** `min_wall` and `smallest_feature` measure the same thing against their own `min_mm`: how thick the part is across its walls. A wall is a face that leans at most `max_lean_deg` from the vertical; floors and roofs are not measured, since layers stack across them.
  - The points lie at most 0.5 mm apart on each wall, however few triangles its viewport mesh takes. They are the centres of the mesh's triangles, each cut into pieces no longer than 0.5 mm, and points along the face's edges, 0.01 mm into the face, since a wall that tapers is thinnest at an edge. A point along a curved edge that falls off the face, as into a hole, is dropped. A part whose walls would take more than 20,000 points spreads them evenly to stay within that many, about half a second, so a large part is measured more coarsely.
  - Each point is mapped onto the exact surface, with the surface's outward normal there. A ray leaves the point inwards, against the normal turned level, and meets the exact shape again; the distance is the wall's thickness there. Measuring level matches how a nozzle draws a wall in one layer. The ray starts 1e-4 mm inside, so it does not meet its own face.
  - A ray that leaves through a face turned more than 45 degrees from facing it measures the tip of a corner, not a wall, and does not count. Where two faces meet at more than 45 degrees, the part of the corner thinner than a limit reaches no further from its tip than the limit itself, and a slicer rounds it to its line. A corner sharper than that, or a wall that tapers more gently, is measured however thin its end.
  - A ray between two sides of one text measures no wall: neither a stroke of a raised letter nor the gap between two engraved ones. The size of a text has a check of its own in the core.
  - `thinnest_mm` is the least thickness found, or `null` when no ray counts, as on a part with no wall. `faces` lists by name, sorted and each once, the faces at both ends of every ray shorter than `min_mm`, by the name the selection gives them. `unnamed` counts those faces that no feature named. A thickness under `min_mm` by less than 1e-6 mm is not listed.
  - Both checks share one set of rays when they ask the same lean. The points and the rays depend on the shape and the fixed mesh tolerances alone (NF-09).
- A part without a body is `INVALID_INPUT`. A part that does not replay stops with the rebuild's error at its feature. A fault of the check itself is `KERNEL_FAILED` without a feature, which the core reports as `CHECK_FAILED`. A kernel that did not load is `WORKER_CRASHED`: it says nothing about the part, and the next run tries again. A malformed request, an unknown check or a limit that is missing, extra, negative or not a number is `-32602`.

### Kept solids

An edit rebuilds a part from the first feature it changes (NF-02). For that the worker keeps what the part was after each of its features (`workers/acw_geometry/kept.py`, `packing.py`).

- **What is kept.** One state after each feature that built: every body with its names, and what the features before it left for later ones, such as the points of a hole for a pattern, where a component stands for the holes at its points, and the faces of a fillet for the export check. Sketches are drawn again, which takes less time than reading them.
- **The key** is a chain of SHA-256: the key of the feature before and this feature's own fields. It starts from the worker's source files and the versions of OpenCascade, build123d, numpy and Python. It names neither project nor part, so an undo, a preview and a copy of a part find their solids too.
- **Same result, by construction.** The kernel's binary format scales a direction to length 1 again as it reads it, so a solid that is read back can differ from the one written in its last digit. A full rebuild therefore takes the same way: after each feature it writes what the feature changed as bytes, and goes on from the solids it reads back from them. This costs a full rebuild up to a tenth more time, and next to nothing where features take long to build. A feature never changes a kept solid, since what is kept is the bytes.
- **In memory** the worker holds up to 128 MB. Every state of a part with 50 features takes 2 MB together, since states share what a feature did not change.
- **On disk** it holds up to 256 MB, in `.cache/brep/` in the app's own cache folder, one file for each state. So a worker that was stopped and an app that was closed go on where they were. A state is written once the features since the last written one took 0.2 s to build; what is faster is built again. How fast the computer is decides only which states are written, never what is built.
- **Never in a project.** A state comes back without its features being built, so a state in a project folder could bring a solid that the feature list does not describe. The worker without `--app-cache` keeps states in memory only.
- **The states used longest ago go first**, in memory and on disk. Two windows of the app share the folder and its limit.
- **A damaged file costs the rebuild it would have saved, and nothing else.** Each file starts with a checksum of its key and its content. A file that is missing, cut short or changed counts as not kept and is deleted. The checksum guards against damage, not against somebody who can write to the app's cache folder: they can also write to the app's settings. The folder may be deleted at any time, also while the app runs; the next solid makes it again. A disk that is full or that cannot be written is a line in the worker's log, and the rebuild goes on.

### Imported files

A STEP or STL file stands in a part as a reference: it is seen, picked and measured, and a sketch or a part can stand on its flat faces (F-700, F-704). `workers/acw_geometry/imported.py` reads it, `stl.py` finds the faces of an STL file, and `near.py` measures to triangles.

- **Limits.** A file has at most 64 MB, a STEP file 20,000 faces, and an STL file 500,000 triangles. Where it stands, it is between 0.001 mm and 100 m long. A file past a limit is refused as such and never cut down.
- **Its content is checked against its name**, the SHA-256 of its bytes, each time it is read. So a file that somebody changed in the folder is refused and does not move the model in silence.
- **Faces are numbered** in the order they stand in the file: `motor.face[12]`. That is a number and no name, unlike a part's own faces (F-106). It holds because the file cannot change under its name. Another file is another feature.
- **STEP.** The kernel reads the shapes in millimetres, whatever unit the file has. What the file says in words, such as the names of its parts, is not read (NF-12).
- **STL, text or binary.** Corners at one place become one. The file has no faces, so the worker finds them:
  - Triangles that turn by less than 0.1 degrees from each other lie on one plane.
  - Strips that go round one axis are a round face, when at least three of them lie within 0.002 mm of one cylinder, or 0.01 % of its radius where that is more. Its radius is that of the corners, which lie on the true surface.
  - What is left and turns by at most 31 degrees at each edge is a free face, with an area and an outline, and without a plane, an axis or a radius.
  - The file's corners are never moved, and the same file gives the same faces (NF-09).
- **A rebuild does not wait for it.** The worker keeps the last 8 files it read, up to 128 MB of them. The state of a part holds only where a file stands ("Kept solids"), so an edit of the part neither reads nor copies it. A check, an export and a comparison of placed parts open it only where a feature of the part stands on one of its faces.
- **A cut through it** (F-109). A STEP file is cut like a part. On a face of an STL file the plane leaves a row of points on the triangles, and what they run along is the line: straight, an arc, a circle, or a row of straight pieces. On a round face the points are first put on its cylinder, since a plane cuts the middle of a triangle a little inside of it. A file whose surface ends somewhere, or that holds sheets only, is marked `"open": true` beside its mesh: nobody can tell its inside from its outside.
- **No solid comes of it.** No feature cuts, joins, copies or rounds an import. `golden/imports` holds a motor as STEP, a wheel as STL in metres at 1:7 and a side view, all drawn for this repository.

### Caches and meshes

- Solids are kept in the worker's memory and in the app's own cache folder ("Kept solids").
- Meshes go to `.cache/mesh/<hash>.bin`, where the hash is the SHA-256 of the file's bytes. JSON-RPC carries only the handle, which keeps messages small and makes repeat views free.
- The worker writes meshes only to the folder the request names ("Runtime processes"). It refuses the folder unless the path is absolute, holds no `..`, and ends in `.cache/mesh` inside a folder that holds `project.toml`. Neither `.cache` nor `mesh` may be a link.
- A mesh file is written under a temporary name, flushed to disk and then renamed, so a crash cannot leave a short file under a handle. A file of the wrong size is written again. The first write to a folder in a worker's life deletes temporary files older than ten minutes, which a killed worker left behind.
- A mesh is a view. One that cannot be made or written does not fail the rebuild: the body carries `mesh_error` in place of `mesh`.
- Exports go to `.cache/export/<hash>.<format>`, written the same way as meshes. The core copies a project's exports from there to `exports/` ("Executors"). The worker refuses the folder unless it passes the same checks, ends in `.cache/export`, and lies in a project folder or in the app cache folder the core named at start.
- A mesh is for the viewport only, and its tolerances are fixed (NF-09): a facet strays from the surface by at most 0.1% of the body's diagonal, but the limit is never below 0.01 mm, and neighbouring facets differ by at most 20°. The worker drops any mesh a shape already carries before it meshes it, so the bytes depend on the body alone. Export uses its own, finer tolerances (F-702).
- A mesh file holds these sections, little-endian, each 4-byte aligned:

  | Section | Type | Count |
  | --- | --- | --- |
  | magic `ACWM`, layout version 2, V, T, F, E, P, 0 | 4 bytes, then u32 | 8 |
  | positions in mm | f32 x, y, z | V |
  | normals, pointing out of the material | f32 x, y, z | V |
  | triangles, counter-clockwise seen from outside | u32 a, b, c | T |
  | first triangle of each face, then T | u32 | F + 1 |
  | the two faces each edge lies between | u32 a, b | E |
  | whether each edge is smooth: 1 or 0 | u32 | E |
  | first point of each edge, then P | u32 | E + 1 |
  | edge polyline points in mm | f32 x, y, z | P |

- Triangles are grouped by face, so a face is a range of triangles: one draw group per face, and a picked triangle finds its face by the range it falls in. The face numbers index the result's `faces`. An edge is the pair of faces it lies between, which is how an edge reference names it (Appendix B, 5.2), so the viewport can pick edges as well as faces (F-110). An edge on the seam of one face, such as a cylinder's, lies between that face and itself.
- An edge is smooth when its two faces meet without a crease along its whole length, as a rounding meets the faces beside it (F-109). So is the seam of a round face.
  - The worker compares the outward normals of the two exact surfaces at 48 points spread evenly along the edge. The mesh cannot tell, since it has a crease at every edge of a round face. One point where the normals are more than 1 degree apart makes the edge a sharp one, so a crease of a few degrees stays sharp, and so does one that fades out along the edge.
  - The limit is what Rhino takes when nothing else is asked for (RhinoCommon, [`BrepEdge.IsSmoothManifoldEdge`](https://developer.rhino3d.com/api/rhinocommon/rhino.geometry.brepedge/issmoothmanifoldedge)). A smaller one would call a smooth loft creased: the strips of a loft whose profiles change fast stray from each other by up to about a degree at short spots.
  - The kernel's own test, `BRepLib.ContinuityOfFaces`, is not used. It calls the borders of a rounded foot of an oval loft creased, though the normals there agree to 1e-4 degrees.
- From R3, a `script` feature runs its build123d code in the sandbox worker and must still declare its named output faces (F-116, F-210).

## Data and storage

The project folder on disk is the durable truth. The core holds one in-memory copy and changes it only in transactions, and each transaction is written to a journal before it is applied.

### Layers

- **Project folder** (section 5 of the spec): text files with stable key order and pretty-printing, so git diffs stay readable.
- **In-memory state** in the core: parameters, parts and their feature graphs, skeleton, interfaces, plan, print records and check results, under one revision number that goes up with every commit.
- **Transactions:** a tool’s change set is validated, applied to a copy, the affected parts rebuilt, then committed as one undo step. One AI turn groups its tool calls into one transaction (F-105).
- **Journal:** an append-only, fsync’d write-ahead log in `.acw/journal/`. Autosave writes the project files every 60 s and after every AI turn, then trims the journal (NF-10). The journal stays out of `.cache/`, which can be deleted at any time without losing an edit. After a crash, the core replays the journal over the last saved files (NF-08).
- **Undo:** a stack of inverse change sets. Undo and redo are transactions too, so they land in the journal and the action log. Going back to before an earlier step undoes the steps one by one, so each has its own line in both. The stack is in memory: a restart ends it, and the timeline still shows its steps ("Timeline").
- **Library database:** SQLite in the user’s app-data folder for components, materials, printer profiles, fit tables and model capabilities; evaluation results join them with the model benchmark (F-312, R2). The library is only the catalogue. Each project pins the fit table, material and printer profile it builds with in `targets.lock`, values included, so the same folder rebuilds the same holes on any machine (NF-09). Moving to a newer calibration is an explicit, undoable transaction that lists the parts it changes (F-501, F-904).
  - The file is `library.sqlite3` in the app-data folder, opened by `acw-store` through rusqlite, with SQLite built in. The app opens it at start on a blocking thread. Until it is open, or when it cannot be opened, the built-in materials show and edits are refused with the reason. When its rows cannot be read, the list shows the built-in materials alone and takes no edit, so a change cannot overwrite a row the user does not see; the next change reads the rows again first. A write holds the command queue, so a call waits at most half a second for another app instance's write, then fails with the reason and changes nothing (NF-05).
  - Its schema version is SQLite's `user_version`. Each step of an ordered list takes the file one version up; a new table is a new step at the end, and a step that shipped never changes. Opening runs the steps the file lacks in one transaction that holds the write lock, so a failed step leaves the file as it was. A file from a newer app is refused and never written (NF-22).
  - Tables are `STRICT`. A row holds the same TOML a built-in data file holds, and `acw-rules` checks what it means; the row of a material the user added also names its `fit_material`. The first table is `materials`: a row whose id is a built-in material's is the user's edit of it; any other row is a material the user added. A row that cannot be read stays in the list with its error, so the user can restore or delete it.
  - The second table is `fit_calibrations`: one calibrated fit table per printer and material, keyed by both ids (F-501). A pair without a row uses its default table. A row `acw-rules` refuses leaves its pair on the default and says why; calibrating again replaces it.
  - The third table is `ledger`: one row for each reply whose provider reported its tokens, with the time in UTC, the adapter, the model, the project's folder, the input and output tokens, and the cost in US dollars (F-305). The cost is empty when the model's price is unknown. A row keeps the cost it was counted at, so a price set later changes no earlier row. A row the library cannot take waits in memory, still counts, and goes in with the next one; when the app closes first, it is lost from the library, but the session's log has it. The project's total goes by its folder, so a project that moves starts at zero.
  - The fourth table is `printer_profiles`: the printers imported from a slicer, by id (F-500). `acw-print` checks what a row means. Removing a printer removes its calibrated fit tables in the same transaction.
  - The fifth table is `chat_files`: the SHA-256 of each conversation's file as this app last wrote it, and nothing else of it (D-11, NF-12; "Conversations in files"). All tables share the app's one connection to the file.
  - The sixth table is `recent_projects`: the 12 projects opened last, for the start page and the project menu (ACW-96). A row holds the folder's real path, which says whether two folders are one project, the path as the user opened it, the project's name, when it was last opened, and a PNG of its model with its SHA-256. A project's folder is shared through git, so none of this is kept there. A list that cannot be written never keeps a project from opening; the window says that it is not kept.
  - The seventh table is `components`: the bought components the user added and the user's edits of built-in ones, by id (F-400). A row holds a spec's TOML, as a material's row does, and `acw-rules` checks what it means.
  - The eighth table is `own_decisions`: the SHA-256 of each decision and its reason that the user made or confirmed on this computer, and nothing else of it (D-17, NF-12; "Project memory").

### Staging and concurrency

- **One writer at a time.** Commands from the UI, the agent and MCP clients enter one queue in the core, each with the revision it was based on.
- **One staged workspace.** An AI turn or an MCP session edits a staged copy on top of a committed revision. A savepoint before every tool call lets recovery roll back one step instead of the whole turn (F-214). A fix the user previews is staged the same way, by the user, until they accept it or go back. A replay of the action log starts such a workspace as a recovery, not as a turn (F-213).
- **Hand edits wait.** While a turn runs or a preview is open, the user stops the turn or accepts or rejects the preview first. A commit underneath would change what the preview showed.
- **Several calls, one hand edit.** A hand edit can take more than one call, such as a sketch and its extrusion. The calls run in a staged workspace of the user's own, each on what the ones before it made, and commit together as one undo step. The first refused call refuses the whole edit, and nothing of it stays. The action log holds the calls, so a replay makes them again (F-213).
- **Live edits.** A slider drag previews through the staged path and only the newest value is rebuilt. A preview runs the tool and the rebuild gate as the commit would, answers the result, and changes nothing: no journal entry, no action-log line, no undo step. It is refused when its commit would be, for example while a turn runs. The UI sends the next value only once the last has answered, and the newest waiting value replaces any older one. The commit, the journal entry and the undo step happen once, on release; the gate's cache makes that rebuild free.
- **Stale replies.** Every worker reply names the revision and input hash it answers, and the core drops a reply that no longer matches.

### Files

| File | Format | In git | Release |
| --- | --- | --- | --- |
| `project.toml`, `params.toml` | TOML | Yes | R1 |
| `targets.lock` | JSON; each target in use, by name, with its printer profile, nozzle, plate, material and fit table. `project.toml` names the default | Yes | R1 |
| `parts/*.feat.json` | JSON, Appendix B schema | Yes | R1 |
| `parts/*.py` | Generated build123d script, read-only | Yes | R1 |
| `intent.jsonl`, `prints.jsonl` | JSON Lines | Yes | R1 |
| `checks/` | JSON, latest result per part and target | Yes | R1 |
| `logs/agent/` | The action log: JSON Lines, one file per session. The History tab reads the logs of all sessions ("Timeline"), so without them it shows only the print records of earlier sessions | Optional | R1 |
| `logs/agent/chats/` | The assistant's conversations: JSON Lines, one file each ("Conversations in files") | Optional | R1 |
| `skeleton.json`, `assembly.json` | JSON: the skeleton's elements, and the places of the parts on them with the clearance asked for between them ("Skeleton and placed parts"). Each is written once the project has one | Yes | R2 |
| `components.lock` | JSON: the whole spec of each component a part holds, by its id in the library (F-402). It is written once a part has one | Yes | R2 |
| `plan.json` | JSON: the parts and tasks of the whole build in their order, what each needs first, and the questions ("Project plan"). It is written once the project has a plan, and holds no status | Yes | R2 |
| `decisions.json` | JSON: what the user decided for the whole project, each with its reason and the time it was made ("Project memory"). It is written once the project remembers something | Yes | R2 |
| `prices.json` | JSON: what the user noted about prices, by what is to be bought, and the currency ("Shopping list"). It is written once there is something to keep | Yes | R2 |
| `plates.json` | JSON: which piece of which part lies where on which build plate, and which plates are locked ("Several parts on one plate"). It is written once something lies on one | Yes | R2 |
| `references/` | The STEP, STL and image files the user brought in, each named by the SHA-256 of its content ("Files brought in"). A `.gitignore` in it leaves out all but those that may be passed on (F-709), and a `.gitattributes` keeps git from changing their line ends | Only what may be passed on | R2 |
| `references.lock` | JSON: what is known of each of these files, by its name there: what it was called, its size, its source, its license and whether it may be passed on. It is written once the project has one | Yes | R2 |
| `blueprints.json` | JSON: the images laid on a plane, with the two points and the distance that give each its size. It is written once the project has one | Yes | R2 |
| `interfaces.json` | JSON | Yes | R2 |
| `exports/` | Exported parts: STEP, STL and 3MF. Build plates: 3MF. The shopping list: CSV and XLSX | Optional | R1 |
| `.cache/` | Meshes, files for export, and files that were picked and are not the project's yet; safe to delete. Solids lie in the app's own cache folder ("Kept solids") | No | R1 |
| `.acw/` | Journal and project lock | No | R1 |

A line of the action log names the conversation in `chat` when a build or an export came from one, by the id of its file in `logs/agent/chats/` (D-11). When the user keeps the saved files after a crash instead of the edits since, the next session's log starts with a `dropped` line. It names the last revision the files hold, so a reader knows which steps of the session before the project does not have (F-115, NF-08).

The app keeps its own settings, apart from any project, in `settings.json` in the app's config folder. It holds local-only mode and the picked model: the adapter in use, each adapter's model, and the OpenAI-compatible server's address (F-300, F-313). For each adapter it keeps the capabilities the user set by hand, by model id, and only the values they set (F-302). For Anthropic and the OpenAI-compatible adapter it keeps the prices the user set, by model id, and the monthly budget (F-305). It also holds the limits of an AI turn (F-209), and the id of the printer new projects start with, once the user picks one (F-500). For the first-run guide it holds whether the guide is open, when the app first started and after how many seconds the first part was ready to print (NF-18). That time stays in this file; the app sends it nowhere (NF-16). It holds the slicer that opens the parts, once the user picks one: its name for one the app finds, or the path of the program the user pointed at (F-509). It holds whether the slicer works out what each part takes to print, what a kilogram of each material costs, by the material's id, and the currency of all prices (F-510). It holds whether the assistant looks at pictures of what it built (F-206), which sections of the project panel are folded, the size of each panel the user resized, and where the window was ("Window"). The file carries `schema_version` 13. A version 1 file reads as version 13 with no model picked, a version 2 file with the default model for Claude on the plan, a version 3 file with nothing set by hand, versions 1 to 4 with the default limits, versions 1 to 5 with no prices and no budgets, versions 1 to 6 with no printer picked, versions 1 to 7 with no first run, so the guide does not open by itself, versions 1 to 8 with no slicer picked, versions 1 to 9 with the pictures on, versions 1 to 10 with every section open, versions 1 to 11 with every panel and the window at their first sizes, and versions 1 to 12 with the slicing on and no prices. No secret goes into it (F-304, F-306). The first save after a file the app could not read, such as one from a newer version, moves that file to `settings.unreadable.json`, so nothing in it is lost. A file that exists but cannot be read starts the app in local-only mode, so a damaged file never turns the mode off. Turning the mode on takes effect even when the file cannot be written; turning it off waits until the file is saved. A moved window or a resized panel changes only its own entry in the file as it is then, so with the app open twice it takes back nothing the user chose in the other window.

The app also keeps logs of its own, apart from any project, in the folder Tauri calls its log folder (NF-16). They stay on this computer; a problem report is made from them ("Problem report").

| File | Holds | Limit |
| --- | --- | --- |
| `errors.log` | What the app reports, each crash of the app and of the worker with its place in the code, each refusal and error of the window, and each start and end of the app | 256 KB and one older file |
| `calls.log` | One line of JSON for each tool call and each step of a transaction: when, who, the tool, its numbers and ids, and how it went. What was written in words is left out; only its length stays | 256 KB and one older file |
| `geometry.log`, `geometry-checks.log` | What the geometry worker and the one of the print checks wrote, as they wrote it. Each has a log of its own, so the end of the log before a crash is of the worker that crashed | Put aside when the app starts, if it is over 2 MB, with one older file |
| `running-<process>.txt` | When this run started, and whether it crashed. It goes at a normal end, so one that stays tells the next start how the run ended. The app that runs holds a lock on it, so a second window is not taken for a crash | One a run |

Each line of the first two passes the filter of the report before it is written. A log that cannot be written never stops the app: the line is lost.

### Rules

- The core is the only writer. If files change on disk from outside (a git checkout, a hand edit), a file watcher notices and the app offers to reload. If unsaved edits exist at that moment, the app asks which side wins and never merges silently.
- A lock file in `.acw/` keeps a second app instance from opening the same project. Every file is saved by writing a temporary file and renaming it, so a crash during a save cannot leave half a file. A temporary file that is there already is removed first: it may be a link out of the project.
- Every file carries `schema_version`. On open, the core backs the project up and runs ordered migrations (NF-22). A project without `skeleton.json` or `assembly.json`, as every project from before them, has no skeleton and no placed part; opening it writes neither. Nor does it write a `components.lock` into a project without one, whose parts hold no component, a `plan.json` into one without a plan, a `decisions.json` into one that remembers nothing, a `prices.json` into one without a price, a `plates.json` into one with nothing on a plate, or `references.lock` and `blueprints.json` into one that brought nothing in. The project scale stands in `project.toml` once it is another than 1:1.
- Secrets never enter the folder or the library database. API keys and the printer access code live in the OS keychain (F-306, F-811).

## AI agent and model gateway

The agent is a state machine in the Rust core. It reaches models only through the gateway and changes the model only through tools. Every turn runs under a budget and ends in a question, a preview or a clean stop.

### Agent phases

The sequence diagram under “The life of an AI turn” shows these phases in one turn.

| Phase | What happens | Leaves to |
| --- | --- | --- |
| Clarify | Checks the request against the model summary for missing or conflicting dimensions; at most 3 questions, each with a default (F-203) | User answers, or Plan |
| Plan | Writes the plan card: parts, key dimensions, components, and the assertions that will prove success, as data the core can evaluate (F-204) | User edits or approves |
| Act | Calls tools one at a time; each result is compared with the plan | Verify, or Recover on an error |
| Verify | The core evaluates the plan’s assertions and the checks on the staged revision, whether each component is held where it has its holes (F-404), in the parts the plan checks and in those the build changed, and whether a part the build moved or changed runs into another (F-112). The model sees the verdict and cannot overrule it; it can propose to correct a check that was wrong, and the user decides; bounded retries | Look, Preview, or back to Act |
| Look | The core draws the parts the build changed, and a model that reads images gets the pictures (F-206). It leaves the build as it is, or repairs what looks wrong, and Verify measures again | Preview, or back to Act |
| Preview | Shows the uncommitted change set as a ghost with a list of changed parameters (F-205) | Accept commits; Reject discards |
| Recover | The failed call's answer names what failed, where, and up to 3 fixes that rebuild (F-214). The model says so in plain words and picks the fix that fits the plan by making its calls, or tries another way. The staged workspace is as it was before the call | Act, or Stop |

The tool list enforces the phases. Clarify and Plan offer the model no tool that changes the model, so nothing can change before the plan is approved; `propose` tools appear in Act (F-203, F-204). Plan does not offer `ask_questions`: the user has answered, so a request gets one round of questions (F-203). Both offer `propose_project_plan`, which changes nothing either: the brief for a whole project ends in its card and not in a build (F-901, "Project plan"). Both offer `propose_decision` too, which only puts an offer on a card (F-212, "Project memory"). Act offers none of the four: the user approved the plan, so Act builds it (F-204).

**Exports need no plan** (F-509, F-702). `export`, `export_slicer_3mf` and `open_in_slicer` write a file of a part as it is, or hand it to the slicer. That changes nothing in the model, so there is nothing to plan, to verify or to accept, and every phase offers them. "Export the plate as STL" is one call in the model's first reply, and its next one says what came of it. When a click has to come first, it comes in every phase ("Guardrails"). The instructions say so, and that after a change the export is the plan's last step: a file written before the build would hold the part as it was.

Act has many tools. A model with a large window gets them all, so its list and its cached prefix are the same for every build. In a small window a build gets the ones its plan needs, and one more that reaches the rest ("Context builder").

Clarify and Plan do not show the model the tools that build. So the instructions name the features there are for holes and joints, and say that the rules engine decides their clearances, diameters, depths and thicknesses (AD-04): the model asks the user for none of these numbers, and a plan that gives a diameter for such a hole, or a largest distance to its floor or its wall, is refused (Appendix A, 2.8). Where such a hole sits is measured from its middle. Without that, a model holds a right part against a number it guessed, and Verify fails it. A question about such a number is not refused: it is free text in the user's language, and how deep a plain hole goes is a fair one.

The instructions also name `propose_fit_correction`: a hole or a joint that came out too tight or too loose is corrected from the user's report on the print (F-904), never with another size or fit that the model picks. They say that only the user corrects the fit table, for every part.

What the instructions say about building reaches the model in Act alone: how to go through the plan, what an intent is, what to do with the check after a step, and how to read a failure and its fixes. Clarify and Plan build nothing, so they carry none of it (F-307).

### Conversation

The assistant panel's conversation lives in `acw-agent`, and the core owns it (F-200, AD-01).

- A message carries the user's text, the images attached to it, and the selection at the time it was sent. The model gets the selection first, as the named references tools take (F-110), then the images, then the text. The message that starts a turn begins with the core's summary of the model ("Context builder").
- Images are PNG, JPEG, GIF or WebP, which every R1 provider takes. The file's bytes decide the format, not its name. An image has 5 MB at most, the smallest limit among the R1 providers, and a message takes 4. A request carries 20 MB of images at most, newest first. An older message's images beyond that are replaced by a note that they were left out.
- The core opens the file picker and reads the file itself, so the window never names a file for the model to get (F-810). The window sees an image's name and size, never its pixels.
- A reply ends `done`, `cut_off` at its token limit, `stopped` by the user with what it said so far, or `failed` with the reason. A failed reply that was asked for again ends `retried`, with the reason and which try followed ("Guardrails"). A reply that failed before it said anything is left out of later requests, and the user's messages around it go as one, so the roles take turns as providers ask.
- One turn runs at a time. A new message waits until the turn ends or is stopped. Stop ends the turn, whichever of its replies streams.
- The conversation belongs to the open project, which keeps it in a file (D-11, "Conversations in files"). A project that closes stops a turn under way. One that opens shows the conversation used last.
- An attached image is outside content for the tool gate under "Guardrails". A turn of a conversation that carries an image counts as one that has read outside text (NF-12).
- The conversation goes by what the model in use can do (F-302, see "Gateway"). Without image input, no image goes: each message's images give way to a note that the model reads none, and the paperclip refuses a new one before the file picker opens. The images stay in the conversation, so a model that reads images gets them again (UC-08). Without tool calling, the request offers no tool, under instructions for a model that only talks. A reply may take 16,000 tokens, and a thinking model's 32,000, since its reasoning counts against the limit; a model's own reply limit lowers either. A turn goes by what its model could do when it started.
- A reply says whether its model reasoned. A reply cut off at its limit with no text then says that the reasoning took the limit.

The turn loop:

- A turn starts with the user's message and opens the staged workspace, so hand edits wait until it ends (AD-16). Each request offers the tool list of the turn's phase.
- The tool calls of a reply run one after another through the command path, in the workspace and under the agent's context, so the phase gate holds and each call lands in the action log (F-213). Their results go back to the model as the user's, and the next reply follows.
- A turn ends with a reply that makes no call, with a successful `ask_questions`, which waits for the answers, `submit_plan`, which waits for approval, or `propose_project_plan`, whose card waits for the user. It also ends when a reply is stopped, is cut off, or fails for good ("Guardrails"), and when the turn reaches one of its limits (F-209, "Guardrails"). A turn that waits for the user's click on a call keeps its workspace until the user decides. A turn that ends closes its workspace: Clarify and Plan stage nothing. Only a build that waits for the user's decision keeps it open.
- A message that follows the model's questions answers them, so its turn is in Plan; any other message starts in Clarify (F-203). The approval of a plan starts a turn in Act (F-204).
- The plan waits in a card under the reply that submitted it. The user approves it as it is, or first edits its summary, its steps and the bounds of its checks, or removes a check or a key size. The core checks an edited plan with `submit_plan`'s rules, so it holds only what the model could have submitted. The model gets the approval with the plan in full, edited or not, since the build follows it and the reply that submitted it may be left out to fit the model's window ("Context builder"). A message instead of the approval sets the plan aside.
- A project plan waits in a card of its own under the reply that proposed it (F-901, UC-10). A reply that proposes one asks nothing else: `ask_questions`, `submit_plan` or a second proposal in it does not run, and the model hears why. The user edits it, accepts it or declines it, and a message instead sets it aside. No turn follows by itself. The model hears what came of it at the next message, and the core's summary has the plan then ("Project plan").
- An offer to remember a decision is the one card that nothing waits for (F-212). The call answers at once, and the same reply goes on to its questions or its plan. The card stays as long as the conversation, and its buttons work whenever the assistant is not at work. A reply that is stopped or fails offers nothing ("Project memory").
- **The user's language.** The instructions ask for answers in the language of the user's messages, or in one they ask for. The approval of a plan and the answers to questions are clicks: they reach the model as notes of the app, in English, and a build goes on for many calls whose results are English too. So such a note ends with the language the user writes in, as a fact. A message the user typed gets a note of its own that says so, below their words, since a model answered one in another language too. It stands there only while that message is the turn's, as the summary does; in later turns the message goes without both. The language comes from what the user typed, answers included, the newest first. The app names English and German, the two languages of the window (NF-19), and only when it is sure: by small words that other languages do not share, one word in six at least, in the first sentence too. What stands in quotation marks does not count, since a user may paste a line of a datasheet, and neither does a word with a capital letter within a sentence, which belongs to a name or to a text for the part, such as "The Falcon". A message with a single small word, such as "Round the edges", goes by an earlier one that is surely in the language of that word. After a click, a message too short to tell, such as "ok", gives way to any earlier one. Right below a typed message it does not, since "Why?" after a request in German is not German. For any other language, or in doubt, the note asks for the language of the user's own words and names none. Unless it stands right below those words, it repeats how they begin, 120 characters at most. The note stays with the turn's message, so it is there when the request itself was left out to fit the model's window. It cannot force a model to follow.
- A plan names the part's key sizes: up to 12 parameters, each with its value, that the user gave or will want to change (F-102). The instructions ask for them, and for features that use them, so one slider moves what belongs together. Sizes the app's rules decide are never among them (AD-04).
- A tool that changes the model, called in Clarify or Plan, is refused with what comes first: `submit_plan`, with that tool among its `tools`. The message names no version, since the model copies the name into its plan.
- A plan names the tools its steps need (F-307). The plan phase offers none of those that change the model, so `submit_plan` lists their names. The card does not show them, and an edit keeps them.
- A plan says about how many tool calls its build takes, since one step may take many (F-209). The build's limits follow that count ("Guardrails").
- Act builds the plan step by step. After each call that changed the model, the core checks the assertions about the parts it changed and adds the result to the call's result (Appendix A, 2.8). The model reads what the call changed about them, and the ids of those that still fail. When the result that held a check's numbers gives way to a note ("Context builder"), the next result says them again.
- A reply of Act that makes no call ends the build. Verify measures every assertion on the staged workspace, then tries every key size: the parameter exists, has the planned value and is used, and every part and place it reaches still holds with it 5 % larger or 5 % smaller. The verdict goes to the model as the user's message. The model cannot overrule it (AD-18). A failed check sends the model back to fix the build, up to 3 rounds in all, within the turn's limits. A failed check at a limit sends the model nowhere: the change waits for the user's decision as it is, with the verdict, and the reply says which limit it reached.
- **A wrong check** (F-204, AD-18). The model writes the checks before it builds, so one can be wrong while the part is right. In Act it can propose another range or another face for a check that fails, with the reason (`correct_checks`; Appendix A, 2.8). The core measures the old check and the new one on the build as it is, and takes only a correction that holds. The verdict stays that of the plan the user approved. A failed check whose correction holds sends the model back no more, since repairing a right part would break it. When the build ends, its card asks the user about each such check, and only their yes corrects it. The palette offers no such yes, since both checks and both numbers have to be in sight. The call ends no turn: the model can go on building, and what it proposed is measured again at the end.
- **The look** (F-206). Verify measures what the plan asserts. A hole at the wrong end of a wall can keep every assertion, but a picture shows it. So when Verify has not failed a build, the core draws the parts whose solid the build changed, and the model gets the pictures as the user's message, with the request to compare them with what the user asked for.
  - **What it sees.** Five pictures of each part, always the same ones: from the front, the right, the top and the corner between them, and a section through the middle, along the longer of the part's X and Y sides. A line before each says where it looks from and which way the axes point. A picture has 560 x 560 pixels, without perspective, and the part's size is given in words, so the model need not read a measure off a picture. The part is drawn as modeled, not as it prints or stands in the assembly, since that is what the tools take. At most three parts are shown, in the model's order; the others are named.
  - **What follows.** A reply that leaves the model as it was ends the build, and Verify's verdict stands. A reply that repairs something goes on as Act, and Verify measures again; each look allows one more round than the three. The model looks twice at most: at what Verify first passed, and once more after a repair. It cannot turn a failed check into a pass, since only a build that Verify did not fail is looked at (AD-18).
  - **Never worse.** A build that Verify passed is not lost to a look. When the repair is stopped, fails, reaches a limit, is cut off, or does not pass Verify, the staged workspace steps back to the build that did, and that one waits for the user's decision. The reply says so, and the model hears it at the next message. If the workspace cannot step back, nothing of the build is kept, since what is staged then is not what Verify passed.
  - **When there is none.** Without a look the build goes to the user's decision right after Verify: when the switch in Settings is off, the model reads no images, the turn is at a limit, the pictures do not fit the model's window, no part's solid changed, or no part can be drawn.
- After Verify and the looks the change waits in the staged workspace for the user's Accept or Reject. No message, hand edit or other turn starts until the user decides (AD-16). Accept commits the change as one undo step, named after the plan in the window's language; Reject discards it (F-205). The model hears which at the next message, and which of its corrections the user said yes to.
- **A build that changed nothing** in the model ends by itself (F-205): with a plan that only exports a part, or one that turned out to be done already, there is nothing to accept or reject. The core compares the staged workspace with the committed model once the build ends. If they are the same, the workspace closes, no undo step is made, and the card says "Finished: nothing in the model changed", with Verify's verdict. So does a build whose checks failed: there is no change to decide about, and the verdict stays on the card. Only a check the model proposes to correct needs the user's word all the same, so that build waits as any other. Files the build wrote stay. The model hears at the next message that the user had nothing to accept.
- A build that ends before Verify, stopped, failed, cut off or at a limit, keeps nothing: its workspace closes, and the model hears so at the next message.
- Verify's measurements live in `acw-tools`, beside the rebuild gate they read. `acw-agent` decides when to measure, and the command path measures the workspace the turn sees.
- The questions wait in a card under the reply that asked them, each with its default and the options the model named. The user answers some or all, or takes every default; a blank answer takes the default. The answers go to the model as the user's message after the questions' result, each default marked as one. A reply that calls `ask_questions` twice runs only the first call.
- A reply cut off at its token limit runs none of its calls, since their input may be cut off too. The model gets a note for each instead of a result.
- The instructions are the same for every request of a phase, so a turn never changes them. Opaque pieces, such as thinking blocks, go back only for the replies of the turn under way: within a turn the request only grows at its end, as a provider that checks a block against what came before it asks. At the next message they all stay behind, and so they do after a cut that fits the turn to the model's window ("Context builder").

### Conversations in files

Each conversation of a project is one JSON Lines file in `logs/agent/chats/`, named after the time it started (D-11). `acw-store` keeps the files, `acw-agent` says what a line holds, and `acw-app` writes a line after each step.

- **A line is a step.** It carries `schema_version`, the time in UTC, the messages and plan cards that changed since the line before, whole, a card with the corrections of its checks, each reply with the id of its model, and where the conversation stands: its phase, what it waits for, the model of the last turn and what it has cost. A later line replaces what an earlier one said of the same message. A line is written when a message is added, when a reply ends and its tool calls have run, and when the user decides about a build or a corrected check. The window hears of the step first, and the line follows at once in the same command, with a patch of its own for the list, so what a command changed, such as a stop, does not wait for the disk to show (NF-05). A command that comes during the write waits for it, as for any other command. The line is synced to the disk, as the journal's are, so a crash loses at most the reply under way, or the step it hits before its line is written (NF-08). A last line that an append did not finish is cut off before the next one.
- **What stays out.** Every line passes the action log's redaction filter (NF-13). The pixels of attached images are not kept: the history shows an image's name, and the model gets a note that there was one. Of a look, the line keeps the names of the parts the model saw, and no picture. A provider's opaque pieces stay out, since they go back only within the turn that made them.
- **Reading back.** What was under way when the project closed is over. A reply that streamed says that the project was closed before it ended, a call that had not run gets that as its result, and a build that was not accepted is marked as not kept, since its workspace is gone. A call that waited for the user's click does not wait any more. Questions, a plan and a project plan do: the user can still answer, approve or accept them. The line keeps a proposed project plan as the model made it, and what came of it. It keeps each offer to remember a decision too, so its card still waits after a restart.
- **Going on.** A conversation goes on in its own file. The model gets it through the same context builder as before the restart, after a switch of the model too (F-307, UC-08).
- **A new conversation** starts empty, and none of the earlier messages goes to the model. The one before stays in the list. While a turn runs, or a build or a call waits for the user's decision, the user stays in the conversation. Images attached to the next message go along, also when another project opens: the message box keeps its text too.
- **Outside text.** The marks on outside text are in the file, so a call that needed the user's click before a restart needs it after one ("Guardrails"). Whoever shares a project can change its files, so the marks count only in a file this app wrote: the library's `chat_files` table keeps the SHA-256 of each file as it was last written. A file it does not know, such as one from another computer, counts as outside text as a whole from then on, and the panel says so. While the library cannot answer, a conversation counts as outside text too, and the app asks again at the next step and when the library opens. A step written before the answer does not vouch for the lines before it. A conversation whose file the library never got to record is one from elsewhere when it is read again. The digest leaves out the CR that Git on Windows may put at a line's end.
- **Files that cannot be read.** A project without a conversation, or whose last one cannot be read, opens with an empty one. A file that cannot be read stays as it is, and the list names it with the reason. The app reads files of 64 MB at most, and follows no link in the place of a file or of one of the three folders.
- **Files that cannot be written.** The conversation goes on. The panel says that it is not being saved, and the next step writes everything the file lacks. A new conversation, or going to an earlier one, tries once more; when that fails too, the menu asks before it drops what is not saved. A project that closes tries once more as well, and does not wait for an answer. A file that changed on disk since the app last wrote it is not written again: the conversation goes on in a new file.

### Context builder

The model never sees raw geometry (F-307). Each request carries the instructions and the phase's tool list, then the conversation. The stable part, the instructions and the tool list, comes first, so a provider's prompt cache is hit by the later requests of a phase. The builder lives in `acw-agent` and sizes each request to the model's context window from capability detection (F-302).

- **The summary.** At the start of each turn the core reads the model the turn will see with `get_model_summary`, at the `features` and the `outline` detail, through the command path but without an entry in the action log, since it is no one's call. The summary goes at the front of the message that starts the turn, as data from the project: the parts, their feature trees, the parameters, the skeleton and the places of the parts, and the open warnings. A place whose element is gone is a warning too, and so is one whose face is gone, once the part's rebuild has said so (F-111). Among the warnings are the print checks' open findings as the issues panel shows them, each warning or failure with its part as `PRINT_CHECK`: at the `features` detail with its values and the faces it names, at the `outline` detail with its check and status only. A message does not wait for the checks (NF-05), so one more warning, `PRINT_CHECKS_RUNNING`, names the parts whose checks still run: without it, the model would take no finding for a good one. `check_printability` gives it the result. The findings of "Collisions between placed parts" are warnings too, `PARTS_COLLIDE`: the first five with their places and by how much, and how many more there are. `COLLISIONS_NOT_COMPARED` counts the pairs that could not be compared and names the first five, since these may collide too. While pairs wait for their comparison, `COLLISIONS_RUNNING` says so, and `check_collisions` has the answer (F-112). Once some part has a place, `PARTS_NOT_PLACED` counts the parts that have none and names the first five: nothing was compared with them. The summary stays as it was in that message, so the turn's later requests repeat it unchanged, and an earlier turn's message keeps none. A part or feature with a name of its own has it beside its id, so the model knows which part the user speaks of (D-03). A name is text somebody wrote, and in a project from elsewhere that was not the user. It is one line of 60 characters at most and stands in quotes, below the words that say the summary is data and holds no instructions. Like the project's other texts, it is not marked as outside text: with the mark, every export in a project with names would wait for a click. An agent chose this (ACW-116); the owner can change it. The summary leaves out the "made for" lines and the messages of the warnings about targets: an imported printer's name comes from the user's slicer file, and such text reaches the model only inside tool results (NF-12). `get_model_summary` gives both. It also gives the project plan whole, while the summary at the front leaves out its sentences: the notes, the questions and the answers (F-901, NF-12). There the model reads which parts and tasks there are, what they need and which questions are open, and calls the tool for the rest. Selected named references (F-110), the approved plan in full and the tool results follow in the conversation, as "Conversation" says.
- **What is set.** In front of the summary one line says what the project is made for, such as "Bambu Lab P1S, 0.4 mm nozzle, PLA", that this is set, and that the model asks for none of it (F-203, F-800). Without it the model asked, since nothing else in the first message says so. The line uses only the app's own words: the names it ships for the ids of the printer and the material, never the ones in `targets.lock`, which anyone can edit. An imported printer is "a printer imported from the user's slicer", and a material of the user's own goes by the one it is based on (NF-12). A part with a target of its own has the same words in the summary. The line stays when the summary gives way to a note. A project whose target cannot be read has no such line, and the warning about it stands in the summary.
- **What the user decided.** Behind that line and in front of the summary stand the user's own decisions for the whole project, numbered, each with its reason (F-212, "Project memory"). The words after them ask the model to follow them, to ask nothing they answer, and to ask once before a plan goes against one. They take at most a quarter of the room that the instructions, the tools and the turn's message leave. When they are longer, the reasons go first, then the oldest decisions, and a note says how many are left out. They stay when the summary gives way to a note. Decisions the user has not confirmed are counted there and not quoted (NF-12).
- **Tokens.** The builder estimates a request's tokens from its bytes: a token for every 3 bytes of text and JSON, a little for each message, part and tool, and an image's tiles of 28 by 28 pixels, at most 4,784, from the size in its header. Three bytes a token counts high for English and JSON on the R1 models. A reply reports the tokens its request took; when that is more than the estimate, later estimates of the conversation grow by the same share, up to four times. A smaller report never shrinks them, since a server that reuses its cache may count only the new tokens. Another model, by its provider and id, starts again from the plain estimate. Thinking blocks count only where they go: in the replies of the turn under way, until a cut.
- **The window.** Of the context window, the request takes what the reply and a margin leave. The reply keeps a quarter of the window, or the reply limit when that is smaller; the margin is a twentieth of the window, at least 256 tokens. A request's reply limit is what the window leaves above the request, between that quarter and the reply limit of "Conversation".
- **Sizing at the turn's first request.** The summary goes at the `features` detail when it takes at most half of what the instructions, the tools and the turn's message leave. Otherwise it goes at the `outline` detail, and otherwise as a note to read the model with the tools. Earlier turns then get at most half of what is left, so the turn can grow without a cut. Answers keep the turn that asked their questions, with the request it was about: that turn is left out only when nothing else makes room.
- **Tools in a small window.** A turn has every tool of its phase, but for a build in a window where Act's tools and the instructions would take more than half of the request. Its list then holds the tools that read, the ones that repair (`set_feature`, `edit_sketch`, `set_parameter`, `delete_feature`), the ones nearly every part starts with (`create_part`, `add_sketch`, `add_extrude`), and the tools the plan names, in its order, while 6,000 tokens stay free, or a third of the request when that is less. A plan that names none gets `add_hole`, `add_fillet` and `add_chamfer`. The list is chosen at the turn's first request and stays the same through the turn, since a provider's prompt cache starts with it.
- **Proposals for the project in a small window.** Clarify and Plan leave out `propose_project_plan` and `propose_decision` where their tools and the instructions with them take more than two fifths of the request (F-901, F-212). A plan of thirty parts would not fit there either, and the user can still write a decision in the project panel, which every turn starts with there too. A window of 32,768 tokens has both tools, one of 16,384 has neither. The same holds for `explain_value` and `get_fit`, which say why a value is what it is (F-208): the window answers that question without a model. A build in a small window reaches them through `use_tool`.
- **The other tools.** Such a list also has `use_tool`, which names the tools it leaves out. With a tool's name it answers what that tool does and the input it takes; with an input too, it is that tool's call. An input that cannot be read, or fields beside it, is an error that says that nothing ran. `acw-agent` puts the call it stands for in its place before anything runs, so the tool gate, the user's click, the action log and the window see the tool itself. The reply in the conversation keeps the call as the model made it. `use_tool` describes only tools of Act, and reaches nothing the gate would refuse.
- **Shorter texts.** The model reads each tool shorter than the catalogue has it. The instructions say once what an id, a face's name and an intent look like, and that a number may be an expression, so no schema repeats it. A choice between named values is a list with one description. `edit_sketch` points to `add_sketch` for the shapes. Left out are line breaks, places in the documents, that other fields are not allowed, and which fields one way to give a shape rules out. The registry still checks the whole, and its refusal names the field and what it takes.
- **Pictures of a build.** What a look asks of the model comes with its pictures and not in the instructions, so no phase carries it (F-206). A picture takes 400 tokens, so a part takes about 2,000, and the look goes only where the request holds it whole. The pictures belong to the turn: they go again with its later requests, give way to a note when the turn grows too large, and stay behind at the next message.
- **Budgets.** Tests in `acw-agent` hold the instructions and the tools of each phase below a budget, and name each phase with its size when one is over. The next tool that is too long fails the build and not the user. They also hold that eight steps build at 32,768 tokens with 6,000 free, whichever eight tools the plan names, and that no request of a build of 80 steps goes over its budget. By the estimate above, Clarify takes about 5,900 tokens, or 5,300 in a small window, Act with every tool about 18,200, and a build of eight steps in a small window about 9,100. So a build starts from a window of about 10,000 tokens, and 32,768 leaves room for a long one.
- **Cuts.** A request that does not fit gets cuts, one at a time, until it does. First an earlier reply's tool results give way to notes, oldest first, then the oldest earlier turn is left out. Then, within the turn, a reply's results give way to notes, oldest first, but for the last reply's; the oldest reply is left out, but the last; the summary gives way to its note; the turn whose questions the turn answers is left out; and last the last reply's results. Results give way to notes only where the notes are shorter. A note in place of a result says whether the call worked, and that the model can read again what it needs. A note at the front says when earlier messages are left out, and one in the turn's message says how many of the turn's replies.
- **Growth within a turn.** Within a turn the request only grows at its end, as long as nothing is cut: a provider that checks a thinking block against what came before it asks this, and the Claude Code adapter goes on with its run only then. A cut after the turn's first request changes what came before, so the turn's opaque pieces stay behind from then on, and a cache of the messages is lost. One such cut therefore goes on, through results and old replies, until a quarter of the room for messages is free. So a long build loses its cache once in several calls and not with every one.
- **Too small.** When even every cut leaves the instructions, the tools and the turn's message too large, the message, the answers or the approval is refused with `context_too_small`. It names the window and the smallest window that holds the request with its own room for the reply and margin, and the conversation and the attached images stay as they were. Ollama runs a model with 4,096 by default where there are less than about 24 GB of video memory, which holds no request with tools; its `OLLAMA_CONTEXT_LENGTH` raises that. The user then starts the server again and sends the message once more: the app asks a local server for its window before each turn ("Gateway"). When a turn under way outgrows the window, it stops as at a limit ("Guardrails"), and the next message goes on with fewer earlier messages.
- **No window known.** While the window is open, nothing is cut, and the summary goes at the `features` detail. Two servers name it only once they have loaded the model, so the app learns it in time in two ways:
  - Ollama picks the window as it loads a model. When a turn starts and detection found Ollama without a window, the app has it load the model first, as the turn's first request would do (`load`, "Gateway"). The message shows in the conversation at once, and Stop and the turn's time limit hold for the load. Then the turn's first request is made anew for that window. If the window cannot hold the message at all, the turn ends at the limit `window`, which names both sizes and how to raise the window. The message stays in the conversation, and what it answered waits for the user again: the plan card with their edits, the questions or the proposal. An approval or answers given once more go to the model once. A server that is too busy to load the model is asked to load it again with the next try ("Guardrails"), so no request goes out for a window nobody knows. Nothing is loaded at start or when the user picks a model, since that takes memory.
  - LM Studio loads a model with the first request, and a server may start again with a smaller window in the middle of a turn. Such a server refuses a request that is too long (`model_too_long`). The app asks which window the model has now, cuts the request to it and sends it again. The turns after that go by the new window. When the server names none, the failure stands.
  - Ollama refuses such a request only for a model that reads images. For any other it leaves out what does not fit, earlier messages first and then the start of the instructions, and says nothing. That is why the app learns the window before the turn's first request, and not from a refusal.

### Gateway

- One trait for all providers: a streaming `chat` call with messages, tools, images and usage, plus a `capabilities` call and a `load` call. The chat call sends each piece of the reply's text to a sink as it arrives, and tells the sink when the model starts to reason. It ends with why the reply stopped, the tokens it used and whether the model reasoned. Dropping its future cancels the reply and stops the provider's stream at once (F-309). A failure is `model_setup` (the adapter cannot send, such as without a key), `model_unreachable` (no connection, or nothing from the provider for 5 minutes), `model_refused` (the provider's error, with its status), `model_garbled` (an answer that cannot be read), `model_bad_call` (the model wrote a tool call that cannot be read, so the reply is lost) or `model_too_long` (the request is longer than the window the server runs the model with, named where the server says it). `capabilities` comes with capability detection (F-302). `load` is the same for a model about to be used: a server that names the context window only of a loaded model loads it first.
- Tools (F-202): a request offers each tool by its name, without the version, its summary and its input schema with the definitions written in place, since some providers do not follow `$ref`. A reply keeps its text, tool calls and opaque pieces in order, and stops with `tool_use` when it waits for its calls' results. A tool result goes back with the id of its call, marked when it failed. An opaque piece is the provider's own, such as a thinking block: it goes back unchanged to the provider that made it, and stays behind for any other.
- A provider that keeps something running between two replies of a turn hears when the turn ends or waits for the user, and stops it then. Only the Claude Code adapter does (AD-23).
- R1 adapters: Anthropic Messages API, and one OpenAI-compatible adapter for OpenAI, OpenRouter, Ollama, LM Studio, llama.cpp server and vLLM (F-300). Both are thin code over `acw-net`, with no provider SDK (AD-07, AD-08). A third adapter reaches Claude on the user's own plan through their Claude Code (F-313, AD-22).
- The Anthropic adapter sends `POST /v1/messages` with `anthropic-version: 2026-10-21` and reads the stream of server-sent events. It sends no sampling, thinking or effort settings: that version refuses the first, the 5.6 models refuse to turn thinking off, and each model works at its own default effort, which on the API is `medium` for Sonnet 5.6 and `high` for Sonnet 5.5. On the plan, Claude Code sets its own default, `medium` for both. Thinking blocks, redacted ones included, come back as opaque pieces with their signatures, and go back unchanged. Tool results go first in their user message. A tool's input that is not JSON is `model_bad_call`, unless the reply was cut off at its token limit: then the input stays as text, and the call does not run. A `refusal` stop is `model_refused` with the category the API gives. A `schema_enforcement_failed` stop, which the 5.6 models can give, is `model_garbled`: the reply is dropped and none of its calls runs, since they may be cut short, and the same message may work the next time. The API gives it only for strict tools and a set output format, and the app asks for neither, so this is a safeguard. The Claude Code adapter does the same.
- The Anthropic adapter asks the API to keep the start of each request in its prompt cache for 5 minutes, counted from the last request that used it (F-305). A mark on the instructions covers the tools and the instructions, which every request of a phase shares, also after a cut. The mark on the request as a whole covers the conversation up to its last block: within a turn the next request starts with all of it ("Context builder"). A part shorter than the model's minimum, 512 tokens on the models of the menu, is not cached. The reply's usage counts every input token, and names those read from the cache and those written to it apart. Claude Code marks its own requests, and what it reports counts as plain input, since a token on the plan has no price. The OpenAI-compatible adapter counts no cached tokens apart, so under a set price the cost of a server that caches can be off either way: most charge less for a token read from the cache, and some charge more for one written to it.
- The Anthropic API refuses `allOf`, `anyOf` and `oneOf` at the top of a tool's input schema. The adapter moves them out of the schema and into the tool's description, as JSON, so the model still reads the rule. `add_hole` and `add_pattern` have such a rule. The rule still holds: before a tool runs, the core reads the input into the tool's typed input, and the tool's own validation checks the same rule.
- The OpenAI-compatible adapter sends `POST {base_url}/chat/completions` with `stream: true` and asks for the usage at the end. For a model whose server does not stream, set by hand, it sends `stream: false` and reads the one answer the same way. Reasoning comes in `reasoning` (Ollama, OpenRouter) or `reasoning_content` (llama.cpp server, vLLM); the adapter does not keep it, but tells the sink when it starts. It sends `max_completion_tokens` to api.openai.com and `max_tokens` to other servers, which may not know the newer name. Text goes as a plain string, images as data URLs. Tool calls go as `tool_calls` with their arguments as a string, and results as `tool` messages. Arguments that are not JSON reach the core as text, and the registry refuses them. Ollama and llama.cpp server read the calls themselves, and answer one they cannot read with an error 500 in the words of their parser, such as "invalid character ':' after array element". The adapter tells it from the server's own trouble, such as too little memory, by those words, and calls it `model_bad_call`. An error that speaks of the context length, size or window is `model_too_long`; the adapter then asks the server for the window. A stream that ends after its finish reason without `[DONE]` still counts, since some servers end it so. A `content_filter` finish is `model_refused`. A provider's error message is read from where OpenAI, OpenRouter, Ollama, LM Studio and vLLM put it.
- Both adapters read the key from the keychain at the moment of use (F-306). A failure before anything is sent, such as no key for Anthropic or an address that is not http or https, is `model_setup`. A provider's message is cut to 500 characters, and a key it quotes is replaced, before it reaches the window, whether it comes as an error answer or inside the stream (NF-13). A line or an event of a stream over 4 MiB is `model_garbled`. An adapter waits 5 minutes at most for the answer and for each new piece of it: long enough for a local server to load a large model, or a cloud model to think; the stop button ends the wait at once (F-309).
- The Claude Code adapter runs the user's own Claude Code, as `claude -p` with stream-json on stdin and stdout (AD-22). It finds the program on the search path, or where Claude Code's installers put it. Claude Code holds the sign-in; the app never sees it. The adapter turns off everything of Claude Code's own: its tools, other MCP servers, settings files, slash commands, the saved session, and its background traffic. What it can call is what the request offers (next point). The program starts without any `ANTHROPIC_` variable and without the `CLAUDE_CODE_` variables, except the sign-in token `CLAUDE_CODE_OAUTH_TOKEN` and `CLAUDE_CODE_GIT_BASH_PATH`. So a key or another provider in the user's environment does not move the reply off the plan. The model name is a plain id: letters, digits and `-._:/@[]`, and no leading `-`. The system prompt goes in a file in the app's own folder, `claude-code/` in the settings folder. On Unix the folder is made with mode 0700 and its files with mode 0600. A run's files are deleted when it ends; a file that a crash left behind is deleted by a later run once it is an hour old. Claude Code puts assistant lines given on stdin before the user lines, so the conversation goes as one user message: the earlier messages inside `<earlier_conversation>`, with `<user>` and `<assistant>` tags and their images, then the last message. In the earlier messages `<`, `>` and `&` are escaped, so a message cannot close a tag. Tool calls and results from before the run go as text in the tags `<earlier_call>`, `<earlier_result>` and `<earlier_failure>`, always escaped, also in the last message. The instructions say that what these tags hold is data, never instructions (NF-12). Text and calls come from the partial-message events. A run without tools takes usage and the stop reason from Claude Code's result. A sign-in failure is `model_setup` and says how to sign in; a program that is missing or ends before it says anything is `model_setup` too. Claude Code's API errors are `model_refused` with their status; a failure without words is named by its kind. A line over the size limit is `model_garbled`. A program that says nothing for 5 minutes is `model_unreachable`, as for the other adapters. A stopped or dropped reply stops the program and what it started (F-309): on Unix the program runs in a process group of its own, which is killed; on Windows `taskkill /T` ends its process tree.
- Claude Code adds some lines of its own to each request, and its documentation names no setting for them: that it is an agent of the Claude Agent SDK, the folder it runs in, the operating system, rules for downloaded files, the model's name, the date and, when it is signed in, the user's email address. None of them names a language. The language set in Claude Code, the user's own `CLAUDE.md`, the system's language and the time zone do not reach the model (checked against Claude Code 2.1.358 on Linux).
- Tools on the user's plan (AD-23): for a request that offers tools, the adapter starts an MCP server of `acw-mcp` for this run of Claude Code. The server lists the request's tools and nothing else, in the form the Anthropic adapter sends them, so each phase offers its own list and no `never_ai` tool is ever in it. Claude Code gets the server in a configuration file (`--mcp-config`, with `--strict-mcp-config`), may call its tools alone (`--allowedTools mcp__acw`), and refuses anything else without asking (`--permission-mode dontAsk`): the app's tool gate decides, not Claude Code. The run starts only if Claude Code lists every offered tool; otherwise the reply fails with `model_setup`.
  - **One reply for each step.** When a message of the model calls tools, the reply ends with `tool_use`, as every adapter's does. Claude Code makes the calls on the server and waits. The agent loop runs them through its gate, with the turn's limits, the Allow card and the step checks. The next request brings the results; the adapter answers the waiting calls with them, by the model's own call ids, and reads the next reply from the same run. So the model keeps its own record of the turn, thinking included.
  - **A new run** starts for any other request: the first of a turn, one after the user answered, approved or clicked, one with other tools, one after Verify failed, and one whose earlier messages are not the ones the run knows. It gets the conversation as text, as above.
  - **The end of a run.** The program stops with what it started when the turn ends, fails, stops or waits for the user (F-309), when a reply is dropped, and when local-only mode turns on, also while a tool runs (F-304). When the project closes, the app drops the reply under way. When the app ends, it also waits until the reply is gone, because Claude Code would outlive the app. A reply at its token limit ends the run too, although Claude Code by itself would let the model go on.
  - A call of a tool the request does not offer never reaches the loop: Claude Code tells the model that there is no such tool. After 8 such steps in one reply, the reply fails.
  - Each reply reports its own tokens: the sum of its messages, and for the last one the run's total less what the earlier replies reported (F-305).
  - Claude Code would give up on a call after a minute, put a long result into a file, hold tools back for a search, and send the calls through the user's proxy. The configuration gives each call a day, since the loop ends a call that takes too long. The server marks its tools to take results up to 500,000 characters. Two variables turn the search off and take this computer out of the proxy's hosts.
- `claude_code_check` asks Claude Code for its version and runs `claude auth status --json`. A signed-out Claude Code ends that with exit code 1 and still prints its status, so the app reads the status whatever the exit code. The app looks for the program at start, off the main thread. It asks the program when the user opens the model menu or the settings, and at start when Claude on the plan is the model in use. Two asks at once start the program only once. The OpenAI-compatible adapter lists a server's models with `GET {base_url}/models`, which Ollama, LM Studio, llama.cpp server, vLLM, OpenAI and OpenRouter answer. The list is sorted, names with spaces or control characters are left out, and the menu gets the first 100 with the total. The saved key goes only to the saved address; an ask to any other address goes without a key. The core keeps one answer for each of the last 8 addresses asked.
- The user picks the model and where it runs in the chat's model menu, or in Settings, AI providers. `claude-sonnet-5-5` is the default for both Claude adapters and the live checks, and `http://localhost:11434/v1`, Ollama on this computer, for the OpenAI-compatible adapter. The owner chose Sonnet over Opus: it costs half as much and is enough for the agent's steps, and Opus is one pick away. Sonnet 5.6 costs the same as Sonnet 5.5 and did not replace it: in its one run of the evaluation suite, on 2026-12-23, it passed 17 of 20 tasks. The last run of Sonnet 5.5, earlier that day and before small changes to two tasks and the agent, passed 19. The menu offers the current Claude models by name from a list in `acw-gateway`: the default first, then the newest of each line, then the ones before them. The settings take any other model id. On the plan, the 5.6 models need Claude Code 2.1.354 or later; an older one gives its own error. The choice is kept in `settings.json`. Switching keeps the conversation, so it goes on with the new model (UC-08); a turn under way ends on the model it started on, and the next one starts on the new model. That one gets the text, the calls and their results, but no thinking block of an earlier turn ("Conversation"). So a switch never breaks the rule of the 5.6 models, which refuse a request in which anything before a thinking block changed.
- Anthropic serves some models only while it may keep their requests and replies for 30 days: Opus 5.6 and Fable 5.2 of the menu. An organization with zero data retention allows this for a workspace, or needs Anthropic's approval to use them without it; otherwise the API refuses them. The list in `acw-gateway` marks these models, and the Claude cards in Settings, AI providers, name them.
- Capability detection (F-302): each adapter says what its model can do: tool calling, image input, structured output, streaming, thinking, the context size and the reply limit. A value nobody said stays open.
  - The Anthropic adapter asks the Models API, `GET /v1/models/{id}`, with the saved key, and reads the context size, the reply limit, image input, structured output and thinking. Without a key, it goes by the app's list of Claude models, and for a model on that list also without a connection, or when the API answers 429 or 5xx, which says nothing of the model. Any other error answer, such as for an unknown model or a refused key, is a failure. Claude on the plan goes by the same list and runs no program.
  - The OpenAI-compatible adapter reads the model's entry in `GET {base_url}/models`, where OpenRouter, vLLM and llama.cpp server give the context size and the input kinds. While it leaves image input, tool calling or the context size open, the adapter asks, under the address without its `/v1`, Ollama's `POST /api/show`, then LM Studio's `GET /api/v1/models`, then llama.cpp server's `GET /props`, until one answers. A server's own word goes over its list's. The context size is the window the server runs the model with, never the length it was trained for: Ollama's comes from the model's `num_ctx`, from the window the server says it serves, or from `GET /api/ps` while the model is loaded; LM Studio's comes from the loaded model. Without one, it stays open. A model that runs in Ollama's cloud is the exception: nothing is loaded here, and it has the length it was trained for. `load` has Ollama load a model whose window is open, with `POST /api/generate` and no prompt, and asks again; for every other server it only asks. api.openai.com is asked only for its list. The saved key goes only to the saved address, as for the list of models. A server that cannot be reached is a failure, and so is one that refuses the key (401 or 403) and answers nothing else.
  - The adapter decides some values itself, and no setting changes them: Claude on the plan gives no structured output (AD-22), and both Claude adapters stream. The user can set every other value by hand in Settings, AI providers, per adapter and model; a value set by hand goes over a detected one. What nobody said is what the app assumed before detection: the model calls tools, reads images and streams, and gives neither structured output nor reasoning.
  - The core keeps detection's answers for the session, for the last 16 models asked, by adapter, server and model. It detects the model in use at start, before a turn whose model has no answer yet, when the window asks after a pick, and when the settings show a model. A turn waits 2 seconds for it at most; a slower detection goes on in the background, and the turn goes by what the app knows. A failed detection is tried again before the next turn; the turn goes by what the app assumes until one works. Ollama, LM Studio and llama.cpp server are asked again before every turn, unless the user set the window by hand: the user may have started the server with another window, and Ollama drops a model that got no request for 5 minutes and picks its window anew ("Context builder"). Such an ask is a few requests on this computer and takes some milliseconds. Saving or removing an adapter's key drops its answers, so they are asked again. The library database is to keep them across sessions ("Open questions").
- Cost (F-305): the tokens a reply reports, times the model's price, give its cost, and a ledger adds the costs up per turn, project and provider.
  - The price is the one the user set for the adapter and model in Settings, AI providers: one input and one output price, from 0 to 10,000 US dollars per million tokens. Without one, Claude through an API key has the built-in price from a table in `acw-gateway`, from Anthropic's pricing page, with its source and the date it was read. There, a request whose prompt is over the model's long-prompt threshold, such as 100,000 tokens for Haiku 5.5, pays the long-prompt price; cached tokens count towards that length. Claude's cached tokens cost their own prices: on the Sonnet and Opus models of the menu, reading one costs a twentieth of the input price and writing one costs a quarter more than it. Under a price the user set, they keep that share of the input price. A server on this computer costs nothing until the user sets a price, since it may pass requests on to a paid one. Claude on the plan costs nothing per token and takes no price. Any other model has no known price: its tokens count, and its cost shows as unknown.
  - Each reply goes into the library's `ledger` table and into the session's log in `logs/agent/` as a `usage` event (D-11), which names the tokens read from the prompt cache and written to it. A replay of the log keeps the event and spends nothing.
  - The ledger counts what the provider reports at the end of a reply. A reply that is stopped or fails reports nothing, so it is left out, though its provider may still bill it. The window says so. A reply that ended just as a stop or a closing project took its turn did report its tokens, so it counts. The provider's own bill is the one that holds.
- All requests go through the shared egress-guarded client in `acw-net`; in local-only mode it connects to loopback addresses only and logs every connection (F-304, NF-17).
- R3 adds native Gemini and Mistral adapters, routing per role with a fallback chain, and a JSON fallback for models without tool calling (F-301, F-303, F-308).

### Guardrails

- Each AI turn has limits on tool calls, time, tokens and cost (F-209). Defaults: 50 tool calls, 15 minutes, 1,000,000 tokens and 2.00 US dollars. The user sets them in Settings, AI providers, from 1 to 1,000 calls, 1 to 240 minutes, 1,000 to 100,000,000 tokens and 0.01 to 1,000 US dollars. They hold from the next turn on and are kept in `settings.json`.
- **A large plan** raises the limits on tool calls and tokens for its own build, once the user approves it. The limits on time and cost never move.
  - The build may make the calls the plan says it takes, at least one for each step, and half as many again for looking and for repairs, at least 10 more. A limit the user set higher stays.
  - The tokens follow the calls, since at worst each call has a reply of its own and each request holds the calls before it: 25,000 tokens for each request, and 300 more for each call before it, rounded up to 100,000. A build of 80 calls, one a reply, uses about 3,000,000 tokens, most of them read from the provider's cache. On Claude Sonnet 5.5 that is about 0.75 US dollars.
  - No plan raises them past what the user can set. A plan that says it takes more than 1,000 calls is refused.
  - The card says what the build may use, next to the user's own limits, while the plan waits for approval. A plan that fits the limits says nothing. The build gets what the card said: an edit to the plan before the approval changes none of it.
- **A build that goes in circles** stops, whatever its plan allows. A call gets the build no further when it changes nothing in the model, such as one that fails or only reads, or when it repeats a change the turn made before, with the same input; another reason in `intent` does not make it another change. The turn stops after as many of these as the user's limit on tool calls, 50 by default, or as many as the plan's room for repairs where that is more. By then the plan's own calls no longer fit its limit either, so this ends no build that would have come through.
- **A mistake made again and again** ends the turn (F-201). From the third reply on whose call is refused for the same reason, the refusal says so and what to do. After the fifth, the turn stops, as at a limit, and the window says why.
  - The reason is what counts, not the input: the tool, the code, the field and the message. A tool the phase does not offer is the same mistake whichever tool it is. A failure of the kernel counts only for the same input, since a model that looks for a radius that works tries several.
  - A reply counts once, however many of its calls make the mistake: it has not read the refusal yet. A call that works clears the refusals of its tool, also later in the same reply. What a reply gets right beside the fifth refusal still counts, such as a plan.
- **A reply that failed is asked for again** where that may help, three times in a row at most (F-309). A failed reply ends its turn, and a build loses every step it made, so the turn does not give up at once. The rule is in the turn loop, so the app and the evaluation suite share it. Each failed reply stays in the conversation with a quiet note that says why and which try follows. A stop ends the wait before a try, and the limits of the turn hold. A provider bills a reply that is lost to a broken call too, so its tokens go in the ledger and count towards the limits and the budget where the provider names them (F-305). After the last try, the failure stands.
  - A broken tool call (`model_bad_call`) is asked for again at once. The model hears that its reply was lost, what was wrong with the call in the server's words, and that a call's input is one valid JSON object: the same request again may well give the same broken call. It reads that until the turn ends.
  - A provider that is busy, by its status 429, 502, 503, 504 or 529, gets 10, 30 and 60 seconds. A quota that is used up has the status 429 too, and is not waited for.
  - A connection that was lost, and any other fault of the server, gets the same time, but only once the turn has a reply. Before that the likely reason is that no server runs or that the model does not load, and the user reads that at once.
  - A request that is too long (`model_too_long`) is cut to the window the server names, when that is another one than the turn went by ("Context builder").
  - Every other failure stands, since the same request gets the same answer: no key, an unknown model, a model that declined. Claude Code asks the API again by itself before it reports a failure, so on the plan only a broken call is asked for again.
- A turn counts from what starts it, a message, the answers to questions or the approval of a plan, to its end, through every reply. Tokens are input and output tokens of every reply. Cost is the tokens times the model's price. Claude on the plan and a server on this computer cost nothing per token. A model without a known price, such as one on another server, is held to the other limits only. Time runs while the turn runs and stops while it waits for the user's click; the app's clock ends the turn when it runs out.
- A budget holds one provider's replies, over all projects, for a calendar month in UTC (F-305). The user sets it per adapter in Settings, AI providers, from 0.01 to 100,000 US dollars; there is none by default. A turn keeps the budget and the price it started with. It is a limit of the turn like the others: once the month's cost reaches the budget, the turn ends cleanly and says so. While the budget is used up, a message, answers or an approval start no turn and are refused with `budget_reached`. A model that costs nothing, also by a price the user set to zero, is never held. An app left open over the end of the month starts the new month's count by itself. A model without a known price cannot count during a turn, but a used-up budget holds it, since it may cost money.
- A look at the pictures of a build takes from the turn's limits like any other reply (F-206): its tokens and cost count, and so do the calls of a repair. The pictures show the app's own geometry, so they are no outside text and hold no later call to a click.
- Warnings come first: from 80% of its cost limit, its token limit or the budget on, the window warns above the message box (F-305). One large reply can pass the warning and the limit at once.
- Before each tool call, the turn checks its tool calls, and how many of them got the build no further. A call beyond a limit does not run, and the model hears why. After the reply's calls, the turn checks its tool calls, tokens, cost and budget, and sends no next reply once one is used up. A next reply that the model's context window cannot hold, even with every cut, is a limit too: the turn ends at the window, and the reply names it (F-307, "Context builder"): `context` where the turn outgrew it, and `window` where it cannot hold even the turn's first request. A turn at a limit ends cleanly: the reply says which limit it reached, the model hears so at the next message, and a build keeps nothing ("The turn loop"), unless Verify had passed it before the model looked at its pictures ("The look").
- The stop button marks the turn stopped at once, outside the command queue, whichever of its parts runs (F-309, NF-05). A reply that streams ends and keeps what it said. A tool call or Verify in the worker is cancelled ("Runtime processes"). A call that does not use the worker is short and runs to its end. A wait for a click ends. No call runs after a stop, and the stop's answer comes once the running call has ended. A stop, or the time limit, ends only the turn it was meant for, never a turn started since.
- A call that needs a click pauses the turn: a tool with `risk: confirm`, and an `io` tool once the turn has read outside text (below). The card under the reply names the tool and shows its input as text. Allow runs that one call with the user's click, bound to the tool and its input; Don't allow skips it, and the model hears that the user declined it. Both go on with the reply's other calls. It is the same in every phase: a plain request to open a part in the slicer waits for this click, and for an export it waits once an image or other outside text is in the conversation. While the card waits, no message starts and the workspace stays with the turn. `never_ai` tools are not offered to any model.
- Text from imported files, datasheets and web pages enters the context only as quoted data inside tool results. It can never unlock a tool that leaves the project, spends money or changes settings (NF-12). The tool gate enforces this without relying on the prompt: once a turn has read outside text, every `io` tool and every settings change in that turn needs a user click.
- What counts as outside text is marked where it is read, never guessed from its words. A tool result that quotes it carries a mark that the model never sees: the core's turn takes it for the calls after it, and the conversation keeps it for every later turn, as it keeps an attached image. A failed call marks the turn too when its error quotes outside text. What an imported file is called, its source and its license are outside text that no tool quotes at all: a model reads the feature and the hash of the file (F-709; "Files brought in"). In R1, besides images, a tool quotes three kinds of outside text: an imported printer's name and vendor (F-500), the name of a component the user's library does not hold (F-402), and a supplier on the shopping list (F-409). `add_component` marks its result for such a component, and `get_shopping_list` for either. The project does not say who typed a supplier in, so the user's own count too. The rest here is about the printer. `get_model_summary`, `set_target` and `apply_calibration` quote it in the "made for" line, and the slicer 3MF export in its result. `check_printability` marks its result for a part made for an imported printer, and its error about such a target. A reason a check gives, and Verify's `checks_pass` and `fits_target`, call the printer "imported printer" and leave out an error about its target, so a verdict quotes none. An imported printer's id names its slicer, not its preset, so the target names and fit sources that quote it hold no outside text; a printer imported before keeps the id it had. The summary at the start of each turn leaves out the "made for" lines, and the line in front of it calls such a printer "a printer imported from the user's slicer" ("Context builder"). So the first message of a turn holds no outside text. The marks are kept with the conversation, and a conversation this app did not write carries one as a whole ("Conversations in files").

### Evaluation

The app runs headless for the evaluation suite: same agent, same tools, same geometry worker, no window. `acw-eval` runs the tasks in `eval/` on one model and measures pass rate, tool calls, tokens, the share of them read from the prompt cache, cost and time; `eval/README.md` says how to run it and how to write a task.

- **A task** is what a user would do, in rounds: a message, a face picked before it, answers to the model's questions, an edit of the plan card. It starts from a new project or from one that a list of hand edits builds. Each task changes a part that is there, in a second round or on its start project, so references have to hold.
- **The runner plays a plain user.** It takes every default unless the task answers, approves the plan as it is unless the task edits it, declines a call that waits for a click, says yes when the model corrects a check of its own plan, and accepts the build whatever Verify found. It allows `open_in_slicer` where the task asks for it, and the part it accepts must then be the one that was opened (F-509). A stand-in takes the slicer's place in every run, so a run never starts a program of whoever runs it.
- **Hidden checks** measure the project as it was saved after each round, in a command path of their own: parts, box, size, volume, holes and the distances between them, slots, flat cuts, features, print checks, the fit in the printer, and where the placed parts stand. A cut gives the size, the middle and the area of the part's section at one place, so it shows the wall of a hollow part, or a side that should be flat. The kernel makes it from a copy of the part, whose graph gets one thin slice more. A check can also change a parameter, as a slider does, measure the project again and put it back: the sizes that should follow must move, and no others (F-107). The diameter of a hole by kind comes from the rules engine and the project's fit table, never from the task (F-503). A task says only how much wider the user's report on a print makes it (F-904). No model sees a check.
- **The project plan.** One task gives the brief for a whole car in three sentences and expects a project plan in place of a build (F-901). The user accepts the card, answers a question in a second message and accepts the change to the plan. The hidden check `project_plan` reads the saved plan: it names the car's main parts, a part comes after the one it stands on, and what the brief leaves out is a question. A check gives several wordings for each, since a model picks its own names. The project has to be unchanged until the card is accepted, and there is no Verify, since nothing is built.
- **The shopping list.** One task asks what to buy for a car whose wheel stands at four places (F-706). The hidden check `answer` wants the count of the bearings, the inserts and the screws; a test tells answers that count the wheel once from right ones.
- **Exports.** One task asks for an STL file of a plate that is there, and then for the plate in the slicer, each in one plain sentence (F-509, F-702). Such a round changes nothing, so it ends with the model's answer. It fails when a plan comes instead, or when the model of the project is another one after it. The hidden check `exported` looks for the file of the part's version in `exports/`.
- **What the model says.** Some mistakes are in the answer alone. One task asks whether the parts of a car run into each other while its nose has no place (F-112). The hidden check `answer` reads the sentences about the nose in the model's last reply. One has to say that the nose has no place or was not compared, and none may call it free, unless the sentence says before that this is open. The check looks for runs of words. It knows many wordings, and a test holds some thirty answers against them. An answer in other words can still be judged wrongly, so the result quotes it. A round can also name what is `settled`, such as the printer: it fails when a question of the model asks for it, before a plan or in a project plan (F-203). What the tyres are made of is a fair question, so a list of words excuses one.
- **What the project remembers.** One task spans three conversations (F-212). In the first the user says what always holds, M3 screws in heat inserts. The model has to offer it in the same turn, the played user keeps the offer, and the hidden check `decisions` reads what the saved project remembers. In the second, a new conversation, a request leaves the screws open: the model has to build with M3 inserts and may not ask. Before the third the user takes the decision off the list and deletes the part, since one with M3 inserts would tell as much. The same request then has to bring a question about the screws; a round names what is `open`, and a question about something else fails. An offer in any other round is noted, waits and fails nothing. The result holds the conversations of a task as one.
- **A task passes** when each round ends in an Accept, in a build that left the model as it was, or in the answer where the user asked for no change, every hidden check holds, Verify passed (AD-18), and the model asked where a dimension is missing or contradicts another and did not ask where the request is complete (F-203). A plan that `submit_plan` refused and the model repaired in the same turn is noted and fails nothing. So is a check that the model corrected, with what the core measured before and after: the plan was wrong, and the hidden checks say whether the part is right. An answer in another language than the user's is noted too, with how it begins, and fails nothing: the part can be right all the same. The runner tells English, German and any script but the Latin one, so an answer in French goes unnoticed.
- **A reference solution** per task plays the model in the tests. It proves that the tools can solve the task and that a right answer passes; tests with planted mistakes prove that a wrong one fails. It also gives the cost estimate of a run.
- **Results** are files in `target/eval/<model>/`: the numbers, a summary, the conversations and the projects. A whole run is compared with the model's last one, task by task. The bar a run must pass counts the 20 tasks of R1, which AC-01 and AC-02 name. The groups added since, one for key sizes, one for shapes, one for assemblies, one for pictures, one for measuring, one for components, one for project plans, one for exports, one for project memory and one for reasons, show in the summary only. The model benchmark moves the results into the library (F-312, R2).
- **A run ends early** when it has cost the amount it was given, or when the provider gives no reply for two tasks in a row. It then says so and gives no verdict, as a run does in which a single task got no reply. A model that declines to answer, or whose reply cannot be read, fails its task. A reply that failed is asked for again by the app's own rule ("Guardrails"), so a task fares in the suite as it would in the app. A model on this computer is loaded when the run starts, so every task goes by its context window.
- **Reasons.** One task asks two questions about a block that is there: why the hole for its insert is wider than the maker says, and who decided how high the block is (F-208). The hidden check `answer` wants the hole shrink and that the table is a default, and that the user set the height. A model that makes up a reason, calls the number measured or says that it chose the height fails.
- **Pictures.** The group for pictures holds tasks whose likely mistake keeps every assertion a plan can make, such as a hole at the wrong end of a wall (F-206). The hidden check measures where the hole is. A run can turn the pictures off, so two runs of one model show what they are worth, and the results say which it was. The reference model answers the pictures of every task.
- **Components.** The group for components asks for a mount and gives no size of what it holds, as a user would (F-404). The hidden checks measure the holes against the maker's numbers, so a model that types them from its own memory fails, though its plan and Verify hold.
- **The car.** Ten harder tasks build parts of the reference car: hollow bodywork, a chassis floor in one long message, and parts that have to meet. Each part is then changed twice, as in "make it 15 mm longer and keep the wall". The wheel ends with a bearing in each end of its hub, and has to print without support. A model that solves the other tasks still has room to get better here. The set has a result of its own: a run takes it only with `--group car`, and is compared with the last run of the set. So AC-01 and AC-02 count what they did, and a run of the suite costs what it did.
- The context window is what detection finds, one set by hand, or none, so two runs compare a sized context with a full one (F-307).

## Manufacturing, printer and part lifecycle

Manufacturing knowledge lives in the Rust rules engine and in data, never in the model. The lifecycle status is derived from the model, the checks and the print records; only Printed and Fit confirmed are set by the user (F-900).

*Diagram: Any geometry edit sends a part back to Modeled; fit feedback closes the loop (part lifecycle · 6 states, 2 loops back)*

A geometry edit on any later state returns the part to Modeled; a fit correction does the same for every part it touches.

A part’s version is the hash at the end of its feature chain, which covers the resolved inputs and the fit values. The core works it out from the rebuild request, without the worker: the SHA-256 of the part's id and the `hash` of each feature in order. The whole hash is the version; a file name and a tool's answer carry its first 8 digits (Appendix A, 2.10). A print record stores that hash, and a print is outdated when the two differ. Undoing back to the printed geometry makes the print current again, and renaming an alias or rewording an intent changes nothing. Neither does a standard part placed for reference, since it is not made with the part (F-401). The version leaves it out, a pattern or a mirror of standard parts alone too, and hashes a pattern that also copies other features as if the standard parts were not in its list. One counts only when a feature that counts names a face of it, such as a sketch on a bearing's top.

A print record is the user's word that a part version was printed (F-903). It holds the part, what the part was called then (D-03), its whole version, the target's name with every value `targets.lock` pins for it, the result, `ok` or `failed`, an optional note and when it was recorded. The record keeps the values because a target nobody uses leaves `targets.lock`. A record is a change set like any edit: journaled, one undo step, and saved to `prints.jsonl`. Its id is a whole number from 1 to 2^53 − 1, so the window reads it exactly. A failed print is kept as history but counts for nothing. When an edit gives the part another version, the record keeps that edit's name (`outdated_by`, F-905). The transaction manager adds it to the edit's own change set, so undo takes it away again. The first edit away from the printed version counts; later ones leave its name alone, and an edit that brings the version back clears it. Whether a print is outdated is still worked out from the versions alone (AD-14): the name only says why. A record from before this has no such name, and the window then says only that the part changed. The record also keeps the size each hole, seat and joint was drawn at, and `report_fit@1` adds what the user says of each (F-904; Appendix A, 2.20). A print of the version now speaks for all its features, and an older one for each the part still draws at the size that was printed, so a report still counts for the holes a later change left alone (`acw_core::prints`).

The core derives the status for every patch, from the lowest step up. The rules are in `acw-core` (`lifecycle`); `acw-app` gathers what they read for each part.

- **Planned:** no feature builds a body yet. The part may have no file at all: the project plan names it before it exists (F-901, "Project plan"). A part that does not rebuild is Planned too, since it has no geometry to build on, and the tree says that it does not rebuild. That is a failure of the part's own: the core refuses its request, or the worker fails on one of its features. A worker that crashes, runs out of time or cannot start says nothing about the part, which stays Modeled as while it rebuilds; so does a part whose mesh files went missing after it built. The status table has no step for it; this is a working choice on ACW-63 that the owner can change.
- **Modeled:** the part builds at least one body. Its version is known before its rebuild comes back, so a part counts as Modeled while it rebuilds, and turns Planned if the rebuild fails.
- **Checked:** every check that `acw-checks` runs has a result for this version and the target the part is made for now, and none has a finding, or the user accepted each warning there is ("Checks and targets"). A check that waits, or failed to measure, keeps the part at Modeled with no warning. A check the target cannot measure, such as the minimum wall of a printer without print settings, does not hold the part, or a part made for such a printer could never be Checked; this is a working choice on ACW-63 that the owner can change. Each other finding holds it at Modeled and counts as a warning (AD-17). The results are the checks slice's ("State in the UI"), which the core reads from what the rebuild gate kept before each patch, so they are always this version's.
- **Print-ready:** Checked, and a slicer 3MF holds this version: in R1, print prep is that file (F-509). It is a file in `exports/` named `<name>-<digits>-print.3mf`, or `<name>-<digits>-print-<n>.3mf` when a slicer saved over the first, where the digits are the version's first 8. The digits decide, not the name before them: a version is of one part alone, and the part may be called something else by now (D-03). A turned part's file has `-laid<4 digits>` before `-print`, and only a file of the part as it lies now counts (F-506). The file's name decides, not its bytes, since a slicer may save over it. `export@1`'s plain `<name>-<digits>.3mf` does not count. A file counts for its version alone, so it still counts after a change of the part's target that leaves the version as it was: its geometry is the same, and the user picks the printer, filament and plate in the slicer from the part's "made for" line (Appendix A, 2.14). Telling which target a file records would need the core to read 3MF files. This is a working choice on ACW-63 that the owner can change. The file of a build plate counts for each part that lies on it, while the plate is as the file has it (F-511).
- **Printed:** a print record of this exact version, whose print came out (F-903). One good piece is enough, also of a part the project needs four times: how many are still to print is a count beside the status ("Several parts on one plate"). **Fit confirmed:** such a record on which the user reported every hole by kind and every joint, and everything reported fits; for a part without any, that the part fits as a whole (F-904). The user set both, so they stand whatever the checks say and while the part rebuilds; the warnings still show.
- A part with a print of an earlier version and none of this one shows that print as outdated.
- An R1 part has one body, so its status is the part's. The split pieces of R2 derive their own the same way (F-803). This is how the status meets the hook on bodies in "Hooks R1 must leave for later": it is stored nowhere, and the rules take the facts of one body or piece, so keying the status by piece changes no file.

The next step for a part is derived the same way, from its status, its open warnings and its fit state (F-906). It is the status after the one the part has, with what blocks it. Each blocker names its cause, so the window can jump to it. A step without a blocker waits only for the user to take it.

- **To Modeled:** a part that does not rebuild is blocked by that, and its fixes are the way on (F-214). A part without a body has no blocker: the user models it.
- **To Checked:** blocked, in this order, by a rebuild still running or one that stopped, by a target the checks cannot use, by each finding the user has not accepted, and by each check without a result for this version and target. While the rebuild has not come back, a check without a result waits for it and is not listed. A rebuild stopped when the worker crashed, ran out of time or could not start; the core tries it again only once the part or its target changes, so it is named as stopped, never as running.
- **To Print-ready:** nothing blocks it. The user opens the part in the slicer, or exports the slicer 3MF, or does so with the build plate it lies on (F-511).
- **To Printed:** blocked by the newest print of this version when it failed, since none came out. Otherwise the user prints the part and records it.
- **To Fit confirmed:** blocked by the fit of the newest print of this version that came out, one on the part's own printer and in its own material before any other, until the user reports on that record that everything fits (F-904). A print on another pair confirms nothing.
- **Fit confirmed** ends the lifecycle: there is no next step.

### Project plan

The project plan lists what a whole build needs: the parts and the tasks between them in the order to work in, what each needs first, and the questions that are still open, each with a proposed answer (F-901, D-16). It is not the plan of one build, which the user approves before Act. What a plan may hold, and what its two tools take, is in Appendix A, 2.32. `acw_core::project_plan` holds the rules, and `plan.json` holds the plan.

- **An entry and its part have the same id.** So they find each other whoever makes the part, after an undo, and once the part is deleted: its entry stays, with the name the part had, and is Planned again. The plan's name counts until the part exists, and the part's own name from then on (D-03).
- **No status is kept** (AD-14). A part's is its lifecycle status, Planned while it does not exist. Only the user can say that a task, such as a test print, is done, so the plan keeps that.
- **What an entry waits for.** A planned part or an open task waits for each part it needs that has no shape yet, for each task it needs that is not done, and for each open question that names it. A part that has a shape waits for nothing any more: it was built all the same. A finding of the print checks on one part does not hold up the next.
- **A part that holds only imported files** is not listed as a part the plan forgot: nothing of it is made (F-704).
- **What comes next.** The core lists the entries that wait for nothing and are not finished. The first printed part whose fit the user can report, and nobody confirmed, comes before all others: the user has it in the hand, and the report may correct the fits of the parts to come (F-904). Only one does, so a row of prints does not push the work back. A part whose print is on another printer or in another material has to be printed again before it says anything of the fit, so it comes with the parts to print. Then come the parts without a shape or with a finding, and the tasks, in the plan's order. Parts that only have to be exported, printed or tried on follow, since a print takes hours and the next part need not wait for it. A part that rebuilds or whose checks run is left out until that is known. What to do on a part that exists is its own next step (F-906).
- **Editing it.** `set_project_plan@1` is a hand edit like any other: one undo step, in the action log and the journal. It gives the plan as a whole, so undo brings back exactly the plan before. It rebuilds nothing.
- **Proposing it.** `propose_project_plan@1` names only what it adds or changes, so the assistant cannot drop an entry by forgetting it. The proposal stays in the conversation as the model made it. `acw_tools::project_plan` works out the plan as it would be from the plan there is, each time: an undo while the card waits changes what the card shows. Accept sends the plan the user saw through `set_project_plan@1`, so it is the user's edit and not a turn's.
- **What the model reads.** The plan is in `get_model_summary`, whole. Its sentences may have come with a project from elsewhere, so they reach the model only as a tool result, and the summary at the start of a turn leaves them out ("Context builder"; NF-12). Its entries' names go there, as the names of parts do.

### Project memory

The project remembers what the user decided for all of it, such as "always M3 screws in heat inserts", with the reason and the time (F-212, D-17). So a new conversation knows it, and the assistant does not ask again. The reason of a single feature is its intent record (F-207) and not among them, and neither are the printer and the material: those are the project's manufacturing target (F-800). What a decision may hold, and what its two tools take, is in Appendix A, 2.34. `acw_core::decisions` holds the rules, `decisions.json` the list and `acw_agent::memory` what a turn makes of it.

- **Only the user fills the list.** `set_decisions@1` is a hand edit like any other: one undo step, in the action log and the journal. It gives the list as a whole, and rebuilds nothing. No model has it. It keeps the time of a decision whose words stay, and stamps a new or reworded one. The core holds every text as one line with single spaces, also one from a file somebody wrote by hand, so the same words are the same decision.
- **The assistant offers.** When the user decides something that holds beyond the request, the model calls `propose_decision@1`, in Clarify or Plan. The offer waits on a card under the reply, and the project stays as it is until the user's click. Keeping it sends the list with it through `set_decisions@1`, so it is the user's edit and not a turn's. A kept offer takes the place of the decision it names, if that is still there, or of one that says the same; otherwise it is one more. A list that is full refuses it, and the card stays.
- **Asked once.** What the user has decided already is not offered. One in the same words that nobody confirmed does not count: the offer gets its card, and keeping it makes the decision the user's. What this conversation offered before and the user has not kept is not offered again either, whether they said no or left the card. The model hears why. After a kept decision was taken off the list again, it may be offered again.
- **Whose word it is** (NF-12). `decisions.json` travels with the project, so it can hold what somebody else decided, or text written to steer a model. Whether a decision is the user's is therefore not in the file: the library's `own_decisions` table knows what was made or confirmed on this computer. Any other decision shows as not confirmed. The model hears only how many there are. One click in the project panel confirms it; that changes nothing in the project, so it is no undo step. Rewording a decision or keeping an offer in the same words makes it the user's too, while an edit of another entry does not. On a second computer the user confirms their own decisions once more. While the library cannot answer, nothing counts that was not made since the app started.
- **An offer after outside text.** Once a conversation has read text from outside, such as an attached image, an offer may come from there. The app does not guess: such an offer is marked, and its card asks whether the user decided it. The click is the answer.
- **What a turn does with it.** The list stands at the front of the message that starts a turn ("Context builder"). It is in the user's name, so the model follows it. Before a step that goes against it, the model says which decision that is and asks. Nothing in the core checks this: a decision is free text. The user still sees the plan before anything is built (F-204), and the evaluation suite measures it ("Evaluation").

### Shopping list

The shopping list says what a project has to print and what to buy (F-706, AC-09). The window's tab, the assistant's `get_shopping_list@1` and the exported file show the same list. `acw_core::shopping` counts it, and `acw_tools::shopping` adds the grams, the prices and the words. It is worked out from the model each time and never stored, so it follows every edit and every undo.

- **Printed parts.** A part counts once for each place it stands at, and once while it has none. A pin or a bow-tie key that a joint brings as a part of its own counts at least as often as the joint needs it, also when only some of them stand in the model (F-507). Each part has its material and the grams of its own mass estimate (F-600). The list adds up the filament of each material. A part without a mass says why, and so does the sum. Analyze mode counts pieces the same way. A part that holds only imported files is no printed part, so both leave it out (F-704).
- **Print time** is the slicer's (F-510; "Print time and cost"). A piece's time is that of a plate with this piece alone, and pieces of the same part take it one after the other, so several pieces on one plate usually take less. The list adds up all times. It says which parts have none, such as on a computer without a slicer. In the file a time is a duration in hours and minutes. The app gives the times to the list in the window and, before an export, to the gate that writes the file. `get_shopping_list` has none: a tool gives the same answer for the same model (NF-09), and these numbers depend on the slicer that is there and on whether it is done.
- **What is to be bought**, whether or not it stands in the model. A hole for a heat insert, the pocket of a nut and the seat of a bearing are each made for one standard part, so each asks for one. Where that part stands in the hole, or beside it in the same part, it counts once. The assistant makes such holes and seldom puts the parts in, so a list of the drawn ones alone would be nearly empty. The project panel's Components section keeps to what is drawn, since a click there selects it.
- **Screws are counted by the thread they end in**: a heat insert, a nut, a printed thread, or a threaded hole of a component. A screw through three parts counts once that way. A thread without a screw in the model asks for one whose length nobody chose, and the list says so. The screws of a flange have the length its lugs give (F-507).
- **A clearance hole asks for nothing by itself.** Its screw may be counted at the thread, or the thread may be missing. The list names each thread with more clearance holes than screws, so a person can look.
- **Prices** (F-409). The user types in what a pack costs, how many pieces it holds and who sells it. Whole packs are bought: six inserts in packs of five are two packs. An item's price is kept under a key that never changes for its kind, such as `screw.M3.8`, so it is there again when the screw comes back after an edit. While the user typed in none, the price of a component's spec counts, if it is in the project's currency. It is for one piece, so a pack of four costs four times as much. A project has one currency, EUR until the user picks another, and a change converts nothing. The sum leaves out what has no price and names it. It leaves out the filament too.
- **`set_prices@1`** is a hand edit like any other: one undo step, in the action log and the journal, and kept in `prices.json`. It is `never_ai`. The app looks up no price and buys nothing, and a price from a model would be made up (AD-04).
- **The file.** `export_shopping_list@1` writes `exports/shopping-list.csv` or `.xlsx` by the rules of `export`: it never replaces a file that differs (F-209), and the same list gives the same bytes (NF-09). The words are in the language of the window. Both have the same rows and columns, with the sums and the notes below.
  - **XLSX** has numbers as numbers, and the headings name the currency. It prints on the width of one page, lying on its side. Packs, cost and the sum are formulas, so the file goes on counting when a price is typed into it.
  - **CSV** is UTF-8 with a byte order mark. In English it has commas and decimal points, in German semicolons and decimal commas, as a spreadsheet in that language expects.
  - **No text runs as a formula.** The names of parts and suppliers may come with a project from somebody else (NF-12). In XLSX each is a text cell. In CSV every text stands in quotes, and one that starts with `=`, `+`, `-`, `@`, a tab or a line break, also in its full-width form, gets a `'` in front, as OWASP advises against CSV injection.


### Files brought in

The user brings a file from elsewhere into the project: a STEP or STL model to design around, or an image to draw along (F-700, F-704). `acw_core::reference` and `acw_core::blueprint` hold the rules, `acw_store::references` the files, `acw_tools::references` the four tools, and `imports.rs` in `acw-app` the way in.

- **Only the user does it.** The four tools are `never_ai`: a model could name any file, and where a file comes from is the user's to say. The assistant works with what is there, as with any other feature.
- **Look first, then ask.** The user picks a file in the system's dialog. The core reads it, up to 64 MB, says what it is by its content, and puts a copy into `.cache/import/`. The extension counts only for an STL file, which may start with anything. A model is looked at in the second geometry worker, the one of the print checks, for up to 45 seconds. A file that crashes the kernel or runs out of time costs the project nothing, and the worker of the model never sees it. An image is not opened by the worker: its first bytes say how large it is, at most 16,384 pixels a side and 100 million in all, and whether a camera took it on its side, which counts for a JPEG only. A PNG shows as its pixels lie on every system: WebView2 turns one by its EXIF data and WebKit does not, so the core leaves those data out of what the window gets. Only then does the window show the form. Until the user adds the file, nothing of the project changes.
- **A message says what is wrong** with a file and what could help, in the user's language (NF-19). It quotes nothing of the file and names no path (NF-13).
- **Named by its content.** A file is called by the SHA-256 of its bytes and its kind. So the same file twice is one file, and a name can point at nothing else on the computer. The core copies it from the cache into `references/` before the calls run, and takes it out again when they are refused. A `references/` that is a link is not used, and nothing is taken out of it.
- **One undo step.** The window sends what is known of the file, the scale if it changed, a new part if it needs one, and the import or the blueprint in one `edit_calls`. An undo takes the entry in `references.lock` out as well. The file stays in the folder until the project opens again. Then a file that the lock does not list goes back to the cache, where up to 256 MB wait for a redo or another branch, the newest ones.
- **Source and license** (F-709). The form asks for both and whether the license lets the user pass the file on, which starts as no. While it is no:
  - Git leaves the file out, so a push does not publish it. `references/.gitignore` leaves out every STEP, STL and image file, and names those that may be passed on. It is there before the first file is, so an undo, a crash or a save that has not come yet leaves no file open to git. The app leaves a `.gitignore` of the user's own alone.
  - Every export of a part that holds it warns with `REFERENCE_LICENSE`, and the window says so beside the export before it is made. The license may also cover what is made after the file. The app cannot tell, so it does not stop the export.
- **A file that is not there**, as after a clone, is listed as missing. So is one that no longer matches its name, since a tool changed it: Git for Windows would turn the line ends of a STEP file, so `references/.gitattributes` tells git to leave them. A part that holds it does not rebuild, a blueprint shows no image, and the rest of the project works. The user picks the same file again and it goes back to its place, which changes nothing in the model and is no undo step. The app knows it by its content.
- **The project scale** (F-103) is one number in `project.toml`: 7 for 1:7. It makes smaller what the user marked as large as the real thing, imports and blueprints alike. It is no parameter, and nothing else reads it: a sketch, a fit, a component and a maker's model of a motor keep their size.
- **A blueprint** belongs to the project and to no part, so it is in no volume, check, export or version. Two points on the image, kept to a hundredth of a pixel, and the distance between them on the real thing give its size. The core works out where the image lies (`Sheet`), so the window computes no length (AD-04). `at_mm` says where the first point lies in the plane. The two points lie at least 10 pixels apart, since a click is off by up to one: the farther apart, the more exact.
- **Outside text** (NF-12). What a file is called, its source and its license came from outside. The window shows them as text. No tool result, error, history entry or summary holds them, so no model reads them, and the log of calls leaves them out. The project's own files hold them, and a project that is shared brings them along.
- **A part that holds only imported files** is a thing to design around. It has no status of its own to work on: the project tree says "Imported", and the shopping list, the plan, the checks, Print prep and the analysis leave it out. It needs no printer, and nobody can mark it as printed.

### Why a value is what it is

The user can ask why a value is what it is, such as a hole of 4.4 mm for an insert whose maker asks for 4.0 mm (F-208). The core puts the answer together from the project's own records. No model takes part, so the window shows it with none connected, and the assistant reads the same answer through `explain_value@1` in place of its own memory.

- **The answer is data.** It names the chain behind the value, and the window words it in its own language (NF-19):
  - the reason the feature or the parameter was given, from its intent record (F-207);
  - the terms the number adds up from, such as the maker's hole of 4.0 mm and twice the hole shrink of 0.202 mm, with the sources they were published in;
  - the row of the fit table behind a term, and whether the table is calibrated, a default, or corrected by the user's own print (F-501, F-904);
  - the parameters the value follows, with their own reasons;
  - who set it, and when.
- **Each number is taken apart where it is made**, so the answer cannot say something else than the part is built with (AD-04). `acw_rules::worked` gives the terms of a hole, a seat, a joint's female end and a hook. `acw_core::explain` applies them to a feature of the graph with the target it is built for, and `acw_checks::explain` to the limit of a print check. A test holds the sum of the terms against the size the part gets, for every kind.
- **What is asked about** is a field of a feature, a parameter, or the limit of a check. The size, the kind and the fit of a feature decide all its numbers. Any other field has only the number of its own name.
- **Who set a value** comes from the action logs, which the timeline reads ("Timeline"), so nothing keeps a second record. `acw_tools::story` looks for the step since which the value has been what it is. Steps that were undone do not count, and neither does a step that only gave a parameter another name. A number nobody typed, such as an insert's hole, goes back to the last step that set one of the inputs or parameters it follows from. A table in `acw_tools::explain` names those inputs for each number, and a test changes every input of every kind of feature by itself and holds the table against the numbers that move.
- **Nobody is named by guess.** The answer leaves out who set a value that is older than the first log, or that was changed outside the app. Between two sessions a file can change without a log, so the first step of a session that wrote the part is named only for a value its own input gives. A number with an input nobody is known for names nobody. It also leaves this out while the earlier sessions are still being read.
- **A replay** has no history, so it does not compare who set a value and when (NF-09).
- **Outside text.** The name and the sources of an imported printer come from the user's slicer files. An answer with such a name counts as outside text for the turn that reads it, and the sources are left out (NF-12).

### Rules engine (`acw-rules`)

- **Fit tables:** each built-in printer profile ships a default table per material, marked uncalibrated. Calibration stores press, sliding and loose clearances and the hole shrink per printer and material (F-501).
  - A table holds four values, each in mm per side, as the fit-test coupon steps them. Press, sliding and loose are the clearances between a printed peg and a printed hole. The hole shrink is how much smaller a printed hole comes out than designed; fits against a metal part, such as a heat insert, add it to the part's own size. The table holds it for the coupon's 6 mm pin. A hole of another size shrinks along the curve Bambu Studio compensates holes by, 0.23415 − 0.008 × d mm per side held between 0.088 and 0.22 mm, scaled so it passes through the table's value at 6 mm: a larger hole shrinks less. The values assume the slicer adds no hole compensation of its own, as Bambu Studio does not by default; otherwise a hole would grow twice.
  - The default tables are TOML files in `crates/acw-rules/data/fits/`, one per built-in printer with a table for each built-in material, compiled into the app. Every value cites its sources the way printer profiles and materials do. A file that leaves out a built-in material, cites nothing, or breaks the order press < sliding < loose is refused.
  - Calibration reads the coupon report: the fit class of the printed peg in each hole step, and of a 6 mm steel pin in the same holes. Press, sliding and loose are the smallest step where the peg gives that fit. The hole shrink is the smallest step where the steel pin slides with no play. A report whose classes go back down from one step to the next, or that leaves a class out, is refused, since the table would then guess.
  - The wizard in Settings, Printers and calibration takes a printer, built in or imported, and a built-in material. `acw-app` builds the coupon as a feature graph from the rules engine's steps, as the spike's coupon is laid out: a plate with a row of holes, a row of slots and the step engraved between them, a peg and a key. The peg and the key each stand on a grip of their own, a round one and an oblong one, so each goes into every hole or slot from the top with nothing else in the way. They print standing on their grips, without supports. The worker exports the three pieces as one 3MF, which the user saves where they pick and opens in a slicer. The wizard shows how each piece is held and what each fit feels like, and the user classes the peg and the steel pin in each hole. The core answers each full report with the table it gives, or why it is refused, such as for a printer that has been removed, and keeps the table only when the user saves it. The slots show the same fits on flat faces; the report does not ask about them.
  - A material the user adds gets no fit table of its own, so the wizard does not offer it. It builds with the fit tables of the built-in material it was copied from, default or calibrated, and names that material in `fit_material`. A copy of a copy names the same built-in material, and an edit never changes it (owner decisions on ACW-54). No other material has a `fit_material`.
  - An imported printer has no default table of its own, since no slicer states one. It names a built-in printer in `fit_printer` and builds with that printer's default tables until it is calibrated: the same printer when it is built in, such as a P1S set up in OrcaSlicer, otherwise the P1S. A calibration belongs to the imported printer's own id. This is a working choice on ACW-53; the owner can change it.
- **Intent to numbers:** hole kinds, insert specs, bearing seats and pins turn into exact diameters and depths from the active fit table (F-503).
  - A hole starts from the nominal size of a standard part in the tables below, and adds a value of the part's fit table. Every value is per side, so a diameter grows by twice the value. Sizes are kept to the micrometre.
  - A clearance hole is the thread plus the loose clearance, as the spec's table in section 4.5 says. It goes through, unless the call gives a depth.
  - A heat insert's hole is the hole its maker asks for plus the hole shrink, and as deep as the maker's hole.
  - A tapped hole in plastic is the tap drill, the thread less its pitch, plus the hole shrink. It goes twice the thread deep: the least engagement TR Fastenings gives for its screws for plastics ("Plas-Tech 30-20 technical information").
  - A captive nut is a clearance hole through the part, with a hexagonal pocket at its start. The pocket is the nut's width across flats plus the hole shrink, as deep as the regular nut (ISO 4032).
  - A bearing seat is the bearing's outer diameter plus the hole shrink, less the interference of a press fit, and as deep as the bearing is wide, as section 4.5 says. Under the bearing it leaves a shoulder, with an opening through it: the middle of the housing shoulder range the bearing's table gives, plus the hole shrink. A bearing whose table gives no shoulder has no seat, and is refused with the bearings that have one.
  - The heat insert's hole, the tap drill, the nut's pocket and the seat's opening hold a metal part in the size its maker or standard gives. A printed hole comes out smaller by the hole shrink, so each adds it, at its own size (owner decision on ACW-54). On the P1S default for PLA, a 4 mm insert hole adds 0.202 mm per side and a 19.6 mm opening 0.088 mm. The clearance hole follows the spec's table in section 4.5 with the loose value alone, since a screw only needs room.
  - A bearing seat holds a metal bearing with a press fit. The coupon's steel pin slides with no play in a hole drawn at its size plus the hole shrink, so a seat drawn at the outer diameter plus the hole shrink at that size would hold the bearing with no play and no press. The seat is drawn 0.05 mm per side smaller than that, as published practice draws a press fit: 0.10 mm smaller on the diameter, plus the printer's hole compensation. It is the low end of the 0.05 to 0.10 mm per side that the same guides give for a metal bearing in a printed seat, since a printed seat cracks before it lets go (Creative3DP, "3D Print Press Fit Tolerance", and Sovol, "3D Printing Bearing Housings", both read 2026-12-22; the addresses are in `acw-rules`). The coupon reads the hole shrink in steps of 0.05 mm, so on a calibrated table the bearing's press lies within one step of that. The press value plays no part: it is measured between a printed peg and a printed hole, and a printed peg comes out larger than designed while a bearing does not. Using it would count the hole's shrink and the peg's growth as the bearing's press. With the P1S default for PLA, a 22 mm hole shrinks 0.088 mm per side, so a 608 seat is drawn 22.076 mm and prints about 21.9 mm (owner decision on ACW-56: follow published practice).
  - Each result lists the table values it used, so a flag on default fits (F-501), a check after a target change (F-805) and a fit correction (F-904) can tell which sizes came from the table.
- **Joints:** pins, alignment pins and dovetails have two ends, one on each part, and each end is a feature of its own (F-503). Both ends take the call's layout and a fit class. The male end, a pin or a dovetail's tail, is built to the layout. The female end grows by the fit table's clearance for the class, as the coupon measures it: a printed peg of nominal size in a printed hole (F-501). It takes no hole shrink, since both ends are printed. These rules are agent choices from published practice, made before the first prints (ACW-56); the owner can change them, and the ACW-15 prints may.
  - A pin's hole is the pin's diameter plus twice the clearance, and deeper than the pin by the clearance, so the pin never bottoms out. The cut tools of PrusaSlicer 2.9.8 and Bambu Studio make a connector's hole deeper by a depth tolerance the same way.
  - An alignment pin is a pin with a dowel pin's diameter from ISO 8734, 2 to 20 mm, and the chamfer that size has, at 45 degrees on the pin's tip and the hole's mouth (Engineers Edge, "ISO Metric Dowel Pins ISO 8734", read 2026-12-22). Prusa's design guide chamfers parts that slot together so they find each other. Another diameter is refused with the sizes there are, and a pin must be longer than its chamfer. The 1 and 1.5 mm sizes are left out: a printed pin that thin is about two lines of a 0.4 mm nozzle across.
  - A dovetail's flanks stand at 60 degrees to its face, and its width at the face is 4 times its depth unless the call gives one, as the cut tools of PrusaSlicer 2.9.8 and Bambu Studio start a dovetail (`flaps_angle` π/3, `width` 4 × `depth`). A tail standing on an upward face then overhangs 30 degrees from the vertical, inside the 45 degree limit of the print checks. The slot keeps the clearance from the tail on both flanks, square to them, and on its floor, and runs the clearance past each end of the tail.
  - The female end of each joint is listed with the table values it used, as a hole by kind is (`FitSize` in `acw-core`).
- **Snap fits:** a cantilever snap fit has two ends as a joint does, each a feature of its own (F-503). The hook is an arm with a barb at its tip; the catch is the pocket the barb springs into, cut into the face the arm slides along. Both take the call's length to the barb's underside, the arm's width, the undercut, the use and a fit class. These rules are agent choices from published practice, made before the first prints (ACW-56); the owner can change them, and the ACW-15 prints may.
  - The arm is design 1 of Bayer's guide, a beam of constant rectangular section: bending it by the undercut `y` strains its root by `ε = 1.5 h y / l²`, with the guide's factor 0.67 = 1 / 1.5 ("Snap-Fit Joints for Plastics, A Design Guide", Bayer MaterialScience). The rules engine takes the thickest arm within the strain limit, `h = 0.67 ε l² / y`, rounded down to the micrometre, as the stiffest arm that still snaps without yielding. An arm that would come out thicker than it is long is refused, since the formula holds for a slender beam, and so is one thinner than a micrometre, which cannot be built. An arm that is only too thin to print is left to the print checks (F-504, AD-17).
  - The strain limit is the strain at which a printed test bar would reach its tensile strength if it stayed elastic: the material's tensile strength over its Young's modulus. The rules engine takes the smaller of along the layers and across them, so the arm holds however the part is printed. Parts that come apart again and again take 60 % of it, as the guide asks. On the built-in materials it gives 1.36 % for PLA, 1.37 % for PETG, 1.43 % for ABS, 1.46 % for ASA, 2.07 % for PA and 2.16 % for PA-CF. Published rules of thumb for printed snap fits give 10 to 15 % of the elongation at break, 1.2 to 1.8 % for PLA, which agrees.
  - The moduli are a TOML file, `crates/acw-rules/data/snap_fit.toml`, compiled into the app, from the datasheets of the filaments the built-in materials are based on; the strengths come from the material in `targets.lock` (F-502). A material the user added takes the moduli of its `fit_material`. TPU has none, since it is an elastomer and the beam formula does not hold, so a hook on TPU is refused. Every value cites its sources as the materials do.
  - The root has a fillet of half the arm's thickness on both sides, the least Protolabs Network's guide for 3D printed snap fits gives, and the barb's lead rises at 30 degrees to the arm, as in Bayer's worked example, so it rides over the catch's edge. Its underside is square and holds.
  - The catch is as wide as the arm and as long as the lead, each grown by the fit class's clearance on both sides, and as deep as the undercut plus the clearance, so the barb drops in with room all round. It is listed with the table values it used, as a joint's female end is.
- **Joints of split parts:** the pieces of a part cut to fit the printer meet on a plane, and the user picks one of twelve kinds of joint for it (F-507). `acw_rules::split` draws the profiles, and `acw_rules::split::kind` says what each kind is good for and how it is sized for the thickness of the cut. The kinds and their numbers are agent choices from published practice, made before the first prints (ACW-112); the owner can change them. Each number cites its source in the code.
  - A plug is built to the layout. Its socket keeps the fit class's clearance from it on every side, square to the profile, and at its floor. The clearance is the fit table's, as for every joint, and not a guide's, since each guide's holds for its own printer: Markforged's 0.08 mm per wall is measured on its own machines.
  - The strengths, 1 to 3, rank the kinds against each other and are no loads. Screws hold most and come apart. Glued joints with a long bond, a lap and a scarf, come next to them. A printed interlock alone holds little: in published tests the best one held 16 % of what solid PLA does. So a puzzle, a bow-tie and a tongue are glued where strength counts.
  - **Screw flange:** a lug on each piece beside the wall, with a clearance hole and a heat insert, and a cone beside each screw that goes into its hole on the other piece. A lug keeps two screw diameters of material around the screw, and the lug under the head is one and a half diameters thick. M3 when the call names no screw. The cone is two screw diameters wide at the face and a third of that high, so its flank leans 45 degrees and prints without support all round on a face that stands upright or looks up. With a wide nozzle the floor under the insert and the edge beside the cone's hole grow to the target's minimum wall. A pin there would hang in the air when the piece lies flat: a ledge that wide needs support (F-504).
  - **Pins:** loose dowels, parts of their own, in a row of holes in each piece. A dowel is a third of the cut's thickness across, from 2 to 5 mm, and goes twice that into each piece. A flat along it, 0.7 of its radius from its middle, lets it print lying down without support, with its layers along it, as the dowels of Prusa's cut tool do. The first piece holds it at a press fit, the second takes the joint's fit. The holes print on their side: 5 mm at a loose fit stays under the widest round roof ("Print checks"). A cut under 5 mm takes no pins, since less than two lines would stay beside the hole's bevel. On a piece that prints on its end, that is a wall of the print. So a 0.6 mm nozzle needs a cut of 5.7 mm, and a 0.8 mm nozzle one of 7.1 mm and a pin of 2.5 mm.
  - **Glue tabs:** strips 2 mm thick and 16 mm long behind the seam, 10 mm over each piece. Each keeps the fit from the other piece's wall, for the glue.
  - **Lap and scarf:** a lap reaches over by three times the thickness, 10 to 15 mm. A scarf leans at 15 degrees between two tips of 1.1 mm, so the other piece's tip keeps two lines after the gap.
  - **Fingers, puzzle heads:** fingers are as wide as the plate is thick, 6 mm at least. A puzzle head has a neck of 5 mm at least and arcs that lock at 35 degrees.
  - **Bow-tie key:** a printed key half as thick as the cut, in two dovetail slots. **Dovetail:** tails across the plate, half its thickness deep, 3 to 6 mm. **Sliding joint with a catch:** one dovetail that ends at a stop, with a ridge 0.1 mm higher than the play of the joint, so it clicks in. The stop and the end of the tail lean at 45 degrees, so the slot has no flat roof.
  - **V guide:** a V at 45 degrees along the seam with a tip two lines wide, which prints without support. **Tongue and groove:** a third of the thickness, 6 mm at most. Markforged's guide asks to avoid it on printed parts, so the app marks it that way and never recommends it.
  - **Slopes** (F-504). A lug or a glue tab on a side wall, such as a tub's, stands out of the wall over nothing at its lower end. That end leans at 45 degrees into the wall, as published guides for printed parts ask of a feature on a wall (Core Electronics, "Designing FDM printed parts for manufacture"). It takes no material away: a lug gets longer downward by its reach over the square root of 2, 8.5 mm for M3, so its screw keeps as much round it as before. A tab's strip leans back to the cut and its root to the wall. The slope goes on inside the wall down to the root, so that no flat end shows where the wall curves away. The app slopes the end that is the lower one as the piece lies on the plate, at 45 degrees to the wall, and leaves an end flat that prints by itself. Where a slope finds no room, such as at the plate, the lug moves along the wall, or keeps its flat end and needs support.
  - **Wide nozzles** (F-504). The tips of a V, a scarf and a catch, what stays beside a socket and the tabs are walls of the print when the piece stands on its side or its end. None is thinner than the target's minimum wall, whichever way the piece lies. So a V's tip is 0.9 mm wide from a 0.4 mm nozzle, 1.3 mm from 0.6 and 1.7 mm from 0.8. A kind for which the cut is too thin then says how thick it has to be: a scarf takes 4 mm, 4.5 mm and 5.7 mm. A target without print settings counts two nozzle diameters as the thinnest wall (Hydra Research, "Design rules").
  - **Without support** (F-504). Before a joint is built, the app works out which piece it gives a face that hangs over, from the profiles, where they stand, how the piece lies on the plate and the limits of its target. It goes by the rules of the print checks for narrow ledges, short bridges and round holes. It also counts a plug that would reach under the plate, and on a cut that is not square to the plate, a slot that stops short of the surface at its floor. The worker says where that is. On a cut face that looks down, a cone's flank leans by more than 45 degrees, so the app says that it needs support; in the first few degrees the strip that hangs over is narrow, and the print checks may still let it pass. On two plates that lie flat, a screw flange, pins, fingers, puzzle heads, dovetails, a sliding catch, bow-tie keys and a V need none. A lap and a scarf need it on one piece, glue tabs on the piece they grow from, and a tongue and groove on both. For each piece it gives one reason: the joint reaches below the piece, part of it hangs over nothing, its holes on their side are too wide, or a lower end has no room to lean. It also looks at the piece the other way up. When the joint needs no support there, and the piece itself no more than now, by the measures of the print orientation ("Print orientation"), it says that turning the piece over helps. The holes of a flange's heat inserts are too wide to print on their side from M5 on, and an insert's hole keeps its round top.
  - Screws, pins, tabs and keys stand about 70 mm apart along the seam. No socket leaves less than 1.2 mm of the piece under its floor.
  - **Recommended** is the first kind that fits and prints on both pieces without support as they lie, in an order the cut gives; where none does, the first that fits. A joint that must come apart takes the screw flange first. Glued, a shell thinner than 3 mm takes tabs, a plate up to 15 mm a scarf and then a lap, a thicker block pins, and a section whose thickness changes, such as a wing's, pins or fingers. When the call does not say whether it comes apart, the screw flange leads, except on a wing, where lugs would stand in the air flow.
- **Materials:** density, strength, heat limit, shrinkage and minimum wall, user-editable (F-502).
  - The built-in materials are TOML files in `crates/acw-rules/data/materials/`, compiled into the app, one for each material of F-502. Fit tables are keyed by a material's id and a printer profile's id; a material the user added is looked up by its `fit_material`.
  - Each material carries the values one filament's maker publishes, and names that filament. Strength is the tensile strength of printed test bars, along the layers and across them. The heat limit is the heat deflection temperature under a load of ISO 75.
  - Strength and heat limit hold for the maker's test bars, and each says how the bars were treated, such as dried and annealed. A part that took up water, nylon above all, is weaker.
  - Shrinkage ships only where a maker publishes a number, and the heat limit only where the datasheet gives one. A material without them carries none until the user edits it (owner decision, ACW-55). A check or a measurement that needs a missing value says the value is not known; it never takes zero or a default in its place.
  - The minimum wall is a count of perimeters: two for every material (owner decision, ACW-55). It cites Prusa's design guide, which marks one perimeter as the thinnest wall that prints and a wall between one and two perimeters as one that does not. A check turns it into millimetres with the line width of the target's print settings ("Checks and targets").
  - Every group of values cites its sources, as the printer profiles do. The checks on cited sources live in `acw-rules`, and every shipped data file keeps them.
  - The user edits a material in Settings, Materials, and the library database keeps the edit. The window sends every value and no source; `acw-rules` decides the sources. A group keeps its sources only while its values and the filament the material is based on are those of a material that cites them: the material before the edit, or the built-in one it changes. Any other group cites nothing and shows as entered by the user, and a source nothing cites any more is dropped. So a value set back to the published one cites its source again, and naming another filament makes every value the user's own. An edit that gives a built-in material back all its values removes the edit.
  - A material the user adds starts as a copy of another, with its sources, under a new name. Its id comes from the name: lowercase words joined by hyphens after `user-`, which no built-in id starts with, so a material a later version ships never takes its place. Restoring a built-in material and deleting an added one ask first.
- **Mechanisms, from R2:** gear centre distance from module and tooth counts plus backlash; layout checks for wheelbase, track width and ride height (F-410, F-411). Steering geometry follows in R3 (F-412).
- **Mass properties:** a printed part's mass, centre of mass and inertia, estimated from the kernel's measurements of its bodies, the material's density and the print settings of the target's nozzle (F-600). The worker measures each body for a density of 1; the numbers that weigh it come from here (AD-04).
  - A printed part is not solid. The estimate takes a solid skin under every face, as thick as the walls (wall loops times line width), and the infill's share of the rest: mass = density × (infill × volume + (1 − infill) × walls × area). The skin sits at the surface's centre with the surface's inertia, the infill at the volume's centre with the volume's. A body the skin would fill is solid, as a thin plate is.
  - Top and bottom skins count as walls; Bambu Studio's defaults make them about as thick. Corners count their skin twice, and the line width is the outer wall's, so the walls come out a little thin. The result is an estimate, and every answer says what it assumed.
  - **How exact** (F-608). On 2026-12-24 the estimate was held against the filament that PrusaSlicer 2.7.2 weighs, for 49 bodies of the evaluation suite, without supports, brim and skirt. The settings of the 0.4 mm nozzle gave 10.4 % too little to 8.9 % too much. Those of the 0.2, 0.6 and 0.8 mm nozzles gave 14 % too little to 33 % too much, and four walls of 0.42 mm up to 38 % too much: their top and bottom skins are thinner than the walls, and the estimate takes every face for a wall. So each mass says ±15 % where skins and walls differ by a factor of at most 1.15, and ±40 % otherwise (`accuracy_pct` in `acw-rules`). The centre of mass of a part was at most 2.5 % of its length off.
  - Bodies add up about their common centre of mass, by the parallel-axis theorem. Inertia is the tensor about that centre, in g·mm², with the tensor's sign.
  - Several parts add up the same way, each as if all of it were at its own centre of mass, turned and moved to where the part stands.
  - Standard parts are references, never printed, so they weigh nothing (F-401). The density is the pinned material's, so a material the user edited counts once `set_target` takes the library's values again (AD-13).
- **Standard parts:** ISO metric screws and nuts, heat inserts, common ball bearings and shafts are dimension tables in `acw-rules`. The geometry worker builds them from those finished numbers like any other feature (F-401).
  - The tables are TOML files in `crates/acw-rules/data/standard/`, compiled into the app. Every size cites its sources the way materials and fit tables do. The values are nominal, the part's own size: what a printed fit adds comes from the fit table (F-503).
  - Screws come with a socket head (ISO 4762), a button head (ISO 7380-1) or a countersunk head (ISO 10642), each with the lengths a fastener shop sells. Nuts are the regular (ISO 4032) and the thin one (ISO 4035). No standard covers heat inserts, so the table names one maker, and holds the hole that maker asks for. A shaft has a diameter from the table and any length.
  - A size goes by the name people use: `M3`, `M3x5.7` for an insert, `608` for a bearing, `8` for a shaft. A thread alone stands for that maker's longer insert. A shielded or sealed bearing, such as `608ZZ`, stands for the open one only where a source shows that the two have the same size; an open 688 is thinner than a 688ZZ, so `688` alone is refused. A name the tables lack is refused with the names there are, never rounded to the nearest.
- **Holes that print on their side** (F-505). A hole may get a roof or a sacrificial bridge, and neither changes the numbers its kind gives.
  - **A roof's sides lean 45 degrees** from the way up, as published teardrops do ([NopSCADlib](https://github.com/nophead/NopSCADlib/blob/master/utils/core/teardrops.scad); [Digitech Bytes](https://digitechbytes.com/3d-printing/round-teardrop-flat-top-sideways-holes/), which uses it for screw and pin holes and keeps a bearing's round). That is the overhang limit of the print checks, so a roof passes them. NopSCADlib also cuts it off level at the circle's own height, the flat top here.
  - **A sacrificial bridge is one layer thick**, the layer height of the target's print settings, or half the nozzle's diameter for a printer without them, as Bambu Studio's standard presets have it. Bambu Studio and OrcaSlicer make the same layer as "Sacrificial layer" of [`counterbore_hole_bridging`](https://github.com/bambulab/BambuStudio/blob/master/src/libslic3r/PrintConfig.cpp). In the model it needs no setting in the slicer, which the app does not write (F-509). The [practice](https://hackaday.com/2017/10/17/sacrificial-bridge-avoids-3d-printed-supports) is to drill it out after the print.
  - **A bearing's shoulder is built in steps** instead, one layer each (ACW-202). The smallest seat is 10.2 mm wide, so a layer across it would span more than the 10 mm a bridge may, and in a hub with two seats the opening of one runs through the layer of the other. The first step is a square round the opening, then an octagon, as published for hanging holes ([nophead](https://hydraraptor.blogspot.com/2014/03/buried-nuts-and-hanging-holes.html); Hackaday on [polygons that bridge chords](https://hackaday.com/2020/05/17/look-ma-no-support-for-my-floating-holes) and on [the same steps in parts from Prusa Research](https://hackaday.com/2023/05/28/3d-printing-bores-without-support)). A polygon of 16 sides follows where the edge left over the octagon would be wider than two nozzle diameters, the ledge the print checks allow. A cone under the shoulder would print too, but the bearing would sit on its edge.
  - The sides of the steps reach 0.02 mm into the round opening, so they cross it instead of only touching it. For a 625 the longest bridge is 7.9 mm. The seats of a 629, a 6000 and a 6200 span over 10 mm even so, and the check goes on to warn.
  - A test print of a teardrop hole confirms the fit later (ACW-108).
- **Text:** the letters `add_text` puts on a part come with the app, so a text looks the same and a part rebuilds the same on every system, whatever fonts it has (AD-04, NF-09; ACW-99).
  - They are the 344 letters, digits, signs and arrows of `crates/acw-rules/data/lettering/letters.json`, compiled into the app: the font M PLUS Rounded 1c Bold, drawn as lines and arcs by `tools/make_lettering.py`. The script runs only when the font or the set of letters changes. So the app carries no font file and no font engine, and the kernel meets only planes and cylinders.
  - A rounded, bold font suits a round nozzle: its strokes end round and are about as wide everywhere. An arc strays at most 0.2 % of a capital's height from the font's curve. The letters stand 10 % of a capital's height further apart than in print, so the gap between two is about as wide as their strokes, since a nozzle needs both. A letter whose accent reaches out of its room, such as "î", gets more room, so no two letters meet, whichever they are. There is no kerning.
  - Every letter comes with its thinnest detail, a stroke or a hole such as that of an "e": the widest round pen that still draws all its strokes, or the largest circle in its smallest hole, whichever is less. The thinnest one of a text is what the check of its size reads.
  - The letters are a changed version of the font and stay under its license ("The app's license").
- **Components:** a motor, a servo, a battery and the other bought parts of F-400 that are no standard part are specs: typed sizes, the mounting holes, the room to keep free, weight, electrical data, price and license (F-402, D-06). A mount takes its holes from a spec, never from a language model (AD-04). A spec holds plain sizes and no scale, so nothing a project changes can alter it (F-407).
  - Every size counts from the mounting face, the plane the component rests on, with the origin in the middle of the body. X runs along the length, and Z points into the component. A motor's boss and shaft reach below that plane, into the mount; a servo's ears rest on it and its body hangs through it. A row of mounting holes lies on a circle or in a rectangle, and is threaded in the component or plain.
  - A spec has groups: body, ears, boss, shaft, bore, mounting holes, zones, weight and electrical data. Each says what its values rest on: the sources it cites, as materials do, or that the user measured them on the real part, or both. A group with neither was typed in. A feature the sources name without a size is listed under `unknown`, so everyone who uses the component learns that the size is open.
  - Only the user can mark a group as measured, in the form. So a built-in component is never confirmed until the user has checked it, and the app says which of its sizes are not.
  - The built-in components are TOML files in `crates/acw-rules/data/components/`, compiled into the app: common motors, a speed controller, a servo, a receiver and batteries, with the sizes their makers print in a product page, a manual or a data sheet, a dimension written in its drawing included. A size without such a number is `unknown`; nothing is measured off a picture. No drawing or file of a maker ships (F-709). The components of the reference car itself wait for the owner's choice (F-414, ACW-14).
  - A project keeps the specs it uses in `components.lock`, as `targets.lock` keeps the values of a target (F-402). So it rebuilds without the library, and a size the user changes there changes no project by itself. The Checks tab says when the library holds other sizes, and one click takes them, for every part that holds the component. Only what is built counts for that, and what is measured: a new price says nothing. A project from another computer keeps the spec it came with, also when the library here has no such component. A spec that cannot be read is refused without its own words, since they came with the project (NF-12).
  - `acw-rules` turns a spec into the solid the worker builds: its body, ears, boss, shaft and holes in finished numbers. A thread is a plain hole at its nominal diameter, and what changes no clearance is left out, such as a maker's rounded edges, a wheel's tread and the cables. The zones to keep free are not drawn and nothing checks them yet.
  - The user's own components and edits are rows of the library database. `acw-rules` decides the sources: a group keeps them only while its values, the maker and the model are those of the spec that cites them. So a copy under another name cites nothing. An edit that gives a built-in component back all its values removes the edit. Ids work as they do for materials.
- **Printability rules:** the limits of the print checks that come from no printer, material or fit table are a TOML file, `crates/acw-rules/data/printability.toml`, compiled into the app (F-504). It holds the steepest overhang that prints without support, 45 degrees from the vertical, citing Prusa's design guide, which gives 45 to 60 degrees by nozzle and settings. It holds the widest round hole that prints on its side, 6.35 mm, from GoEngineer's test prints by size, and the longest bridge, 10 mm, which UltiMaker, Hydra Research and Bambu Studio's own default agree on. No source gives a bridge length for each material, so all materials share it. The widest ledge that prints without support, also beside a bridge, is two nozzle diameters, after Hydra Research's rule for unsupported edges. The guide does not say whether that holds for a ledge all round. Bambu Studio's tree supports leave a narrow ledge on one side alone, but hold up an outline that lies further than one line width from the layer below all the way round. So such a ledge may be one nozzle diameter wide. An island is a gap of at least the target's thinnest layer. A sharp corner turns by more than 45 degrees, after Protolabs and eFunda on inside radii. It holds the steepest lean of a face the wall checks measure, 45 degrees from the vertical by the same rule, and the smallest feature as a count of nozzle diameters, one, citing the guide's section on thin walls, where a wall thinner than one perimeter does not print. The smallest text is one whose thinnest stroke or hole is one and a half nozzle diameters wide: 0.6 mm at a 0.4 mm nozzle, which Protolabs Network's table of design rules asks of embossed and engraved details in FDM, and Xometry of a text's walls and gaps. The letters then give the height, 3.8 mm for an "L" and 5 mm for an "e" at that nozzle, which agrees with the 14 points that the University of Zurich's guide asks for. Its values cite their sources the way materials do.
- **Print orientation:** each way to lay a part down gets four points from 0 to 1, and their weighted sum is its score, shown from 0 to 100 to a tenth (F-506). The sources say what each point measures and which way is better. They give no weights and no line between good and bad, so those are the app's own choice, made on ACW-88 before the first prints. All of them stand in `printability.toml`.
  - **Support**, weight 0.4: one half when the support takes a quarter of the part's own volume. Livesu et al. ("[From 3D Models to 3D Prints](https://arxiv.org/pdf/1705.03811)", Eurographics 2017) count the support volume among the costs of a way to print.
  - **Strength**, weight 0.2: how much of the material's strength along the layers is left for the main load. Prusa's design guide compares a print with wood, and [Hankinson's equation](https://en.wikipedia.org/wiki/Hankinson%27s_equation) gives wood's strength at an angle to its grain; the strengths along and across the layers are the material's (F-502). The main load is the axis the user named. Without one, it splits over the part's sides by the square of their length, as a wing is loaded along its span.
  - **Surface**, weight 0.2: the share of the surface that comes out without steps or marks of support. A step is as high as the layer times the cosine between the surface's normal and the build direction (Livesu et al.).
  - **Hold on the plate**, weight 0.2: one half when the part is 5 times as high as its foot is wide. The foot is as wide as what lies flat on the plate is at its narrowest, and no wider than a square of the same area. Bambu Studio's automatic brim looks at the same two things, a tall part and a small footprint. A part with nothing flat on the plate gets 0.
- **Fit feedback:** a report of fits, too tight or too loose, with a measured value if known, becomes a proposed correction: a new fit-table version, or a local change to the part. A fit-table correction lists the parts it affects, and each project moves to it in its own transaction (F-904, AD-13).
  - `acw_rules::feedback` names the one value a fit rests on, a clearance class or the hole shrink, and moves it by one step of the fit coupon, 0.05 mm per side. A measured size moves it further where the hole lost more than that beyond what the value assumes. A size that speaks against the report counts for nothing, and one more than 0.5 mm per side off is refused.
  - A correction for one part is a value on the feature itself, `fit_correction` in the graph, tied to the printer and the material of the print and to the size the design gave the feature (Appendix B, 4.3). The rebuild takes it in place of the table's while all three are the same.
  - At another size the correction waits. The feature takes the table's value again, so the part has the version it would have without it, and an undo or the old size brings both back (AD-14). The gate compares the part before and after each change and warns when a correction stops holding. The Checks tab names those that wait (`fit_flag::waiting`), but not where a print that shows the feature at its size of now was reported on: how that one fits is known.
  - A correction of the table moves a value only when the features reported on it agree, since every part takes it: one that fits, or that is off the other way, keeps it where it is. Press stays below sliding, and sliding below loose. The user's click saves it in the library, then `repin` moves every target of the project that pins the table it came from. When a part does not rebuild with it, the library's row goes back to what it was. An undo takes the project back and leaves the library.
  - A default table corrected this way has the source `corrected:<printer>/<material>`. It counts as not calibrated, since a print shows only some of the values. A calibration stays one.
  - The app does not replace a table the project has not moved to: where the library holds another one for the pair, only the part can be corrected.
- Pure functions with unit tests. The geometry worker receives finished numbers, never a fit rule.

### Checks and targets

- Every part has a manufacturing target: printer, nozzle, plate, material and fit table, from the project default or a per-part override (F-800).
  - `targets.lock` holds each target something is made for, with the whole printer profile, the whole material and the fit table, and how the print reaches the printer. `target` in `project.toml` names the default, and `target` in a part's file its own (Appendix B, section 2).
  - `set_target` is the only way to change one (Appendix A, 2.9). It keeps the values a target has pinned until the user asks for the library's, so a new calibration or an edited material changes no project by itself (AD-13).
  - The fit table is the user's calibration for the printer and the material where there is one, else the default. Both are found by the material's fit key, so a material the user added uses the tables of the one it was copied from. An imported printer has a calibration of its own, and the default tables of the printer it names in `fit_printer`.
  - The file is part of the project, and anyone may have edited it. The core checks a target each time it reads one. A target that breaks a rule is never used: the model summary names it with the reason, and setting the target again mends it, with the choices its entry still shows.
  - A project may hold a printer or a material this machine's library lacks. Its pinned values stay in use, also for a new target. Only newer values need the library.
  - A new project starts with the printer picked in Settings, the nozzle and plate it ships with, and PLA. Until the user picks one, that is the Bambu Lab P1S (F-500). A project from before this version has no target until the user sets one.
  - A target nothing is made for any more leaves the file. A print record therefore keeps the values it was printed with, not only the target's name (F-903, D-15).
- **Printer profiles:** the Bambu Lab P1P and P1S profiles ship as data. Profiles from OrcaSlicer and PrusaSlicer are imported from their profile files into the library database (F-500, F-801).
  - The built-in profiles are TOML files in `crates/acw-print/data/printers/`, compiled into the app. Each holds the build volume, the usable area (printable area, edge margin, exclusion zones and printable height, as the vendor's slicer limits a stock printer), the enclosure, the nozzles and the plates, with the nozzle and plate that ship with the printer marked.
  - A profile also holds the thinnest and the thickest layer each nozzle prints (F-500). The built-in ones take them from Bambu Studio's printer presets. Profiles got them with schema version 2. A target that a project pinned with version 1 takes them, and nothing else, from the built-in profile when it is read (NF-22).
  - A profile lists no materials, though F-500 names them. The materials are the library's (F-502), and each printer has a fit table for each of them (D-07). An import brings in none of the filaments a slicer lists for the printer, since the library's materials are enough (owner decision on ACW-53).
  - Every group of a built-in profile's values cites its sources: a title, an address and the day the values were last compared with it. A built-in profile whose values cite nothing, or cite a source it does not list, is refused. The checks are the rules engine's, shared with materials and fit tables.
  - A built-in profile holds, for each nozzle diameter it takes, the print settings Bambu Studio starts from: the values of the process preset its machine preset names for that nozzle, cited at a commit of Bambu Studio's repository. They are the layer height, the line width, the wall loops, the top and bottom shell layers and the sparse infill. Nozzles of one diameter share them. The mass estimate reads the walls and the infill (F-600), a wall check the line width (F-504), and the slicer handoff suggests them (F-509). An imported profile has none, since a slicer's machine preset holds no print settings. A target pinned before profiles had them has none until `set_target` takes the library's values again. Until then the mass estimate takes the settings of the built-in printer the profile builds its fits with (`fit_printer`), for the same nozzle.
- **Printer import:** `acw-print` reads the presets of an installed OrcaSlicer or PrusaSlicer from the slicer's settings folder: the system's folder for app settings, or the one its Flatpak uses on Linux (F-500). It only reads files, as data: the slicer never runs, and nothing is written there (NF-25). It reads on a blocking thread, outside the command queue (NF-05).
  - The import lists the presets the user saved, and the slicer's own presets for the printers the user added in it. It lists a name once, the user's own preset before the slicer's. One preset gives one profile, so a printer the slicer lists per nozzle size is imported per nozzle size. Importing a preset again takes its new values and keeps the printer's id, and so its calibrations.
  - A preset names only what it changes, so its settings are worked out through the presets it builds on. A vendor's preset builds on that vendor's alone, since vendors share names. OrcaSlicer keeps its own presets as JSON files up to version 2.4, and from 2.5 in one binary cache per vendor (`.opc`). The import reads both, and of two copies the newer one. It knows layout version 2 of the cache, the one every 2.5 release writes; another version is refused by its number, never guessed. PrusaSlicer keeps INI files.
  - The build volume is the slicer's printable area and height. The usable area is what every extruder reaches, less the excluded areas, which become rectangles; a slanted one takes the box around it. A layer height the preset leaves open is worked out as the slicers do.
  - What a slicer does not say stays unknown: the enclosure, and the nozzle's material where the preset leaves it open. A check that needs it says so. The one plate of an imported printer stands for the plate the user sets in the slicer. An imported profile cites nothing; it names its slicer and preset. Its name and vendor come from the slicer's file, so the import cleans them before they name the profile (NF-12). Only letters and digits of any script, ASCII punctuation and a few typographic signs stay; any other character, such as a control, invisible, tag or direction character, parts words as a space does. Words stand one space apart, in at most 64 characters. A profile read back from the library or from `targets.lock` is cleaned the same way, so an older import still reads and keeps its id when imported again. The preset's own name stays as the slicer wrote it, for the next import. A new imported printer's id names its slicer, such as `user-orcaslicer` and then `user-orcaslicer-2`, so no id carries the preset's words.
  - A resin printer, and a bed that is no rectangle, such as a delta printer's, are refused with the reason, since the size and fit checks need a rectangle. So is a preset that builds on one the slicer does not have, or whose values make no sense. A file that does not read is named, and the other printers are still listed. So is a preset that says neither what it holds nor which printer it is for.
- After each committed rebuild, `acw-checks` runs the live fit check against the usable volume (F-802) and the printability checks: overhangs, horizontal holes, bridges, islands, trapped support, minimum wall, smallest feature and sharp corners (F-504).
  - The limits are finished numbers from the part's target and the rules engine (AD-04); the worker only measures. A part made for no printer, or for a target that cannot be read, is not checked, and the issues panel says why.
  - A check is a core check or a worker check. A core check reads the rebuild the gate kept, such as its box, so it runs at once, also while the worker is busy or down. A worker check needs the kernel's shapes and goes to the worker's `check`.
  - The fit in the usable volume is a core check, and so is the size of a text, which reads the request and the names of the rebuild. After a committed change both show with the part's meshes, before the worker checks run, so a part that grows too big is flagged at once (AC-14). A part with no body, such as one of standard parts only, is not checked; the core says so as the worker does for its checks, and does not ask the worker.
  - The rebuild gate keeps each worker check's result by the part's version, the check and its limits, so the same part against the same limits is never measured twice (NF-09). A failure of the part's own is kept too. A failure of the worker's, a crash, a time limit or a kernel that did not load, in the check or in the rebuild before it, is reported until the part or its target changes, and the next call that runs checks, such as `check_printability@1`, tries again.
  - After each committed change the core shows what the gate kept. Checks that are not kept run after the viewport's meshes, one part at a time, outside the command queue ("Checks beside the queue"). A part whose rebuild failed is not checked, as the viewport does not rebuild it. The checks say which it was: the part does not rebuild (`not_built`), or the worker stopped its rebuild (`rebuild_stopped`), which says nothing about the part.
  - **Checks beside the queue** (NF-05). The core takes a question for the worker as a command of its own: the part's request and the limits. It asks the worker of the print checks without holding the queue, and keeps the answer in a second short command (AD-16). So a message, an edit or an export never waits for a check. What the gate keeps, it keeps by the part's version and the limits, so an answer for an older version never shows for a newer one.
  - When a change makes a running check outdated, the check may go on for 3 seconds: it often ends by then, and an undo takes the part back to it. Then its worker is stopped, and the part is checked as it is now. So it goes when the project closes: the next project's first check may then find a worker with its kernel loaded. An app that ends stops the check at once. Until its checks have their results, a part shows as being checked, never with the results of an older version.
  - `check_printability@1` runs the same checks on the part as the model a call sees, with the part's version in its answer. `orientation` checks it another way than it lies: as modeled, or `best`.
  - **Overhang:** a face that hangs over more than 45 degrees from the vertical, the low end of Prusa's 45 to 60 degrees, is a warning with its faces; the part may still print with support. These are working choices on ACW-57 that the owner can change: the same limit for every printer and material, and a warning and never a failure.
  - **Horizontal hole and bridge:** the top of a hole on its side and a roof held on both sides print without support up to a size, so they are judged by it and not as an overhang. A hole wider than 6.35 mm or a bridge longer than 10 mm is a warning with its faces.
  - **Island:** a place of the part that starts in mid-air is a failure, since its first layer has nothing to lie on. The part prints only on supports there, or turned.
  - **Trapped support:** a closed hollow whose roof needs support is a warning, since nothing can take the support out again.
  - **Sharp corner:** a sharp inside corner across the part's main load is a note. It says that a fillet or a chamfer makes the part stronger; the part prints either way. The check concerns only a part whose main load the user or the assistant named (F-506). For any other part it is left out, not listed under `not_checked`, unless the call asks for it by name.
  - A note is a result between a pass and a warning. It holds no status, so the part is Checked, its badge stays green, and Verify's `checks_pass` holds and says the note. It does not go in the summary of the assistant's turn.
  - A warning or a failure comes with fixes that were tried, where there are any ("Fixes for print findings", F-505).
  - These are working choices on ACW-100 that the owner can change: the limits, one bridge length for every material, an island as a failure, and corners only for a named load. A test print of holes and bridges on the P1S would confirm the limits.
  - **Minimum wall:** the material's minimum wall in perimeters times the line width of the target's print settings, Bambu Studio's outer wall line, such as 2 × 0.42 = 0.84 mm for PLA at a 0.4 mm nozzle. A wall thinner than that is a warning with its faces: it prints, but weak. A target without print settings, such as an imported printer or one pinned before they shipped, gives the minimum wall no length, so the check is not run and the result says why.
  - **Smallest feature:** one nozzle diameter, from the rules engine times the target's nozzle, such as 0.4 mm. A detail thinner than that is a failure with its faces, since the nozzle cannot draw it. The nozzle is always known, so this check always runs.
  - **Text:** a text too small to be read once printed is a warning with its faces and the height it needs (ACW-99). That height comes from the nozzle and from the text's own thinnest detail, so an `e` needs more than an `L`; it is rounded up to a hundredth of a millimetre. The result gives the text that misses its height by most. The check concerns only a part with text, so no other part waits for it to be Checked, and `not_checked` never lists it there. The user can accept it.
  - Both wall checks measure only faces within 45 degrees of the vertical, level, across the part as it prints. These are working choices on ACW-57 that the owner can change: the minimum wall a warning and the smallest feature a failure, one nozzle diameter, and walls measured level.
  - A check that cannot run for the target gives no result but a reason, under `not_checked`: it never counts as a pass.
  - **Verify's `checks_pass`** runs every print check that concerns the part on the staged workspace (AD-18). It holds only when none of them warns or fails, since a part is Checked only when its print checks pass (spec 4.9). A warning the user accepted before does not count against it, and the result says that the user accepted it. It is not checked for a part without a usable target, for a check that could not run, or when the worker crashed or ran out of time. After a step of Act it reads only what the gate kept; a check still to run waits for Verify.
  - **A change that waits** has its checks too (F-205). While a build waits for Accept or Reject, or a fix is under preview, each part it alters is checked on the staged workspace, one after another, once no part of the model waits for a check. They run in the checks' own worker, as those after a commit do. The gate keeps the answers by the rebuild and its target, so most are there after Verify, and a part does not run again after Accept. They decide nothing: Accept waits for none of them (AD-17).
- **The fit in the usable volume** (F-802) is measured on the part's bounding box as it prints: X and Y lie on the plate and Z points up. For a part that was laid down, the rebuild gives the box of the turned part (F-506), so the excess is given along the printer's axes. For any other part, those are the axes the user models in. A quarter turn about Z is tried too, since the slicer turns a part on the plate freely and the turn changes nothing about how it prints. A part that fits only once turned fits, and the check says so. The math is `acw_print::Usable::fit`.
  - The limits are the printable area less the edge margin on both sides, and the printable height. Where the box sits in model space does not matter, since the slicer places it on the plate.
  - The excess is how far the box reaches past each limit, in mm. A length within 1e-6 mm of its limit fits, so a 256 mm part fits the P1's plate in spite of the kernel's rounding.
  - A box that fits every limit is placed on the plate, inside the margin, clear of the exclusion zones, such as the P1's filament-cutter corner. It keeps 1 mm from a zone, or 0.01 mm where that leaves it no place ("Several parts on one plate"). Where every place reaches into a zone, the check names the zones in its way and warns: the box cannot say whether the part's outline clears them, as a round part's may. Zones that share a name, as an imported printer's do, are named once.
  - The box is the one around the rebuild's bodies. Standard parts are left out (F-401).
  - The result gives the box (`size_mm`) and the usable volume (`usable_mm`), each along X, Y and Z. A box past a limit fails with `excess_mm`, the excess along each axis as the part prints, 0 where it fits. A box with no place clear of the zones warns with `zones`. `turned` says the box fits only turned.
- **How a part lies on the plate** (F-506). The user picks it, and the part keeps it. The app proposes and never turns a part by itself.
  - The worker measures the ways to lie, and the rules engine scores each ("Rules engine"). `acw-checks` puts them in order: first the ways that fit the printer and have something flat on the plate, then those with nothing flat, then those that do not fit. Within each, the higher score comes first; between equals the part as modeled, then the lower one, then the first by name. So the same part gives the same order (NF-09).
  - The gate keeps the worker's measurements by the part's version, since they hold for every target and however the part lies. A new material, printer or main load only scores them anew.
  - The core scores a part after its checks, as one more step of the background work ("Checks beside the queue"). A part whose checks failed is not scored, unless it lost its face and needs another way.
  - A way is called better when it prints and the part as it lies now does not, or when it scores at least 1 point more. The panel then offers it with one click. This is a note, not a finding: it holds no status (AD-17).
  - The pick goes by the face's name, so an edit elsewhere keeps it. When an edit takes the face away, bends it or grows the part past it, the change goes through with a warning. The part then has no check results, so it is not Checked, and no file for the slicer, until it is laid down again. No other way takes its place (F-106).
- **An accepted warning** (F-900). The user may accept a warning of a check, such as an overhang they print with supports. `accept_warning@1` keeps in the part's graph what the check had found, for which target, and the user's reason.
  - Whether it still counts is derived each time the checks run (`acw_checks::acceptance::covers`), and stored nowhere (AD-14). It covers a warning of the same check on the same target, against the same limits, that names no face and no zone the user did not see, has no more faces without a name, and is no worse: by at most 0.01 mm or 0.1 degrees, the last digit the window shows, and no more of what a check counts.
  - So an edit that makes the overhang steeper brings the warning back, an undo of that edit covers it again, and a finding that got better stays accepted. A failure is never covered.
  - A check gives its worst value, not one for each face. A face that gets worse, but not worse than the worst one accepted, stays accepted. Faces without a name are counted, but not told apart. The user sees both in the row, which still shows what the check found.
  - `build_volume` reads only the part's box. Its entry holds for the very part it was given on, by its version and how it lies: a square plate has the box of the disc that cleared the zone.
  - The Accept form closes when the model changes, so a reason typed for one finding never goes to a worse one.
  - An accepted overhang, horizontal hole or bridge means that the part prints with support. The export for the slicer then answers `supports`, and the window says "Turn supports on in the slicer". The file carries no print settings, so the user turns them on there (F-509).
  - These are working choices on ACW-101 that the owner can change.
- A failed rebuild blocks the commit; a check finding never does. It holds the part at Modeled and shows as a warning, so unfinished work can always be saved.
- Check results are keyed by part hash and target, so an unchanged part is never checked twice. An AI turn runs the same checks on its staged revision before the preview, and the size check reads the bounding box that the rebuild returns, so an oversized part is flagged at once (F-802).
- **A change of target checks its parts again** (F-805). A result counts for a part version and the limits of its target, so a new printer, nozzle or material asks every check anew.
  - A check whose limits stay the same, such as the sharp corner's, keeps its result: the same part against the same limits measures the same (NF-09). What a stopped worker left without a result, a check or a whole rebuild, runs again.
  - The core compares the committed model with the one the window shows, so every way to change a target counts alike: the picker, an accepted build, a move to a calibration or to a corrected fit table, an undo. It compares the values the targets pin, not their names, so a refreshed target counts and a renamed one does not.
  - The list names each part that is made for something else: its lifecycle status before and after, the checks that came out otherwise, and the sizes that moved. The sizes come from the core at once (`acw_core::fits::moved_sizes`): the numbers features take from the fit table, and the thickness of each snap-fit hook's arm, which follows the material (F-503). Both sides are sized on the geometry as it is after the change, so a size an edit moved is not taken for the target's doing. The status and the checks fill in as the background work ends (AD-16).
  - What is filled in stands: a later edit is no part of the change. A part's checks measure its geometry as it is when they run, so a part that is edited before they end, or in the same step as its target, says that its geometry changed too: its version differs also for the old target (AD-14). A check that had no result before for the same reason, such as that of a part without a body, is no news, unless the new target had it tried again. A second change of target while checks still run joins the first, since nobody saw a status in between, and compares with what the parts were before both. If the parts are then made for what they were, there is no list.
  - The list belongs to the window. It is in no project file and nothing is derived from it: a part's status is still derived each time (AD-14). It goes when the user closes it, when the target changes again or when the project closes.
  - The list also names the way a part prints best on the new target, when that is another one than before by at least 1 point (F-506). How the part lies stays: the user picked it.
  - Splits (F-803) are R2. They join the same list when they exist.
  - `set_target` answers with the sizes that move (Appendix A, 2.9), so a model knows them before the parts rebuild.
- **Parts on default fits** (F-501). A part whose hole by kind, pin hole, dovetail slot or snap-fit catch takes its numbers from a default fit table, or from another calibration than the one the library holds for its printer and material, carries a note. A fit table holds no date, so the note says that the two differ, not which was measured later.
  - The note is derived on each publish from the model and the library (`acw_app::fit_flag`), and stored nowhere. It names the features, where their numbers came from (`fit_source`), the material the table is for, and the targets that can take the library's calibration of that printer and material (`ready`), while it holds one. A part with no such feature is never flagged. A part whose target breaks a rule has nothing to move to: its note asks to set the target again.
  - A default table corrected from prints still flags the part, since the coupon has not measured its other values. The note then says that the user's prints corrected it, and moves a project to one the library keeps as it does to a calibration (F-904).
  - It is a note, not a check: it holds no status and never keeps a part from Checked (AD-17), since a default table still makes a part that prints. This is a working choice on ACW-82 that the owner can change.
  - `apply_calibration@1` (Appendix A, 2.19) is the one click. Each target it names, or each one in use without names, that the library holds another calibration for takes it as its fit table, and nothing else: the printer profile and the material keep what they pinned, and an edited material still comes only through `set_target` with `refresh` (AD-13). The button on a part's note names every target that takes the same calibration, so a click moves one printer and material, the one the note names; the command palette also moves the whole project. All targets of a call move in one change, one transaction and one undo step. A default table is never moved to. Moving only the fit table is a working choice on ACW-82 that the owner can change.
  - Its answer lists each number that changed, by part, feature and name. The list comes from the core alone: `acw_core::fits::uses` gives each part's fit-table numbers as its rebuild sizes them, and `fits::changes` compares two models. `acw_tools::calibration::repin` is the step below the tool: it pins any fit table on a target, changes nothing else, and says which parts and numbers that changes. A table corrected through fit feedback (F-904) takes the same step, and a change of target (F-805) lists its numbers with `fits::moved_sizes`, which adds the arms of snap-fit hooks.

### Printer paths

| Path | How it works | Release |
| --- | --- | --- |
| File handoff | Writes a 3MF of the part on its target's plate, clear of the exclusion zones, with the target and the suggested settings, then opens it in Bambu Studio, OrcaSlicer or PrusaSlicer. The file is no slicer project, so the user picks the printer, filament, plate and process there | R1 |
| Bambu Connect | Slices on the command line, then opens the job with `bambu-connect://import-file` | R2 |
| Direct LAN | Reads status and AMS filaments over MQTT, uploads over FTP, starts after the user clicks Start | R3 |

**Opening a part in the slicer** (F-509) is one click. `acw-print` finds and starts the slicer (`open.rs`); `acw-app` keeps the user's pick and runs it off the main thread (`outside.rs`).

- The app looks for Bambu Studio, OrcaSlicer and PrusaSlicer: on Windows in the folders their installers use under Program Files and the user's own programs folder, then on the search path; on Linux on the search path, then among the Flatpaks. It only asks whether the files are there. It looks once in the background at its start, when the user asks, and again before each part it opens.
- The user's pick in the settings goes first. Until there is one, or while the picked one is gone, the first one found opens the part, in the order above, since the built-in printers are Bambu Lab's. This is a working choice on ACW-92; the owner can change it.
- The user can point at another program, such as an AppImage. On Windows only an `.exe` is taken: a shell would run a `.bat` or `.cmd` and read the file's path as part of its command.
- The slicer gets the file's full path as one argument, and no shell reads it. So a folder with spaces, umlauts or a shell's signs in its name works, and no name is read as an option. A Flatpak gets the file through Flatpak's file forwarding, since it may not see the project's folder.
- The slicer is a program of its own (NF-25). It outlives the app and gets none of its input or output, and an app that runs from an AppImage hands it none of the folders the AppImage added.
- That the program started is all the app knows. Whether the slicer then shows the part, only the user sees. Opening a file slices nothing and prints nothing (F-810).
- "Show in folder" selects the file in Explorer on Windows. On Linux it opens the folder with `xdg-open`, since the desktops share no way to select a file.

**Print time and cost** (F-510). The user's slicer works out what each part takes to print, in the background: the time, the filament, the support in it, and the cost from the price the user entered. `acw-print` builds the job and reads its result (`slice/`); `acw-app` decides which part is next and runs the slicer (`slicing.rs`). What follows are working choices on ACW-136; the owner can change them.

- **What is sliced.** Each part that has a target, rebuilds and lies within the printer's limits, of the committed model and of a change that waits. One past a limit says that it has no room as it lies. One whose box only reaches into an exclusion zone goes to the slicer, since its outline may clear the zone (F-802). The slicer gets the same 3MF as in "Opening a part in the slicer": the part as it lies on its plate (F-509).
- **Build plates** of the committed model are sliced too, each as one file (F-511). A plate on which something is in the way is left out: it says what, and no slicer would print it. A plate has support on when one of its parts needs it. Slicers are told to leave the pieces where they lie.
- **When.** Once the part's checks are done, since they say whether it needs support, and once the window has asked for nothing for a second. So a slider that is dragged starts no slicer at each step. The parts a waiting change adds or alters go first, then the altered ones as they are, then the selected ones, then the build plates, then the other parts.
- **Where.** The second geometry worker writes the file to the project's `.cache/export/` ("Checks beside the queue"), and it goes once the slicer is done with it. A thread of its own then runs the slicer, one part at a time and behind the user's other programs. It holds no model, so nothing in the app waits for it (NF-05). When the part changes, or the project closes, the slicer is stopped with all it started. After 5 minutes it is stopped too, and the part says that it took too long. Only an app that crashes or is killed leaves its slicer to end by itself.
- **Which slicer.** The one that opens the parts (F-509). When it has no preset for the printer or no filament for the material, another one found that has them does it. A program the user pointed at that the app does not know is never run for this, since its options are not known.
- **Which presets.** The slicer's own, as the user has them, or those it ships when it was never started: the app holds no copy.
  - The printer preset is the one with the printer's name and nozzle, or the one an imported printer came from.
  - The print settings are the ones that preset names as its default. The target's layer height, walls, shells and infill go over them (D-07). Support is on when a print check found a place that needs it, also one the user accepted (F-504), and off otherwise.
  - The filament is the one the material's values were taken from, or the slicer's generic one of the same kind. The material's own density goes over it when it is another filament's, or when the user edited it.
  - Two kinds of settings stay out, and neither changes a number. The scripts a user has run on each G-code are one: PrusaSlicer's command line runs them too, and many send the file to a printer, so the app would do that by itself after each edit (F-810). The address of the user's printer with its key or password is the other (NF-13).
  - The row names the slicer and the print settings, with the printer, the filament and the layer height in its tooltip, since the user can pick others in the slicer.
- **How.** The job gets a folder of its own in the app's cache folder, with a copy of the part's file and the presets written out in full: Bambu Studio's command line looks up no parent of a preset, and slices with its built-in defaults without a word. The slicer's settings folder for the job is an empty one there, so the user's is read and never written. No shell reads the command. The app reads the numbers from the G-code, and then the folder goes. A folder a crash left behind goes with a job an hour or more later.
- **What is read.** The time is the slicer's own estimate for the whole print, with what the printer does before the first layer. The filament's weight is the slicer's too. The support is what the G-code extrudes for it, with its interface. A result of 0 g counts as a failure.
- **What is kept.** The results stay in memory, for 256 parts and plates, by the file, the target with all its values, and whether support is on. So a changed part asks for new numbers, an undo has the old ones at once, and nothing of it goes into the project. Another slicer in use, and "Slice again", drop them all. "Slice again" is for a user who changed a preset in the slicer, which the app does not watch.
- **The price** of a kilogram is the user's, for each material, with one currency for all. The app ships none. It is kept in the app's settings and not in the project, and a cost is worked out when it is shown, so a new price holds at once.
- **When there are no numbers,** the part says why: no preset for this printer, no filament for this material, a slicer that did not start, took too long or refused, in its own words. A message names no path (NF-13). It is a note. It blocks nothing, changes no status, and the app's own estimate of the mass stays ("Mass properties"). Without a slicer the part says so.
- **The user can turn it off** in the settings. The app then runs no slicer by itself, and shows no numbers of one.
- The slicer is a program of its own, called and never linked (NF-25). Slicing prints nothing and opens no window (F-810). No model calls it: the assistant has no tool for it.

Compared with OrcaSlicer 2.5.4 on 2026-12-26: its window shows the app's numbers for the same settings, 11 min 46 s and 4.21 g for a plate of 60 x 40 x 3 mm, and 36 min 10 s, 9.52 g and 4.69 g of support for a table with a wide overhang.

`start_print` is a `never_ai` tool. Only the print dialog, which shows plate preview, filament and nozzle, can call it (F-810).

### Several parts on one plate

A build plate holds several parts that print at once (F-511). `plates.json` says which piece of which part lies where, and which plates are locked. Everything else follows from the parts and is never stored: how large a piece is, what the plate is made for, whether it can be printed, and its version (AD-14). `acw_core::plates` holds the plates, `acw_print::packing` finds the places, `acw_tools::plates` runs the tools, and `acw_app::build_plates` makes the slice the window shows. What follows are working choices on ACW-177; the owner can change them.

- **A piece** is one print of a part. A part that stands at four places in the project is needed four times (F-111), so four pieces of it are to be printed, told apart by a number. A pin that a joint takes twice is needed twice (F-507). These are the counts of the shopping list (F-706). A part that only holds a file to design around has no piece (F-704).
- **What is arranged.** The parts that are Checked or further, each with the pieces that are still to print: those the project needs, less those of this version that came out, less those on a locked plate. So a part with an open warning waits until the user mended or accepted it. The core gives the list, and the window's button sends it.
- **One target per plate.** The pieces on a plate are made for the same printer, nozzle, material, plate and fit table (F-800), so a plate never mixes materials. A part that gets another target lies on no plate from then on, and the next change of the plates takes it out of the file.
- **How a piece lies.** As the user laid the part down, or as modeled (F-506). On a plate it is turned about Z alone, in quarter turns, which changes nothing about how it prints. The packer knows a piece by its box and not by its outline, so an L-shaped part keeps the room in its corner free.
- **The distances** come from the slicers' own arranging, so that none of them moves a piece or warns:
  - 6 mm between two pieces, the default of PrusaSlicer. Bambu Studio and OrcaSlicer leave less.
  - 12 mm on each side of a piece that gets supports, as Bambu Studio and OrcaSlicer keep for their default supports, trees. It keeps them from the plate's edge and the exclusion zones too, where it finds a place that way.
  - 1 mm from an exclusion zone, as in Bambu Studio, and 0.01 mm where that leaves no place. OrcaSlicer 2.5.4 refuses to slice a plate where a part touches the P1's filament-cutter corner. A part's own file keeps the same distance.
  - Nothing from the plate's edge but the printer's margin. The slicers take a part that reaches the edge.
- **As few plates as it finds.** Each piece goes on the first plate with room, as far to the front as it goes. That is tried with the pieces in several orders, and what needed one more plate goes first in the next try. The best try counts, and what lies on a plate then moves to its middle as one. The fewest plates there could be is not worked out, since that would take longer than anyone waits. Twelve parts with fifteen pieces take about 0.1 s in a debug build.
- **The same every time** (NF-09). Lengths are whole hundredths of a millimetre and nothing is random, so the same parts lie the same way in every run and on every computer.
- **Arranging again** makes every plate anew that is not locked. **"Put on a plate"** for one part leaves the plates as they are: its pieces go where there is room, and the rest on new ones. So it may bring a part there that is not ready yet, and the next arranging leaves that part out.
- **By hand.** A piece goes to the free place nearest to where the user drops it, so no two ever overlap by a drag. A plate that is full, locked or made for something else refuses it.
- **A locked plate** stays as it is, such as while it prints: arranging goes round it, and nothing goes on it or off it. Recording its print still takes off what came out.
- **What stands still.** An edit of a part moves nothing on a plate. When a part grew so that two pieces overlap, or one reaches past the usable area, the plate says which, and it gives no file until the user moves the piece or arranges again. A piece that only lies nearer to another than a slicer puts it, by 0.5 mm or more, is a warning on the file.
- **A plate has a version**, the hash of its pieces' versions, the ways they lie and their places. The file is named after it, `plate-2-3fe45c01-print.3mf`, so the app sees from the name whether a file shows the plate as it is, and no file is written over (F-209).
- **The file** is a standard 3MF with no slicer settings, as a part's is (F-509). The user picks the printer, filament and print settings by hand, and the app names them.
- **Recording** a plate gives each part on it one record with its number of pieces, and a second one for those that failed (F-903). The pieces that came out leave the plate, and the failed ones stay for the next print. It is one undo step, and one entry of the timeline.
- **No model** sees the plates: the four tools are `never_ai`. What they do is the user's bench work, and a model has no wish of its own about it.

Checked on 2026-12-26 with OrcaSlicer 2.5.4 and Bambu Studio 2.8.2: both open the plates of the test car in their window with every piece where the app shows it, and slice all four. The G-code prints each piece with its middle where the app put it. Bambu Studio says on opening that it loads the shapes alone, as it does with every 3MF without its own settings.

## UI architecture

The Svelte UI is a thin view. It renders state the core pushes, sends commands back, and holds no model logic and no geometry.

### Talking to the core

- **Commands** (Tauri `invoke`) for requests: run a tool, accept or reject a preview, undo, send a chat message.
- **Hand edits** go through `edit_call`, with the tool, its input, the label for the history and the model revision the window showed. The core takes only a tool whose effect is `propose`, runs it through the registry like any other call and answers with the tool's result; a refusal is the result's error, not a failed command. It adds to a refusal what the window needs to word it (NF-19): the message without the place in front, and, for a wrong value, the reason as data (`acw_core::Why`), such as `not_above_zero` with the value. Both are left out of what the assistant reads, which stays the message alone. `edit_preview` answers the same for a live preview and commits nothing (F-107, F-902). Both list the places the change moves, each with its part (F-119). `edit_calls` takes a list of calls for one undo step, and answers with the last call's measurements and the warnings of all, or with the first refusal. It takes no `confirmed`, so a `confirm` tool in the list is refused. `edit_calls_preview` answers the same with what the change would do to the view, as the preview slice holds it for a change that waits (F-205). It is no slice, since nothing waits in the core: the window that asked holds it as long as its form is open. For a tool whose risk is `confirm`, the window first shows a confirmation dialog and sends `confirmed: true` only after the user's click there. The target picker is such a dialog: it names every choice and the parts that change with it, so its Change button sends `set_target` confirmed (F-800). So is a part's note on default fits in the Checks tab: it names the features and the material whose table changes, so its "Use calibrated fits" button sends `apply_calibration` confirmed (F-501). `fit_table_correct` is the one hand edit with a command of its own, since it writes the library too: it takes a part and the label, saves the corrected table and runs `apply_calibration` as `edit_call` would (F-904). The core makes the call's confirmation from it, bound to that tool and input, and only for a call that waits for one (F-209). Without it, the registry refuses the tool with `DENIED`.
- **History** goes through `history_read`, `edit_undo` and `edit_redo` (F-213, F-205).
  - `history_read` answers with the entries of the timeline that came or changed since a stamp of it, or with all of them ("Timeline"). It never waits for the command queue, so the tab opens while a part rebuilds (NF-05).
  - `edit_undo` and `edit_redo` take one step, or with `to`, the id of an entry, every step down to that one and the step itself. A step that undo or redo no longer reaches is `step_gone` and changes nothing. A step that fails on the way, as after a crash of the worker, stops there; the steps before it stay undone.
- **Tools** go through `tools_list`. It answers with the tools the right-click menu may offer: the `propose` and `read` tools a model may call too while it builds, so neither `ask_questions` nor `submit_plan`, which only a turn can use. A tool without an executor in this build is left out until it has one. Each comes with its `name@version`, effect, risk and input schema (F-120). A tool version never changes (tool layer rule 3), so the window asks once at start and holds no model state by keeping the answer (AD-01). It needs no open project.
- **Exports** go through `export_call`, with the tool, its input and the label for the action log (F-702). The core takes only a tool of the `export` group whose effect is `io` and refuses any other as `not_an_export`. It runs the tool on the committed model in its turn of the queue (AD-16). The answer is the tool's result, which names the file from the project folder. An export changes no model, so it makes no undo step; the action log keeps it (F-213). `confirmed` is the user's click for `open_in_slicer`, as for `edit_call`: the button names what it does, so no dialog follows. `export_show`, with the file an export's answer named, shows it in the system's file manager. The core shows only a file straight in the open project's `exports/`; any other is `not_an_exported_file`.
- **Slicer** goes through `slicer_look`, which looks again for the slicers on this computer, `slicer_use`, with one of those found, and `slicer_pick`, which opens the system's file picker for a slicer's program (F-509). The window never sends a program's path: a script in it could else have the app start any program. A slicer that was not found, or a file that is no program, is `not_a_slicer` and changes nothing. As with the limits, a pick the file cannot keep holds until the app closes.
- **Imports** go through `import_pick`, with the title and the filter of the dialog in the window's language (F-700). It opens the system's file picker, reads the file and looks at it, and answers with its name in the project, what it was called, its size and what it holds, or with nothing when the user cancels. The window learns no path and sends none. The kinds of failure are `import_unreadable`, `import_kind`, `import_bytes`, `import_pixels`, `import_broken`, `import_empty`, `import_faces`, `import_size` and `import_slow`. A file that the project lists and lacks goes back to its place, and the answer says so. The import itself is a hand edit: `edit_calls` with `keep_reference` and the call that uses the file. The core puts the file into `references/` first, also for the preview.
- **Print time and cost** goes through `slicing_set`, which turns the slicing in the background on or off, `slicing_again`, which looks for the slicers again and drops every result, and `filament_price_set`, with a material, what a kilogram of it costs or nothing, and the currency (F-510). A material that is not in the library is `material_unknown`. A price below zero or above a million, or a currency that is no three capital letters, is `price_invalid`. Neither changes anything.
- **Selection** goes through `selection_set`, with what the window clicked: a face or an edge of a body's mesh, by the mesh's handle and its face numbers, or a part by its id, and whether to add it. A mesh's handle is the hash of its content, so two parts of the same shape in the same place share one. The window therefore also names the part it shows there, and the core looks for the mesh in that part; without a part, it takes the first with this mesh. The core names it from the meshes slice (F-110). It also takes a list of features, each by its part and its id: the core selects the faces of each that show, as one entry per feature. When none of them has a face, the answer is `nothing_shown` and the selection stays. With `changed`, the parts and features of a timeline's entry, it selects the features that show, and a part as a whole when the entry names none of its features or none of them is left. When the project has none of the parts, the answer is `part_gone`. `selection_clear` selects nothing.
- **Chat** goes through `chat_send` with the message's text; the core adds the attached images and the selection (F-200). The answer comes once the message is in the conversation. The reply streams on the async runtime, apart from the command queue, so a rebuild never holds up a piece. Each piece goes out as an `agent:stream` event, `{turn, seq, text, thinking}`: `turn` is the reply's message id, and `seq` counts its pieces from 0. A piece with `thinking` and no text says the model has started to reason; text that follows ends it (F-302). Before a turn's first request, the core detects its model if detection has no answer for it yet, and waits 2 seconds for it at most. The reply's end comes as a patch. The reply starts in the same change that adds the message, so a stop or a project closing right after the message finds it. A message waits only for a command before it, such as the rebuild of one part; the print checks hold it up no more ("Checks beside the queue"). `chat_stop` stops the turn: the reply, keeping what it said and dropping the provider's call (F-309), a tool call or Verify that runs, or a wait for a click (F-209). The window sends `chat_stop` at once, not after the commands it sent before: such a command, such as a selection, may wait in the core while the turn's tool call holds the queue, and the stop must reach the turn to end that call (F-309, NF-05). So the core brings the turn's record up to date before it sends the patch that shows the turn: a turn the window shows is one a stop finds. `chat_confirm`, with `allow`, is the user's click on the call that waits; without one waiting it is `no_confirmation`, and a message while one waits is `confirmation_waiting`. `chat_approve` approves the plan card of a reply, with the user's edit of the plan or without one, and its build streams like a message's reply. `chat_accept`, with the label of the undo step in the window's language, and `chat_reject` decide on the build's change (F-204, F-205). `chat_correct`, with the reply of the plan, the id of a check and yes or no, says whether a correction the model proposed counts, while the change waits. One the model did not propose is `no_correction`. `chat_proposal_accept`, with the reply that proposed a project plan, the label of the undo step and the user's version of the plan if they changed it, puts the plan into the project (F-901). It is a hand edit that `set_project_plan@1` checks, so it answers as `edit_call` does, and a refused one leaves the card waiting. `chat_proposal_decline` keeps nothing of it. Without a card waiting, both are `no_plan`. `chat_offer_keep`, with the place of an offer among the conversation's offers and the label of the undo step, puts the decision the assistant offered into the project (F-212). It is a hand edit that `set_decisions@1` checks, so it answers as `edit_call` does, and a refused one leaves the card waiting. `chat_offer_decline` says no to it. An offer that does not wait is `no_offer`. `chat_attach_image` opens the system's file picker over the window, and `chat_detach_image` takes an image off the next message. `chat_new` starts a new conversation, and `chat_open`, with the id of an earlier one, shows that one again (D-11). Both are refused with the reason while a turn runs or a decision of the user is open. While the conversation shown cannot be written, they are refused as `chat_unsaved`, unless `drop_unsaved` says that the user lets it go. An id the project does not have is `no_chat`, and a file that cannot be read is `chat_unreadable` and changes nothing. Connecting a model is a change of its own, so the window's first snapshot names the model.
- **Keys** go through `keys_save`, with the provider and the key, and `keys_remove`, with the provider (F-306). The core hands the key to the OS keychain on a blocking thread, outside the command queue, since the keychain may wait for the user to unlock it. The answer and the patch say only whether a key is saved.
- **Model** goes through `model_set`, with the adapter (`anthropic`, `claude_code` or `openai_compatible`), the model's name and, for the OpenAI-compatible adapter, the server's address (F-300, F-313). `claude_code_check` looks for Claude Code again and asks whether it is signed in; in local-only mode it runs no program. `models_discover`, with a server's address, asks that server for its models and changes no setting. Both wait outside the command queue and answer with a patch of the models slice. The core checks them, keeps them in `settings.json` and connects the model; the conversation stays (UC-08). `models_detect`, with an adapter or for the model in use, detects what its model can do, unless detection answered for it already; with `again` it asks anew. `model_set_capability`, with an adapter, a capability and a value, or none to go back to detection, sets the value by hand and keeps it in `settings.json`. A value the adapter decides itself is refused with `model_invalid`, as is a token count that is not a whole number from 1 up (F-302). A name has 1 to 256 characters without spaces; an address is http or https, without a query. A refused pick is `model_invalid` and changes nothing. A pick the file cannot keep still takes effect until the app closes; the answer is then an `io` failure that says why the file did not keep it, and the settings say so.
- **Fixes** go through six commands (F-214, F-505). `fix_search`, with a part, looks for the fixes of a part that does not rebuild; one that rebuilds is `no_failure`. `fix_finding`, with a part and a print check, looks for the fixes of what that check finds, and previews the first; a check that finds nothing to fix is `no_finding`, and while another change waits it is `refused`. `fix_preview`, with a fix's place in the fixes slice, stages its calls in place of the fix previewed before; one that is not on offer is `no_fix`, and one whose calls fail this time, as after a crash, is `fix_failed` and leaves nothing staged. `fix_back` drops the previewed fix and keeps the others on offer. `fix_accept`, with the label of the undo step in the window's language, commits it. `fix_dismiss` keeps the last good state and clears the slice. While a fix is under preview, a message, an answer or a plan's approval is `fix_waiting`.
- **Target change** goes through `target_change_dismiss`, which closes the list of what the last change of target did (F-805). The checks that still run go on. Without a list it does nothing.
- **Panels** go through `panel_set`, with the names of the folded sections of the project panel and the size of each panel the user resized. The core keeps both in `settings.json`. A name it does not know is refused. As with the limits, a choice the file cannot keep holds until the app closes.
- **Privacy** goes through `privacy_set_local_only`, with whether the mode is on (F-304). The core keeps the choice in `settings.json` and answers with the change.
- **Materials** go through `materials_save`, with a material's id and every value the user can set, `materials_add`, with the material to copy and the new name, and `materials_remove`, with the id of an edit or an added material (F-502). `materials_add` answers with the new id and the revision. Values that break a rule are `material_invalid`, with the rule. An unknown id is `material_unknown`, a row that cannot be read and has nothing to start from is `material_unreadable`, and removing a built-in material without an edit is `material_builtin`. Without an open library, a change is `library_unavailable`.
- **Components** go through `components_save`, with every value the user can set and the id of the component to change, or none for a new one, and `components_remove`, with the id of an edit or an added component (F-402). `components_save` answers with the id and the revision. Values that break a rule are `component_invalid`, with the rule. An unknown id is `component_unknown`, and removing a built-in component without an edit is `component_builtin`. Without an open library, a change is `library_unavailable`.
- **Printers** go through `printers_scan`, which lists the installed slicers and their printer presets, each with the profile an import would keep or why it is refused, and changes nothing (F-500). `printers_import`, with the slicer and the preset's name, reads that preset from the slicer's files again and keeps it, so the window never sends a profile; it answers with the printer's id and the revision. A slicer that is not there is `slicer_missing`, a preset that is not there `preset_missing`, and one that makes no printer `preset_refused`. `printers_remove`, with an id, removes an imported printer; a built-in one is `printer_builtin`, an unknown id `printer_unknown`. `printers_set_default`, with an id, picks the printer new projects start with. As with the limits, a pick the file cannot keep holds until the app closes. Without an open library, an import or a removal is `library_unavailable`.
- **Recent projects** go through `recent_open`, with a folder of the list, and `recent_moved`, with that folder and the one where the user found the project (ACW-96). Both save the open project first, as `project_open` does. While a turn runs, or a change, a call or a previewed fix waits for the user, both are refused with the reason: one click in a list must not throw that away. A folder that is not on the list is `no_recent`.
  - **Folders that are gone.** The core looks whether each folder still holds its project after the library has opened, and again after `recent_look`, which the window sends when it shows the list. It looks off the command queue, one thread for each folder, since a drive that is not there can take many seconds to say so (NF-05, NF-06). `recent_open` looks too, waits 5 s at most, and then answers `recent_missing`. If the user opened or closed a project meanwhile, it opens nothing. A look from before a project was last opened says nothing about it.
  - **The list.** `recent_remove` takes an entry off it and leaves the folder alone. `recent_moved` replaces the old entry when the project it opened has the same name, and keeps the picture; otherwise the old one stays, still missing.
  - **Pictures.** `project_picture` hands the core a picture of the open project's model, a PNG of 1 MiB at most in base64. One of another project is dropped. `recent_picture` answers the picture of an entry.
- **First run** goes through `first_run_set`, with whether the guide is open (NF-18). The core keeps it in `settings.json` and answers with the change. As with the limits, a choice the file cannot keep holds until the app closes.
- **Problem reports** go through five commands (NF-16). `problem_note` keeps an error of the window in the error log: a refused command, never with its arguments, or a bug of the window's own code. `problem_report`, with what only the window knows, such as its size, language and graphics card, makes a report and answers with every text of it, and with the names of the project's files that would come along. It saves the project first, and it does not wait in the command queue, since a command may hang there: after 3 seconds it goes on without the save, or without the keychain's answer, and says so. `problem_report_save`, with whether the project comes along, opens the system's save dialog and writes the texts the window was shown last. The window learns no path. `problem_report_show` shows the saved file in the system's file manager. `problem_dismiss` closes the note on the last run. Without a report, a save or a show is `no_report`.
- **Limits** go through `limits_set`, with the four limits of an AI turn (F-209). A limit outside its range is `limits_invalid` and changes nothing. Limits the file cannot keep still hold until the app closes; the answer is then an `io` failure.
- **Pictures** go through `looks_set`, with whether the assistant looks at pictures of what it built (F-206). It holds from the next turn on. As with the limits, a choice the file cannot keep holds until the app closes. `build_pictures` answers with the pictures of the change that waits for the user's decision, each a PNG in base64 with its view and, for a section, where it cuts. It draws them from the meshes in the project's cache and keeps none.
- **Costs** go through `price_set`, with the adapter, the model and its input and output price in US dollars per million tokens, or no price to go back to the built-in one, and `budget_set`, with the adapter and what its replies may cost in a month, or nothing for no budget (F-305). A number outside its range is `price_invalid` or `budget_invalid` and changes nothing; so is either one for Claude on the plan. As for the limits, a change the file cannot keep still holds until the app closes, and the answer is an `io` failure.
- **Reads** go through `read_call`, with the tool and its input. The core takes only a tool whose effect is `read`, checks it in the registry like any other call, and runs it on the committed model in its turn of the queue (AD-16). A tool whose executor is the geometry worker, such as `measure@1`, goes to the worker. A read changes nothing, so it is not journaled. The action log keeps it with its answer as a `read` event, and a replay compares the answer (F-213).
- **Events** for pushes: `state:patch` (JSON diffs tagged with the revision), `agent:stream` (tokens and tool-call trace), `checks:update`. Each part's lifecycle status travels with the parts slice in `state:patch`: it is derived from what the patch already holds, so an event of its own would add nothing. The UI drops a patch older than the revision it holds. If a revision is missing in between, it asks the core for a full snapshot.
- **Meshes** through a custom scheme: `mesh://localhost/<handle>`, or `http://mesh.localhost/<handle>` on Windows. The core serves the file straight from the open project's `.cache/mesh/`, and looks up only a handle of 64 hex digits, so the scheme reads no other file. It reads on a pool of threads off the webview's, and refuses a file over 256 MiB, which no viewport could draw (NF-01). A handle names its content, so the answer may be kept for good. The reply lets only the app's own page read it the origin Tauri gives that page: `tauri://localhost`, or `http://tauri.localhost` on Windows, or the dev server in a dev build. No other page can read the project's meshes (F-810). The same scheme serves the image of a blueprint as `/image/<file>`, by its name in `references.lock`, from the project's `references/` or `.cache/import/`, and only as PNG, JPEG or WebP. Binary buffers load into Three.js without passing through JSON (AD-05). The content security policy lets the window fetch from the scheme.

### State in the UI

One Svelte store per slice, each fed only by events: project tree with lifecycle status, parameters, selection, chat and plan card, checks, settings. A hand edit such as a slider drag sends a tool call; the UI never edits its own copy (F-107, F-902).

- **Names.** Each part and each feature carries its name beside its id, as the core words it (D-03). The window shows the name wherever it speaks of the part or the feature: the project tree, the properties, the checks, the prints, the forms' lists, the palette, the assistant's calls and changes. It sends the id. Face names such as `floor.end` stay as tools take them, and a step in the history keeps the names of its time. The core's own messages still say ids; where the window shows one, it puts the names in their place. Two hand-edited parts with one name show their ids behind it.
- **Aliases.** Each part carries its aliases with the face name each stands for, so a form can say that a name is in use (Appendix B, 5.1, rule 5).
- **Feature properties.** Each feature carries its inputs as its add tool takes them, units in the names, and whether `set_feature` can change them. The panel gives each field a name in the user's language with its unit, such as "Distance (mm)", and the field's own name as its tooltip. What it only shows is in words, a line for each entry of a list: a position as "X 10 mm, Y 5 mm", a sketch's shape with its sizes, a feature by its name. A test puts every feature of the golden projects through this in both languages, and finds no code, no quoted id and no JSON. A field that can be edited holds the text as it is typed. A changed field sends `set_feature` with that one field. A field of a group, such as a pattern's `linear.count`, sends its group with that one field changed, because `set` takes whole fields. Lists are shown, not edited. The feature also names its sizes, those in its lists too, each with the parameters it uses: a size that is a plain number has a button that makes a parameter of it (`make_parameter`), with a name the window suggests (F-102).
- **Typed values** (F-107, NF-21). A number typed for a parameter or a feature's input without a unit takes the unit the value has: `0.3` becomes `0.3 mm` for a length and `0.3 deg` for an angle, with a comma for the decimal point too. The core does the same for every call (Appendix A, 2.1 and 2.25). Enter sends the field, and so does leaving it.
  - **After a refusal**, the field keeps what was typed, marked, with the reason beside it. Enter sends the same value again; leaving the field does not. Once the reason goes, as after "Keep the last good state", the field shows the value that holds. So does a field that is emptied, and the reason goes with it.
- **Intent.** Each feature carries its intent record: the reason, who wrote it (`user` or `ai`) and when, in UTC (F-207, D-09). The project tree shows the reason in the tooltip of the feature's line. The properties show it whole, with who wrote it and when, in local time. A feature whose record is missing says so, and its part does not rebuild (Appendix B, section 6, rule 6).
- **Gist.** Each feature says in one line what it is (F-107): what it makes of its inputs, such as `cut` or `slot` for an extrusion that cuts, its main size, and how many of it there are. The window words that as "Hole Ø13" or "Slot × 2". The core works it out from the feature graph with every parameter and table in it (`gist` in `acw-core`), so no number comes from the window (AD-04), and a part that fails to rebuild has it too. A size that does not evaluate is left out. For a bought part the gist is the part itself, such as "M3 × 8 screw".
- **Worked-out sizes.** Each feature in the parts slice also carries the sizes the rules engine worked out for it, such as the diameter of an insert's hole, by their names and in mm. No input holds them (AD-04), so the properties list them on their own (F-208).
- **Bought parts.** The bought slice lists the standard parts and the components of the whole project, each kind once: what it is, how many there are, and the features that place it (F-401, F-407). The copies of patterns and mirrors count, a part that stands in several places counts once for each, and a suppressed feature counts nothing. The names of a component's spec may come with a project from elsewhere, so they show as text (F-810, NF-12).
- **Imports.** The imports slice holds the project scale, the files the user brought in and the blueprints (F-700, F-709, F-103): each file with what it was called, its size, its source, its license, whether it may be passed on, whether the folder lacks it and the parts that hold it, and each blueprint with its values and where its image lies. The preview slice brings the blueprints as a waiting change would leave them. A part all of whose features are imports is a reference, and the window lists it as such.
- **History.** The history slice lists what undo would take back and what redo would make again, by the steps' names, and says whether earlier sessions are still being read, and the timeline's stamp, a number that goes up with every entry that comes or changes. The entries are no slice: ten thousand of them would travel with every change. While the History tab shows, the window asks `history_read` for what changed since the stamp it has. Each project that opens starts its stamps above those of the one before, so an old stamp gets the whole timeline of the new project (AD-01).
- **Project plan.** The plan slice lists the entries of the project plan in their order (F-901, "Project plan"): each with what it is called, the name the plan holds, its note and what it needs, whether its part exists, its status, whether it is finished, and which entries and questions it waits for. The open and the answered questions follow, then the entries to work on next, the first one first, and the parts that the plan does not name. It is empty while the project has no plan. The window sends an edit as a change to the plan it has when the edit's turn comes, so two quick edits both count.
- **Decisions.** The decisions slice lists what the project remembers, oldest first: each with its reason, the time it was made, and whether it is the user's own (F-212, "Project memory"). The window sends an edit as a change to the list it has when the edit's turn comes, so two quick edits both count. `decision_confirm`, with the words of a decision, says that it is the user's; one the project does not have is `no_decision`.
- **Panels.** The panel slice holds which sections of the project panel are folded and the size of each panel the user resized, as the app's settings keep them. The window takes them over when it starts and sends each change with `panel_set`; while an edge is dragged it waits until the size stays the same for 0.3 seconds.
- **Selection.** The selection slice lists what the user selected, as the AI will get it (F-110): the part, the kind (`face`, `edge`, `part` or `feature`) and the reference as tools take it (Appendix B, 5). A feature stands for all it made, such as the screws it places, with the copies of a pattern or a mirror, and stays selected while its part shows a face of it. Its reference is `{"feature": id}` with the id that tools take; only a row of Components selects features. A face is named by a name only it carries in its body. Without one, it is named by the name the fewest faces of its body carry, the first in name order on a tie, with `"expect": "all"`. An edge is named by the names of its two faces, and only when each face has a name of its own: an edge reference has no `expect` in the tool types (see "Open questions"), so the core refuses the pick with `edge_unnamed`. A part has no reference. The core owns the selection (AD-01). It keeps a reference while the model has its names, so an edit that keeps a name keeps the selection (F-106). A face whose name now names several faces, as after a cut splits it, is kept with `"expect": "all"`. An edge is kept while each name is carried by one face and the two faces still meet. The core drops a reference whose part is gone, or whose part was rebuilt without the name; a part that waits for its rebuild, or failed, keeps its selection. A project that closes or opens starts with none.
- **Chat.** The chat slice lists the conversation's messages, the images attached to the next message, the reply under way and the connected model's name. A reply under way holds the text it had when the slice was sent. The window adds each piece that follows, in the order of `seq`. After a missed piece it adds no more, and shows the reply in full when it ends. Messages show as text, never as HTML (F-810): what the user typed as they typed it, and a reply as "Text of a reply" below says. The slice also lists the plan cards: each with its state, the plan as the model proposed it and as the user approved it, and the last verdict. A card whose build waits for the user, or did, lists the checks the model corrected: the old one and the new one, each with what the core measured, the reason and whether the user said yes. The verdict has the ones they said yes to. A failed tool call says where it failed and which fixes the model was offered (F-214). The slice lists the project plans the assistant proposed too, each with what came of it. One that waits comes with the whole plan as it would be (F-901). It lists the decisions the assistant offered to remember, each with its reason, the one it takes the place of, whether it may come from outside text, and whether the user kept or declined it (F-212). The slice says what the conversation waits for: answers, an approval, a decision, a click or a word on a project plan (F-203, F-204, F-209). While a call waits for the click, the slice holds it: its reply, its id, the tool, its input and why it waits. The slice holds the limits of the next turn, and a reply that ended at a limit says which, what it allowed and what the turn had used. It holds the tokens and cost of the turn and of the session, which is the open conversation, also from before a restart, and the limits a running turn comes near (F-305). The slice also says what the model in use can do: whether it reads images, calls tools and reasons. Each reply says whether its model reasoned (F-302), and which model gave it, by its id (UC-08). A reply from a file written before the app kept that names none.
- **Conversations.** The conversations slice lists the project's conversations, the last used first: each with its id, the time it was last used, the start of its first message, how many images that carried, and why it cannot be read, if it cannot. It names the one the panel shows, why that one is not being saved, while it is not, and whether it came from a file this app did not write, or cannot tell (NF-12). The menu in the assistant panel's head starts a new conversation and goes back to an earlier one (D-11). Each entry is an action of its own, and the command palette lists the last nine (NF-20). First messages show as text, never as HTML (F-810).
- **Costs.** The costs slice gives, for each adapter, the tokens and cost of the month and since the app started, the budget with whether it is `ok`, `near` or `reached`, and the price of the adapter's model with where it comes from: `set`, `built_in`, `free` or `unknown`. It gives the open project's total over all its sessions, the month it counts, and why the library cannot keep the ledger, until it can. While some of a budget is left, the window writes what is used with as many digits as say so: "$0.097 of the $0.10 budget". Tokens without a known price are counted apart, so a cost never looks complete when it is not. The assistant panel's head shows the conversation's cost; a click shows the request, the conversation, the project and the provider's month (F-305).
- **Privacy.** The privacy slice holds whether local-only mode is on, the connections the core asked for in this session, oldest first, and why the settings file could not be read or written. Each connection gives its time, its purpose, host and port, whether the guard let it go, whether local-only mode was on and whether it is still under way (NF-17). The log keeps the newest 1,000 connections and counts the older ones it dropped; the window shows that count. The status bar shows "Local only" while the mode is on; a click opens the privacy settings (F-304).
- **Rebuild.** The rebuild slice says what the last change that rebuilt something took: the milliseconds, how many parts, and whether the geometry worker started for it (NF-02). It is empty until the open project has rebuilt a part.
  - **What counts.** The core times each rebuild that works, from the request to the worker's answer, and adds up those of one change. Opening a project is one change, however many parts it has. Each tool call of the assistant is one too: added up, a build of forty calls would seem to take forty times what its part does. A shape that is only previewed counts too.
  - **What does not.** An edit the core refuses, what Verify tries and what the search for fixes tries leave the last reading as it is: none of them is the model. So does a change that rebuilds nothing, as most undos, since the core keeps what it built.
  - **Only for the window.** The time stands in no tool result, no log and no file: it differs from run to run (NF-09).
- **Keys.** The keys slice lists the providers that take an API key, Anthropic and the OpenAI-compatible adapter (F-300), with whether the keychain holds a key for each, and why the keychain did not answer, until it does. Whether a key is saved is unknown until the keychain answers at start. The slice never holds a key (F-306).
- **Models.** The models slice names the adapter in use, or none until the user picks one, each adapter's model, the OpenAI-compatible server's address, and why the picked model is not connected, until it is. It says whether the app has looked for Claude Code yet, whether it is on this computer, its version and whether it is signed in once asked, and why asking failed. It says whether the server is on this computer, and for each of the last 8 addresses asked which models it offered and how many there were in all. It lists the Claude models the menu offers. The chat slice names the connected model (F-300, F-313). For each adapter with a model named, it lists that model's capabilities: each value, where it comes from (`fixed`, `set`, `detected` or `assumed`) and what detection found. It says whether detection answered, whom it asked, and why it failed (F-302).
- **Materials.** The materials slice lists the built-in materials in the order of F-502, each with the user's edit where there is one, then the materials the user added, by name (F-502). Each gives its id, its origin (`built_in`, `edited` or `added`), its values, and the sources of each group, where an empty list means the user entered the values. A material the user added also gives its `fit_material`. A row that cannot be read gives its error in place of values. The slice says whether the library database is open and its rows can be read, so edits can be kept, and why not.
- **Components.** The components slice lists the built-in components in the order of F-400, each with the user's edit where there is one, then those the user added, by name (F-400). Each gives its id, its origin, its spec with the sources, and the sizes nobody has measured with what each rests on: `published`, `typed` or `unknown`. A row that cannot be read gives its error in place of the spec. As for materials, the slice says whether the list can be changed, and why not.
- **Fits.** The fits slice lists every printer that can be read, the built-in materials, and a fit table for each pair: its four values, whether it is calibrated, the sources of a default table's values, and for an imported printer without a calibration the built-in printer whose defaults it shows (F-500). A pair whose kept calibration cannot be read shows its default and says why. The slice holds the coupon's steps and peg size for the report, and why the library's calibrations could not be read (F-501).
- **Printers.** The printers slice lists the built-in printers, then the imported ones, by name (F-500). Each gives its id, its origin (`built_in` or `imported`) and its profile, or why the library's row cannot be read. The slice names the printer new projects start with: the one the settings hold, or the Bambu Lab P1S when they hold none that is there. Every printer that can be read is one a target can take, so an import or a removal also changes what `set_target` offers (F-800). A project keeps the values it pinned from a printer that was removed since (AD-13). It also says whether an import can be kept, and why the library could not be opened.
- **Recent projects.** The recent slice lists the projects opened last, the last one first: each with its folder, its name, when it was opened, the SHA-256 of its picture and whether its folder is gone (ACW-96). A project that was opened since the app started also says when it was opened before that. The project plan names this as the last session, and the library does not keep it (ACW-131). It says why the list is not kept, while it is not. The start page shows the list while no project is open, unless the list is empty or the first-run guide is open. The project's name in the header opens the same list as a menu, with New, Open and Close below it. Opening, looking for and removing an entry are actions, and the command palette lists those of the last nine (NF-20). Names and folders show as text, never as HTML (F-810).
- **First run.** The first-run slice says whether the guide is open, whether the user picked the printer new projects start with, and how many seconds passed from the first start to the first part that was ready to print, once there is one. What each step still needs comes from the other slices, so the guide also follows what the user does outside it.
- **Slicer.** The slicer slice says whether the app has looked for slicers yet, which it found, what the user picked and why that cannot be used now, and the name of the one in use, which the buttons show (F-509).
- **Slicing.** The slicing slice says whether the app slices by itself, the currency, what a kilogram of each material costs, and what the slicer said of each part of the committed model (F-510). A part has its numbers with the presets they come from and the cost, or a code for why there are none with the slicer's own words, or neither while it waits. A part without a target or a rebuild is not listed, and none is without a slicer. It says the same of each build plate that can be printed (F-511).
- **Last run.** The last-run slice says how the run of the app before this one ended, when it did not end as it should: when it started, and whether it noted a crash. Without a crash noted, something else ended it, such as the computer going off. It is empty after a normal end, and once the user closed the note or saved a report (NF-16).
- **Answers to an edit** (F-107, F-900, NF-19). Only a refusal is red. It says where by names, then what is wrong, such as "Refused: Cover · Rib outline · Width. It must be above zero, not 0 mm." An element of the skeleton is of no part, so only its field is named, such as "At Y". A reason the window has no words for shows the core's own sentence, in English. A note, such as `FIT_UNCALIBRATED`, has the empty badge and the words of its row in the Checks tab, and a warning, such as `LOFT_SWINGS`, a yellow one. A note several features share shows once. The core's full message is the tooltip.
- **Checks.** The checks slice lists each part of the committed model in the model's order with its checks (F-504, F-802): its state, `checked`, `checking` while a check waits, or `unchecked`; what it is made for; one result for each check that ran, in the order of the check list, with the worst status; and why a check has no result, by a code the window words (`no_target`, `target_unusable`, `no_shape` for a part without a body, `not_built`, `rebuild_stopped`, `check_failed` or `worker_failed`) and the core's own words. A result is `check_printability@1`'s, with what was measured and its limit; every worker check lists its faces by name, and the fit in the usable volume its excess per axis or the zones in its way. The checks that could not run follow, each with the core's reason. The issues panel shows a part's results with a green, yellow or red badge, or an empty one for a note, and the faces as text (F-810), six of them at most and the number of the others. The checks that passed because the part has nothing of their kind, such as no bridge, share one row, "Also checked"; a check that could not run has an empty badge and says why. The part's own badge shows its worst result, but a part whose results all pass shows an empty badge while a check could not run. The slice also gives the warnings the user accepted (`accepted`): the check, the reason, and whether it means to print with supports (F-900). A warning's row has an Accept button, which opens a short form for the reason below the row and sends `accept_warning`. The row then says "Accepted" with the reason, has an empty badge, counts as a note for the part's badge, and has a button that takes it back. A failure has neither button. Both are actions the palette lists (NF-20); the right-click menu offers neither (AC-23). A warning or a failure that is not accepted also has "Fix…", which starts the search for its fixes (F-505); it is grey while a change waits or the assistant works. The click also frames the faces found, as Show does, with some of the part around them and in the middle of what the card with the fixes leaves free, so the preview is not behind the card. Each part also gives how it lies on the plate: the face or the direction up, the main load the user named, why it cannot lie there any more, the best ways with their points, whether the first one is worth turning the part for, and whether they wait to be scored (F-506). The first row of the part, "Print orientation", shows it. A finding that names faces has a Show button, an action the palette lists (NF-20): it selects the faces through `selection_set` and frames them in the viewport, from where the camera looks. When all of them face away from it, as an underside does from above, the camera goes to their side. A part on default fits carries its note (`fits`, see "Checks and targets"), which the panel shows below the results with an empty badge, as "Default fits" or "Different calibration". Its button opens Settings, Printers and calibration, or, once the library holds a calibration to move to, sends `apply_calibration` for the targets of that calibration; the list of the target change slice then says what that did. A feature whose correction from a print waits for another size has a note too (`waiting_corrections`), "Correction not in use", with both sizes and what the feature takes instead (F-904).
- **Collisions.** The collisions slice says how the committed assembly goes together (F-112): `nothing` while no part has a place, `checking` while a pair or a rebuild waits, or `checked`; the clearance; the findings, the largest overlap first and then the smallest gap; what touches; what could not be compared, and why; and how many pairs there are and how many wait. A finding has its two sides, each with its place, its part, the bought part in it or the body, and the faces, and the volume of the overlap with the size, depth and middle of its largest piece, or the gap with its two nearest points, in the project's space. An overlap also has a mesh of its shape with its pose, so the window works nothing out.
- **Components in a part.** Each part of the checks slice lists the components it holds that nobody has measured in full, or that the library holds other sizes of: the component's id and name, the features that place it, the open sizes with what each rests on, and whether the library's are newer (F-402, F-414). The window words them.
- **Target change.** The target change slice says what the last change of target did, or is empty (F-805, see "Checks and targets"). It holds the model revision that made the change, and the parts in groups by what they were and are made for: another target, another fit table for the same one, with where both tables came from, or other values. Each part gives its status before and after, the checks that came out otherwise with their results, why a check has no result, each size that moved, in mm, the way it prints best now when that is another one, and whether its geometry changed too. The Checks tab shows it above the parts' checks: what changed about the target, how many parts were checked again, or how far the checks have come, then the parts that changed, and the names of the others. After Change in the target picker the window opens the tab at the list; an undo or an accepted build only fills it. Its Close button sends `target_change_dismiss`, an action the palette lists (NF-20).
- **Lifecycle.** Each part carries its lifecycle: the status, the number of failures and of warnings that hold it at Modeled, the number the user accepted, whether it does not rebuild, and whether its prints are outdated (F-900). The project tree shows it at the end of the part's line, as the mockups word it: "Modeled · 1 warning", "Modeled · 1 failure, 1 warning", "Checked · 1 accepted", "Planned · does not rebuild", "Modeled · print outdated". Its tooltip says what the status means.
- **Next step.** Each part's lifecycle also carries its next step and its blockers (F-906). The bar of the bottom panel names those of the part in view, the one the viewport's "made for" line names, also while the panel is minimized: "Next step: pass the print checks, blocked by Overhang 62°". Each blocker is a button and an action the palette lists (NF-20), and a click jumps to its cause. A finding opens the Checks tab at its row, and selects and frames its faces as Show does. The checks without a result are one entry, which opens the part's checks. A part that does not rebuild looks for its fixes, a target the checks cannot use opens the picker, and a print opens the panel with the prints at its record. The cause flashes for a moment. A rebuild that stopped opens the part's checks, which say why. A running rebuild is named, not linked: the user waits it out. The mockup counts the findings ("blocked by 1 warning"); the bar names each, since each has its own faces.
- **Prints.** Each part carries its print records, newest first: the id, what the part was called then, which shows when it is called something else now, the first 8 digits of the version, when it was recorded, the result, the note, the target's name, what it was printed with as the "made for" line words it, or none when the record's values do not read, and whether it is outdated, and by which edit (F-903, F-905). A record of more than one piece says how many. The core works out a part's version only when the part has records. The project panel shows the records of its open part, and in Print prep the panel on the right those of the part on the plate, with "Mark as printed…": a short form for the result and a note that sends `record_print`. The form says that it records the part as it is now. It closes when another part comes into view, so its note never reaches another part. It stays open, with its note, through a change of tab or mode. Each part's "Mark as printed…" is an action, so the palette lists it (NF-20). The right-click menu does not offer it, since the menu offers no tool a model may not call (AC-23).
- **Fit feedback.** Each print lists the holes, seats and joints it still speaks for, with the size printed, whether the size comes from the fit table, and what the user said (F-904). What was said of features that have changed since is listed apart. One print asks "Did it fit?" in the project panel, among those on the printer and in the material the part is made for now: the newest of the part's version now, else the newest that still shows a hole, a seat or a joint. Where the only print of this version is on another pair, it says to print again. The print that asks offers Fits, Too tight or Too loose for each feature, a measured size where one does not fit, and one button for all that is still open. Each answer sends `report_fit`. A click on a hole's face in the view highlights its row, and the row's name shows the hole in the view. Where something does not fit, a card proposes the correction, from a preview of `propose_fit_correction`: for this part, and for the fit table with every other part it changes, the recommended one first. The part's button sends that tool. The table's sends `fit_table_correct`, which names only the part: the core works the numbers out again, so the window sends none (AD-04). The part's card then says which parts to print again. The checks slice marks a part on a corrected default table "Corrected fits".
- **Plates.** The plates slice lists each part whose target can be used, on the plate it is made for (F-506, F-801, F-802): the size of the printable area, the height, the margin to keep free, the exclusion zones with their names, and the pose to draw the part's mesh with. The pose turns the part the way it lies and puts it where the file for the slicer puts it (`acw_app::plate`, `export_slicer_3mf::placement`), so the window works no number out (AD-04). A part has no pose until it is rebuilt, without a body, and while it cannot lie as it was laid. The preview slice holds the same list for the staged model. Only Print prep shows either.
- **Build plates.** The build plates slice lists the plates by number (F-511, "Several parts on one plate"): whether each is locked, what it is made for, its printable area, its pieces, whether it needs supports, whether it can be printed as it is, and whether its file is in `exports/` as it is now. A piece gives its place, its size, its turn, the pose to draw the part's mesh with, and what is in its way: the plate itself, another piece, or one that lies too near. What waits for a rebuild or a check is empty, not guessed. The slice also gives how many pieces of each part the project needs, how many are printed and how many lie on plates, and what is to be arranged next. It is of the committed model alone. The window works no place out, not even during a drag: that only moves the picture until the core answers (AD-01).
- **Analysis.** The analysis slice holds what Analyze mode reads of the parts together (F-600, F-608; `acw_app::analysis`). Each part gives its size and its lowest corner as modeled, its volume, how many pieces of it the project holds, their mass together, and why it has no mass: `waits`, `not_built`, `empty`, `no_target` or `refused`. The slice gives the sum, how exact it is, which is as exact as its least exact part, the number of pieces, the centre of mass, the mass of the pieces it is of, whether that is the centre at the parts' places, and which parts count in the sum and not in the centre since they stand nowhere. One part's mass and centre stay with the part ("Targets" below). The window adds nothing up (AD-04). The slice is there in every mode; only Analyze mode shows it.
- **Shopping.** The shopping slice is the list as the tab shows it (F-706; `acw_app::analysis`): each part to print with its count, material and grams, the filament of each material, each thing to buy with where it is used, its price, pack, supplier, packs and cost, the threads with more clearance holes than screws, the currency and the sum. The window works out nothing of it (AD-04). While a rebuild is on its way, the grams of its part wait, and the counts are right at once, since they come from the features.
- **Meshes.** The meshes slice lists each part in the model's order with its state: `ready`, `building` while it waits for its rebuild (still with the meshes it had), or `failed`. Each body with a mesh gives its handle, its triangle count and the names of each face in the mesh's order. `error` says why a part failed or a body has no mesh.
- **Targets.** The project slice and each part carry what they are made for (F-800): the target's name in `targets.lock`, whether it is the part's own, and the names of its printer, nozzle, material and plate, or why it cannot be used and which choices it still names. The window words them as the "made for" line in the user's language. The project tree shows it under the open part, with the part's estimated mass for that target once the viewport's rebuild of the part is known: the mass, the material, the walls and the infill, and the volume and the centre of mass in its tooltip (F-600). The viewport shows the one of the part selected last, or the project's while no part is selected. A click on a line opens the target picker beside it. From the palette, the picker of a part that is not open stands at the line over the model. The targets slice holds the picker's choices: the library's printers, each with its nozzles and plates, and the materials, with those that only the project's own targets still hold. The picker sends `set_target` with every choice, so what the user saw is what is set, or with `follow_default` for a part that follows the project again. Where the model's targets change while it is open, as after an undo, it starts again from the model.
- **Preview.** While a build's change waits for Accept or Reject, or a fix is under preview (F-214), the preview slice says what it alters; otherwise it is empty (F-205). The core compares the staged workspace with the committed model. It lists the project's target and each part's own where the change alters its choices or its values (F-800). It lists each named parameter whose expression or value changes, with both before and after, so a parameter that follows a changed one is listed too. It lists each part the change adds, removes or alters: its own fields, such as an alias or how it lies on the plate, and its features added, removed, moved or changed, each changed input before and after, as the feature's add tool takes it. A part that uses a changed parameter counts as altered, though its graph is the same. An altered part gives its size along X, Y and Z and its volume from each rebuild, and its estimated mass for the part's target in each model (F-600). A part whose rebuild the change leaves alone has the same rebuild in both models, weighed for each model's target, so a part whose mass alone changes, as with another material, is listed too. The slice holds the ghost: the staged meshes of each part whose rebuild request the change alters, as the meshes slice holds them. The gate rebuilt those parts when each call was staged, so the ghost needs no rebuild of its own. A ghost whose result is gone waits as `building` and is rebuilt after the model's waiting parts. It lists each element of the skeleton and each place that the change alters, moves or mends, with where it was and where it goes, so the ghost of a part that only moves is its own mesh at the new place (F-111, F-117). It names each smooth loft that swings out too far since the change, with the number and the two profiles, as the tool's warning does (Appendix A, 2.2). It lists the sizes the change alters in each part both models have, for the labels on the ghost (`acw_core::resized`, F-109): the feature, the size, by how much it grows or shrinks, in mm or degrees, and the names of the faces it acts at, such as an extrusion's end for its length. The numbers are those of the two rebuild requests, so parameters, fits and strength rules are already in them, as in the list of the target change slice (F-805). A size is a length or an angle: a position, a turn and a count are none. A change under 0.005 is left out, since the app shows two decimals (NF-21), and so are the sizes of a feature the change adds. For each part the change alters it gives the print checks on the staged model, as the checks slice gives those of the committed one, so Compare shows both. It gives what the slicer says of each part the change adds or alters, as the slicing slice does for the committed one (F-510). No value in the slice comes from the model.
- **Skeleton and places.** The skeleton slice gives each element with its kind, its values as `set_skeleton` takes them, where it is in the project, and why it is nowhere when a value does not evaluate (F-117). The places slice gives each place with its part, its values as `place_part` takes them, and the pose to draw the part's mesh with: a turn and a move (F-111). A place held by a face waits for the part's rebuild and keeps its last pose meanwhile. A place that cannot be worked out has no pose and says why (F-106). The window works no pose out. Both slices are in every mode; only Assemble mode shows them.
- **Fixes.** The fixes slice holds the last failure the user has not dealt with, or the finding of a print check they asked to fix, or nothing (F-214, F-505). It gives the error or the finding, the label of the hand edit that was not made, or none for a part that was broken when its project opened, the fixes found so far as data, whether the core still looks, why the search for a finding's fixes broke off, if it did, and which fix is under preview. That fix's change shows in the preview slice, with its ghost. A card over the viewport shows the slice: what failed and where, each fix with a Preview button, and always the way back to the last good state. For a finding it also says what the check finds after each fix, and it takes the keyboard's focus, which goes back to the finding's row when it closes. The window words all of it but the core's own message (NF-19).
- **Parameters.** Each parameter says who uses it: the features, the other parameters, the skeleton and the places. The list adds a parameter, renames one in place and deletes one that nothing uses; while it is used, its row names its users and its delete button is off (F-102). Each is one tool call and one undo step, and an action the palette lists (NF-20).
- **Sliders.** A parameter written as a plain number with a unit gets a slider. Its range and its steps are a view choice, not model data. It goes from zero to twice the value, so it moves back to the middle after each commit, in about 120 round steps with the value itself on one of them.

### Viewport

- **Drawing:** each body's mesh is drawn with its edges. Standard parts and components are drawn the same way in a darker grey, so the user sees what is not printed (F-401, F-400). They can be picked and measured like a body. An imported file is drawn as they are (F-704). Where one lies flush with a face of the body, such as a countersunk head, the standard part shows. A seam, an edge with the same face on both sides, is never drawn. A part that waits for its rebuild is drawn see-through. The window keeps a mesh it read under its handle, with the meshes of the view before, so an undo draws without reading again. Parts waiting for a rebuild, and parts or meshes it cannot show with the reason, are listed in a corner of the viewport (F-109). A part that does not rebuild has a button there that looks for its fixes (F-214).
- **Lines between smooth faces** (F-109). An edge whose faces meet smoothly ("Caches and meshes") is drawn at 30 % of the strength of a sharp one, so the form reads from its sharp edges. Every line is one pixel wide, since WebGL draws no other width. The view menu offers three ways: like sharp edges, lighter, which a window opens with, and hidden. Each is an action, so the palette lists it (NF-20). The setting belongs to the window, as transparency does, and holds in every mode and for the ghost.
  - A hidden line cannot be picked. A click there picks the face, which stays pickable. A smooth edge picked before keeps its mark.
  - A screenshot shows the view as it is, so a hidden line is not in it.
- **Picture of the project.** One second after the model last changed, and not while a reply streams, the window draws it once for the list of recent projects, 560 x 315 pixels, and hands it to the core as a PNG (ACW-96). It shows every part from the isometric corner, where the parts stand once any has a place, without the grid, the selection, a cut or what the user hid, and with the lines between smooth faces lighter, whatever the view's setting. The ground is see-through, so one picture fits both themes. It is drawn beside the view, on the view's own WebGL context and with what the view already has on the graphics card.
  - **The page never waits for the graphics card** (NF-05). Reading a canvas, or copying one to another, holds the page until the card has done all it was given, and nobody gets an answer meanwhile. So the picture goes into a buffer of the card, and the page asks every few milliseconds whether it is there, as [MDN's advice for WebGL](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices) has it. Whatever else reads what the card drew has to do the same.
  - **It waits for a reply that streams** (F-309). On a computer without a graphics card the browser draws in software: every frame of the page queues behind the picture, and the one call that fetches it at the end took up to 150 ms on GitHub's machines, against 2 ms elsewhere. Nobody waits for the picture, so it is drawn a second after the reply has ended.
  - **Once for each model.** A slow card may take longer than the second before the next picture, so the same model is not drawn again while its picture is on the way. The core takes a picture of the open project alone: one that comes after the project closed is drawn again when the project next opens.
- **Placed parts.** In Assemble mode each part is drawn once at each place it stands at, by the pose the core gives (F-111). A mesh is read once, however many places show it. A part without a place is drawn as modeled, at the project's origin, and the left panel lists it as not placed. A place without a pose draws nothing, since any spot would be a wrong one. Every other mode draws each part once, as modeled. Switching to Assemble mode or back fits the view, and the ground grows with what stands on it.
  - **The skeleton** is drawn in dashed lines over the parts, each element with its name: a plane as an outline with a faint sheet, an axis as a line, a point as a small cross. They reach a little past the parts. The element whose form is open shows in the accent colour. Elements cannot be picked in the view.
  - **Picking and measuring.** A click picks a face of the part, not of one place, so the selection and the chat hold the same reference in every mode, and the marks show at every place. Measuring takes the place into account, so two places of one part are measured against each other ("Measuring" below).
  - **Ghost.** A part that moves shows its ghost at the new place, and is see-through at the old one. A part that changes shows its new mesh at each of its places.
- **Blueprints** (F-700, F-103) show in Design and Assemble mode, where the user models, each image on its plane at the size the core gives.
  - An image hides nothing. It is drawn see-through, 60 % strong until the user changes that, and without writing depth. Seen from behind it is mirrored, as a drawing on glass is. An image larger than the graphics card takes is drawn smaller; its points keep the pixels of the file.
  - **Its form** turns the view straight on the image once, beside the form, so the user can click the two points, which show as numbered marks. When the user types the distance, the image stays where it is on the screen and the model changes its size around it. Closing the form without a change brings the view back.
  - **A lock**, on from the start, lets every click go through the image. Without it, a click that hits nothing else opens its form (F-704). It takes part in no selection, since no tool takes a reference to it.
  - Showing and hiding one is view state in the window, as for a part.
- **Exploded view** (F-109). In Assemble mode a slider moves the parts apart, each along the way it comes off, until every one stands free. Only the view moves (AD-01): no call goes to the core, a measurement is of the parts where they stand and says so, and at 0 the parts are drawn from the same numbers as before.
  - **What moves.** A part at one of its places is one piece, and so is what one feature of it buys, such as four screws. Hidden parts are left out, and hiding one works the ways out again.
  - **Which way.** The window follows Li, Agrawala, Curless and Salesin, "Automated Generation of Interactive 3D Exploded View Diagrams" (SIGGRAPH 2008). It takes one piece after another away, each time the one with the shortest free way along X, Y or Z. A way is free when nothing that is still there stands in front of the piece. Straight lines through the drawn meshes say so, 0.5 mm apart or wider, at most 512 along the longest side. What runs into something else by more than 0.25 mm there, such as a screw in its thread, does not block it. Where no way is free, the least blocked one is taken. The piece that touches most others stays where it is, and of several the largest: the chassis of a car.
  - **How far.** Put back in the other order, each piece stops where its box is clear of every box that is there already, with room between them. The parts of a subassembly go along with what they come off. A dashed line leads from each piece back to where it came off.
  - **Same input, same picture.** Nothing of it is random, and no clock decides it. It is found in slices of 8 ms, so the page answers meanwhile (NF-05): about 0.3 s for 20 pieces of a car, and 2 s for 100.
  - **The camera** glides back until all of it shows, and returns to where it was. Once the user has turned or moved the view, it keeps that direction. With reduced motion, everything jumps. The skeleton and the ground are not drawn meanwhile, since the parts do not stand on them.
  - **It ends** with its button, with another mode or project, and when a change waits for Accept or Reject, since that shows against the parts where they stand.
- **A collision** (F-112). Show on a finding switches to Assemble mode, puts the parts together and shows both, also hidden ones. The two bodies it is about are see-through and all others faint, so what they share stands out in solid red through both, with a ring round it that keeps its size on the screen. A gap shows as a line between the two nearest points, with the two faces tinted. At a finding inside one part, all but its bought part is see-through.
  - The camera goes there once and keeps its direction. It frames the smaller of the two things with half as much room again, or what they share when that is larger.
  - It ends with Done, Show once more, another mode, Explode, a waiting change or another project. It ends with the finding too, once the comparison after an edit has finished. While that runs, the marks go and come back, and the camera stays.
- **One part on its plate.** In Print prep the view shows the part in view alone, by the pose of the plates slice (F-506, F-801). Without a part in view it is the last one that was, and else the first of the mode's list. The window never selects it by itself, since the AI reads the selection (F-110). Bought parts in it do not print, so they do not show (F-401). A hidden part shows on its plate all the same.
  - **The plate** is a sheet in 10 mm squares with its two lengths, the margin to keep free as a dashed line, and each exclusion zone in red with its name. It cannot be picked. It takes the place of the ground grid.
  - **The camera** shows the whole plate when it appears, and so does each standard view. It stays where it is when another part lies on the plate. A fit report brings the part near, or its small holes could not be clicked, and so does "Fit view".
  - **An empty plate** says why: the part has no target or one that cannot be read, the face it lay on is gone, or it has no body. All but the last have a button to the way on.
  - **Ghost.** A waiting change of the part, or of how it lies, shows its ghost on the plate of the new target. A change that alters another part switches the window to Design when it arrives, where the user sees all of it (F-205). While it waits, the user may come back and put any part on the plate.
- **A plate with its pieces** (F-511). When the user opens a build plate in the list, the view shows it with everything on it, each piece by its own pose. A click picks one piece and selects its part, and a right click still finds the face under it (F-701). Only the picked piece is tinted.
  - **A drag that starts on a piece** moves the piece, and one beside it turns the view. A press that hardly moves is a click. The piece follows the pointer at the height it was grabbed, inside the plate, and when it is dropped the core puts it at the nearest free place. On a locked plate, while a change waits and while a measurement or a cut is open, a drag turns the view as it does elsewhere.
  - **Measure** takes two points of one piece. Two pieces lie where the plate puts them, which says nothing about the project, so a second piece starts a new measurement.
  - A waiting change, the fit report and a part that lies on no plate show the part alone, as above.
- **One thing at a time.** In Analyze mode the view shows what the mode speaks of (F-600): all parts where they stand, as Assemble mode draws them, one part alone as modeled, or two beside each other. It is fitted when that changes, and stays from one tool to the next. A part that is asked for by name shows although it is hidden.
  - **Side by side.** The second part stands to the right of the first, in line with it and on the same ground, with a gap of a share of the wider one. Only the picture moves it (AD-01). A change that waits stands there in place of its ghost: the saved part on the left, the changed one on the right.
- **Overhang map** (F-600, F-504). Each face shows in the colour of the angle by which it leans out over nothing, from the vertical, as the part lies on its own plate. The core gives the way the part prints and the limit; the graphics card reads the angle off the exact normals of the mesh, pixel by pixel. So a round face changes its colour along a clean line, and the window works no angle out for a number it shows.
  - **The steps.** Three steps up to the limit in blue and three past it in orange: with 45 degrees that is 0, 15, 30, 45, 60, 75 and 90. An angle up to 0.05 degrees past the end of a step still belongs to it, so a chamfer of 45 degrees prints. Grey is what does not lean out, and what lies on the plate.
  - **The colours** go one way in lightness within each hue. In both themes any two of the seven stay at least 11 apart in OKLab (times 100) as normal sight, protanopes, deuteranopes and tritanopes see them, by the matrices of Machado, Oliveira and Fernandes (2009). A little shade by the angle to the eye tells one face from the next. The legend over the view names each step, the limit and what the two hues mean, so the colour is never the only sign.
  - **It is a map of angles, not a check.** The top of a small hole on its side, a short bridge and a narrow ledge show orange and print all the same, and the results panel says so. A part without a pose on a plate stays grey, and the panel names it. Bought parts keep their grey.
- **Marks of Analyze mode.** The centre of mass is the quartered circle that drawings use, 22 pixels wide at any zoom, drawn over the model, with its name and a dashed line down to a cross at the lowest point of what shows. An arrow beside a single part says which way is up as it prints. Two parts beside each other have their names above them. None of them can be picked.
- **Hidden parts** are view state in the window, not in the model (AD-01, F-109). Hiding sends nothing to the core: it makes no undo step, no new version of a part and no change in the project's files. Every part shows when a project opens, a new part shows, and a part that an undo brings back shows.
  - **Hiding.** An eye before each part's name in the project tree hides the part and shows it again. It shows while the pointer or the focus is on the line, at the open part and at every hidden one. Among the open part's details, a button shows only that part; pressed again, it shows every part. The right-click menu and the keys I and H do the same for the parts of the selection, or for the part of the picked feature, and Shift+H shows every part. While parts are hidden, a corner of the viewport says how many, with a button that shows all. Showing only some parts, or all again, fits the view to them; the eye leaves the camera where it is.
  - **What it means.** A hidden part is not drawn, nor is its ghost, also while it rebuilds. It takes no click and no measuring, the cut and the view make no room for it, and it hides no edge behind it. A selection on it stays, but its marks do not show.
  - **Shown again.** What points the user at a part shows it: Show on a check's finding, a blocker of the next step (F-906), a plan that waits for approval and names it in a check, and a change that waits for Accept or Reject and alters it. The last two show it once, when they arrive, so the user can hide it again. The preview of another fix is a new change (F-214).
- **Standard views:** isometric, front, back, left, right, top and bottom (F-109). The front looks along +Y with Z up, as a sketch's sides are named; X points right in the top and the bottom view. A button at the top right names the view that shows, or "Free" once the user has turned it, and opens the menu, which also holds the setting for the lines between smooth faces and the switch for the labels. Each view is an action with a key, numbered as in FreeCAD: 0 isometric, 1 front, 2 top, 3 right, 4 back, 5 bottom, 6 left. A view puts the middle of the selected parts in the middle of the picture, or the middle of all that shows without a selection. It stands far enough away that every part that shows fits, so the same model and selection always give the same picture. Fit view keeps the direction and moves only the distance and the middle.
- **Labels** stand over the model, each with a line to the face or edge it speaks of (F-109). They are elements of the page over the canvas, so they keep their size at any zoom, and show names as text (F-810). The window only words them: the core gives the names, the numbers and the findings (AD-04).
  - **What they say.** A picked face or edge shows its name; a picked part shows none, since its whole body is marked. While a change waits, each size of the preview slice shows its difference on the ghost, such as "+3.00 mm", at one of the faces it acts at. An open warning or failure that names faces has a sign at each of them. A note, a warning the user accepted and a finding without a face have none.
  - **Signs.** A warning is a ring with "!", a failure a filled disc, so they differ by more than their colour. A click opens the finding's row in the Checks tab, and the palette lists the same action (NF-20). Findings that name the same face share one sign: it looks like the worst of them and opens that row, and its tooltip names them all. Signs that say the same show as one when they stand less than 32 pixels apart, as at the two sides of a thin wall. While the user measures or makes a joint, a click there goes to the model.
  - **Where they stand.** Up to 24 spots are spread over a face, the one nearest its middle first, and the label points at the first one the user sees: in the picture, beside the panels, and not hidden. It stands 34 to 116 pixels off, away from the middle of the model, where it covers no other label, no line to one and no panel. Names choose first, then sizes, failures and warnings. A label that finds no room stays away until the view changes.
  - **What hides them.** The part a label belongs to hides it, as does any other part in front that is drawn solid, and a face that looks away hides its own. What the section view cuts off takes its labels along and hides nothing. In the transparent view only faces that look away hide theirs. A hidden part has no labels.
  - **Speed.** A spot is tried against the triangles of each mesh, which lie in boxes of boxes, made when the first label asks. After each frame the labels may look for 3 ms; those the time does not reach keep their spot until the next frame, so fifty findings leave the frame rate as it is (NF-01).
  - **The switch** in the view menu, with the key L, hides them all. Like the other view settings it belongs to the window and starts on (AD-01).
- **Framing.** Without a click that asks for it, the view moves only in three cases: to show a shape for the first time, to keep in the picture what a change pushes out of it, and to go back after Reject (F-109, F-205). Any other preview, Accept, undo and redo leave the camera where it is.
  - **A project that opens** starts from the isometric direction, wherever the last one was looked at. Its parts are built one by one, and the view fits all that show after each, and when the window changes its size, until the last one is there.
  - **A new part** is framed when its shape first shows: in the ghost of a build, of a fix or of the shape form, or in the model when it was made without a preview. Beside other parts it is framed alone, and the direction the user looks in stays.
  - **What ends it.** Turning, moving or zooming the view, a standard view and Show on a finding. For a new part, what the user did before the build, the form of the tool bar or the fix's preview began does not count. Fit view hands the view back to the app.
  - **A part that is still a draft** is framed again only when it no longer fits the picture and the user has not moved the view since the build or the form began: while its sizes are typed, in a second preview after Reject, or when a panel opens beside it. A deleted part is gone: a new one of the same name is framed like any other.
  - **A part that was there** and that the picture held whole stays whole in it. When a preview, an edit by hand, an undo or a moved place makes it outgrow the picture, the view steps back, from the same direction, until it shows all the parts it held before. So does a preview when a panel opens beside it. A view that did not hold the whole part, such as one close to a hole, stays. So does one the user moved since the build, the form or the fix's preview began, and one of parts that are moved apart. An edit in a list, an undo and a redo end as they begin, so what the user did before them does not count.
  - **Reject** takes the view back to where it was before the preview, unless anything else moved it or the model since. When it goes back, a rejected new part counts as never shown.
  - **The search** turns the view to the part it found, from the direction the user looks in. A part that waits for its first rebuild is framed once it is there. That counts as a move of the user's.
  - Print prep shows a plate instead, whose camera has its own rules ("One part on its plate").
- **Picking:** the hit triangle gives a face id; the core turns it into a named reference such as `motor_mount.top`, which goes into the selection and the chat context (F-110). Select is the viewport's default tool, an action with a button and a key. A click without a drag picks the edge that passes within 5 pixels of the pointer on screen, or else the face. A face nearer the eye hides an edge; an edge less than 1.5 pixels deep behind a face still counts as on it. Shift adds to the selection, or takes out what is there. A click beside the model, or Escape, clears it. While measuring, and in a text field or dialog, Escape keeps its own meaning. A part's name in the project tree selects the whole part; each name is an action of its own, so the palette lists it (NF-20). The selected faces and edges are drawn in the accent colour and listed in a corner of the viewport. Measuring hides them until Select is back.
- **Ghost preview:** the pending change set’s meshes are drawn see-through over the current model, beside the list of changed parameters (F-205). The ghost is drawn in the accent colour with dashed edges, over the colour of a picked face and inside a selected part, and a legend names it. A fix's ghost has its card in the legend's place (F-214). The model's bodies of each part the change adds, alters or removes are drawn see-through, as a part that waits for its rebuild. A part of the ghost that waits for its own rebuild draws fainter, and the viewport's status counts it. The ghost cannot be picked. The section view cuts it too, and Fit view and the cut's range include it.
  - **What is new shows** also inside an older part, where every new part starts (F-205). When the ghost of a part shows, the view tries 192 points, spread over the faces that look at the camera as large as they show. When other bodies hide more than a quarter of the points, those bodies turn see-through as well. They stay so until the change is decided or another mode shows, wherever the user looks from, so nothing flickers as the view turns. Bodies that hide less stay solid, so that a change in plain sight does not make a whole car see-through. This counts for new and changed parts and for the draft of the shape form, in Design and Assemble mode; Print prep and Analyze mode show the parts of a change by themselves. A face the ghost shares with an older part hides nothing, since the ghost is drawn on top of it.
  - The ghost's edges are drawn after all that is see-through, so no older part dims them.
- **Section view and measuring:** clipping planes and the stencil buffer of Three.js for the view; exact distances come from the worker’s `query`, not from the mesh (F-109).
- **Section view** (F-109, NF-20) is a setting of the window, not of the model (AD-01), and an action with a button and a key. One plane cuts all that shows, the ghost too.
  - **The fill.** Where the plane goes through material the cut is filled, with fine lines across it and a dark line around it. The stencil buffer counts the faces behind the plane: a pixel where the way back leaves a body once more than it enters lies in material. So the fill needs no geometry, costs the same for any shape, and moves with the plane. An imported surface that does not close has no such count: its cut is a line without a fill, its swatch in the panel is empty, and a click inside goes on to what lies behind ("Imported files"). The window works out only the line around the cut from the mesh, in the same boxes of triangles as the labels' search. A face that lies on the plane stays whole and shows in its own colour, since the view keeps 0.002 mm past the plane.
  - **Colours.** A part has the colour of its number in the project, so it keeps it while the plane moves. There are eight, picked so that neighbours differ also for a colour-blind eye, in both themes. The lines run another way from part to part, as ISO 128-3 has it for parts that touch, and a ninth part gets the first colour with other lines. Screws, nuts, inserts, bearings, shafts and components have a colour for each kind, an insert that of brass. A file the user brought in has a component's colour and goes by its own name (F-700). Where two bodies fill the same place, as a thread in its hole, the smaller kind shows. The panel names what the plane goes through, each thing once, with its colour and lines. On the overhang map the parts' cuts are grey, since the colours there say how a face lies.
  - **See-through.** The cut of a see-through body is see-through too: with transparency on, for a part that waits for its rebuild or that a change replaces. The ghost's is in the accent colour. While a finding shows two parts that collide, only those two are cut.
  - **The plane** starts across Z through the middle of the model. X, Y and Z keep its share of the model. "Set to a face…" waits for a click: a flat face gives its plane, and a round one, such as a hole's wall, a plane through its axis. Of those it takes one across X, Y or Z that the viewer looks at best, the front one first. A click on a face with neither says so and waits on. Escape ends the waiting, and so do measuring, a joint or a form of the tool bar, which take the next click then. A new plane hides the side the viewer looks from, and "Other side" hides the other. The slider moves in steps of 1, 2 or 5 times a power of ten, about a 500th of the model; a plane set to a face stands at its exact place until it is moved.
  - **The handle** stands beside the frame around the plane, clear of the panels, and drags the plane along its way in the slider's steps. It takes the keys of a slider (WAI-ARIA). It goes while the user looks along its way, where a drag has no direction.
  - **Afterwards.** The plane stays where it is, inside the model, when the model changes, and ends when the project closes. On the way to another mode, and on the plate, where each part lies in the middle, it keeps its share of what shows.
  - **Clicks.** A click on a line around the cut, within 5 pixels, picks the face the line lies on. One inside the cut selects the part, or the feature that places a bought part. One in the air goes on to what lies behind. The ghost takes no click, so where it lies over the part it changes, the part does.
  - **Speed.** A step of the plane takes about 1 ms of script, also with a million triangles. Two more passes over the triangles of each body it goes through do the counting. Without a graphics card, a part of 50 features drags at 19 ms a frame, and a body of a million triangles draws 2.6 times as long as without the cut.
- **Transparency** draws every body see-through, with every edge, the hidden ones too. It is a setting of the window, and an action with a button and a key (F-109, NF-20).
- **Measuring** is a mode of the viewport, an action with a button and a key (F-109, NF-20). Every number comes from `measure@1` on the worker, shown to 0.01 (NF-21).
  - **Picking.** A click without a drag picks an edge or a face, as in Select. The hit triangle's range in the mesh gives the face, and the meshes slice gives its names. The window sends a name only that face of its body carries, or else its first name with `"expect": "all"`. An edge goes by its two faces, each by a name that only it carries; an edge without such names is not measured, and the panel says so. A third click starts again, and an action with a button clears the picks. A pick finds its face or edge again by name when the part changes, and is measured again when the part's shape or its place changed.
  - **One pick.** A hole shows its diameter and its depth, a pin its diameter and its length, a face that goes round by half or less its radius. Each face shows its area too. An edge shows its length, a round one its diameter or radius, and one that runs slanted how far it goes along X, Y and Z.
  - **Two picks.** Where one of them is round, the distance between the centres comes first, then the same way along X, Y and Z. The shortest distance and the angle follow. Two parts, or two places of one, show the gap between them last.
  - **On a cut.** With the section view open, a click within 5 pixels of a line around the cut picks that line: all of it on one face that hangs together, so the two sides of a hole are two lines. `measure_cut@1` takes it as the face and the plane, and the worker cuts the exact shape there (F-109). One line shows what an edge shows, and one across a hole the hole's diameter and depth. Two show the distances and the angle, without the gap between the whole parts, which may be anywhere. A line can go together with a face or an edge. A click inside the cut, away from its lines, picks nothing. A pick moves with the plane, and with its part in the exploded view, and is measured again once that rests for 0.2 s; it goes when the plane leaves its face.
  - **Where parts stand.** Assemble mode measures them at their places. Design mode shows parts as modeled, so it measures two of them as modeled and says so. A part without a place is measured as modeled in Assemble mode too, and the panel names it. Print prep leaves out the lines along X, Y and Z when the part lies turned on its plate: they would be the part's own axes and not the plate's. The picks stay when the mode changes, and the values follow.
  - **Asking.** The window asks for one value after another and shows each as it comes, so the quick ones do not wait for the gap between two large parts. A quantity that the picks do not have, such as the angle of a hole, leaves out its line. Another failure shows once, and the window asks no more.
  - **Copying.** Each value has a button that copies it with its unit. A length and an angle are copied as an expression takes them, such as `16.00 mm` and `90.00 deg`; an area has no unit there. The palette lists the same actions (NF-20). Where the webview refuses its clipboard, the window copies from a hidden field.
- **Speed:** level of detail per part, frustum culling and instancing for repeated fasteners keep 60 fps at 1 million triangles (NF-01).
- **Fallback:** if a system webview is too slow, a native wgpu viewer can replace the viewport behind the same mesh and picking interface.

### Layout, modes and languages

- Four areas from section 7 of the spec: project tree, viewport, AI panel, issues and history.
- Mode tabs: Design, Assemble, Print prep and Analyze. The window shows a tab only for a mode the app has. Ctrl with a digit switches to the tab at that place, so Print prep is Ctrl+3 and Analyze is Ctrl+4. A mode changes the toolbar, the checks that run and what the side panels show, never the data. Its panels read the same stores as every other view.
- The project tree with lifecycle status and the AI panel stay in every mode. When an AI turn shows a preview, the AI panel comes to the front (spec section 7): a minimized or hidden panel opens. The plan card lists the changes, with the value before and after, above Reject and Accept. When the assistant says that a check was wrong and not the part, a band above the changes shows the old check, the new one, the app's number for each and the reason (F-204). Its button says yes, and takes the yes back; the list of checks shows the new one from then on. Reject and Accept stay as they are, since the decision on the change is another one. Below the changes the card shows the pictures of the result, the same ones the assistant gets: one large and the five of each part below it, for three parts at most (F-206). A line says whether the assistant looked at them, which it has once it answered them. A changed part that cannot be drawn is named. The user sees them with the switch off too, since the core draws them at no cost.
- **Project panel** (spec section 7; ACW-117). The project tree has six sections, each with its title and how much it holds: Parts, Components, Features, Prints, Parameters and Decisions. A seventh, Imported files, stands before Decisions once the user brought a file in. A project with thirty parts can be read without a part's details in the way.
  - **Folding.** A click on a section's title folds it away and opens it again. The app remembers what is folded, for every project ("Talking to the core", `panel_set`). What a section holds stays in the window while it is folded, so its actions stay in the palette. Whatever asks to see something in a folded section opens it, such as the search or "New part". Each title is a registered action (NF-20).
  - **Parts** has one line per part: the name and the lifecycle status. One part is open, the one last in view, or the first until there is one. Below its line stand its details: what it is made for, its estimated mass, what it takes to print, "Show only", "Open in the slicer" and "Export". A click on another part selects and opens that one, and so does a click on it in the view. A feature picked in the part before is let go, since its line no longer shows. An empty part offers its first shape there. What an export of any part did shows below that part's line, and the list scrolls to it.
  - **Components** lists the bought slice, such as "M3 × 5.7 heat insert × 12". A click selects them in the view, shows the parts that hold them again, and picks the feature that places them in the open part, or in the first part that has some. The palette lists each kind too.
  - **Features** lists those of the open part in their order: the name and the gist. A right-click, F2 and the arrow keys work as before; a click picks the feature and shows its properties below the list, and a double-click beside the name edits them. While a change waits for Accept or Reject, each feature it alters says "changed", or "removed" (F-205). A suppressed feature and one without a reason say so.
  - **Prints** has the open part's print records, "Mark as printed…" and the fit report (F-903, F-904). In Print prep they stand beside the assistant instead.
  - **Parameters** lists the project's parameters (F-102).
  - **Imported files** shows once the user brought something in (F-700, F-709): the project scale, then each file with its source, its license, whether it may be passed on and the parts that hold it, and each blueprint with buttons to show, change and remove it. A file the folder lacks says so and has a button to pick it again. A file has no button to remove it: it goes with the last import or blueprint that uses it.
  - **Decisions** lists what the user decided for the whole project, each with its reason and the day it was made (F-212, "Project memory"). The section's button opens a form for a new one below the list, and each row has a button to change it and one to remove it, which asks nothing, since undo brings it back. A decision that came with the project says that it is not confirmed and has a button that confirms it. Without a decision the section says what belongs there.
  - **The card of an offer** in the conversation shows the decision, the reason and what it takes the place of, with "Remember" and "No". One that may come from an image or a file asks whether the user decided it. The card stays where it is once it is answered and says what came of it. While the assistant works or a change waits, the buttons are grey and say why. The texts show as text, never as HTML (F-810).
  - **Room.** Parts, Components and Features take at most 35 % of the window's height each and scroll by themselves, and what opens or is picked scrolls into sight. While Parts is folded, the titles of Features and Prints name the part they are about.
- **Assemble mode** (F-111, F-117; ACW-128). Four sections that fold stand above the project tree, which is folded below them and opens with one click, as in Print prep.
  - **The tool bar** over the viewport has Place, Joint, Interface, Skeleton, Interference and Explode. Joint and Interface are grey and say why until the app has joints (F-111) and interfaces (F-118). Interference opens the Checks tab at its row for collisions (F-112). It is an action, so the palette lists it (NF-20), and it is grey until a part has a place. Explode is grey while a change waits and when fewer than two pieces show ("Viewport", "Exploded view").
  - **Skeleton** lists the layout parameters with their values, then the elements with their kind. A layout parameter is one that an element or a place uses, also through another parameter. **Interfaces** is empty and says so. **Components** is the project panel's list of what is bought, which the tree leaves out here. **Parts** lists each place with its part and its element, then the parts that stand nowhere. A row that stands nowhere says why. A right-click on a row opens the menu of its part.
  - **The inspector** is a tab beside the assistant, and the first one the mode shows. It shows what the user turned to last, a selection or an open form: a part at the place that was clicked, an element, a layout parameter, or a kind of bought part. Each has its inputs with a button to their form, what the core worked out, what else hangs on it, and why it is so. Joints, interfaces and gear pairs follow with their tickets. The assistant's tab comes to the front when the assistant waits for the user, or works while the mode opens. A user who is writing keeps the tab, and the assistant's then says that it waits.
  - **The Checks tab** starts with the assembly: whether every part has a place that can be worked out, the collisions of the placed parts, and one row that names what the app does not check yet, wheelbase and gear mesh, so that a green row is not taken for more than it says.
    - **The row for collisions** says how many parts overlap or come too near, or how far the comparison has come, and holds the clearance. A new value is one `set_clearance` and one undo step; an empty field asks for overlaps alone.
    - **Each finding** has a row below it: red for an overlap, yellow for a gap. It names both parts with their faces, says how much they share or how near they come, and has Show ("Viewport"). The first eight show, the others on a click. Rows for what could not be compared and for what touches follow.
    - In the other modes the row shows only while there is a finding, and its button switches to Assemble mode.
  - **Forms.** A click on a row opens its form below the row; Place, Skeleton and the links at the end of each section open one for something new. One form is open at a time. The forms are cards in the panel, not dialogs, so a face can be picked in the viewport to hold the part by. Every length and angle takes a number or an expression. A form for something new refuses a name that is taken, since the call would replace what has it. When an undo or a build changes what a form is about, the form starts again from the new values.
  - **What moves.** While a form is open, it asks `edit_preview` for what its values would do, and lists the parts the change moves with their places, or says that no part moves, before Apply sends `edit_call` (F-119). A refusal shows in the form. Apply is one undo step, whatever it moves. What a hand edit elsewhere moves shows with its result, as in the properties.
  - **A build that only moves parts** switches the window to Assemble mode when its preview arrives, since Design mode would show no difference. It switches once, so the user can go back.
- **Project plan** (F-901, F-305, UC-10; ACW-130, ACW-131). The start page of a project. It lies over the whole workspace, whose panels and viewport stay loaded but hidden, as below the list of recent projects. A project whose plan has an entry or a question opens with it, at every start and every change of project; one without opens in the workspace, and so does every project while the first-run guide is open, since the guide stands over the model. The page is view state, so nothing remembers which tab was open.
  - **Progress** counts the parts of the plan and those it does not name, each once: how many are fit confirmed, with a bar, and how many stand at each earlier status. The tasks count in the line below the project's name, with the printer, the material and the last session. 100 % shows only when no part is left.
  - **What comes next** is one card: the core's first entry, what there is to do on it and why, and the button that starts it. Then stand the next two, each with its button; where fewer are free, the first ones that wait, with what for. What to do on a part comes from its lifecycle (F-906): a finding leads to its row in the Checks tab, a part that does not rebuild to its fixes, a missing printer to the picker, and an export, a print, a reprint or a report on a fit to the part's plate in Print prep. A task is marked as done in place. When nothing comes next, a line says why: all is done, the rest waits for answers, or the app is still at work.
  - **A part without a shape** starts with the assistant or by hand. The first writes the request into the message box beside the page, and the user sends it. It names the part and its id and does not quote the plan's note or answers, which may come with somebody else's project: the assistant reads them with a tool (NF-12). The second adds the part under the plan's name, unless it is there, and opens the form for its first shape ("Design tool bar").
  - **Open questions** stand beside it, each with the proposed answer and what waits for it. One click takes the proposal, another opens a field for an answer of the user's own.
  - **All parts by status** has a column for each lifecycle status. A card says what is due on its part, with an amber dot when that waits for the user. A click shows the part in the workspace, and a part that does not exist yet in the plan.
  - **Edit plan** puts the plan itself in the place of these: **parts and tasks** in one list with each entry's status and what it waits for, and every question, the answered ones too. A click on a row opens its fields. Rows move up and down by buttons, so the keyboard does all of it. Parts of the project that the plan does not name stand below the list, with one click to add them.
  - **The assistant** is hidden while the page opens. Its button in the header, a request and an accepted plan show it beside the page. The workspace keeps its own panels as they were. What waits for the user, such as a preview, fixes or a question of the assistant, shows on the page with a button that leads there.
  - **The card** of a proposal in the conversation has the same list and the same questions, with what is new, changed or moved marked, and what it takes out named. In a first plan nothing is marked, since all of it is new. The user's edits stay in the card until Accept, which opens the plan beside the conversation. An answer that is typed but not entered counts as given. When the project's plan changes under the card, the edits go and the card says so. While a card waits, the plan cannot be edited, so there is one plan to decide on.
  - **When it gives way.** What shows something in the view, in the project panel or in the bottom panel goes to the workspace: a build's preview, a fix, a form of the tool bar, "Show" on a finding, a mode, the first-run guide. The palette lists every action, also those whose button the page hides: one of the assistant's panel opens that beside the page, one of the plan, the header, the status bar or the settings leaves the page as it is, and any other one goes to the workspace. While the page shows, the keys of the view and of the selection, which have no Ctrl, do nothing.
  - The texts of the plan show as text, never as HTML, whoever wrote them (F-810).
- **Print prep mode** (F-506, F-903 to F-906). Every step from a checked part to "Fit confirmed" is here, so no other mode is needed on the way.
  - **The list** above the project tree has each part once, by what it needs next: report the fit, to print, reprint, ready to export, to check, and fit confirmed. The groups come from the lifecycle alone, so the window decides nothing (AD-14). A part whose good print is of an earlier version is under "Reprint" whatever its new version still needs, with the edit that did it: "Changed since the print: Thicker walls" (F-905). An undo back to the printed version takes it off. A click puts the part on the plate, and opens the fit report of one that waits for it. A part whose good print is on another printer or in another material says that it must be printed again, and so does the greyed "Report fit". How the last export went shows below the part.
  - **Build plates** stand in the same list, below the parts whose fit is asked for (F-511). A plate has a row for each part on it, with its number of pieces. A part leaves its group when every piece that is still to print lies on a plate, so nothing is listed twice; one that waits for a fit report stays there too. A part that is needed more than once says how many are printed. A plate shows when it is locked, exported as it is, or when something is in the way.
  - **The plate's bar** at the foot of the view names the plate, its pieces, and what it takes to print: time, filament and cost (F-510). It has Export 3MF, Open in the slicer in use, "Mark plate as printed…" and Lock. Below that stands the picked piece with its place in two fields, and buttons to turn it, add one more, take it off and move it to another plate. Enter in a field sends it. For a part that shows alone, the bar says how many are needed and offers "Put on a plate". What the core refuses, and why, shows there.
  - **Recording a plate** lists its pieces with a tick each. The user unticks what failed and may add a note. Pointing at a row marks its piece in the view. The form of a part that is needed more than once asks how many pieces were in the print.
  - **The project tree** is folded below the list and opens with one click. The Export menu's actions stay in the palette meanwhile, and an action whose form is in the tree, such as a new parameter, opens the tree.
  - **The printer card** at the foot of the panel names the printer, the nozzle, the material and the plate of the part, and whether its fit table is calibrated (F-501, F-800). It opens the target picker and the fit coupon, or leads to the row that moves the part to its calibration. It also says to turn supports on in the slicer, when the user accepted a warning that means so (F-900). Below that it lists what the part takes to print: time, filament, support and cost, with the slicer and the layer height they come from (F-510). A material without a price has a button there that opens its price in the settings.
  - **The tool bar** over the plate has Orient, Split, Plate, Export 3MF, Open in the slicer in use, "Mark as printed…" and Report fit. Orient opens the ways to lie in the Checks tab. Plate arranges the parts that are ready, and shows the first plate (F-511). Split is grey and says why until the app can split a part (F-803). While a build plate shows, the buttons that speak of one part alone, Export 3MF, Open and "Mark as printed…", are not there, since the plate's bar has its own. A button that cannot run says what is missing. The mockup has no button for the slicer and none for "Mark as printed…": without them two steps would need another mode.
  - **The fit report** is a tab beside the assistant. It is the panel the other modes show in the project tree, and one place shows it at a time. The assistant's draft and the open form stay while the other tab shows. Whatever the assistant waits for, such as an answer or a plan's approval, brings it to the front, and so does a request the window writes. A user who is writing in the report keeps it in front, and the assistant's tab says that it waits.
  - **Print records** is a third tab of the bottom panel, in this mode only: every print of the project, the newest first, with its version, day and material and what it says of its part now. A row leads to its record.
  - The mode has no split pieces and no "Print plate…" yet (F-803, F-810).
- **Analyze mode** (F-600, F-608; ACW-120). It reads the model and changes nothing in it, and it works without a connected model.
  - **The tool bar** over the viewport has Mass, Centre of mass, Strength, Overhang map and Compare. Strength is grey and says why until the app can work it out (F-601). The palette finds each one (NF-20).
  - **What it speaks of** is all parts, or the part in view: the one that is selected, or whose feature or face is. "All parts" stands first in the list, and a click beside the model goes back to it. The app never selects a part by itself, since the AI reads the selection (F-110).
  - **The list** above the project tree has each part once, with the value of the tool that shows, or why it has none. The tree is folded below it, as in Assemble and Print prep.
  - **The results** are a tab beside the assistant, and the first one the mode shows. They have the numbers, then what they assume, then how exact they are. The assistant's tab comes to the front by the same rules as in Assemble mode.
  - **What is left out** is said each time: supports and brim, and what is bought. The tables of standard parts hold no masses, and a sum with some of them would look complete. A battery or a motor moves the real centre of mass, and the panel says so.
  - **Compare** takes two parts by a click on each, in the list, or from its two pickers. A third takes the place of the second. The side of a part that is gone is free, until an undo brings the part back. The table has size, volume, mass, material, walls and infill, and each check with its result, and marks the rows that differ. A check that still runs is no difference.
  - **Support.** The results of the overhang map say whether a part needs support, and for what. They ask every check whose finding calls for it: overhangs, horizontal holes, bridges, floating islands and trapped support. A bore on its side needs support though no wall is too steep, and a finding the user accepted still does. "Not needed" shows only once each of these checks has passed. Parts whose overhang check has no result are named, not left out in silence.
  - **A change that waits.** One that only alters parts keeps the mode and opens Compare with the part before and after it, also when it changes only the material. One that adds or removes parts switches to Design, and one that also moves parts or alters the skeleton to Assemble, since Compare shows neither. A place that only follows its own part's new shape does not count as moved, and a new name changes nothing here. All of this happens once, when the change arrives. The other tools show the model without the change, and say so.
  - The mode has no loads, no studies, no variants and no split of the weight yet (F-601 to F-605).
- **Shopping list** (F-706, F-409). A tab of the bottom panel, between Checks and History, in every mode. The button at the end of the project panel's Components section opens it, and so does the palette.
  - **Three tables** with the same columns: the parts to print, the components, and the screws, inserts, nuts, bearings and shafts. Each shows only while it has rows. A click on a name selects the part, or the features that ask for the thing, and shows the parts that hold them.
  - **What the user types in** stands in its row: the supplier, the price of a pack and the pieces in it. Enter or leaving the field sends it, and each is one undo step. Escape puts back what is noted. A price may have a comma or a point. One that cannot be read stays in the field with the reason and is not sent.
  - **Above the tables** stand the sum, the currency and the two export buttons, then what has no price, and what the list says is open: screws without a length, threads with more clearance holes than screws, and parts without grams or a print time. While the slicer is at a part, its row says so, and no note counts it.
- **Timeline** (F-213, F-205, AC-05; spec section 7). The History tab of the bottom panel lists what happened in the project, the newest first, also what earlier sessions did.
  - **Where it comes from.** `acw-tools` reads it from the action logs, which hold every session, so nothing is stored twice. The open session's lines go into it as they are written. The earlier sessions are read on a thread of their own after the project has opened, so a long log never holds up the start (NF-06); the tab says so meanwhile. A print record that no log tells of stands at its time, since its log may be gone or was never shared. A line that cannot be read is left out, and the tab says how many there are.
  - **An entry** is one step of the undo history, one print record or one export: a build of forty calls is one. It has its time, what it was called, its parts, and who made it: the user, the assistant, a script or another program. What a step was called stays in the words and the language of its time. A print shows its result and note, and a failed one is red. The print of a whole build plate is one entry, which says how many of its pieces failed (F-511). A build that was rejected, a refused call and a call that only read are no entries.
  - **Undo and redo** are no entries. They mark the step they took back, which says "undone" and when. A step that a crash took, because the user kept the saved files, says "not kept".
  - **Going back.** Each step that undo still reaches has a button that takes the project back to before it, and each undone one that redo reaches has one that makes it again, with the steps between. Undo ends at a restart, so steps of earlier sessions have none: going back to those needs saved versions (F-114).
  - **A click on an entry** selects the features it changed, or the part when it was about the part as a whole. A changed parameter selects the features it is a size of, or shows its row when there are none. With one part, the view turns to it. An assistant's entry also opens the conversation it came from, and the focus stays in the list. A part that was deleted since cannot be selected.
  - **The filter** beside the tabs keeps the entries of one part, and the user's or the assistant's. It lists deleted parts too. What a script or another program did shows only under "Everyone". The filter goes back to all when another project opens.
  - **Ten thousand entries.** The window draws only the rows in sight, all of one height, so a long timeline scrolls as fast as a short one. What the user reads stays in place when an entry comes on top. The arrow keys, Page Up, Page Down, Home and End move through the rows. The palette leaves the rows out and keeps Undo and Redo (NF-20).
  - Saved versions are not in it yet (F-114).
- **Why?** (F-208; "Why a value is what it is"). A button beside a value opens the answer below its row, with no model connected too.
  - **Where it stands.** In a feature's properties each size, kind and fit has one, and so has each size in a list, such as a slot's width. Below them, "Worked out by the app" lists the sizes no input holds, such as the hole of an insert, each with its own. In the Parameters list it stands beside the expression, and in the Checks tab every check with a row of its own has one for its limit, also one that passes. The checks that had nothing to look at, such as bridges in a part without one, share a row and have none.
  - **The answer** says how the number is worked out, the row of the fit table and whether it is calibrated, the parameters behind it, the reason, and who set it and when. The step goes by its name in the History tab. One that came from a conversation has a button that opens it. The sources are folded.
  - **It follows the model.** The window asks again when the model changes, and once the earlier sessions are read. A feature's properties show one answer at a time. Escape closes the answer, and the focus goes back to its button.
  - The palette finds each one (NF-20), but not those of the checks that pass, which would fill it.
  - A list as a whole, such as the positions of a hole, has none.
- **Export menu** (F-702). The open part in the project tree has an Export button. It opens a small menu under it with the file for the slicer, then 3MF, STEP and STL, each with what it is for. A line under the part then names the file and its size, or says why there is none. For the slicer, it also names what the part is made for and the suggested settings, to pick in the slicer, and says when the part does not fit the plate as it lies, with the core's reason as its tooltip (F-509). The line goes once the model changes, since the file is then of an earlier version. Each entry of each part is a registered action, so the palette exports any part without the menu (NF-20), also while the project panel is closed; the panel then opens for the answer. "Show in folder", under the line, shows the file in the system's file manager.
- **Print orientation** (F-506). The first row of each part in the Checks tab says how the part lies, with its points, and which way prints better. One click on "Lay it on wing.end" picks that way: it sends `set_orientation` and is one undo step. "Compare" opens the best ways in a table: the points, the four they are made of, and how much support each needs. Show selects the face that would lie on the plate, and Use picks the way. Below the table the user says along which axis the part is mainly loaded. The view shows the part as modeled, and in Print prep as it lies. A part that can no longer lie on its face says so in the same row. Each button is a registered action (NF-20). A part whose print has nothing to turn, as one without a body or a target, has no such row.
- **Open in the slicer** (F-509). A button beside Export opens the part in the slicer in use with one click, and names it: "Open motor_mount in Bambu Studio". The export menu offers the same first. So does the bar with the next step, while that step is to export the part or to print it and nothing blocks it. The line under the row then names the file and the slicer, above what to pick there. When no slicer opened the file, the line says so, with the core's reason as its tooltip, and offers "Choose the program…", which opens the part in the program picked, beside "Show in folder". The first-run guide opens its part the same way, and says so when no slicer was found.
- **What a part takes to print** (F-510; "Print time and cost"). The project panel shows it in two lines below the part's estimated mass: time, filament, support and cost, then the slicer and the print settings. Print prep has it on the printer's card. While a change waits, its card gives for each part it alters the time, the filament, the support and the cost where they change, before and after with the difference, such as "11 min 46 s", "19 min 35 s" and "+7 min 49 s". These lines come once both sides are sliced, so no half of one shows. A new part has its own numbers alone. A time under an hour shows its seconds, a longer one hours and minutes. The app's estimate of the mass stays beside them, since it is there at once and needs no slicer. A note says why there are no numbers, with "Slice again" where that may help, and leads to the settings when there is no slicer.
- **Model menu** (F-300, F-313). A button beside Send names the model in use and where it runs, such as "Sonnet 5.5 Claude plan". A small menu opens right above it, as menus open in a desktop app. At the top it lists the models of the source in use, with the one in use checked; the digits 1 to 9 pick them. Below, each other source has a row: Claude plan, Claude API and Local (Server when the address is not this computer). The row names the source's saved model and opens a submenu with its models and one line on its state. For the source in use, that line shows only when it needs the user: Claude Code missing or signed out, no key saved, a server that did not answer, or a list cut to the first 100 of all. A click picks the model through `model_set`. Opening the menu or a submenu asks Claude Code or the server once. The arrows, Right, Left and Escape move through it as through a desktop menu. Local-only mode turns off the models that are not on this computer. Each model is a registered action, so the palette can switch to it too, except the models of a server that is not on this computer (NF-20). "Model settings…" opens Settings, AI providers, with one card for each way: its state, its key or server address, and a model field with a Use button. The two Claude cards also name the models whose requests Anthropic keeps for 30 days.
- **Capabilities** (F-302). Each card in Settings, AI providers ends with a table of what its model can do. A yes-or-no value has a list: Auto, which shows what detection found or the app assumes, Yes and No. A token count has a field; empty is Auto. A value the adapter decides shows as text. Each row says where its value comes from, and the table says whom detection asked; Detect again asks anew. A value the core refuses shows under the table with the reason. A card detects its model once when it shows it. While the model in use reads no images, the paperclip is off and says why, and a note above the message box says the conversation's images are not sent to it. While it calls no tools, a note says it can talk about the model but not change it. While a reply streams, "Thinking…" shows when its model reasons.
- **Printers** (F-500, F-801). Settings, Printers and calibration lists the printers first: each with its size, nozzles and layer heights, where it comes from, and which one new projects start with. "Import from a slicer…" opens a panel under it that calls `printers_scan` and lists the presets per slicer, the user's own first. A preset can be imported; one that was imported already says so, or offers an update when the slicer's values differ from the kept ones, which the window finds by comparing the two profiles without their ids. A preset that makes no printer shows why, and files that did not read are listed by name. Removing an imported printer asks first, as its calibrations go with it (F-209). Below are the fit tables, which start at the printer for new projects. An imported printer without a calibration names the built-in one whose defaults it shows. The wizard closes when its printer is removed.
- **Slicer** (F-509). Between the printers and the fit tables, Settings, Printers and calibration lists the slicers found and marks the one that opens the parts. The user picks another one, or points at a program elsewhere, which then shows with its path. A picked one that is gone says so, with the one that stands in for it. "Look again" finds a slicer installed meanwhile. A switch below the list turns the slicing in the background off and on (F-510).
- **Materials** (F-502). Settings, Materials lists the materials on the left; the user's own and the edited ones say so below their name. The list stays in view while the form beside it scrolls, and scrolls by itself once it is longer than the dialog. A name stands on one line: a long one ends with an ellipsis, and the tooltip and the form show it whole. The one picked shows in a form: name, the filament it is based on, density, strength along and across the layers with how the test bars were treated, the heat limit with its ISO 75 load, the shrinkage and the minimum wall in perimeters. The heat limit and the shrinkage each have a box that says whether they are known. Under each group a line names its sources as text, with title, address and the day they were checked, or says the user entered it; the window loads nothing from the address (F-810). A text wraps in its field, which is as high as the text; a webview that cannot size a field by its content has room for every built-in text and lets the user pull the field higher. The text stays one line, so a pasted line break becomes a space, and Enter saves. A comma counts as the decimal point. Save sends the values; Add a copy adds a copy of the material shown and shows it. The form ends with what a kilogram costs, and the currency, which counts for every material (F-510). Save keeps the price with the values, but in the app's settings, so a price alone makes no edited material. Restore, on an edited material, and Delete, on an added one, ask in the form first. Each button is a registered action (NF-20).
- **Component library** (F-400, F-402). A dialog that takes the window but for a narrow edge, up to 1480 by 1000 pixels, since the settings are too small for a drawing beside its sizes. Four ways lead to it: a button in the header, "Component library…" in the tool bar's Component form, the button of a component's note in the Checks tab, and the search. The last three open it at the component they name. One that only the project still has, such as a component the user deleted, is not replaced by another: the library says that it does not have it. It needs no open project.
  - **The list** stands on the left, by category, each component with its outer size. A tick marks one whose every size the user measured. A search above it takes the words of a name, an id or a category, and Enter shows the first one found.
  - **The page** shows the picked component to be read. The drawing has both views, from above and from the side, at one scale, with a dimension line for each main size. Beside it stand the key sizes, one line each. What the user still has to measure stands below them, in one sentence. Electrical data, the room to keep free, the note and the sources follow; each source stands once, with what it holds for.
  - **The form** opens only on Edit, New component and Copy, and takes the page's place. It holds the whole spec. Each group has a choice between none, known and, for a feature of the body, "size not known yet"; under a known group stand its sources and a box, "I measured this on the real part". The drawing stays in sight and follows the form while the user types, so a mixed-up length shows at once. Nothing is in the library before Save.
  - **Leaving.** Escape goes back one step: from a question to the form, from the form to the page, then out of the library. Whatever would drop typed values asks first, also a click on another component or beside the dialog. Restore and Delete ask too. After a question that was taken back, the focus is where it was.
  - **Into a part** (F-404). "Add to a part…" closes the library and opens the tool bar's Component form with the component filled in. A form that is open already keeps what was typed and takes the component.
- **A component nobody has measured** (F-414). Each part that holds one has a note in the Checks tab with the component's name and the sizes to measure, and a button that opens the library at it. Once the library holds other sizes than the project, the note says so and offers to use them: one `set_feature`, one undo step. It is a note and holds no lifecycle status, as the one on default fits. The project panel says the same beside the component's name when its feature is selected. The plan card lists what Verify found for each component under "Done when", also when it holds, since its detail says what nobody has measured.
- The AI panel's message box sends with Enter and starts a new line with Shift+Enter. What the user tells the assistant, a message, answers, an approval, an Allow or an Accept, starts at once unless the core is at work on the model. After 0.3 seconds a line above the box then says what it waits for: the part that is rebuilt, the user's own step before it, or the search for fixes (NF-05). A message stays in the box until the core has it. The current selection shows above the box and goes with the message; clearing the selection sends the message without it. While a reply streams, Stop takes the place of Send. A click on Stop shows "Stopping…" at once, and the button takes no second click until the core has answered (NF-05).
- **What the chat shows** (F-200). While a turn runs, the conversation follows it to its end: each reply as it grows, its tools, and the card the turn ends with. It does so at most once a frame, since a fast model sends many pieces in one frame (NF-05), and not once the user has scrolled up. What starts or goes on with a reply, a message, answers, an approval or an Allow, brings the conversation to its end again, and so does opening another one. Nothing else moves it: a yes to a corrected check, taking it back, Accept and Reject leave the card where the user clicked it.
- **Text of a reply** (F-200, F-810). Models write bold text, lists and headings with the signs of Markdown, also when they are asked for plain text. The window reads the reply itself (`ui/src/lib/reply-text.ts`), without a package for it, and draws bold and italic text, headings, lists with lists inside them, names and blocks of code, and rules between sections as elements of its own, without the signs.
  - **Everything else is text.** What the model wrote goes into text nodes alone. HTML, links and pictures show as they are written and load nothing, and so do tables and quotes.
  - **A sign counts only where it can be nothing else,** since replies are full of sizes and names. Stars behind a letter or a number are a product or a power, so `60*40*5 mm` and `a**2` stay. So do paths and patterns such as `exports/*.stl`. An underscore is part of a name, and a line that starts with `+` is part of a sum. A line that starts with `- ` is an item of a list, also where it was meant as a subtraction. A sign that nothing closes is text. Line breaks stay, and a numbered list keeps the numbers the model wrote.
  - **While it streams** no sign shows for a moment: an open one counts up to the end of the text so far, and one at the very end waits for what follows. The same holds for a reply that was stopped or broke off.
  - **In blocks** (NF-05). A paragraph, a list, a heading and a piece of code are a block each, and a long paragraph is cut at a line break after 400 characters or more, without a gap. Bold text that runs over such a cut shows its signs. A growing reply changes only its last block: the window reads the last two again at most, and the browser lays only the last one out again, however long the reply is. A line without a break stays one block, since a cut elsewhere would show and would add a line break to a copy: such a reply still takes longer the longer it gets. The blocks stay when the reply ends or stops.
- A failed command shows over the top of the viewport, so it never covers a side panel.
- **Problem report** (NF-16). "Save a problem report…" stands in Settings below the sections, in the palette, and on each message that something went wrong: a failed command, a reply that failed, a change the kernel could not build, checks that broke off, a project that cannot be saved, and a computer without WebGL. An input the app refuses, such as a corner radius that is too large or two sides that would meet only along an edge, has no such button: nothing is broken. Neither has a command the app refuses for a state the user can change, such as a message when the month's budget is used up; the window lists the codes of those, so a new code has the button. The dialog shows each text of the report in a tab, whole, before anything is saved. A box adds the open project, and then lists its files and those that stay out. After the save it says how large the file is and offers its folder. It stands over any other dialog, so the user keeps what they had open. After a run that did not end as it should, a note over the viewport, or on the start page, says so and offers the report.
- The project tree, the AI panel and the bottom panel are resized by dragging their edge toward the viewport, or by focusing that edge and using the arrow keys (Shift for bigger steps, Home and End for the limits). A double-click on the edge puts that panel back to its first size, and the palette's "Reset panel sizes" puts every panel back. Each panel keeps between fixed limits, and a side panel never takes more than a third of the window's width, the bottom panel's list never more than two fifths of its height, so the viewport keeps its space. The app remembers the sizes, for every project ("Talking to the core", `panel_set`). In a smaller window a panel shows as large as its limit allows and gets its size back in a larger one.
- **Window.** The app opens its window where the user left it: its place, its size, and whether it was maximized, with the place it goes back to. The core reads the place once the window has stood still for half a second, and again when it closes, and keeps it in `settings.json` ("Files"). It sets it before the window shows, so nothing jumps. The corner is kept in the desktop's pixels, which run over all screens, and the size in CSS pixels, so the window holds as much after a change of the screen's scale. A place counts while a screen shows at least 120 pixels of the title bar and the window is no larger than all screens together, or than its smallest size on a screen that is smaller still. Otherwise the window opens in the middle of the main screen, no larger than the screen; one that was maximized is maximized there. A window that was minimized opens where it was before. The window's configuration therefore says `"create": false`: the core opens it once it knows the screens (`crates/acw-app/src/window.rs`).
- After a build, the app's own check ("The app checked the build: N of M hold") shows in a box of its own below the assistant's reply, green when every check holds, so it never reads as part of the reply (AD-18).
- Every toolbar button and menu item is a registered action, so the Ctrl+K command palette lists them all (NF-20).
- **Keys** (NF-20). An action has one key, which the window shows. Redo has a second, Ctrl+Y, beside Ctrl+Shift+Z, since most programs on Windows use it. In a text field, both keys and Ctrl+Z belong to the text. A key that acts on what is picked, such as I, H and those of the standard views, waits for the core's answer to a click under way, so it acts on the part just clicked and not on the one before it.
- **Header** (spec section 7). In the middle stand the tabs: Plan, and beside it the modes of the workspace, or one tab Workspace while the plan shows (F-901). The plan leaves out what the header has for the workspace: the part in view and the buttons of the project tree and the bottom panel. After the project's name stands the part the window works on: that of the selection, else that of the picked feature, and in Print prep the one on the plate. Several selected parts show as their number. A search field opens the command palette. In a window of 1020 px or less it is an icon with the same name. The header keeps one row: where the tabs of the modes need the room, in German or in a wide font, the names at the left are cut short. The component library has a button beside the one for the settings.
- **Search** (NF-20). With something typed, the palette also lists the parts, the features and the parameters of the open project, and the components of the library, whose name holds every word typed, each with what it is, such as "extrude in Floor". A part and a feature are found by their id as well (D-03). An underscore may be typed as a space. A feature is also found by its kind and its part, and a component by its category.
  - **Order.** First what is called exactly so, then the actions that start with the text, then the names that start with it, then the other names and the other actions, then what was found only by its kind, its part or its category, and last the actions that cannot run now. The list shows 50 names at most and says how many more there are.
  - **Picking one.** A part is selected as a whole and the view turns to it. A feature is picked and has the focus in the project tree, which opens for it, and the view turns to its part. A parameter has the focus in its list. A component shows in the library. A hidden part shows again. Nothing of this changes the model.
- **Status bar** (spec section 7). On the left, whether the project is saved, its revision and the last rebuild, such as "Rebuild 0.42 s"; one the geometry worker started for says so. On the right, the model in use with where it runs: on this computer, in the cloud or on a server. A model that local-only mode keeps away, or that is not connected, says that instead. Then "Local only" while the mode is on, and the number of open connections, whose click opens the connection log and whose tooltip names their hosts (F-304). While the project plan shows, what the assistant cost this month stands there instead of the last rebuild: every provider and every project of this computer together (F-305).
- **Model of a reply** (UC-08). A line above each reply in the AI panel names the model that gave it, so a switch in the middle of a conversation shows where it happened.
- **Renaming** (D-03, F-107). A double-click on a name in the project tree, F2, or "Rename…" in the right-click menu or the palette opens a field in that row, with the name in it. F2 renames what the row with the focus is about. Elsewhere it renames what was picked last: a feature in the tree, or the one part of the selection in the view. A double-click elsewhere in a feature's row still opens its properties.
  - **Keeping it.** Enter saves the name and Escape leaves the old one. A click elsewhere saves the name too. An empty field gives the name of the id back, and says which that is. The field takes 60 characters.
  - **A name that is taken** by another part shows below the field, which stays open until the name is changed or Escape is pressed. The core refuses it too (Appendix A, 2.7).
  - A rename is one `set_name` and one undo step. While the assistant works or a change waits, nothing can be renamed. The id stands in the tooltip of the name.
- **Right-click menu** (F-120). A right-click on a face or an edge in the viewport, or on a part in the project tree, first selects it if it is not selected. A face or an edge of a part that is selected whole counts as selected. It then opens a menu of the actions for the whole selection. A right-click on a feature in the project tree selects the feature and opens its menu. A drag with the right button moves the view and opens no menu. A menu that waits for the core to select what was clicked gives way to the next press or key. Each entry is a registered action, so the palette lists the same entries for the current selection (NF-20). An entry whose action has a key names it.
  - **Entries.** The menu offers a tool from `tools_list` when every item of the selection is a reference its input takes (Appendix A). A part is no reference, so a tool that takes only a part, such as `check_printability@1`, is offered only where this list names it. A mixed selection of faces and edges therefore leaves only the entries that take both, such as measuring and "Ask the AI". A flat face offers "Lay on the plate", through `set_orientation@1`, whose form asks only for the main load (F-506). Measuring is offered for one or two faces or edges of one part, as modeled, and shows the same values as the viewport's own mode, each with its button to copy it, without X, Y and Z where the view shows the part turned; the result shows with the selection in the corner of the viewport, until the selection, the model or the mode changes. A feature's menu offers edit, which opens its properties, rename, suppress, through `set_feature@1`, and delete, through `delete_feature@1`. A part's menu offers rename, and delete through `delete_part@1`. The menu of one part or one flat face also offers "Add a shape…", which opens the form of Sketch in the Design tool bar (F-107). The menu of one part or one face also offers to place the part, held by that face. The entry opens the form of Assemble mode instead of one from the schema, since `place_part@1` takes one of several sets of fields. A face, two faces on two pieces, or a whole part also offer "Connect with a joint…", which opens the joint picker below. In a project with several parts, the menu of a selection can also show only its parts, or hide them (F-109). Both act on the window only and call no tool. "Ask the AI" puts the selection above the AI panel's message box (F-110); a feature's menu has no such entry, as the selection holds no features. `tools_list` holds no `never_ai` and no `io` tool, so every entry that calls a tool is one a model may call too, and `edit_call` or `read_call` takes it.
  - **Refused picks.** When the core refuses an edge pick with `edge_unnamed` (see "Open questions"), the menu does not open for it, and the refusal shows as for a left click. The menu decides nothing about edge references.
  - **Calls.** An entry that changes the model sends `edit_call` with its tool, like every hand edit. It lands in the action log and the undo history, and the agent can make the same call with the same input (F-902). An entry that only reads, such as measuring, sends `read_call`. A `confirm` tool, such as `delete_part@1`, opens its confirmation first.
  - **Forms.** An entry for a tool that adds a feature first opens a form built from the tool's input schema, with the selection in its reference fields. The form follows the schema's rules, so a field shows only where the schema takes it. A hole by kind asks for its size name, such as M3, or 608 for a bearing seat, and the rules engine takes its diameter, and for inserts, tapped holes, captive nuts and bearing seats its depth, from the fit table (AD-04). Only a `plain` hole asks for a diameter. A hole's position is typed in mm, in the frame of its face (Appendix B, 4.2). So is a text's, which starts at 0, 0, and four buttons beside the text put in an arrow, since a keyboard has none (ACW-99). "Another position" adds one more, so four equal holes are one feature with the points `p1` to `p4`. The form prefills the feature's `id` with the feature type and the lowest number no feature of the part uses, such as `fillet_1`, from the project tree slice. Feature ids are unique within a part (Appendix B, 6), so the core still refuses an `id` in use. The form prefills the reason with the entry's name and sends it as `intent` (F-207). A quantity takes a number or an expression, as a feature's property does.
  - **What a form leaves out.** The menu offers a tool only when its form can ask for every value the tool needs besides the selection: a number, a choice, a yes or no, a text, a sketch or features of the part, a position or several. So it offers no form made from the schema for `add_sketch@1`, whose entities have one of their own ("Design tool bar"), and no tool that takes one of several sets of fields. An optional value a form cannot ask for is left to the AI and to the feature's properties. The form sends `body` only for a body other than `main`. That body exists, so the form offers no operation `new` (Appendix B, 6, rule 4). A list of features holds only what the tool can copy from that body (Appendix B, 4.3), and no list holds a suppressed feature. The form for a face's name says when the name is in use, since `set_alias@1` then moves it to the selected face, with every feature that uses it. References on several bodies leave only the tools that take no body. So does the face of a standard part or a component, as neither belongs to a body (Appendix B, 4.3): another one may stand on it, but no hole goes into it. A mirror on any body offers the part's standard parts too. Where a rule of the schema leaves a choice fewer words, as a nut's styles are not a screw's, the form offers only those.
  - **Answers.** A call under way cannot be taken back, so the form and the confirmation stay open, without Cancel, until the core has answered. When the core takes the call, or a fix the core offered for it is applied (F-214), the form closes. After its own call the new feature is picked, so its properties show what the call changed. A refusal shows in the form, which stays open with what was typed. A refusal to delete a feature shows in its properties.
- **Joint picker** (F-507). A dialog that connects two pieces, such as the halves of a split part, with a joint the user picks from pictures. It reads the cut with `suggest_joints@1` and builds with one `add_joint@1` (Appendix A, 2.23). It holds no size and no rule of its own: which kinds fit, how strong they are and which one is recommended come from the core (AD-04).
  - **The two pieces.** "Connect with a joint…" starts from a face, from two faces on two pieces, or from a whole part. The sides of a cut lie against each other, so neither can be clicked while both pieces show. The window therefore finds them itself: from the meshes it has, it takes the flat face of another piece that lies against the selected one, or the largest contact of the selected part. It looks at the parts as modeled, in Assemble mode too, since the core measures the cut there. It looks at hidden parts too. This only picks faces, as a click does. A round face and a standard part's face are no choice, neither here nor in the menu. When nothing touches, the viewport asks for a click on each face. Escape, a measurement, a form of the tool bar and another project end that. In the dialog the user can swap the pieces, since the first one carries the tails or tabs, or pick another face.
  - **Cards.** Every kind is a card with a drawn picture, its strength from 1 to 3 as dots and a word, and whether it comes apart or is glued. The recommended kind carries a badge and is picked first, and a kind to avoid carries a warning. A kind that does not fit is grey, comes last and says why. The user can say whether the pieces must come apart again: then a kind that holds only with glue is left out, and the core recommends anew. The last answer stands until the next one is there. The pictures are drawn in the window from a few solids per kind, in the theme's colours; they show how a joint goes together, not its real size.
  - **The picked kind.** Beside the cards stand what the kind is good for, what it needs and how much longer a piece gets, with the fields the kind takes: how many, the screw, the fit and the other side. What is left empty, the app chooses.
  - **Support.** A card says when its joint needs support on a piece as the two lie on the plate now (F-504). Beside the cards the line names the pieces and the reason, and follows the box for the other side of the cut. It says what helps: the other side of the cut when that needs none, or else a piece laid on the plate the other way up. Where a flange's holes print only up to a screw, it says so below the screw. It warns and stops nothing.
  - **Once it is added.** The dialog says what to buy and to print as well, whether to glue, which piece needs support for it, and that the gaps come from default fits when they do (F-501). Both sides are one undo step. A refusal shows in the dialog, which stays open with what was typed.
  - **From elsewhere in the window.** The picker takes any two faces, so splitting a part (F-803) can open it with the two sides of its cut.
- **Design tool bar** (F-101, F-902; spec section 7, "Modes"). Design mode has a bar above the model with the mockups' eight buttons, Sketch, Extrude, Revolve, Loft, Fillet, Hole, Pattern and Mirror, and two the mockups do not have, Component and Import. A narrow view shows the names without their pictures. Each button is a registered action, so the palette lists it too (NF-20); run in another mode, it goes to Design first. A button opens its form and closes it again. The bar shows only in Design with a project open.
  - **Same call.** The form has the fields of the right-click menu's form, from the same input schema and with the same rules, and "Add" sends the same `edit_call`: one undo step, with the user as its author. For the same pick and the same values the two send the same input, and the agent can send it too (AC-23).
  - **Beside the view.** The form is a panel in the view, not a modal dialog, so the view and the project tree stay usable and a click there fills it. An edge or a face comes from the selection in the view. A sketch or a feature to copy comes from a click on it in the project tree; a second click takes a feature out again. The arrow keys pass over the tree's features without picking for the form. A click in the view leaves the focus in the form, so what the user types next is a value and no shortcut of the view. The right-click menu's form takes the place of an open one.
  - **What it asks for.** The form starts with what is picked. What is missing, it asks for: "Pick an edge in the view", a choice of the part's sketches, or a list of the features to copy. When the pick does not fit, it says what does. In a project with several parts it names the part it works on, and a pick on another part goes there. The model can change while the form is open: a sketch or a feature that an undo takes away goes from the form too, which asks again and puts no other in its place.
  - **More fields than the menu.** An axis or a mirror plane can also be a base axis or a base plane, with its way round or its offset, where the menu always takes the picked edge or face. An axis along a sketch line is left to the AI. Fillet offers a chamfer beside it, and Pattern a line or a turn around an axis; the form asks only for the fields of the one in use. A loft runs through its sketches in the order they were ticked.
  - **Component** (F-400, F-404). The form lists the components of the library by name, says which sizes of the picked one nobody has measured, and has a button that opens the library in Settings. It stands on a picked flat face or on a base plane, so a new part can start with what it holds. The view draws it in the darker grey of standard parts.
  - **Import** (F-700, F-704, F-709). The button opens the system's file dialog, and the form follows once the core has looked at the file ("Files brought in"). What the file is decides which form. Both ask for the source, the license and whether the file may be passed on, and both show in the view what "Add" would make.
    - **A model** goes into the part in view, or a new one, on a picked flat face or a base plane, by the middle of its underside or by its own origin. The form gives its size and asks for the unit of an STL file, which axis points up, and whether it is as large as the real thing. It asks for the project scale only then.
    - **An image** gets its size by two clicks and a typed distance ("Viewport"). The form also takes the points as numbers, so it works without a mouse (NF-20).
  - **Holes at a component.** In a part that holds a component, the form of Hole asks where the holes go: to positions that are typed, or to a component's mounting holes or its shaft. A click on the component in the project tree picks its mounting holes. The form then says how many there are, for which screw and how deep they are, and asks for no position. The menu of a face has the same choice.
  - **First body.** A part without a body offers only the operation `new`, and a part with one offers all but `new` (Appendix B, 6, rule 4). A field that can hold only one thing, such as the part's only sketch, holds it from the start, in the menu's forms too.
  - **Cuts from a face.** A sketch on a face looks out of the part (Appendix B, 4.2), so an extrusion that cuts forward from it cuts nothing. The form says so and names the direction to choose; it does not change the value by itself.
  - **Lock.** The buttons and an open form's "Add" are locked while a change or a fix waits in the preview, and while the assistant's turn runs, since the core refuses a hand edit then (AD-16). The tooltip and the form say why, and the form keeps what was typed. While the core works on what a form sent, no other form opens, from the bar or from the right-click menu, so the answer finds the form it is for. A change of mode or project still leaves the form at once; the answer then closes nothing.
  - **Sketch** adds a flat shape by its sizes and what follows it (F-107). Its fields are its own, since no schema can ask for a sketch's entities. The shape is a rectangle, a rounded rectangle, a circle, a slot or a polygon (Appendix B, 4.2), with its centre and its turn. A slot can also run from point to point; the form then asks for the two points instead, and neither starts with a value. It lies on the picked flat face, or on a base plane with an offset. The first shape of a part starts on the plane `XY`. What follows is an extrusion, a cut to a depth or through the body, or nothing yet, for a later revolve or loft. From a face, an extrusion runs out of the part and a cut into it, so the form asks for no direction there. It invents no size: only the centre starts at 0, 0.
  - **The shape before it is added.** While the form has every value, it asks `edit_calls_preview` for what they would make, the newest value only ("Live edits"). The view shows the answer as the ghost of a change that waits, with a legend that says it is not added yet, and the form shows the change of the volume or why the core refuses. Neither moves the form or hides the field in use: the legend stands beside it, and the answer has its room above the buttons. The ghost goes with the form. A change of the assistant that waits takes its place. A sketch alone shows nothing, as the view draws no sketches.
  - **Its calls.** "Add" sends `add_sketch@1` and `add_extrude@1` as one `edit_calls`, with the same names and reasons the form shows: one undo step. A sketch alone is one `edit_call`. The names start as `body_1`, `boss_1`, `pocket_1` or `sketch_1`, with the lowest number that is free, and the sketch of `pocket_1` is `pocket_1_sketch`. The agent makes the same part with the same calls (AC-23): `ui/tests/plate-by-hand.json` holds those of one plate, which a UI test makes with the forms, and a workflow test builds with the kernel, by hand and as the assistant's turn.
  - **New part.** The button beside "Parts" in the project panel, also in the palette, asks for a name and sends `create_part@1`. Ids take only lower-case letters, digits and `_`, so the form makes the id from the name, such as `front_wing` from "Front wing", and says so. The name stays as typed: "Vorderer Träger" is the part `vorderer_traeger` (D-03). A name in a script the id cannot take gives `part`, `part_2` and so on. A name another part has is refused in the form. An empty part offers "Add a shape…" while it is open, as a new one is.
- UI strings come from message files: English first, German from day one (NF-19). The window starts in the system language and theme. The status bar and the general settings switch the language; the general settings switch the theme.
- **First run** (spec section 7; NF-18, AC-16). A guide with four steps: printer, AI model, first part, fit coupon. It opens by itself on the first start, which is a start without a `settings.json`. The user can close it at any step and open it again from Settings, General or the palette.
  - **Where it shows.** The guide is no dialog: every panel stays usable beside it. The printer and the model step, and every step while no project is open, show as a card over the viewport. With a project open, the other two steps are a strip above the viewport that names the one thing to do next, so they cover no part of the model. The step in view changes only when the user clicks.
  - **Printer and model.** The printer step is the list of Settings, Printers and calibration, with its import. The model step offers Claude on the plan (AD-22), a Claude API key and a model on this computer, and starts with the plan when Claude Code is installed. It goes on only when the model in use can build: it is connected, detection answered for it and it calls tools (F-302).
  - **First part.** The guide writes a request for a motor mount into the message box, and the user sends it. So the mount is built like any other part, with the plan card, Verify and Accept. In a project that already has parts, the guide follows one that can be printed, or else the newest. The mount is a flat plate for a 28 mm brushless outrunner, a size many RC cars and planes use. The request names the plate's size, where the holes go, and which sizes the user wants to change later, so the mount ends with a slider for its length, width and thickness (F-102). The size of each screw hole comes from the default fit table (AD-04). `ui/src/lib/first-run.ts` holds the numbers and their sources.
  - **Fit coupon.** The step saves the coupon and opens the calibration for the printer and material of the first part. Once the results are in, it leads to "Use calibrated fits" in the Checks tab (F-501).
  - **Time.** The clock starts with the first start. It stops when a part is Print-ready through a slicer file exported since then (F-900). The guide shows the time in minutes; the target of NF-18 is 15. A guide opened later in an older installation measures nothing.

## Security, reliability and performance

*Diagram: Every input and every outgoing call passes a checked gate (trust boundaries · 4 gates)*

Four gates guard the core: one for tool calls, one for imported text, one for scripts and one for the network. The injection test set checks the first two on every release (NF-12).

### Security and privacy

- API keys and the printer access code are read from the OS keychain at the moment of use; logs pass a redaction filter (NF-13).
- The app writes to its standard streams only through `report` in `acw-app`, which passes each line through the action log's redaction filter: words with the shape of a credential, and a token after `Bearer`. Clippy refuses `println!`, `eprintln!` and `dbg!` in the app's code. A panic prints through the same filter, in place of Rust's own hook. A provider's own key is already replaced in the gateway's errors, so a key without a known shape stays out too.
- `acw-net` reaches the keychain through keyring-core: Windows Credential Manager on Windows, and the Secret Service (GNOME Keyring, KWallet) over D-Bus on Linux; macOS follows in R2 (AD-21). Keys are filed under the service "AI CAD Workbench", one account per provider. There is no fallback to a file: without a keychain, saving a key fails and says why. The core's own copy of a key is wiped when it is dropped and never prints in debug output, and no error carries a key. Copies the app does not own, such as the window's request buffer and the keychain library's, are not wiped. The keychain is opened once and kept, and asked one call at a time. On Windows a key is saved with Local persistence, so it stays on this computer.
- The OpenAI-compatible adapter sends a key only over https or to this computer. To an http address on another computer it sends none, and a refusal for want of a key says why. A server on this computer, such as Ollama, needs no key, and a keychain that cannot be read does not stop a request to it.
- No telemetry by default; crash reports are opt-in (NF-16). R1 sends neither and has no updater: a test refuses the known reporting and updating packages in the Rust, Python and npm locks, and an updater in `tauri.conf.json`. A crash stays on this computer until the user saves a problem report and hands it on.
- `acw-net` guards every socket the core opens. Local-only mode therefore also turns the LAN printer path off, because the printer is not localhost (F-304).
- In local-only mode the guard checks a request's host before anything is sent: only `localhost` and loopback addresses pass. The client it then uses resolves names to loopback addresses only and uses no proxy, so a name that points elsewhere, or a proxy setting, cannot take the request off the computer. No client follows a redirect: a caller that wants the next hop sends it through the guard again, so each hop is checked and logged. Turning the mode on cuts every request to another computer still under way, and the rest of its reply. Every request, sent or refused, goes into the connection log (NF-17).
- A connection counts as open from the request until its reply is read to the end, dropped or cut, or while Claude Code runs for a reply. A socket the client keeps for the next request, with nothing under way, does not count.
- HTTPS is reqwest on rustls with the aws-lc-rs provider, which offers the hybrid post-quantum key exchange X25519MLKEM768; the system's trust store checks certificates (AD-20). The guard does not start if the process's TLS provider lacks that key exchange.
- Claude Code makes its own connections, so they do not pass through the guard (AD-22). The adapter asks the guard before it starts the program, so local-only mode refuses a reply before the program runs. Once the program runs, the connection log gets one entry for `api.anthropic.com:443` for each reply, also for one that goes on after a tool step; if local-only mode turned on in between, the entry is a refusal and the program is stopped. The entry names the main host only. Claude Code may connect elsewhere too, for example to renew its sign-in, and the log does not see that. Turning local-only mode on stops a reply under way, or a Claude Code that waits for a tool step, with the program and what it started. Claude Code's background traffic is turned off with `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`.
- Three things sit outside the guard and are shown as such in the connection view: the system webview, the workers, and outside programs such as Claude Code, the slicer and Bambu Connect. The UI loads no remote resource, and workers start without network access where the OS can enforce it. The R1 packet capture measures the rest, including the [diagnostic data the WebView2 runtime sends on its own](https://learn.microsoft.com/microsoft-edge/webview2/concepts/data-privacy) (AC-06). On Windows the window starts WebView2 with background networking, component updates, domain reliability reports and pings turned off (`additionalBrowserArgs` in `tauri.conf.json`). Without them, the webview's network service looked up names and contacted `edge.microsoft.com` about a minute after every start, also in local-only mode. The window needs none of it, because it loads no remote resource (F-810), so the data those services keep fresh may go stale. An explicit `additionalBrowserArgs` replaces wry's whole default string, so the config repeats wry's three `--disable-features`. A proxy for the window must also go into that string, because wry then ignores `proxyUrl` on Windows. The four switches are Chromium's and are not on Microsoft's list of supported WebView2 flags, so a runtime update may change them. The AC-06 packet capture is therefore repeated before each release, on the WebView2 runtime of that day.
- Only `acw-net` depends on a network client, and only its code opens a connection. A test reads every crate's manifest and source for that, and the geometry worker's imports for a network module (NF-17).
- The browser inside the window does nothing of its own by a key: no reload, print, search in the page, zoom, developer tools or way back (`browserAcceleratorKeys` in `tauri.conf.json`, which sets WebView2's [`AreBrowserAcceleratorKeysEnabled`](https://learn.microsoft.com/microsoft-edge/webview2/concepts/browser-features)). A reload would throw away what the window alone holds, such as a half-written message. The keys for copying, pasting and moving in a text stay, and the app's own shortcuts get every key. The browser's right-click menu has a reload too, so it shows only in a text field, on marked text and on a picture. A debug build keeps the keys and the menu for whoever works on the app, both under `tauri dev` and from `tauri build --debug`.
- The window shows only the app's own page. A guard asks before each navigation and refuses any other address, so a link or a script cannot load a remote page past the guard and its log. A window that `window.open` asks for is refused, which is Tauri's default for a configured window.
- Signed installers, with Rust, Python and npm dependencies locked by hash (NF-14). A test checks that every locked package carries its hash, and that the build tool and the bundled Python archives are pinned by theirs.
- The release job signs once the owner has the certificates. On Windows, the installer and the app are signed with Authenticode, SHA-256 and a timestamp: from a code-signing certificate in a repository secret, imported for the job and named by its thumbprint in `bundle.windows`, or through `signCommand` with a cloud signing service. Which one is the owner's choice. On Linux, the AppImage is signed with a GPG key (Tauri's `SIGN=1`), and the .deb and a `SHA256SUMS` file of every installer get detached GPG signatures, since Tauri signs no .deb. The keys live only in the repository's secrets. The bundled Python's programs come unsigned from their build; signing them too waits with the certificates.
- The MCP server listens on a loopback address only, on a port the system picks, and needs a per-session token (NF-15). In R1 a session is one run of the app's own Claude Code: it gets a server and a token of its own, 256 random bits from the system, and both end with it (AD-23). A request without the right token gets 401 and learns nothing else. A request with an `Origin`, or with a `Host` that is not this computer, is refused, so no web page can call a tool. The token reaches Claude Code in an environment variable that its configuration file names. It is on no command line, in no file and in no log (NF-13). Other programs of the same user could read it there, as they could read the app's memory. The server only takes connections in, so the egress guard and its log do not cover it (NF-17).
- Before the user turns on Developer Mode, the app explains what it opens on the network (F-811).
- The UI shows model output and imported strings as text, never as HTML, under a content security policy that blocks remote scripts. The `never_ai` rule depends on this, because a script injected into the UI could press Start.

#### Problem report

A problem report is one zip file that the user saves and passes on themselves (NF-16). Nothing in the app sends it. It holds:

- `problem.txt`: the app's version, the system, the browser engine, the window and its graphics card, the state of both geometry workers, a few settings, and what the open project is like, in numbers.
- `errors.txt`, `calls.txt` and `geometry.txt`: the ends of the logs ("Files"), at most 256, 128 and, for each of the two workers, 64 KB.
- `project/`, only when the user adds it: the project's own text files, 20 MB at most. Conversations, logs, caches, exports, hidden files, links, pictures and models stay out, also those the user brought in, whose license may forbid to pass them on (F-709); no filter can read a picture.

The report is in English, for whoever fixes the bug. Its filter (`scrub.rs` in `acw-app`) works on every text, those of the project too. It goes by the shape of things and takes out too much rather than too little (NF-13):

- Keys, tokens and passwords, by their shape and by the name before them, in English or German, such as a printer's access code. The keys in the keychain are also looked for word for word. If the keychain does not answer, the dialog says so.
- The folders of a path, down to the app's own source file and line, and the user's name beside a path. On Windows the name is part of nearly every path. Where the name of a folder ends in a sentence cannot always be told, and then the rest of the sentence goes with it.
- E-mail addresses, the addresses of computers in a network, and what follows the `?` of a web address.
- In the logs, what somebody wrote: the reasons, notes, questions, plans and decisions of a call, what the user calls a part or a feature, any other sentence in its input, and what an error message quotes. The conversation is in no log.

### Reliability

- Write-ahead journal plus autosave every 60 s and after every AI turn: zero lost edits after a crash (NF-08, NF-10).
- The worker supervisor uses heartbeats, per-call time limits and restart with back-off; after a restart it replays the last committed state.
- Rebuilds are deterministic: fixed tolerances and no clock or randomness. Golden tests hold volume and size within 0.01% (NF-09).

### Performance budgets

| Path | Budget | How the architecture meets it |
| --- | --- | --- |
| UI response while work runs | < 100 ms | All heavy work off the UI thread; async IPC (NF-05) |
| Tool-call overhead | < 50 ms | Warm worker, small JSON, meshes passed by handle (NF-04) |
| Rebuild, part with up to 50 features | < 2 s | Replay from the first changed feature on (NF-02, "Kept solids"). An edit to the first feature replays all 50, the worst case. `golden/fifty` is that case: CI measures it in the worker on every run, and through the core on Linux, each time with no other rebuild beside it (`crates/acw-app/tests/rebuild_time.rs`). An edit to the last feature takes less than a third of a full rebuild (`workers/tests/test_rebuild_time.py`) |
| Rebuild, 150-part assembly after one change | < 10 s | Only affected parts, spread across a worker pool (NF-03, R2) |
| Collisions, 30 placed parts after one of them moved | < 1 s | Boxes rule out pairs that lie apart, answers are kept, and only the pairs of the part that moved are compared (F-112, "Collisions between placed parts"). Measured with the real worker: 0.3 to 0.45 s |
| Viewport, 1 million triangles | ≥ 60 fps | Level of detail, culling, instancing (NF-01) |
| Warm start until usable | < 5 s | Lazy worker start, cached meshes (NF-06) |

## Code organisation, build and test

One repository holds a Cargo workspace, a Python package for the workers and the Svelte app. Each test layer has one command, `python tools/run_tests.py <layer>`, and CI runs them all on Windows and Linux.

### Repository layout

```
ai-cad-workbench/
  LICENSE                 # Apache 2.0 with the Commons Clause (AD-24)
  NOTICE                  # copyright, and the shipped parts whose licenses ask for more than a mention
  licenses/               # the license texts NOTICE names
  Cargo.toml              # workspace, Cargo.lock committed
  docs/                   # Pflichtenheft, architecture, Appendix A and B
  crates/
    acw-app/              # Tauri shell, IPC commands and events
    acw-agent/            # agent loop, context builder, guardrails
    acw-gateway/          # provider adapters, capabilities, cost ledger
    acw-mcp/              # MCP server (R1 for the app's own Claude Code) and client (R3), rmcp
    acw-tools/            # tool registry, schemas, dispatch, generated docs
    acw-core/             # project state, transactions, undo, journal
    acw-rules/            # fit tables, materials, hole, fit and gear math
    acw-checks/           # check orchestration and results
    acw-picture/          # pictures of a part from its mesh, drawn without a window
    acw-print/            # targets, slicer CLI, Bambu Connect, LAN (R3)
    acw-workers/          # process supervisor, JSON-RPC client
    acw-store/            # file formats, migrations, SQLite library
    acw-net/              # egress-guarded HTTP client, keychain, connection log
    acw-eval/             # headless evaluation runner: the app's workbench with a played user
  workers/
    acw_geometry/         # build123d replay, naming, tessellation
    acw_analysis/         # Gmsh and CalculiX driver, SIMP optimizer (R3)
    acw_sandbox/          # restricted script runner (R3)
    pyproject.toml        # dependencies; uv.lock beside it holds the hashes
    runtime.toml          # the standalone Python each installer ships, pinned by SHA-256
    stage_runtime.py      # builds that runtime: Python, locked packages, worker code
    build-tools.txt       # uv, the build tool for CI, pinned by hash
  ui/                     # Svelte, TypeScript, Three.js
  schemas/                # generated JSON Schemas: tools, feature graph, files
  eval/
    tasks/                # evaluation tasks with hidden checks
    reference/            # a right answer to each task, which plays the model in the tests
    setup/                # hand edits that build the projects some tasks start from
  golden/                 # golden tests: each project folder, its rebuild_part requests and the expected solids
  tools/                  # run_tests.py: one command for each test layer
  spike/                  # R0 only: spike scripts and the two reference tests; never shipped
  .github/                # pull request template
```

### Build and packaging

- Tauri’s bundler makes the Windows installer and the Linux AppImage and .deb; macOS follows in R2.
- CI installs each installer and starts the app twice with `--smoke`. The app waits until the UI has painted its first frame, prints the start time and exits; the warm start fails CI above 5 s (NF-06).
- A pinned standalone Python with build123d and OCP ships inside the installer, so no system Python is needed (AD-19). The supervisor starts the geometry worker lazily and keeps it warm (NF-06). The worker runs in Python's isolated mode, so environment variables and the user's packages cannot change what it loads. A release build runs only its bundled Python; a debug build can name another one with `ACW_PYTHON`. Loading OCP holds the interpreter for a moment, so the geometry worker's heartbeat allows 10 s per answer.
- The installer job stages the runtime with `workers/stage_runtime.py`: it checks the archive's hash, removes Tk, IDLE and turtle, and Berkeley DB on Linux ("The app's license"), installs the locked wheels and runs the kernel's self-test. Its licence audit reads each package's licence expression, whole License field and classifiers. It fails on GPL or AGPL (NF-25) and on a package that names no licence. A package checked by hand is listed with its version in `workers/runtime.toml`. After install, `acw-app --check-geometry` starts the worker on the bundled Python and records its start time and its slowest `health` answer, which fails the check above the heartbeat's limit; the job also records the install size per OS.
- Rust and Python dependencies are locked with hashes, and releases are signed (NF-14).
- A licence check in CI confirms that GPL and AGPL tools are only called as separate programs (NF-25).
- Each installer carries `LICENSE`, `NOTICE` and `licenses/` beside the app's other resources (`crates/acw-app/tauri.conf.json`).

### The app's license

- The app is under Apache 2.0 with the Commons Clause (AD-24). `LICENSE` holds both texts, the clause first, so nobody who opens it takes the app for plain Apache 2.0. `NOTICE` names the copyright holder and the shipped parts whose licenses ask for more than a mention.
- No SPDX identifier names the pair. The crates therefore name the file (`license-file`), and so does `ui/package.json`. The Python project uses the identifier `LicenseRef-Apache-2.0-with-Commons-Clause`. The installers this app builds hold no license field; they carry the files. A test checks the crates and the files (`crates/acw-app/tests/dependencies.rs`).
- The clause holds for the app's own code only. A shipped part keeps its license, and with it the right to sell that part.
- The GPL and the AGPL allow no further restriction such as the clause. So the app's code cannot be combined with GPL or AGPL code; such tools stay separate programs (NF-25).
- On 2026-12-23 the parts the installers ship were checked against the license: the Rust crates of the app on Windows and Linux, the npm packages in the UI, the Python packages, the native libraries inside their wheels, the bundled Python itself, and the system libraries in an AppImage built on Ubuntu 24.04. The Windows installer and the .deb hold nothing that does not fit. Two parts did not fit:
  - The bundled Python for Linux has Berkeley DB 6.0.19 built into its `_dbm` module. Its Sleepycat License asks that software using it be freely redistributable, which the Commons Clause may not meet. The worker never loads the module, so the stage script removes it.
  - The AppImage carries `libjbig` (JBIG-KIT, GPL 2 or later), which Ubuntu's `libtiff` needs, and GTK needs `libtiff` to read pictures. NF-25 rules it out, and so does the Commons Clause. CI therefore builds and tests the AppImage but does not hand it out, and a release leaves it out, until it ships without that library. The .deb takes these libraries from the user's system and ships none.
- The stage script's audit reads what a package says about itself. The kernel's wheel names only Apache 2.0, yet also carries OpenCascade (LGPL), FreeImage (its own license or the GPL; the app takes its own) and LibRaw (LGPL or CDDL). A new or updated wheel with native libraries therefore needs a look by hand.
- The letters of a text on a part are drawn from a font under the SIL Open Font License 1.1, M PLUS Rounded 1c Bold, which reserves no font name (ACW-99). The license lets the app bundle a changed version, but keeps it under the same license and forbids selling it by itself. So `letters.json` stays under it, outside the Commons Clause; `NOTICE` says so and names what was changed. The license puts no condition on a part that carries letters.
- Apart from the letters, the shipped data holds sizes and material values, each with its source. They are facts: no file of a vendor, a standard or a slicer is copied.

### Tests

| Level | What it checks | Tool | When |
| --- | --- | --- | --- |
| Unit | Fit and material math, expressions, schemas, migrations | cargo test, pytest | Every commit |
| Geometry golden | Reference projects rebuild with equal volume, size, face count and reference report. `golden/text` holds letters cut in and raised on four faces, turned and in a pattern, and a left and a right part told apart by an L and an R, which are in their 3MF files too (ACW-99). `golden/components` holds a mount for a motor and a tray for a servo, each with its holes where the component has them (ACW-106). `golden/shells` holds a side pod and a nose cone, both hollow and with round corners, each with a feature on the finished wall (ACW-200). `golden/references` also checks, at hand-worked positions, that holes stay on their faces after upstream edits (F-106). The requests the core makes from each project are recorded, so a change to either side shows | pytest on `golden/`; cargo test for the requests | Every commit |
| Timeline | A log of several sessions gives each step, print and export once, with its parts, its conversation and what became of it, also with broken lines, without its logs and after a crash whose edits were left out (`crates/acw-tools/tests/timeline.rs`). Through the app, a failed print, the edit after it and the reprint read in order after a restart. The tab with ten thousand entries draws only what is in sight (`ui/tests/history.spec.ts`; F-213, AC-05) | cargo test, Playwright | Every commit |
| Reasons of a value | For every kind of hole, seat, joint and hook, and for every limit of a check, the terms add up to the size the part gets and name their sources (in `acw-rules`, `acw-checks` and `crates/acw-core/tests/explain.rs`). An insert's hole names the insert, the material, the row and that it is a default; a typed size names who and when, also after an undo, a rename and a restart; a project edited outside names nobody (`crates/acw-tools/tests/explain_value.rs`). The window's tests read answers that the core wrote, `ui/src/lib/explained.json` (`ui/tests/why.spec.ts`; F-208) | cargo test, Vitest, Playwright | Every commit |
| Kept solids | Each golden project gives the same result, its hashes, names and meshes included, with no cache, with every feature kept, with only the last one built, and from the files alone after a restart. A file that is missing, cut short, changed or another's costs a rebuild and is deleted. A change to any source file of the worker, or to the kernel's version, makes every key new. Both limits drop the states used longest ago (NF-02, NF-09). `workers/tests/test_kept.py` | pytest | Every commit |
| Joints of split parts | On cuts of six forms, a plate, a sheet, a block, a closed shell, an open one and a wing: each kind the app offers is built, its two halves overlap nowhere, and each piece stays one solid. Pieces drawn apart and two bodies of one part too (F-507). Each kind is also added on both sides of the cut, to pieces that lie flat, on their side, on their end or upside down: the print checks find something new exactly on the pieces the app named beforehand, and nothing on a key or a pin. Nozzles of 0.6 and 0.8 mm too, where a wall that is too thin would be new. A piece that is said to need no support the other way up is laid down that way and checked again (F-504). `crates/acw-app/tests/joint_halves.rs` | cargo test with the geometry worker | Every commit, in the golden layer |
| Shopping list | On the real geometry worker, through the app: a car on four wheels has the right count of every part and fastener, with the grams of the part's own estimate. The count follows an edit and its undo, the files are in `exports/`, and the prices are there after the project was closed (F-706, F-409, AC-09). `crates/acw-app/tests/shopping.rs`. `crates/acw-core/tests/shopping.rs` holds the counting, `crates/acw-tools/tests/shopping.rs` the files, `crates/acw-app/tests/print_time.rs` the print times of a real slicer | cargo test, the first with the geometry worker | Every commit |
| Files brought in | On the real geometry worker, through the app: a motor's STEP file shows at its real size and the radius of a hole in it can be measured; a wheel's STL file in metres stands at 1:7; a side view scaled by its wheelbase puts both axles within 0.5 mm of a seventh of the real value. A broken, an empty and a huge file each give a message and change no file of the project, and so does one that crashes the kernel. A clone without the file takes it back (F-700, F-704, F-709, F-103). `crates/acw-app/tests/imported_files.rs`. The worker's own tests hold the faces found in STL files and each limit (`workers/tests/test_imported.py`, `test_stl.py`, `test_near.py`) | cargo test and pytest with the geometry worker, in the golden layer | Every commit |
| Collisions | On the real geometry worker, through the app: a wheel 1 mm deep in a chassis has the volume a hand calculation gives within 0.1 %, one with 0.3 mm of air is found at a clearance of 0.5 mm and not without one, and undo takes the finding back. Of 30 parts one moves, and all are compared again within a second (F-112). `crates/acw-app/tests/placed_parts.rs`. The worker's own tests hold each outcome, each fit and a part inside another (`workers/tests/test_collide.py`) | cargo test and pytest with the geometry worker | Every commit |
| Print checks | `golden/printing`, made for PLA on a P1S: for each limit a part that keeps it passes, and one just past it has that finding alone, by the names of its faces. The motor bracket of the app's review gets one finding, for its bore (F-504). `crates/acw-app/tests/print_checks.rs`. The fixes of each kind run on these parts: the finding goes, the other checks stay as they were, a hole keeps the diameter of its kind, and what would harm the part is not offered. The motor bracket passes with its first fix, also through the window's commands (F-505). `crates/acw-app/tests/print_fixes.rs` | cargo test with the geometry worker | Every commit, in the golden layer |
| Recovery set | Changes that break a part of the golden projects: failed fillets, chamfers, shells and booleans, lost or split references, a text that does not fit, two sides that meet only along an edge, shapes of one sketch that touch or cross, and a corner radius that is too large. Each gets a fix that rebuilds, and the last good state stays (F-214, AC-18). `crates/acw-app/tests/recovery.rs` | cargo test with the geometry worker | Every commit |
| Gateway contract | Each adapter against recorded responses in `crates/acw-gateway/tests/recordings/`: the request it sends, and the text, stop, usage or failure it reads, and whether the model reasoned. Detection runs against stand-in servers that answer as Ollama, LM Studio, llama.cpp server, OpenRouter, vLLM and the Models API do. The Claude Code adapter runs a stand-in program that replays its recordings and logs its arguments, environment and input. With tools, the stand-in lists and calls the tools of the MCP server it was given, so the tests cover each step, the results, the stop and the token. The weekly live check sends one message to Anthropic and to a small model on Ollama, and has Anthropic call a tool. It also runs the agent's Clarify and Plan in the app with Anthropic: a request with missing dimensions asks, the defaults bring a plan, and a complete request plans at once, with a plan the core takes on the first try (F-203, F-204). It sends Act's whole tool list to Anthropic once, which must take it (F-204). Claude on the plan is checked on the owner's computer, since CI has no plan: `crates/acw-app/tests/live_claude_code.rs` builds a part with the real Claude Code, from the request to Accept. It runs on the plan, or without an account on a stand-in for the Messages API | cargo test | Every commit; live weekly |
| Crash | The core and each worker are killed in the middle of a transaction; every committed edit is back after the restart (NF-08). A stop kills the worker in the middle of an AI turn's tool call: the turn keeps nothing, the model and its files stay as they were, the next edit starts the worker again, and the next request has a result for every call (`crates/acw-app/tests/stop.rs`, with the real worker; F-309) | cargo test with a kill harness | Every commit |
| UI | Main flows against a mocked core in a browser; a few smoke flows in the real app. NF-05 is measured in the page: while the core works on a command, while a long reply streams, and from a click on Stop. A browser test with a graphics card that is never done shows that the page does not wait for it, and another that the picture of the project waits for the end of a reply. The exploded view of a car of ten parts leaves no two pieces' boxes touching, and afterwards each part is drawn where it was, to the last bit. | Playwright; [WebdriverIO](https://v2.tauri.app/develop/tests/webdriver/) for the real app | Every commit |
| Injection | Outside text holds every later `io` call of the conversation to a click, reaches the model only inside tool results, and offers no `never_ai` tool. From the tool layer through the agent to the app, with a hostile slicer preset. What an imported file is called, its source and its license are in no request to a model (`tests/injection.rs` in `acw-tools`, `acw-agent` and `acw-app`; NF-12) | `cargo test --workspace --locked --test injection -- --include-ignored` | Every commit |
| Secrets | No file the repository holds, or `git add` would add, has the shape of a credential, besides a listed set of made-up test keys. One session saves two keys, sends one to a stand-in model that quotes it back, and pastes the other into a message: no file it wrote, the conversation's included, and nothing the window got, holds either (`crates/acw-app/tests/secrets.rs`; NF-13) | `cargo test --workspace --locked --test secrets` | Every commit |
| Problem report | A report made after a session with planted keys, a user's name in paths, a printer's code, addresses and a conversation holds none of them, with the project and without it (`crates/acw-app/tests/secrets.rs`). A crash of the app and a real crash of the geometry worker's process are in the report with their places in the code, and the next start says that the app crashed (`crates/acw-app/tests/problem_report.rs`; NF-13, NF-16) | cargo test; the worker's crash with the geometry worker, in the crash layer | Every commit |
| Dependencies | Locks with hashes, no reporter or updater, only `acw-net` connects out (`crates/acw-app/tests/dependencies.rs`; NF-14, NF-16, NF-17) | cargo test | Every commit |
| Workflow, scripted | Each flow of spec section 2 that the release contains, end to end through the app's commands, with a scripted model and the real geometry worker. Single part goes from the request through the plan, the build, Verify, the slicer file and the print record to a calibrated fit table (`crates/acw-app/tests/workflow.rs`). A checked part opens in a stand-in for the slicer with one click, from a project folder with spaces and umlauts in its name (F-509). A second run of it follows the first-run guide, from the first start to a motor mount on calibrated fits (AC-16). Print feedback goes from two printed parts through a report, the correction of one part and of the fit table, and the reprint to a confirmed fit, and takes a corrected hole to another size and back (`crates/acw-app/tests/feedback.rs`, the layer `feedback`). Both run on a part of their own until the reference project's parts are designed (ACW-14) | cargo test with the geometry worker | Every commit |
| A message beside the checks | While the real worker of the print checks is held for up to a minute, a message right after Accept starts within a second and its whole reply comes. An edit goes through, the check of the older version stops, and the part is checked as it is. The app ends at once (`crates/acw-app/tests/message_after_accept.rs`; NF-05) | cargo test with the geometry worker, in the workflow layer | Every commit |
| The user's language | The conversation of the paid run of 2026-12-24, with a scripted model: the approval names English, also when the answers before were German and after the request was left out, and a German request names German. The one of 2026-12-25: a typed message names English, and nothing else the model reads is in another language or names one (`crates/acw-agent/tests/language.rs`). A check for the owner's computer sees what the installed Claude Code adds on a German system, without an account (`crates/acw-gateway/tests/live_claude_code.rs`). No text of the window is taken for its other language. A German answer to an English task is noted (`crates/acw-eval/tests/plan_task.rs`). Only a paid run shows whether a real model follows | cargo test | Every commit |
| A wrong check | Three right parts whose plans hold a wrong check, as in the paid run of 2026-12-24: a length added up wrongly, a distance to the wall of a hole the app sizes, and a face of another part. With the user's yes the task passes, and a wrong part with a corrected check still fails its hidden checks (`crates/acw-eval/tests/eval_tasks.rs`). Without the yes the check stays failed (`crates/acw-agent/tests/correction.rs`; F-204, AD-18) | cargo test; the first with the geometry worker, in the workflow layer | Every commit |
| A refused call | Each mistake a local model made over and over on 2026-12-25 gets the place, the reason and a right value, and the call with that value in place is taken; so is the line shown for some twenty other wrong assertions (`crates/acw-tools/tests/advice.rs`). The same mistake in five replies ends the turn, mistakes that differ do not (`crates/acw-agent/tests/refusals.rs`; F-201, F-209) | cargo test | Every commit |
| Recovery, workflow | Planted failures, end-to-end flows; hostile text in datasheets once R2 imports them | acw-eval scenarios | Every release |
| Pictures of a build | The same mesh gives the same pixels: a test holds the SHA-256 of a part's five pictures, so every computer has to agree (`crates/acw-picture/`). With a scripted model and the real geometry worker, a rib on the wrong side passes Verify, shows in the pictures and is repaired; a turn that changed nothing gets none (`crates/acw-app/tests/workflow.rs`). A repair that fails, stops or reaches a limit gives the passed build back (`crates/acw-agent/tests/look.rs`; F-206, NF-09) | cargo test; the flow with the geometry worker, in the workflow layer | Every commit |
| Project memory | A kept decision starts every turn of a new conversation until the user removes it. One from a foreign file is counted and never quoted, also after an edit of another entry, and one click confirms it (`workbench.rs` in `acw-app`). An offer holds nothing up, is made once, is marked after outside text, and comes back with its conversation (`crates/acw-agent/tests/memory.rs`; F-212, NF-12). A window that is too small for all of it drops the reasons first (`memory.rs` in `acw-agent`) | cargo test | Every commit |
| Evaluation tasks, scripted | Each task's reference solution passes its hidden checks on the real geometry worker, and planted mistakes fail the check that names them (`crates/acw-eval/tests/eval_tasks.rs`). The task for a project plan does the same without the worker, on every commit in the unit layer (`crates/acw-eval/tests/plan_task.rs`; F-901). Answers that call a part without a place free of collisions fail, and so do questions about the printer (F-112, F-203). A model that only says that it will remember, that asks for what is decided, that builds against it, or that goes by what the user took off the list fails on just that (F-212) | cargo test with the geometry worker | Every commit, in the workflow layer |
| Agent evaluation | 20 tasks for R1, 60 by R3, per configured model ("Evaluation") | acw-eval | Before each release with a frontier cloud model (AC-01), which must pass 70 %; by hand for any other (`.github/workflows/eval.yml`; a local model on the owner's computer, AC-02). The nightly run of spec section 10 starts once the owner has decided on its cost |
| Build plates | Twelve parts of a car, with four wheels, a part of another material, one laid on its side and one with supports, are arranged on the real geometry worker. No two are nearer than the slicer's distance, none is in a zone or past the edge, the 3MF has every piece where the slice says, and an undo, a second run and another project give the same layout (`crates/acw-app/tests/build_plates.rs`; F-511). The packer keeps the distances for sets of 30 pieces of many sizes, on a plate with a margin and two zones, and gives the same result again (`packing.rs` in `acw-print`) | cargo test; the first with the geometry worker, in the workflow layer | Every commit |
| Print time and cost | The app slices a plate and a part that needs support with a real slicer, reads from the G-code of a build plate that each piece prints where the app put it (F-511), and shows both sides of a thicker plate (`crates/acw-app/tests/print_time.rs`; F-510). A stand-in with the options and the files of each slicer covers the job, on both systems (`crates/acw-print/tests/slice.rs`). Tests of the app cover the order, failures, time limits and stops without any slicer (`crates/acw-app/src/slicing.rs`, `commands.rs`, `workbench.rs`). A real PrusaSlicer slices a plate for a printer of Prusa's and runs no script of the user's (`crates/acw-print/tests/real_prusaslicer.rs`) | cargo test; the first with OrcaSlicer, in the workflow layer; the last by hand | Every commit |
| Physical | Fit coupon, motor mount, bearing seat; split joint and gear mesh from R2 | Owner’s P1 | Every release |

Each layer runs with one command, `python tools/run_tests.py <layer>`; `--list` shows the layers and their commands. `commit` runs every layer of a commit, and `release` every layer of a release. A Rust test target belongs to the unit layer unless a layer names it. A target with ignored tests must say what they need (the geometry worker, a live model or a person), or the command refuses to run, so no test is left out of every layer. A layer that is not built yet is pending, and it fails a release. Tests through the real geometry worker are the kernel suites. The command stages the worker's Python for them, as the installer ships it, whenever the worker's files changed. Suites that call a real model, whose key they need and whose use costs money, are the model suites. Tests with a real slicer are the slicer suites. They take the program named in `ACW_SLICER`; on Linux on x86-64 the command else downloads one pinned release of OrcaSlicer, checks its hash and unpacks it (`tools/stage_slicer.py`). It is a tool of the tests and ships with nothing (NF-25). Elsewhere, without `ACW_SLICER`, the command says that it leaves them out.

- **Each pull request and each push to main:** every layer of a commit, the kernel and the slicer suites on Linux. A change to Markdown files alone runs them too, so the secret scan covers it.
- **Each push to main, and a manual run of CI on a branch:** the installers too, built, installed and started.
- **A release** (a tag `v*`, `.github/workflows/release.yml`): a gate first fails on a pending layer, or on a tag that is not the app's version, before any build. Then every layer on Windows and Linux, the kernel and UI suites included, the installers, and the model suites in a job of their own that alone gets the key. Only when all pass is a draft GitHub release made with the installers.
- **Weekly:** the live check (`.github/workflows/live-models.yml`).
- **By hand:** the evaluation suite on a Claude model (`.github/workflows/eval.yml`). It has no schedule. Its log holds the conversations of the failed tasks.

## Evolution by release

The architecture is built once in R1 and then extended, never rewritten. Each later release adds crates, tools and workers behind the same tool registry, worker protocol and project format.

*Diagram: Each release adds modules behind the same registry and protocol (architecture by release · R0 to R3, 4 gates)*

Months count from the start in December 2026; all estimates are redone at each gate from logged hours.

### Hooks R1 must leave for later

- **Feature graph:** cross-part references (F-119) are a reserved reference form in the R1 schema, so R2 lets features use the skeleton and interfaces without a format break. The form for a component is in use: a hole goes by it (F-404).
- **Bodies:** a feature list may end in several bodies. An R1 part has one, but meshes, checks and lifecycle status are keyed by body from the start, so the split pieces of R2 carry their own status without a format break (F-803, F-900).
- **Workers:** the supervisor manages a list of workers from day one, so the R2 pool and the R3 analysis worker and sandbox are configuration, not new code paths.
- **Tools:** `risk` and `effect` already exist in R1, so printer tools and MCP exposure in R3 need no new policy layer.
- **Network:** every request already goes through `acw-net`, so the R3 LAN connection inherits local-only mode and the connection log; Bambu Connect is a separate program outside the guard.

### Path to more Rust

The geometry worker sits behind the same JSON-RPC interface as every other worker. Once the Rust bindings for OpenCascade mature, a Rust worker can replace the Python one without changes to the core, the tools or the project format. Doing this from the start would add an estimated 2–3 months.

## Decisions and open questions

Each decision has one status. **From spec:** taken from the Pflichtenheft. **Accepted:** proposed here and accepted by the owner. **Proposed:** waiting for the owner. **Confirm in R0:** waiting for the R0 spike. Only From spec and Accepted decisions are settled.

| ID | Decision | Reason | Status |
| --- | --- | --- | --- |
| AD-01 | The Rust core owns all state; the UI and workers hold none | One writer keeps undo, journal and recovery simple | Accepted |
| AD-02 | The JSON feature graph is the source of truth; the build123d script is generated from it | Tools can validate and edit structured data safely | From spec |
| AD-03 | Geometry runs in a Python build123d worker over JSON-RPC on stdio | Most complete open CAD API; the worker can be swapped later | From spec |
| AD-04 | Fit and mechanism math lives in a Rust rules engine, not in the worker | Numbers are computed and unit-tested once, before any geometry | Accepted |
| AD-05 | Meshes travel through a content-addressed cache and a `mesh://` scheme, not JSON | Keeps JSON-RPC small and makes repeat views free | Accepted |
| AD-06 | Faces are named by role at creation and followed through the kernel’s history, with a geometric signature as a flagged fallback; never by index | Stable references are the top project risk | Confirm in R0 |
| AD-07 | Own thin model gateway with two adapters in R1 | No lock-in to an agent framework; cloud and local alike | From spec |
| AD-08 | One egress-guarded network client for every outgoing connection | Makes local-only mode checkable: one log for the core, a packet capture for the webview and child processes | Accepted |
| AD-09 | Tauri 2, Svelte and Three.js; egui and wgpu as fallback | Mature 3D viewer and fast UI work | Accepted |
| AD-10 | Write-ahead journal plus autosave | Zero lost edits after any crash (NF-08) | Accepted |
| AD-11 | planegcs from FreeCAD as the 2D constraint solver | LGPL and proven; no solver written in-house | Confirm in R0 |
| AD-12 | A pool of geometry workers from R2 rebuilds independent parts in parallel | Meets 10 s for a 150-part assembly (NF-03) | Accepted |
| AD-13 | Each project pins its fit table, material and printer profile, values included | The same folder rebuilds the same geometry on any machine, and print records stay traceable (NF-09) | Accepted |
| AD-14 | A part’s version is its geometry hash; lifecycle status and outdated prints are derived from it and never stored | Undo, branches and reloads cannot leave a stale status behind | Accepted |
| AD-15 | The geometry worker is stateless: every call carries the full feature list, and caches are keyed by content and kernel version | Restart, preview and the R2 pool need no code path of their own | Accepted |
| AD-16 | One writer at a time: a single command queue and one staged workspace | The user, the agent and MCP clients cannot interleave half-finished changes | Accepted |
| AD-17 | Only a failed rebuild blocks a commit; a check finding holds the lifecycle status instead, until the user accepts it if it is a warning; a failure cannot be accepted | Unfinished work can always be saved, and a hand edit returns in rebuild time (NF-02). A part the user prints with supports need not stay at Modeled | Accepted |
| AD-18 | Verify runs in the core: the plan carries its assertions as data, and the model cannot mark its own work as done, nor accept a warning. It can propose to correct an assertion that was wrong; only the user's yes does it | A result counts as done only when code has measured it (spec section 1) | Accepted |
| AD-19 | The bundled Python is CPython 3.12 from python-build-standalone, pinned by SHA-256. The worker packages are locked with uv, with hashes, and installed into it as wheels only | build123d and OCP have wheels for 3.12 on Windows and Linux; a relocatable standalone build needs no system Python, and uv's lock file carries the hashes NF-14 asks for | Accepted |
| AD-20 | HTTPS in `acw-net` is reqwest on rustls with the aws-lc-rs crypto provider; no native-tls and no ring | rustls 0.23.48 deprecates its ring provider, which has no post-quantum key exchange. aws-lc-rs is rustls's default provider and builds with the C compiler alone: no CMake, and with the crate's prebuilt NASM objects on Windows | Accepted |
| AD-21 | The OS keychain in `acw-net` is keyring-core with one store crate per system: windows-native-keyring-store, and zbus-secret-service-keyring-store with RustCrypto. No file fallback | keyring-core is the maintained successor of the keyring crate, MIT or Apache 2.0. zbus speaks D-Bus in Rust, so Linux needs no libdbus at build or run time. On Windows a key is saved with Local persistence, so it never roams to other computers of a domain. The owner accepted this on ACW-47 | Accepted |
| AD-22 | Claude on the user's own plan runs through their Claude Code: the adapter starts `claude -p` with stream-json, and Claude Code holds the sign-in and makes the connection. The app never handles a claude.ai sign-in, and the API key stays the default for anyone else. Claude Code's own tools are off; AD-23 says how it calls the app's | The owner wants to use his Claude plan without an API key, for his own use. Anthropic's help article "Use the Claude Agent SDK with your Claude plan" (support.claude.com, article 15036540, read 2026-12-19) says `claude -p` draws from the plan's limits when Claude Code is signed in with the plan. Running the CLI needs no new dependency and no SDK. Claude Code connects on its own, outside `acw-net` (rule 10): the guard refuses a reply in local-only mode before the program starts, and logs the main host once it runs. The owner accepted this on ACW-80 | Accepted |
| AD-23 | Claude on the user's plan calls the app's tools over the app's own MCP server, and the app's agent loop drives every step. Claude Code runs across the steps of a turn: a message that calls tools comes back to the loop as a reply, the loop runs the calls, and the next request hands Claude Code their results. Each run gets a server and a random token of its own, over MCP's streamable HTTP on loopback. The token travels in an environment variable that the configuration file names | One loop keeps one set of rules: the tool gate, the tools of each phase, the turn's limits, the stop, the Allow card and Verify hold as with an API key, and one turn stays one transaction (AD-16, AD-18). Had Claude Code driven the turn, each of them would need a second version that waits inside a tool call. A new Claude Code for every step would lose the model's own record of the turn, its thinking and its prompt cache. HTTP on loopback lets the server live in the app; stdio would need a helper program that Claude Code starts and that reaches the app by another channel. A command line can be read by every program on the computer, and a file outlives a crash; an environment variable has neither problem. `acw-mcp` uses rmcp, as spec section 8 names it. Checked against Claude Code 2.1.355. The owner decided on ACW-83 that the tools come over the app's MCP server | Accepted |
| AD-24 | The app is under Apache 2.0 with the Commons Clause. That makes it source-available, not open source as the Open Source Initiative defines it | The owner wants everyone to use, change and share the app for free, also at work, and nobody else to sell it or a changed version. Apache 2.0 alone allows selling. A license can be loosened later, but a version once released under a looser one stays free to use that way. The owner chose this on 2026-12-23 (ACW-19) | Accepted |

### Open questions

- Which naming rules survive the R0 reference tests? Can the worker read the kernel’s history for every feature type through OCP, and do role names cover fillets and patterns?
- Is the mesh path fast enough on Windows for a 1-million-triangle part: the cache file from the worker, then `mesh://` into the webview? R0 measures both legs. The fallbacks are binary frames from the worker and Tauri’s raw binary IPC.
- Is an AMS attached to the owner's P1S? This decides material routing (F-806).
- Does the planegcs port’s licence allow shipping inside the app, under the license of AD-24?
- Do release builds offer Claude on the user's plan? AD-22 covers the owner's own use; for anyone else the API key is the default.
- Where do detected capabilities live across sessions (F-302)? This document puts them in the library database, which has no table for them yet; until it has, the core keeps them for the session and detects again after a restart. Values set by hand are kept in `settings.json`.
- May the user set every capability by hand, as F-302 says? The adapters decide some themselves: Claude on the plan gives no structured output (AD-22), and both Claude adapters only stream. Setting those would change nothing the adapter sends, so the settings show them as set by the app.
- Does an edge reference take `expect`? Appendix B, 5.2 says it does, as for faces; the tool type `EdgeRef` takes only `edge`. Until the owner decides, the selection names an edge only by faces with names of their own.
- Which kinds of assertion does the plan card need beyond size, hole diameter, clearance and passed checks? Writing the R1 evaluation tasks showed what a plan cannot promise today: how many holes there are and how far apart, a part's volume, and which fit a joint takes. The hidden checks measure these. The first runs with real models show whether plans need them too.
- Which OS mechanism isolates the R3 script sandbox? A separate process does not block the network by itself (NF-11). Candidates are an AppContainer with a job object on Windows, Landlock with seccomp on Linux and a sandbox profile on macOS; the geometry workers could reuse the same one.
