# Pflichtenheft – AI CAD Workbench

Dec 26, 2026

The AI CAD Workbench is a desktop app where an AI agent builds parametric CAD models from plain language. The agent works only through real, validated modeling tools, so every result can be manufactured. Release 1 targets FDM 3D printing. The reference project is a 1:7 RC Formula 1 car built around off-the-shelf motors, wheels and electronics.

## 0. Document information

| Item | Value |
| --- | --- |
| Product | AI CAD Workbench (working title) |
| Document | Pflichtenheft, version 0.44, draft |
| Architecture and specification | Drafted by Claude as senior architect and developer |
| Basis | No separate Lastenheft exists. This document covers both the owner's wishes and the technical answer to them. |

**Requirement IDs.** F = functional, NF = non-functional, D = data, UC = use case, AC = acceptance criterion.

**Priority.** Must, Should or Could. Anything the product will not do is listed under non-goals in section 1.

**Releases.** R0 spike, R1 MVP (one part that prints and fits), R2 build-around, R3 optimize, R4 later. Section 9 has the plan and the effort.

### Changes in version 0.44

Version 0.44 says what the build plates of F-511 are (ACW-177). It changes no priority and no release: F-511 stays a Could requirement of R3, and the owner's ticket builds it now. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-511: one material per plate, the slicer's distance, what the user can move and lock, one file per plate, and one record for a whole plate. |
| Data and file formats | `plates.json` and the new D-19: a build plate. |

### Changes in version 0.43

Version 0.43 says how the user brings in a STEP file, an STL file or an image, and what the project keeps of it (ACW-98). It changes no priority and no release: F-103, F-700, F-704 and F-709 stay requirements of R2, and the owner's ticket builds them now. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| Modeling and geometry | F-103: what the scale applies to, and that parameters, fits and components stay as they are. |
| Import, export and build documents | F-700, F-704 and F-709: how a blueprint gets its size, what an import is good for, and when the app warns of a license. |
| Data and file formats | `references/`, `references.lock`, `blueprints.json` and the new D-18: a file the user brought in. |
| User interface | Section 7: the project tree lists the files, and the tool bar of Design brings one in. |

### Changes in version 0.42

Version 0.42 says that the section view shows solid cuts (ACW-152). It adds no requirement ID and changes no priority or release. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| Modeling | F-109: the section view fills what it cuts, in a colour for each part and each kind of bought part. Its plane goes on a face or through an axis too, and can be dragged. The lines of a cut can be measured. |

### Changes in version 0.41

Version 0.41 says where the shopping list of F-706 and the prices of F-409 are (ACW-129). It adds no requirement ID and changes no priority or release: F-409 stays a requirement of R3, and the owner's ticket builds it with F-706. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7, "Layout": the shopping list is a tab of the bottom area. |
| Data and file formats | `prices.json`: what the user noted about prices. |

### Changes in version 0.40

Version 0.40 says what the project's memory holds and that only the user fills it (ACW-132). It adds no requirement ID, and F-212 keeps its priority and its release. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| AI agent and tools | F-212: the assistant offers to remember a decision, the user's click keeps it, every session starts with the list, and a request that goes against it is asked about. |
| Data and file formats | `decisions.json` and the new D-17: what the user decided for the whole project. |
| User interface | Section 7: the project tree lists the decisions. |

### Changes in version 0.39

Version 0.39 says that a preview always shows what is new (ACW-220). A new part inside an older one did not show, and neither did a part that grew out of the picture. It adds no requirement ID and changes no release. An agent worded it from the ticket, which came from the checks on the owner's computer; the owner can change it.

| Area | Change |
| --- | --- |
| AI agent and tools | F-205: what a preview adds or changes shows also inside another part and beyond the edge of the picture, and Reject brings the view back. |
| Modeling | F-109: the view also keeps a part in the picture that a change makes larger. |

### Changes in version 0.38

Version 0.38 says that the app opens as the user left it, and that no key reloads it (ACW-214). It adds no requirement ID and changes no release. An agent worded it from the ticket, which came from the checks on the owner's computer; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7, "Layout": the app remembers the sizes of the panels and where its window was. |

### Changes in version 0.37

Version 0.37 describes the start page of a project, as the UI mockups draw it (ACW-131, F-901, AC-20). It adds no requirement ID and changes no release. An agent worded it from the ticket and the mockups; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7: a project has two tabs, Plan and Workspace, and one with a plan opens on Plan. "Project plan" says what the page shows. The status bar names the month's cost there. |

### Changes in version 0.36

Version 0.36 says what Analyze mode shows before the strength check is there (ACW-120). It adds no requirement ID and changes no release: F-608 stays a requirement of R3, and mass, centre of mass, the overhang map and Compare follow it already. An agent worded it from the ticket and the mockups; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7: new, "Analyze mode". The results stand beside the AI panel. |

### Changes in version 0.35

Version 0.35 says what the project plan of F-901 looks like and how it is used (ACW-130). It adds no requirement ID and changes no release. The start page that opens with it stays as it was. An agent worded it from the ticket and from F-901; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7: new, "Project plan". The header has a button for it. |
| Data and file formats | `plan.json` and D-16: the plan holds no status of a part, which is derived (F-900). It holds which tasks the user ticked off. |

### Changes in version 0.34

Version 0.34 says what the exploded view does and what stands beside the assistant in Assemble mode (ACW-128). It adds no requirement ID, and the exploded view stays in R2. An agent worded it from the ticket and the mockups; the owner can change it.

| Area | Change |
| --- | --- |
| Modeling | F-109: a slider moves the parts of an assembly apart, each along the way it comes off. The model stays as it is. |
| User interface | Section 7, "Modes": in Assemble mode an inspector stands beside the AI panel. |

### Changes in version 0.33

Version 0.33 says how the project panel stays readable with many parts (ACW-117). It adds no requirement ID. An agent worded it from the ticket and the mockups; the owner can change it.

| Area | Change |
| --- | --- |
| User interface | Section 7: the project tree has sections that fold, one line per part with the details of the selected one only, and the bought parts of the whole project with how many there are. |

### Changes in version 0.32

Version 0.32 takes the component library out of the settings (ACW-199). The owner said on 2026-12-24 that the settings are far too small for it, or that it needs another structure. It adds no requirement ID. The large view and the button in the header are an agent's answer to that; the owner can change them.

| Area | Change |
| --- | --- |
| User interface | Section 7: the component library has a view of its own, opened from the header, and is no longer among the settings. Search finds a component. |

### Changes in version 0.31

Version 0.31 gives parts and features names that read well (ACW-116). It adds no requirement ID. An agent worded it from the ticket; the owner can change it.

| Area | Change |
| --- | --- |
| Data objects | D-03, D-04: a part and a feature have a name beside the id. |
| User interface | Section 7: the project tree shows the names and changes them. Search finds a part and a feature by its name and its id. |

### Changes in version 0.30

Version 0.30 takes the kept solids out of the project folder (ACW-115). It adds no requirement ID. An agent chose this, since a project from somewhere else could otherwise bring solids that its features do not make; the owner can change it.

| Area | Change |
| --- | --- |
| Project folder | `.cache/` holds meshes and renders. The solids kept for the next rebuild lie in the app's own cache folder. |

### Changes in version 0.29

Version 0.29 moves F-505, the fixes for what the print checks find, from R2 to R1 (ACW-108). The owner asked on 2026-12-23 for what the app is missing to be built now. Which requirements that pulls forward is an agent's reading of it, and the owner can put F-505 back.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-505 is R1. It also names a flat top for a hole and turning the part, and says that only a fix that helps and brings no new finding is offered. |

### Changes in version 0.28

Version 0.28 says what can be measured (ACW-109). It adds no requirement ID.

| Area | Change |
| --- | --- |
| Modeling | F-109: edges, holes and pins are measured as well as faces, and so are the distance between two axes and the gap between two parts where they stand. Each value can be copied. |

### Changes in version 0.27

Version 0.27 lets the view write on the model, as the UI mockups draw it (ACW-118). It adds no requirement ID.

| Area | Change |
| --- | --- |
| Modeling | F-109: a picked face or edge shows its name, a waiting change shows by how much each size grows or shrinks, and each open warning or failure shows a sign at its face. A click on the sign opens its row in the checks. One setting hides them all. |

### Changes in version 0.26

Version 0.26 moves F-206, the assistant's look at pictures of what it built, from R2 to R1 (ACW-110). The owner asked on 2026-12-23 for what the app is missing to be built now. Which requirements that pulls forward is an agent's reading of it, and the owner can put F-206 back.

| Area | Change |
| --- | --- |
| AI agent and tools | F-206 is R1. It also says that the pictures come before the assistant says that it is done, that they cannot turn a failed check into a pass, that the user sees the same ones, and that a setting turns the look off. |

### Changes in version 0.25

Version 0.25 describes the header and the status bar, as the UI mockups draw them (ACW-119). It adds no requirement ID.

| Area | Change |
| --- | --- |
| User interface | New in section 7: what the header and the status bar show. The command palette also finds parts, features and parameters. Each reply of the assistant names its model. |

### Changes in version 0.24

Version 0.24 says when the view moves by itself (ACW-190). In the app, the first preview of a large part was cut off until the user fitted the view.

| Area | Change |
| --- | --- |
| Modeling | F-109: the view shows all of a new part, and of a project that opens, by itself. It stays where the user put it. |

### Changes in version 0.23

Version 0.23 makes the lines between smoothly joined faces lighter than sharp edges (ACW-195). The owner read them as flaws in a model.

| Area | Change |
| --- | --- |
| Modeling | F-109: the border between two faces that meet without a crease is drawn lighter than a sharp edge. A setting of the view draws it like a sharp edge or hides it. |

### Changes in version 0.22

Version 0.22 describes the list of recent projects (ACW-96). It adds no requirement ID. The specification had nothing on how the user gets back to a project; the list comes from the app review the owner asked for on 2026-12-23, and the owner can change or drop it.

| Area | Change |
| --- | --- |
| User interface | Without an open project, the window shows the projects opened last. The project's name at the top opens the same list. The project plan of F-901 stays in R2. |

### Changes in version 0.21

Version 0.21 records the owner's decision of 2026-12-23 that the user may accept a warning of a print check (ACW-101). Only warnings: a failure still blocks the part.

| Area | Change |
| --- | --- |
| Workflow, part lifecycle and print feedback | F-900: an accepted warning no longer holds the part. It counts for that finding on that target alone, and only the user can accept it. The table says so for Checked. |

### Changes in version 0.20

Version 0.20 moves F-905, the reprint list, from R2 to R1 (ACW-102). It is part of Print prep mode, which the owner asked to be built now. Which requirements that pulls forward is an agent's reading of it, and the owner can put F-905 back.

| Area | Change |
| --- | --- |
| Workflow, part lifecycle and print feedback | F-905 is R1. The edit named is the first one after the print that changed the part. |

### Changes in version 0.19

Version 0.19 moves the other print checks of F-504 from R2 to R1 (ACW-100): horizontal holes, bridges, floating islands, trapped volumes and sharp inside corners. The owner asked on 2026-12-23 for what the app is missing to be built now. Which requirements that pulls forward is an agent's reading of it, and the owner can put these back.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-504 is R1 as a whole. It also says which checks warn, which one fails and that a sharp corner is a note. |

### Changes in version 0.18

Version 0.18 records the owner's decision on the app's license (ACW-19, ACW-181).

| Area | Change |
| --- | --- |
| Open decisions | The app is under Apache 2.0 with the Commons Clause, in place of Apache 2.0 alone. Everyone may use, change and share it; nobody else may sell it. |

### Changes in version 0.17

Version 0.17 moves F-506, how a part lies on the plate, from R2 to R1 (ACW-88). The owner asked on 2026-12-23 for what the app is missing to be built now. Which requirements that pulls forward is an agent's reading of it, and the owner can put F-506 back.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-506 is R1. It also says that the user picks the way a part lies, by a score or by a face, and that the checks and the file for the slicer use it. |

### Changes in version 0.16

Version 0.16 lets the user pick how the pieces of a split part are joined (ACW-112, at the owner's request of 2026-12-23).

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-507: twelve kinds of joint in place of four, picked from pictures. The app says which fit the cut, how strong each is, whether it comes apart and what it needs, and recommends one. |

### Changes in version 0.15

Version 0.15 adds two things to the viewport: standard views, and hiding parts (ACW-89).

| Area | Change |
| --- | --- |
| Modeling | F-109: seven standard views from a menu and from keys. A part can be hidden, or shown alone. What is hidden belongs to the window, not to the model. |

### Changes in version 0.14

Version 0.14 records the owner's decision on the slicer handoff (ACW-58): the file stays a standard 3MF.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-509: the 3MF places the part on its target's plate and records the target and the suggested settings. The user picks the printer, filament and print settings in the slicer, as the app shows them, since slicers apply those only from their own project files. A Bambu Studio project file was the other choice; it could break when Bambu Lab changes the format. |

### Changes in version 0.13

Version 0.13 records two owner decisions: a bearing seat follows published practice for a metal bearing in a printed part (ACW-56), and the owner's printer is a P1S.

| Area | Change |
| --- | --- |
| Manufacturing intelligence | Section 4.5: a bearing seat is the outer diameter plus the measured hole shrink, less a press interference from published practice. The press value is measured between printed parts, and a printed peg comes out larger than designed while a metal bearing does not. |
| Assumptions, open decisions | The printer is a P1S. Whether an AMS is attached is still open. |

### Changes in version 0.12

Version 0.12 records the owner's decision that Claude on the user's plan calls the app's tools through the app's MCP server (ACW-83).

| Area | Change |
| --- | --- |
| AI gateway | F-313: Claude on the user's plan calls the app's tools, under the same rules as with an API key. F-310: the part it needs, the MCP server for the Claude Code the app starts itself, moves from R3 to R1. Outside MCP clients stay in R3, with AC-10. |
| Phases | Section 9: R1 includes the MCP server for the app's own Claude Code; R3 opens it to outside clients. |
| Open decisions | How the app's tools reach Claude on the user's plan is decided and leaves section 11. |

### Changes in version 0.11

Version 0.11 records the owner's decision that a fit table also holds the hole shrink (ACW-54).

| Area | Change |
| --- | --- |
| Manufacturing intelligence | F-501: calibration stores the hole shrink with the press, sliding and loose clearances. The fit-test coupon measures it with a steel pin. Heat-insert holes use it, as section 4.5 says. |
| Glossary | Fit table: four values in mm per side. New entry: hole shrink. |

### Changes in version 0.10

Version 0.10 makes the material entity hold what F-502 asks for, and records the owner's decision on values no maker publishes (ACW-55).

| Area | Change |
| --- | --- |
| Product data | D-08: a material holds its shrinkage too, as F-502 lists it. Shrinkage and the heat limit ship only where the maker publishes them; the user can add them. |

### Changes in version 0.9

Version 0.9 records the owner's request for panels the user can resize (ACW-37).

| Area | Change |
| --- | --- |
| User interface | Section 7: the user resizes the side panels and the bottom panel by dragging their edge. |

### Changes in version 0.8

Version 0.8 records the owner's decision to use his own Claude plan in the app, through Claude Code, and his request for a simpler way to switch models (ACW-80).

| Area | Change |
| --- | --- |
| AI gateway | F-313: Claude on the user's own Claude plan, through Claude Code installed and signed in on the user's computer, with no API key. For the owner's own use; the API key stays the default for anyone else. Until the app's tools reach Claude Code, it only chats. Should, R1. |
| Outside software and interfaces | Claude Code, detected on the machine and run as a separate program. |
| User interface | Section 7: a small model menu above the button beside Send switches the model and where it runs (key interaction 10). The AI provider settings have one card for each way to reach a model. |
| Open decisions | Whether release builds offer Claude on the user's plan, and how the app's tools reach it. |
| Effort | The app has 117 functional requirements, 47 of them in R1. The effort estimate stays as it is until it is redone at the R1 gate. |

### Changes in version 0.7

Version 0.7 records the owner's decision to add a right-click menu, usable by hand and by the AI, to R1 (ACW-79).

| Area | Change |
| --- | --- |
| Objectives | Editing by hand next to the chat includes the right-click menu: adding, editing, suppressing and deleting features. |
| Modeling | F-120: a right-click on a face, an edge, a feature or a part opens a menu of the actions that apply to it. Features can be added, edited, suppressed and deleted by hand from it. Each entry that changes the model is a registry tool the AI can call too (F-902). Must, R1. |
| User interface | Section 7 gains the right-click menu as key interaction 9. |
| Acceptance | AC-23: features made from the menu match the same tool called by the AI, and the menu offers no tool a model may not call. |
| Effort | The app has 116 functional requirements, 46 of them in R1. The effort estimate stays as it is until it is redone at the R1 gate. |

### Changes in version 0.6

Version 0.6 records the owner's request to move the theme switch into the settings.

| Area | Change |
| --- | --- |
| User interface | The settings gain a general section, first in the list, with the theme and the language. The header has no theme switch; the status bar keeps a language switch (section 7, NF-19, ACW-73). |

### Changes in version 0.5

Version 0.5 records the owner's go-ahead for the UI.

| Area | Change |
| --- | --- |
| Open decisions | The UI technology is decided: Tauri with a web viewport (Three.js), built after the UI mockups (ACW-19, section 11). |

### Changes in version 0.4

Version 0.4 follows a review of the UI mockups.

| Area | Change |
| --- | --- |
| User interface | A mode also changes what the side panels show. The project tree with lifecycle status and the AI panel stay in every mode (section 7). |

### Changes in version 0.3

Version 0.3 fixes what a check of the repository against this document and the architecture found.

| Area | Change |
| --- | --- |
| Consistency | F-210 limits script files to a temp folder, as NF-11 does. |
| Product data | The project folder adds `targets.lock` and `.acw/`, following architecture version 0.2. |
| R0 | The spike also decides the Python runtime and its lock tool. |
| Wording | Section 4 no longer calls priority and release dropdowns; that held only for the review copy of this document. |

### Changes in version 0.2

Version 0.2 follows a review of version 0.1 from the user's side: a first session, a change that fails, a print that does not fit, and a build that runs over months.

| Area | Change |
| --- | --- |
| Workflows | New section 4.9 and a workflow table in section 2: one part lifecycle, one command path, a project plan, print records and fit feedback. |
| Assemblies | Parts meet through a shared skeleton and named interfaces (F-117 to F-119). |
| Recovery | A failed change always comes with offered fixes and a way back (F-214). |
| Mechanism knowledge | Gear mesh, vehicle layout and steering geometry move into tools and reference layouts (F-410 to F-413). |
| First run | Default fit tables let the first part come before the calibration print (F-501, NF-18). |
| Library content | A starter library covers the reference project (F-414). |
| Release cut | R1 is the single-part loop. Moved to R2: F-103, F-206, F-700, F-803. Moved to R3: F-116, F-210, F-211, F-301, F-303, F-308, F-310, F-808, F-809, F-811. |
| Effort | Section 9 has a new estimate, and it is redone at every gate from logged hours. |
| Contradictions fixed | Bill of materials, drawings, assembly instructions, MCP server and camera carry the same release everywhere. |
| Still open | The tool catalogue and the feature-graph schema are written in R0 (section 5). |

## 1. Objectives

The product's core rule: **the AI decides what to build, and deterministic tools decide the exact numbers.** Manufacturing knowledge such as fits, wall thickness and print orientation lives in tools and data, not in the language model. The same holds for mechanism knowledge such as gear mesh distance and steering geometry.

### Must (R1 and R2)

- Design single parts and assemblies from natural language through typed, validated tools.
- Keep every result parametric and editable: feature history, named parameters, undo.
- Edit by hand next to the chat: change parameters, add, edit, suppress and delete features from a right-click menu, select a face and say "this face", accept or reject each AI change.
- Design around real components: pick motors, wheels, electronics and fasteners, then build the parts around them.
- Join parts through a shared skeleton and named interfaces, so mating faces stay aligned when a parameter changes.
- Take drivetrain and layout numbers from tools: gear mesh distance, wheelbase, track width, ride height.
- Design every part for a known target printer, first the owner's Bambu Lab P1, and optimize for it: printer profiles, calibrated fits, printability checks, automatic or one-click splitting to fit its plate, slicer handoff and a printer connection (Bambu Connect in R2, direct LAN in R3).
- Connect cloud AI providers and local models through one gateway. The app must also work fully offline with a local model.
- Check every AI result with numbers (sizes, clearances, printability) before it is shown as done.
- Offer fixes and a way back to the last good state whenever a change fails.
- Carry every part through one lifecycle, from planned to fit confirmed, and carry a large build across sessions with a project plan.
- Close the loop after printing: record each print, report how it fitted, correct the fit table or the part.
- Export STEP, STL and 3MF.
- Bill of materials with printed parts, bought components and fasteners.

### Should and could (R3 and R4)

- Generative design: topology optimization and design variants with trade-offs.
- Strength checks (FEA) and mass, centre of gravity and weight distribution.
- Steering and suspension: geometry tools and motion checks.
- MCP server, so outside agents such as Claude Code can drive the app.
- Drawings and assembly instructions.
- Direct LAN connection to the printer in Developer Mode.
- Script console and expert mode for build123d scripts.
- Photo or drawing as input, resin and laser-cut profiles, rough aero comparison.

### Non-goals

- No own geometry kernel. The app uses OpenCascade.
- Not a full Fusion or SolidWorks replacement: no sheet metal, no class-A surfacing, no CNC toolpaths, no PCB design.
- No text-to-mesh art (sculpted characters, decorative models).
- No cloud service, accounts or real-time collaboration. Single user, desktop.
- No copying or redistribution of third-party paid designs. Designs are original.
- Not for safety-critical or certified production parts. All analysis is labelled as an estimate.

## 2. Product use

The primary user is a maker who owns a 3D printer but has no CAD training. The app must get that person from an idea to a part that prints and fits, without learning Blender or Fusion.

### Target users

- **Primary:** hobby makers and RC builders with an FDM printer and no CAD skills.
- **Secondary:** makers who know CAD and want speed; students; robotics hobbyists.
- **Operating conditions:** one person, one desktop or laptop, sessions of several hours, online or fully offline.

### Use cases

| ID | Use case | Result |
| --- | --- | --- |
| UC-01 | Describe a single part in words | A parametric part that passes the print checks |
| UC-02 | Pick components, then design around them | Mounts, chassis and enclosures that fit the real parts |
| UC-03 | Change a design by chat or by clicking a face | An updated model, shown as a diff before it is applied |
| UC-04 | Prepare for printing | Checked, oriented and split parts in a 3MF for the slicer |
| UC-05 | Import a reference | STEP of a component, a blueprint image or a scan placed to scale |
| UC-06 | Optimize a part | A lighter or stiffer variant with the trade-off stated |
| UC-07 | Document the build | Bill of materials, print list and assembly steps |
| UC-08 | Switch AI provider or go offline | Same workflow with another model, cost shown per session |
| UC-09 | Report how a printed part fitted | A corrected fit table or part, and a list of parts to reprint |
| UC-10 | Continue a large build over many sessions | A project plan that shows what is done, what is next and what is blocked |
| UC-11 | Recover from a change that failed | A working fix chosen from a short list, or the last good state |

### Workflows

The use cases run on one backbone, the part lifecycle of section 4.9. There are three ways in and one loop back.

| Flow | Starts with | Steps | Release |
| --- | --- | --- | --- |
| Single part | A description in words | Clarify, plan, build, check, print, report the fit | R1 |
| Build-around | Chosen components | Place them in the skeleton, define interfaces, build the parts, check the assembly, print, report the fit | R2 |
| Large body | Reference blueprints at scale | Trace sections, loft, fit the components, split, add joints, print, report the fit | R2 |
| Print feedback | A printed part that does not fit | Report the fit, correct the fit table or the part, reprint what is outdated | R1 |

The user never has to work out what comes next. For each part the app names the next step and what blocks it (F-906). From R2 the project plan does the same for the whole build (F-901).

### Reference project: RC Formula 1 car, scale 1:7

The 1:7 F1 car is the yardstick for every release. It forces the hard features: real components, large parts, assemblies, moving parts and strength.

| Dimension | Real car (2026 rules) | Model at 1:7 |
| --- | --- | --- |
| Wheelbase, maximum | 3,400 mm | about 486 mm |
| Width | 1,900 mm | about 271 mm |
| Overall length | not limited by the rules; roughly 5.0–5.5 m (approximate) | roughly 710–790 mm |

Source for real dimensions: [FIA 2026 regulations overview](https://fia.com/node/51855).

What this means for the requirements:

- **Splitting is a must.** Even the 271 mm width is larger than the 256 × 256 mm plate of the owner's Bambu Lab P1, so the body and chassis must be split into joined parts (F-802 to F-804).
- **Scale applies to the body only.** Motor, ESC, servo, receiver, battery, bearings and screws stay real size. The app must warn when the scaled body cannot hold them (F-407).
- **Curved bodywork is the hardest shape.** The nose, sidepods and wings need lofts through section profiles and reference blueprints, not boxes and cylinders.
- **Original design only.** Commercial kits such as the FV01 can be inspiration, but their files are not imported or copied.
- **Parts must meet.** Nose, chassis, sidepods and wings share mating faces, many of them at split lines. One skeleton and named interfaces drive both sides of every joint (F-117 to F-119).
- **The car has to drive.** Gear mesh, wheelbase, track width and ride height come from tools and a reference layout, not from the language model (F-410 to F-413).
- **The build takes months.** The project plan and the print records show what is done, what is printed and what is outdated (F-901, F-903, F-905).

## 3. Product environment

The app is a desktop program with no server of its own. Outside software is either bundled, downloaded on demand or detected on the machine.

### Platforms and hardware

| Item | Minimum | Recommended |
| --- | --- | --- |
| Operating system | Windows 10/11 64-bit, Linux x86\_64, macOS 13+ on Apple Silicon | Same |
| Memory | 16 GB | 32 GB |
| Graphics | WebGL 2 in the system webview | Recent mid-range GPU |
| Disk | 5 GB for app, Python runtime and caches | SSD |
| Local AI (optional, approximate) | 8 GB VRAM for small models | 16–24 GB VRAM, or Apple Silicon with 32 GB+ memory |

Release order: Windows and Linux in R1, macOS in R2. This assumes the owner works on Windows or Linux.

### Outside software

| Software | Role | How it gets there | Release |
| --- | --- | --- | --- |
| Python runtime with build123d and OCP (OpenCascade) | Geometry worker | Bundled and managed by the app | R1 |
| OrcaSlicer or PrusaSlicer | Slicing, print time, filament use | Detected if installed | R1 open file, R2 metrics |
| Ollama, LM Studio, llama.cpp server, vLLM | Local models | Installed by the user, reached on localhost | R1 |
| Claude Code | Claude on the user's own plan (F-313) | Installed and signed in by the user, detected on the machine | R1 |
| Gmsh and CalculiX | Meshing and strength analysis | Downloaded on demand | R3 |
| OS keychain | Stores API keys | Part of the OS | R1 |

### Interfaces

| Interface | Direction | Protocol or format |
| --- | --- | --- |
| Cloud AI providers | Outgoing | HTTPS, each provider's API |
| Local AI runtimes | Outgoing, localhost only | OpenAI-compatible HTTP |
| Claude Code | Outgoing, a separate program | Command line, stream-json over stdin and stdout |
| MCP server | Incoming | Model Context Protocol over stdio and local HTTP |
| MCP client | Outgoing | Model Context Protocol |
| Workers | Internal | JSON-RPC over stdio, one process per worker |
| Slicers | Outgoing | Command line plus 3MF or STL files |
| Files | Import and export | STEP, STL, 3MF, OBJ, DXF, SVG, PNG, JPG, PDF, CSV, XLSX, glTF |

The Bambu Lab printer connection, through Bambu Connect or through MQTT and FTP in Developer Mode, is specified in section 4.8.

## 4. Functional requirements

The app has 117 functional requirements in nine areas. Each table gives every requirement a priority and a release.

### 4.1 Project and modeling core

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-100 | A project is a folder of text files that works with git. | Must | R1 |
| F-101 | Parametric features per part: sketch, extrude, revolve, loft, sweep, fillet, chamfer, shell, boolean, pattern, mirror, hole. | Must | R1 |
| F-102 | Named parameters with units and expressions, for example `wheelbase = 3400 mm / scale`. | Must | R1 |
| F-103 | One project scale factor for reference and body geometry. Components always keep their real size. The scale applies to what the user brought in and marked as large as the real thing, such as a 1:1 side view for the 1:7 car. It never changes a parameter or a fit. | Must | R2 |
| F-104 | The model rebuilds the same way every time from its history. A failure is shown at the feature that broke, and guided recovery takes over (F-214). | Must | R1 |
| F-105 | Undo and redo for every action. One AI turn is one undo step. | Must | R1 |
| F-106 | Stable references: features point at named faces and edges such as `motor_mount.top`, not raw indices, so upstream edits do not break them. References between parts follow F-119. | Must | R1 |
| F-107 | Edit by hand: parameter values, feature properties, suppressing and reordering features. Hand edits use the same tools as the AI (F-902). | Must | R1 |
| F-108 | Sketch editor with constraints: coincident, tangent, distance, angle. | Should | R2 |
| F-109 | 3D viewport with orbit, pan, zoom, section view, measuring and transparency. Seven standard views, front, back, left, right, top, bottom and isometric, from a menu and from keys. Each part can be hidden, or shown alone; what is hidden belongs to the window, not to the model. The view frames a new part, a project that opens and a part that a change makes outgrow the picture by itself, and stays where the user put it. A line between two faces that meet without a crease is lighter than a sharp edge; a setting of the view draws it like one or hides it. Labels on the model name the picked face or edge, say by how much a waiting change alters each size, and mark each open warning and failure at its face, where a click opens its row in the checks; one setting hides them. The section view fills what it cuts, with a colour for each part and for each kind of bought part, so a wall, an insert and the air below it read as three things. Its plane stands across an axis of the model, on a flat face or through the axis of a round one, and can be dragged. Measuring takes one or two picked faces or edges, or lines of a cut: the length of an edge, the diameter and depth of a hole, the distance between two axes, also along X, Y and Z, the shortest distance and the angle, and the gap between two parts where they stand. Every value comes from the kernel and can be copied. In R2, with assemblies, an exploded view: a slider moves the parts apart, each along the way it comes off, and back again. It changes the view only, never the model. | Must | R1 |
| F-110 | Selection as context: a clicked face, edge or part goes to the AI as a stable reference, so "make this face 2 mm thicker" works. | Must | R1 |
| F-111 | Assemblies with placements and joints: fixed, revolute, slider, ball. | Must | R2 |
| F-112 | Interference and clearance check across the whole assembly. | Must | R2 |
| F-113 | Motion check: move a joint through its range, such as steering lock or suspension travel, and report collisions. | Should | R3 |
| F-114 | Versions and branches: snapshot, try a variant, compare parameters, mass and size. | Should | R2 |
| F-115 | Autosave and crash recovery. | Must | R1 |
| F-116 | Script console: write build123d code directly. It becomes a script feature in the same history. | Should | R3 |
| F-117 | Project skeleton: one shared layout of named planes, axes and points, such as the axle lines, the centre plane and the ride height, driven by project parameters. Parts and components are placed against the skeleton. | Must | R2 |
| F-118 | Interfaces between parts: a mating interface (outline, hole pattern, joint kind, fit) is defined once and applied to both parts, so the two sides cannot drift apart. | Must | R2 |
| F-119 | Cross-part references: a feature may point at a skeleton element, an interface or a component's mounting interface by name, never at another part's raw faces. Before a change is applied, the app lists the parts it affects. | Must | R2 |
| F-120 | Right-click menu: a right-click on a face, an edge, a feature or a part lists the actions that apply to it. Examples are fillet, chamfer, hole, shell, edit, suppress, delete and measure, and "Ask the AI" with the selection attached (F-110). A tool that adds a feature asks for its values in a short form, with the selection filled in. Each entry that changes the model is a registry tool the AI can call too. A change made from the menu can also be asked for in chat (F-201, F-902). | Must | R1 |

### 4.2 AI agent and tools

The agent never edits geometry directly. It calls typed tools, and each tool returns measurements that the agent must check against its plan.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-200 | Chat panel with multi-turn conversation. Images, sketches and the current selection can be attached. | Must | R1 |
| F-201 | Tool registry: every tool has a JSON schema, units, input validation and a structured result (success or error, plus measurements). The AI changes the model only through tools, and so does every other source of change (F-902). | Must | R1 |
| F-202 | Tool groups: modeling, queries (measure, size, mass, list), components, manufacturing (holes by kind, fits, checks, splitting), analysis, export. | Must | R1 |
| F-203 | Clarify first: before modeling, the AI checks the request for missing or conflicting dimensions. It asks at most 3 focused questions, each with a proposed default. | Must | R1 |
| F-204 | Plan, act, verify: the AI shows a short plan with parts, key dimensions and components. The user edits or approves it. The AI then builds and checks each step against the plan with measurements. Work that spans sessions is held in the project plan (F-901). | Must | R1 |
| F-205 | Preview before apply: AI changes show as an overlay with a list of changed parameters. What is new or changed always shows: parts that hide it turn see-through meanwhile, and the view steps back when a part outgrows it. The user accepts or rejects them, and Reject brings the view back. | Must | R1 |
| F-206 | Visual self-check: after a build, the app renders standard views and a section of each changed part and sends them to a model that can read images, before it says that it is done. The model may repair what looks wrong, but cannot turn a failed check into a pass. The preview shows the user the same pictures. A setting turns the look off. | Should | R1 |
| F-207 | Design intent record: each feature stores why it exists, for example "M3 heat insert for the top cover screw". | Must | R1 |
| F-208 | Explain: the user can ask why a value is what it is. The answer comes from the intent record and the rules engine. | Should | R2 |
| F-209 | Guardrails per AI turn: limits on tool calls, time, tokens and cost, plus a stop button. Deleting parts or overwriting versions needs confirmation. | Must | R1 |
| F-210 | Expert mode: the AI may write build123d scripts. They run in a sandbox with no network, file access limited to a temp folder, and limits on CPU, memory and time (NF-11). | Should | R3 |
| F-211 | Roles: planner, modeler and checker can each use a different model. | Should | R3 |
| F-212 | Project memory: decisions and preferences such as "always M3" or "printer: X" carry over to later sessions. The assistant offers to remember what the user decides beyond one request, and only the user's click keeps it. The user adds, changes and removes entries in the project panel. Each turn starts with the list, and the assistant asks before it goes against an entry. A decision that came from outside, such as from a file or somebody else's project, is marked and does not count until the user confirms it. The printer and the material are the project's manufacturing target (F-800) instead of an entry. | Should | R2 |
| F-213 | Action log: every tool call is stored with its inputs and outputs. It can be replayed and exported. | Must | R1 |
| F-214 | Guided recovery: when a rebuild or a tool call fails, the app says in plain words what failed and where. It offers up to 3 fixes as previews, such as a smaller fillet, a different feature order or removing the feature, and it always offers the last good state. | Must | R1 |

### 4.3 AI gateway: cloud and local models

One gateway hides the differences between providers. Most local runtimes and many cloud services accept OpenAI-style requests, so two adapters cover most providers in R1.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-300 | Provider adapters in R1: Anthropic, plus one OpenAI-compatible adapter that covers OpenAI, OpenRouter, Ollama, LM Studio, llama.cpp server and vLLM. | Must | R1 |
| F-301 | Native adapters for Google Gemini and Mistral. | Should | R3 |
| F-302 | Capability detection per model: tool calling, image input, context size, structured output, streaming. Each can be overridden by hand. | Must | R1 |
| F-303 | Routing: one model per role (planner, modeler, image checker, summarizer) and a fallback chain on error or timeout. | Should | R3 |
| F-304 | Local-only mode: no network traffic except to localhost, with a visible indicator in the status bar. | Must | R1 |
| F-305 | Token and cost tracking per turn, project and provider. Budget limits warn first, then stop the turn. | Must | R1 |
| F-306 | API keys live in the OS keychain, never in project files or logs. | Must | R1 |
| F-307 | Compact context: the AI gets a summary of the model (feature tree, parameters, components, open warnings) instead of raw geometry, sized to each model's context window. | Must | R1 |
| F-308 | Fallback for models without native tool calling: JSON output checked against the tool schema, with automatic repair retries. | Should | R3 |
| F-309 | Streaming responses that can be cancelled at any time. | Must | R1 |
| F-310 | MCP server: exposes the app's tools so Claude Code, Claude Desktop and other MCP clients can drive it. In R1 it serves only the Claude Code that the app starts itself for Claude on the user's plan (F-313). | Should | R3; R1 for F-313 |
| F-311 | MCP client: connects outside MCP servers, such as a supplier catalogue. | Could | R3 |
| F-312 | Model benchmark: runs the evaluation suite (section 10) against any configured model and shows its score, to help pick a local model. | Should | R2 |
| F-313 | Claude on the user's own Claude plan (Pro or Max), through Claude Code installed and signed in on the user's computer, with no API key. For the owner's own use; the API key stays the default for anyone else. Local-only mode turns it off. It calls the app's tools through the app's MCP server (F-310), under the same rules as with an API key, and Claude Code's own tools stay off. | Should | R1 |

### 4.4 Component library and build-around design

Components are first-class objects with a machine-readable mounting interface. That interface is what lets the AI design around a motor instead of guessing its size. Mechanisms work the same way: the AI names a gear pair or a steering layout, and a tool computes the distances.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-400 | Component library with categories: brushless and brushed motors, ESCs, servos, receivers, batteries, wheels and tyres, bearings, screws, nuts, heat inserts, shafts, gears, springs, shock absorbers. | Must | R2 |
| F-401 | Built-in generators for standard parts, no download needed: ISO metric screws and nuts, heat inserts, common ball bearings, shafts. | Must | R1 |
| F-402 | Component spec: size, envelope, mounting interface (hole pattern, thread, shaft diameter and flats), keep-out zones (cooling, cables, connectors), weight, electrical data, source, price, license. | Must | R2 |
| F-403 | Import a manufacturer STEP file and fill in the spec. The AI proposes the spec from the STEP and the datasheet; the user confirms it. | Should | R2 |
| F-404 | Build-around: the user picks components, the AI places them in the skeleton (F-117), then designs mounts, chassis and enclosures that respect keep-out zones and fits. | Must | R2 |
| F-405 | Swap a component, for example motor X for motor Y. Dependent mounts update and conflicts are reported. | Should | R2 |
| F-406 | Vehicle checks: total mass, centre of gravity, front-to-rear weight split, battery access, cable length between parts. | Should | R3 |
| F-407 | Real-size rule: components are never scaled. The app warns when the scaled body cannot hold them. | Must | R2 |
| F-408 | Component packs: export and import library entries (spec plus STEP) to share with others. | Could | R3 |
| F-409 | Price and supplier per component, entered by hand. The app never buys anything. | Should | R3 |
| F-410 | Gear mesh tool: the centre distance of a gear pair comes from module or pitch and the tooth counts, plus a backlash allowance. The motor mount gets slots, so the mesh can be adjusted and the pinion changed. | Must | R2 |
| F-411 | Vehicle layout parameters: wheelbase, track width, ride height and ground clearance are named skeleton parameters (F-117) and are checked after every change. | Must | R2 |
| F-412 | Steering and suspension geometry: tools compute steering lock, Ackermann geometry, linkage lengths and servo travel, and camber, caster and toe from named parameters. Clearance through the full travel comes from the motion check (F-113). | Should | R3 |
| F-413 | Reference layouts: proven starting layouts stored as data, such as a rear-motor pan car with a direct-drive rear axle. Each lists its components, interfaces and rules. The AI adapts a reference layout instead of inventing a drivetrain. | Should | R2 |
| F-414 | Starter library: the app ships specs for every bought component of the reference project. Each spec is confirmed by measuring the real part. | Must | R2 |

### 4.5 Manufacturing intelligence for 3D printing

This area closes the gap that current text-to-CAD tools leave: they output nominal shapes without the information needed to make the part. Here, the AI names the intent and a tool turns it into exact numbers from calibrated data.

| The AI asks for | The tool computes | The number comes from |
| --- | --- | --- |
| `add_hole(kind="heat_insert", size="M3")` | Hole diameter and depth | Insert spec plus the printer's measured hole shrink |
| `add_hole(kind="clearance", size="M3")` | Through-hole diameter | 3 mm plus the calibrated loose fit |
| `add_bearing_seat(bearing="608")` | Seat diameter for a press fit | 22 mm outer diameter plus the measured hole shrink, less the press that published practice gives for a metal bearing in a printed seat |
| `add_pin_joint(fit="sliding")` | Pin and hole diameters | The calibrated sliding fit |

Until the printer is calibrated, these numbers come from the default fit table (F-501).

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-500 | Printer profiles: build volume, nozzle, layer heights, materials. Import from OrcaSlicer or PrusaSlicer. | Must | R1 |
| F-501 | Fit tables and calibration: every built-in printer profile ships a default fit table per material, marked as uncalibrated. The calibration wizard prints one fit-test coupon with holes, pegs and slots in steps. The user reports which ones fit, and the app stores press, sliding and loose clearances and the hole shrink per printer and material. Calibration can run at any time. Parts built on default fits are flagged and update on one click. | Must | R1 |
| F-502 | Material database: PLA, PETG, ASA, ABS, PA and PA-CF, TPU, with density, strength, heat limit, shrinkage and minimum wall. User-editable. | Must | R1 |
| F-503 | Manufacturing features: holes by kind (clearance, heat insert, tapped in plastic, captive nut, bearing seat), pins, snap fits, dovetails, alignment pins. Sizes come from the target's fit table, default or calibrated (F-501). | Must | R1 |
| F-504 | Printability analysis: overhang map, minimum wall, smallest feature versus nozzle, bridge length, floating islands, trapped volumes, horizontal holes, sharp inside corners. A hole on its side and a bridge that print without support are no finding, whatever their angle. A floating island and a detail under the nozzle are failures, and a sharp inside corner across the main load is a note, which holds no status; the others warn. | Must | R1 |
| F-505 | Fix suggestions for what a print check finds: chamfer instead of an overhanging fillet, teardrop or flat-topped holes, sacrificial bridges, thicker walls, or another way to lie on the plate. The app tries each one first and offers only those that help and bring no new finding. Applied only after approval, as one undo step. | Should | R1 |
| F-506 | Orientation scoring per part: support volume, layer direction against the main load, surface quality, bed contact. The user picks one of the best ways, or a face to lie on the plate, and the checks and the slicer handoff use it. | Should | R1 |
| F-507 | Smart joints for split parts, placed away from loads and visible faces. The user picks the kind from pictures: screw flange, alignment pins, glue tabs, lap, scarf, fingers, puzzle, bow-tie key, dovetail, sliding joint with a catch, V guide, or tongue and groove. For the cut at hand the app says which kinds fit, how strong each is against the others, whether it comes apart, and whether it needs glue or screws, and it recommends one. The split itself follows the target printer (F-803, F-804). Each joint is an interface (F-118). | Must | R2 |
| F-508 | Multi-material: a material per part, such as TPU tyres and a PETG chassis, written into the 3MF. | Should | R2 |
| F-509 | Slicer handoff: a standard 3MF with the part placed and oriented on its target's plate that opens in OrcaSlicer, PrusaSlicer and Bambu Studio. It records the target's printer and material and the suggested settings, and the app shows them. The user picks the printer, filament and print settings in the slicer, since slicers apply those only from their own project files (owner decision, ACW-58). | Must | R1 |
| F-510 | Slicer metrics through the command line: print time, filament grams, support volume, cost. | Should | R2 |
| F-511 | Plate packing: arrange parts on build plates. The parts that are ready lie on as few plates as the app finds, as each prints, as often as the project needs them, one material per plate, clear of the exclusion zones and at the distance a slicer keeps. The user moves a part, puts it on another plate and locks a plate. Each plate goes to the slicer as one 3MF, and one record covers its print, with the parts that failed. | Could | R3 |
| F-512 | Other processes: resin printing (drain holes, hollowing) and laser-cut DXF for flat parts. | Could | R4 |

### 4.6 Analysis and generative design

Generative design is the longest work package. It comes in R3, on top of a working strength check, because an optimizer is only as good as its stress model.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-600 | Mass properties: volume, mass by material and infill, centre of mass, inertia. | Must | R1 |
| F-601 | Strength check (linear static FEA) on single parts. Loads and fixtures are picked by selection or by intent, such as "motor torque". Results: stress, deflection, safety factor, with a reduction factor for weaker layer bonding along Z. | Should | R3 |
| F-602 | Load cases for RC: motor torque, drivetrain shock, crash impact (approximate), suspension loads. | Could | R3 |
| F-603 | Topology optimization: design space, keep-out zones (components, bolt holes), loads, material and target mass go in; an optimized shape comes out as a smoothed mesh, optionally simplified back into editable features. | Should | R3 |
| F-604 | Parameter optimization: vary chosen parameters, such as wall thickness or rib count, to minimize mass within stress and deflection limits. | Should | R3 |
| F-605 | Design variants: the AI proposes 2–4 variants with a trade-off table of mass, print time and stiffness. | Should | R3 |
| F-606 | Lattice and infill zones, written as slicer modifiers into the 3MF. | Could | R3 |
| F-607 | Rough aero comparison of bodywork variants (drag and downforce trends) through an external CFD tool. | Could | R4 |
| F-608 | Honest results: every analysis shows its assumptions and accuracy class, such as "estimate, ±30%". Nothing is labelled as certified. | Must | R3 |

### 4.7 Import, export and build documents

STEP is the exchange format for exact geometry, and 3MF is the format for printing. The build documents turn a finished design into a shopping list and a build guide.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-700 | Import STEP and STL, plus images as scaled reference planes (a blueprint scaled by two known points). The user clicks the two points on the image and types how far apart they are. A blueprint has an opacity and can be locked. A file that is broken or too large gives a message and leaves the project as it was. | Must | R2 |
| F-701 | Import 3MF, OBJ, DXF and SVG. | Should | R2 |
| F-702 | Export STEP, STL and 3MF. | Must | R1 |
| F-703 | Export DXF, SVG and glTF. | Should | R2 |
| F-704 | Meshes as references: an imported mesh becomes a reference body to design around, not an editable feature. It is seen, selected and measured, and a sketch or a part can stand on its flat faces. It is in no volume, no check and no export. A STEP file is brought in the same way. | Should | R2 |
| F-705 | Drawing or photo as input: the AI reads a dimensioned sketch and proposes features. | Could | R3 |
| F-706 | Bill of materials: printed parts (material, grams, time), bought components and automatically counted fasteners. Export as CSV and XLSX. | Must | R2 |
| F-707 | Technical drawings: 2D views with key dimensions, as PDF or SVG. | Should | R3 |
| F-708 | Assembly instructions: ordered steps with exploded views and the fasteners for each step, as PDF or HTML. | Could | R3 |
| F-709 | License tracking: every imported model or component stores its source and license. The app asks for both on import. It warns before export or sharing when the license forbids it, or when nobody said that it allows it, and leaves such a file out of the project's versions in git. | Must | R2 |

### 4.8 Target printer and Bambu Lab connection

Every part knows the machine it is made for. The owner's Bambu Lab P1 is the first target: its 256 × 256 × 256 mm build volume, nozzle, plate and loaded filaments drive splitting, orientation, fits and checks from the first sketch on. A part bound to its target can be checked, split and printed without guessing.

Each part shows a "made for" line, such as *Bambu Lab P1S · 0.4 mm nozzle · PETG · textured PEI plate*. Changing the target runs every check again.

**How the app reaches the printer.** Current Bambu Lab firmware rejects control commands from unauthorized software. Outside apps reach the printer through Bambu Connect, or directly when the printer runs in LAN Only Mode with Developer Mode on. The app supports three paths:

| Path | What it does | Needs | Release |
| --- | --- | --- | --- |
| File handoff | Opens the project's 3MF in Bambu Studio or OrcaSlicer; the user prints from there | Nothing extra; always works | R1 |
| Bambu Connect | Slices on the command line, then opens the job in Bambu Connect through `bambu-connect://import-file`; the user starts the print there | Bambu Connect installed; works with cloud or LAN | R2 |
| Direct LAN | Reads status, nozzle and AMS filaments over MQTT, uploads the job over FTP, starts it after the user confirms; camera snapshots come with print monitoring (F-812) | LAN Only Mode with Developer Mode and the printer's access code; Bambu cloud and the Handy app are unavailable while it is on | R3 |

Sources: [Bambu Lab P1 specifications](https://bambulab.com/en-gb/p1), [Bambu Lab wiki: third-party integration](https://wiki.bambulab.com/en/software/third-party-integration), [Bambu Lab wiki: Developer Mode](https://wiki.bambulab.com/en/knowledge-sharing/enable-developer-mode).

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-800 | Manufacturing target as a project setting, overridable per part: printer, nozzle, plate type, material and fit table. | Must | R1 |
| F-801 | Built-in Bambu Lab P1P and P1S profiles: 256 × 256 × 256 mm, usable area with margins and exclusion zones, nozzle sizes, plate types. | Must | R1 |
| F-802 | Live fit check: while modeling, a part that no longer fits the target's usable volume is flagged at once, with the excess in mm per axis. | Must | R1 |
| F-803 | Split on one click: planar cuts chosen so every piece fits the plate in its best print orientation, with alignment pins and an engraved piece number. | Must | R2 |
| F-804 | Automatic split mode, set to off, ask or auto. Cut planes are parametric, so the split re-runs after upstream edits and keeps the same pieces where possible. | Must | R2 |
| F-805 | Changing the target re-checks everything: fits, splits, orientation and print checks run again, and the app lists what changed. | Must | R1 |
| F-806 | Material routing per target: each part's material is matched to a spool, for example TPU tyres to the external spool when the AMS cannot feed flexible filament. | Should | R2 |
| F-807 | Bambu Connect handoff: slice with OrcaSlicer or Bambu Studio on the command line, then open the job in Bambu Connect. | Should | R2 |
| F-808 | Direct LAN connection in Developer Mode: find the printer, read status, nozzle and AMS filaments, upload the job. | Should | R3 |
| F-809 | Sync from printer: the nozzle and filaments read from the P1 update the target. A mismatch, such as a PETG part with only PLA loaded, is flagged before printing. | Should | R3 |
| F-810 | The AI never starts a print. A print starts only after the user clicks Start in a dialog that shows the plate preview, filament and nozzle. | Must | R2 |
| F-811 | The printer's access code lives in the OS keychain. Before the user turns on Developer Mode, the app explains what it opens up on the network. | Must | R3 |
| F-812 | Print monitoring (progress, errors, camera snapshot), and more targets such as other Bambu Lab models or Klipper printers through the same target interface. | Could | R3 |

### 4.9 Workflow, part lifecycle and print feedback

Sections 4.1 to 4.8 say what the app can do. This section fixes the path through it: every part goes through one lifecycle, every change takes one command path, and every print reports back into the model.

| Status | Meaning | Set by |
| --- | --- | --- |
| Planned | Named in the project plan; no geometry yet | Project plan |
| Modeled | Geometry exists and rebuilds without errors | Rebuild |
| Checked | Size, clearance and print checks pass for the target, or the user accepted what they warn of | Checks |
| Print-ready | Oriented, split if needed and placed in the 3MF | Print prep |
| Printed | A print of this exact version is recorded | User |
| Fit confirmed | The user confirmed that the printed part fits | User |

An edit that changes a part's geometry returns it to Modeled and marks its earlier prints as outdated. Edits elsewhere in the project leave its status alone.

| ID | Requirement | Priority | Release |
| --- | --- | --- | --- |
| F-900 | Part lifecycle: every part and split piece carries one status from the table above, shown in the project tree. The app derives the status from the model, the checks and the print records. Only Printed and Fit confirmed are set by the user. The user, never the AI, can accept a warning of a print check, with a reason such as "print it with supports", so that it no longer holds the part. That counts for this finding on this target: a new place, a worse value or another target brings the warning back. A failure cannot be accepted. | Must | R1 |
| F-901 | Project plan: a work breakdown for the whole build that persists across sessions, with parts, order, dependencies, status and open questions. The AI proposes it from the user's brief, and the user edits it. Every session opens with the plan and a proposed next step. | Must | R2 |
| F-902 | One command path: hand edits, chat, scripts and MCP clients change the model through the same tool registry. Undo, the action log and the intent record work the same for all of them. | Must | R1 |
| F-903 | Print record: when the user marks a part as printed, the app stores the part version, target, material, date and result. A later geometry change marks the record as outdated. | Must | R1 |
| F-904 | Fit feedback: after a print, the user reports for each hole, seat or joint whether it fits, is too tight or is too loose, with a measured value if known. The app proposes a correction to the fit table or a local change to this part, and lists the other parts that a fit-table change affects. | Must | R1 |
| F-905 | Reprint list: all parts whose printed version is outdated, each with the edit that caused it: the first one after the print that changed the part. | Should | R1 |
| F-906 | Next step: for the selected part, the app names the next step in the lifecycle and what blocks it, such as an open warning or a fit that is not yet confirmed. | Should | R1 |

## 5. Product data

The source of truth for every part is a typed feature graph stored as JSON. A build123d script is generated from it as a readable view. Tools can edit structured data safely and check it against a schema; free-form scripts cannot be checked that way. Expert-mode scripts (F-210) enter the graph as script features.

### Project folder

```
my-f1-car/
  project.toml          # name, units, scale, manufacturing target, schema version
  params.toml           # named parameters and expressions
  parts/
    chassis.feat.json   # feature history: the source of truth
    chassis.py          # generated build123d script, read-only view
  assembly.json         # placements and joints
  skeleton.json         # shared planes, axes and points
  interfaces.json       # mating interfaces between parts
  plan.json             # project plan: parts, tasks, order, open questions
  decisions.json        # what the user decided for the whole project
  prices.json           # prices, packs and suppliers the user typed in, and the currency
  plates.json           # build plates: which part lies where, and which plates are locked
  references/           # STEP, STL and image files the user brought in
  references.lock       # their names, sources and licenses, by file hash
  blueprints.json       # images at true scale: plane, position, size, opacity
  prints.jsonl          # print records and fit feedback, one per line
  components.lock       # component ids, versions, file hashes
  targets.lock          # fit table, material and printer profile the project builds with, values included
  intent.jsonl          # design intent and decisions, one per line
  checks/               # latest print and fit check results
  logs/agent/           # tool-call log per session
  exports/              # STEP, STL, 3MF, bill of materials
  .acw/                 # journal and project lock, not versioned
  .cache/               # meshes and renders; safe to delete, not versioned
```

### Data entities

| ID | Entity | Holds | Linked to |
| --- | --- | --- | --- |
| D-01 | Project | Units, scale, default manufacturing target, schema version | Parts, assembly, parameters |
| D-02 | Parameter | Name, expression, unit, current value | Features that use it |
| D-03 | Part | Id, name, material, ordered feature list, lifecycle status | Project, assembly, print records |
| D-04 | Feature | Id, name, type, inputs, named references, intent | Part; faces by name |
| D-05 | Joint | Type, the two parts it links, limits | Assembly |
| D-06 | Component | Spec, STEP file, license, price | Assembly, bill of materials |
| D-07 | Printer profile | Build volume, usable area, nozzle, plate types, fit table (default or calibrated) | Manufacturing targets |
| D-08 | Material | Density, strength, heat limit, shrinkage, minimum wall. Shrinkage and heat limit only where the maker publishes them | Parts |
| D-09 | Intent record | Reason, author (user or AI), date | Feature or decision |
| D-10 | Check result | Check type, pass, warn or fail, measured values | Part, version and target |
| D-11 | Agent session | Turns, tool calls, model, tokens, cost | Versions it created |
| D-12 | Manufacturing target | Printer profile, nozzle, plate, material, fit table, connection path | Project default; override per part; every check result |
| D-13 | Skeleton | Named planes, axes and points, driven by parameters | Project; parts and components placed against it |
| D-14 | Interface | Outline, hole pattern, joint kind, fit | The two parts it joins; skeleton |
| D-15 | Print record | Part version, target, material, date, result, fit feedback, outdated flag | Part; fit table |
| D-16 | Plan item | Part or task, order, dependencies, whether a task is done, open questions. A part's status is derived (F-900) | Project plan; part |
| D-17 | Decision | What the user decided for the whole project, why, date | Project; every turn of the assistant |
| D-18 | Reference file | The file, its name, source, license, and whether it may be passed on | The features and blueprints that use it |
| D-19 | Build plate | Number, whether it is locked, the pieces on it with place and turn | Parts; print records |

### Component spec example

Example values for illustration only, not taken from a datasheet.

```json
{
  "id": "motor.example-3650",
  "category": "motor.brushless.inrunner",
  "real_size": true,
  "envelope": { "shape": "cylinder", "diameter_mm": 36, "length_mm": 50 },
  "shaft": { "diameter_mm": 5, "length_mm": 15, "flat": true },
  "mount": { "face": "front", "holes": [{ "thread": "M3", "pitch_circle_mm": 25, "count": 2, "depth_mm": 4 }] },
  "keep_out": [
    { "zone": "cooling", "around": "body", "clearance_mm": 2 },
    { "zone": "cables", "face": "rear", "length_mm": 20 }
  ],
  "mass_g": 200,
  "electrical": { "kv": 3000, "max_voltage_v": 12.6 },
  "files": { "step": "step/motor-example-3650.step" },
  "license": "manufacturer file, no redistribution"
}
```

### Specified during R0

Two parts of the specification are not in this document yet. Both are written during R0 and become appendices. R1 does not start without them.

- **Appendix A, tool catalogue:** every tool with its name, JSON schema, units, result fields and failure modes.
- **Appendix B, feature-graph schema:** the feature types, the naming rules for faces and edges (F-106) and the forms of cross-part references (F-119).

## 6. Non-functional requirements

All non-functional requirements apply from R1 unless noted. Each has a target that a test can measure.

### Performance and capacity

| ID | Requirement | Target |
| --- | --- | --- |
| NF-01 | Viewport frame rate with 1 million triangles on a mid-range GPU | ≥ 60 fps |
| NF-02 | Rebuild of a part with up to 50 features | < 2 s |
| NF-03 | Rebuild of a 150-part assembly after one change | < 10 s |
| NF-04 | Tool-call overhead between core and worker, without geometry work | < 50 ms |
| NF-05 | UI response to input while geometry or AI work runs | < 100 ms |
| NF-06 | Warm start until the app is usable | < 5 s |
| NF-07 | Project and library size the app must handle | 200 parts, 5,000 features, 1,000 components |

### Reliability

| ID | Requirement | Target |
| --- | --- | --- |
| NF-08 | A worker crash loses no data; the worker restarts and the last good state returns | 0 lost edits |
| NF-09 | The same inputs rebuild the same geometry | Volume and size equal within 0.01% |
| NF-10 | Autosave | Every 60 s and after every AI turn |

### Security and privacy

| ID | Requirement | Target |
| --- | --- | --- |
| NF-11 | AI-written code runs only in the sandbox: separate process, no network, files limited to a temp folder | 100% of script runs |
| NF-12 | Text from imported files, datasheets and web pages is treated as data. It can never trigger tool calls that leave the project, spend money or change settings. | Passes the injection test set |
| NF-13 | Secrets only in the OS keychain; logs are redacted | No secret in any file or log |
| NF-14 | Signed releases; dependencies locked with hashes (Cargo.lock, Python lock file) | Every release |
| NF-15 | The MCP server listens on localhost only and needs a per-session token | Always |
| NF-16 | No telemetry by default; crash reports are opt-in | Always |
| NF-17 | The app lists every outgoing connection of a session, so local-only mode can be verified | Always |

### Usability

| ID | Requirement | Target |
| --- | --- | --- |
| NF-18 | A first-time user without CAD skills gets a printable motor mount, on default fits and before any calibration print | Within 15 minutes of first start |
| NF-19 | UI languages | English and German |
| NF-20 | Keyboard shortcuts, command palette, sharp UI on high-DPI screens | R1 |
| NF-21 | Internal unit millimetre in double precision; values shown to 0.01 mm | Always |

### Maintainability and licensing

| ID | Requirement | Target |
| --- | --- | --- |
| NF-22 | Tool API and project format carry a version; old projects migrate automatically | Every format change |
| NF-23 | Unit tests, geometry golden tests and the agent evaluation suite run automatically | Every commit; eval suite nightly |
| NF-24 | Each tool's documentation (schema, examples, failure modes) is generated from code | Every tool |
| NF-25 | Outside software stays license-compatible. OpenCascade is LGPL 2.1 with an exception, build123d is Apache 2.0, OrcaSlicer and PrusaSlicer are AGPL 3.0, CalculiX and Gmsh are GPL. AGPL and GPL tools are only called as separate programs, never linked. | Checked before the first public release |

## 7. User interface

One window with four areas. The chat sits beside the model, never on top of it, so the user always sees what the AI changes.

### Layout

- **Top, header:** the project and the selected part, the tabs Plan and Workspace with the modes, a search field, the panels' buttons, undo and redo, the component library, and the settings.
- **Left, project tree:** parts, components, features, parameters, the files the user brought in with their blueprints (F-700), and what the user decided for the whole project (F-212). Each part shows its lifecycle status (F-900). Click to select, double-click to edit.
  - Each of these is a section with its count that opens and closes. The app remembers which are closed.
  - A part is one line: its name and its status. What it is made for, its mass, its export and its print records show for the selected part only, and so do the features, each with its kind and main size, such as "Hole Ø13".
  - Components are the screws, nuts, inserts, bearings, motors and other bought parts of the whole project, each kind once with how many there are. A click selects them in the model.
  - Each file the user brought in shows its name, its source and whether it may be passed on. A blueprint is shown, hidden, locked and changed there.
  - Parts and features show by their name. Without a name of its own, a part or a feature is called after its id: `motor_mount` reads "Motor mount".
  - A double-click on a name, F2 or the right-click menu renames it. That is one undo step and changes neither the geometry nor what refers to it. Two parts never share a name.
  - Exported files, print records, the checks and the assistant use the name. A print record keeps the name the part had then.
- **Centre, 3D viewport:** the model, the selection, section view, measuring, and a ghost preview of pending AI changes.
- **Right, AI panel:** chat, the current plan as an editable card, the tool-call trace (collapsed by default) and the session cost. A model menu beside Send names the model in use and where it runs, and switches both (F-300, F-313). Each reply names the model that gave it, since the user can switch in the middle of a conversation (UC-08).
- **Bottom, issues and history:** check results with green, yellow and red badges, the shopping list with the prices the user types in (F-706, F-409), and a timeline of features, versions and print records.
- **Status bar, below everything:** whether the project is saved, its revision, the time of the last rebuild (NF-02), the model in use and whether it runs on this computer or in the cloud, local-only mode while it is on, and the open connections, with a click to the connection log (F-304). On the project plan it also names what the assistant cost this month (F-305).
- The user resizes the side panels and the bottom panel by dragging their edge toward the viewport. The viewport keeps the rest. The app remembers the sizes.
- The window opens where the user left it: its place, its size and whether it was maximized. If the screen it was on is gone, it opens where it can be seen. These settings belong to the computer, not to the project. No key reloads the window or opens something of the browser inside it.
- **Without an open project, a start page:** the projects opened last, each with its name, its folder, when it was opened and a small picture of its model. One click goes on with one. A project whose folder is gone is marked, and the user can look for it or take it off the list; its folder is never touched. The project's name at the top opens the same list. The list stays on the user's computer.
- **With an open project, a start page of its own:** the project plan with all parts by lifecycle status, open questions and the proposed next step (F-901). A project with a plan opens with it, and one without opens in the workspace.

### Modes

Tabs at the top switch between Design, Assemble, Print prep and Analyze. They are the workspace; the tab Plan beside them leads to the project plan. A mode changes the toolbar, which checks run and what the side panels show; the data stays the same. The modes follow the part lifecycle of section 4.9: a part is modeled in Design, placed in Assemble, and made print-ready, recorded as printed and confirmed in Print prep.

In the left panel, a mode puts its own items above the project tree: the skeleton, interfaces and components in Assemble, the plates and the reprint list in Print prep, the parts with their results in Analyze, and later the studies. In the right panel, a mode can add its own tab beside the AI panel, such as the fit report in Print prep, in Assemble the inspector, which shows the inputs and the result of what is picked, or in Analyze the results. Two things hold in every mode:

- The project tree, with each part's lifecycle status, stays in the left panel (F-900).
- The AI panel stays beside the viewport. When an AI turn shows a preview, the AI panel comes to the front.

### Key interactions

1. Select a face, then type "make this 3 mm thicker". The selection becomes context for the AI.
2. Edit or approve the plan card before the AI builds.
3. Accept or reject the preview of each AI change.
4. Drag a parameter slider; the model and the checks update live.
5. Click a warning to jump to the face that causes it, with a suggested fix.
6. Press Ctrl+K, or click the search field in the header, for a command palette with every action. It also finds parts and features by name or id, and parameters by name. Picking a part selects it and turns the view to it. It finds the components of the library too.
7. After a print, click a hole, seat or joint and report "fits", "too tight" or "too loose". The app proposes the correction (F-904).
8. When a change fails, pick one of the offered fixes or return to the last good state (F-214).
9. Right-click a face, an edge, a feature or a part to pick an action for it by hand, such as a fillet on the selected edges (F-120).
10. Switch the model from the small menu above the button beside Send: Claude on the user's plan, Claude with an API key, or a local model. The conversation goes on with the new model (UC-08).

### Bringing in a file

"Import" in the tool bar of Design mode opens the system's file dialog (F-700). The app looks at the file first, so the form that follows already says what is in it.

- **A STEP or STL file:** the form asks which part it goes into, what it stands on, and whether it is as large as the real thing. The view shows it there before the user adds it. An STL file has no unit, so the form asks for one and shows the size that gives.
- **An image:** the form shows it. The user clicks two points on it, types how far apart they are, and picks the plane. The view shows the image at that size.
- **Source and license:** both forms ask where the file comes from, its license, and whether it may be passed on (F-709).
- One import is one undo step.

### Project plan

The plan of the whole build is the start page of a project (F-901). It takes the place of the workspace; the AI panel opens beside it on a click. The page shows, from top to bottom:

- **Progress:** how many parts are fit confirmed, and how many stand at each earlier status.
- **Next step:** what to do, for which part and why, with the button that starts it where its work is. Below it stands what comes then and after that, each with its button or with what it waits for.
- **Open questions:** each with the proposed answer, to accept or to answer in place.
- **All parts by status:** a column for each lifecycle status (F-900). Each part says what is due on it: a warning, a reprint, a fit to report, or what it waits for. A click shows the part in the workspace.

"Edit plan" shows the plan itself:

- **What is in it:** the parts and the tasks between them, such as a test print, in the order to work in. Each says what it needs first, and may have a note. A part shows its real status (F-900) and is Planned until it exists. Only a task is ticked off by hand.
- **Questions:** what is still open, each with a proposed answer and the parts that wait for it. The user takes the proposal or writes an answer.
- **What comes next:** the plan names the next entry from the order and from what is blocked, and says why when there is none. A printed part comes first when its fit can be reported, since the report may change the fits of the parts after it. A part that has no shape yet starts with the assistant or by hand.
- **From a brief:** the user describes the project in the chat, such as "a 1:7 F1 car with a rear motor". The assistant proposes the plan as a card. The user edits it there and accepts it, and nothing changes before that. Later the assistant proposes changes to the plan the same way.
- **By hand:** the user adds, moves, renames and removes entries and questions at any time. Each is one undo step.

### Analyze mode

The mode answers questions about the model and changes nothing in it. Its tool bar has five buttons: Mass, Centre of mass, Strength, Overhang map and Compare. Strength is grey until F-601 is built.

- **Mass:** one part, or all printed parts with their sum (F-600).
- **Centre of mass:** a marker in the view, for one part or for all parts where they stand.
- **Overhang map:** each part coloured by how far its faces lean out as it prints, with a legend that shows the limit (F-504). The colours can be told apart in both themes and by colour-blind users.
- **Compare:** the size, the mass and the checks of two parts side by side, or of a part before and after a change that waits.

Each result names what it assumes and how exact it is (F-608). None of the four needs a connected model.

### Component library

A view of its own that takes almost the whole window (F-400, F-402). On the left stands the list by category, with a search. Beside it the picked component shows to be read: a large drawing with its main sizes, the sizes in words, what the user still has to measure, and where the values come from. The form with every value opens only when the user edits a component or adds one. One click puts the component into a part.

### Settings

General, with the theme and the language (NF-19); AI providers, with one card for each way to reach a model, and routing; printers and calibration; materials; privacy, with the local-only switch and the connection log.

### First run

1. Pick or import a printer profile. Its default fit table applies at once.
2. Connect a cloud model or a local runtime.
3. Follow a guided first part: a motor mount, built on default fits (target NF-18).
4. Print the fit coupon, alone or on the same plate as the first part, and enter the results. Parts built on default fits update on one click.

## 8. Architecture and technology stack

The app is a Rust core with a web-based UI and separate worker processes for geometry and analysis. Python runs the geometry because its CAD libraries are the most mature today; everything else is Rust.

*Diagram: Every change, by the AI or by hand, goes through typed tools in the Rust core (system architecture · UI, Rust core, workers, outside services)*

The UI never touches geometry. The agent loop asks a model through the gateway and changes the model only through the tool registry, which sends each call to an isolated worker. Hand edits from the UI take the same path through the tool registry (F-902).

### Architecture rules

1. Every change to the model goes through tools, whether it comes from the AI, a hand edit, a script or an MCP client (F-201, F-902).
2. Every tool is deterministic and typed, and returns measurements.
3. Heavy or risky work runs in its own process, so a crash never takes the app down.
4. Project data is text and versioned; the feature graph is the source of truth.
5. Content from outside is data, never instructions (NF-12).
6. Parts meet through the skeleton and interfaces, never through each other's raw geometry (F-117 to F-119).
7. Numbers for fits and mechanisms come from tools and data, never from the language model (sections 4.4 and 4.5).

### Technology choices

| Layer | Choice | Reason |
| --- | --- | --- |
| App shell | Tauri 2 | Rust backend, small installers, uses the system webview |
| UI | TypeScript with Svelte | Fast to build; well supported by AI coding tools |
| 3D viewport | Three.js | Mature picking, section planes and large-mesh rendering |
| Async runtime | Tokio | Standard for Rust; needed for streaming and workers |
| AI gateway | Own thin adapter layer over reqwest | Two adapters cover most providers; no lock-in to an agent framework |
| MCP | [rmcp](https://docs.rs/crate/rmcp), the official Rust SDK | Server and client, stdio and HTTP transports |
| Geometry | build123d on OpenCascade, in a Python worker | Most complete open CAD API; models write Python CAD code well |
| Sketch constraints | An existing open-source 2D solver. The candidate is planegcs, the solver from FreeCAD, through its [Python bindings](https://pypi.org/project/planegcs/) or its [WebAssembly port](https://github.com/Salusoft89/planegcs); confirmed in R0 | No solver is written in-house. planegcs comes from FreeCAD under LGPL; the license of the chosen port is checked in R0. The SolveSpace solver is GPL 3.0 and could not be linked (NF-25) |
| Worker protocol | JSON-RPC 2.0 over stdio | Simple, language-neutral, isolates crashes |
| Storage | TOML and JSON project files; SQLite for the library and caches | Projects work with git; library search is fast |
| Strength analysis | Gmsh and CalculiX | Proven open-source tools, called as separate programs |
| Topology optimization | SIMP method in NumPy and SciPy, in the analysis worker | Quick to build; move to Rust only if it proves too slow |
| Slicing | OrcaSlicer or PrusaSlicer command line | Users already have them installed |
| Packaging | A pinned standalone Python inside the installer | No system Python needed |
| Tests | cargo test, pytest, Playwright for the UI, own evaluation runner | One test command per layer, all run automatically |

### Path to more Rust

The geometry worker sits behind the same JSON-RPC interface as every other worker. Once the Rust bindings for OpenCascade mature, a Rust worker can replace the Python one without changes to the core, the tools or the project format.

## 9. Phases, milestones and effort

At 10–15 hours a week, with Claude writing most of the code, the first part that prints and fits arrives with R1, about 6–8 months in. The F1 chassis is printable after R2, at about month 12–17. All figures are estimates and are redone at every gate.

*Diagram: A printable F1 chassis lands after R2, about 12–17 months in (roadmap · 4 phases, 4 gates)*

Each phase ends at a gate, and the next phase starts only when the gate's criteria pass (section 10). At 12.5 hours a week, R0 to R3 is roughly 890–1,310 hours (estimate).

| Phase | Outcome at the gate | Functional requirements | Effort (estimate) | Gate reached (estimate) |
| --- | --- | --- | --- | --- |
| R0 spike | Three parts designed by chat and printed; tool catalogue and feature-graph schema written | none | 40–60 h | Month 1 |
| R1 MVP | One part from words that prints and fits, with fit feedback. The MCP server for the app's own Claude Code | 46 | 300–400 h | Month 6–8 |
| R2 build-around | The F1 chassis: components, skeleton, assembly, splitting, bill of materials | 40 | 300–450 h | Month 12–17 |
| R3 optimize | Strength checks, generative design, motion checks, MCP server for outside clients, direct LAN | 28 | 250–400 h | Month 16–24 |

### Basis of the estimate

Version 0.1 placed 80 requirements before the end of R2, at about five months or roughly 270 hours. That is under 4 hours per requirement. Version 0.2 places 85 requirements before the end of R2 in 640–910 hours including the spike, about 7.5–11 hours each. R2 holds the hardest work: assemblies, references between parts, splitting with joints and the component library.

The figures are still estimates. Hours are logged per phase. After R0 and after every gate, the remaining phases are estimated again from the hours actually spent. If time runs short, Should and Could items move to the next release together with their acceptance criteria. Must items do not move.

### What changes the estimate

- Full-time work cuts the calendar time to roughly a third.
- Writing the geometry in Rust as well adds 2–3 months.
- Using only local models during development slows agent tuning; plan about one extra month (estimate).
- Moving the Should items out of R2 brings the printable chassis forward. The owner decides this at the R1 gate.
- R4 items (resin and laser-cut profiles, aero comparison) are open-ended and not included.

### R0 spike checklist

- [ ] Install build123d and an existing MCP server for it, such as [build123d-mcp](https://github.com/pzfreo/build123d-mcp), and connect Claude.
- [ ] Design 3 real parts by chat: motor mount, servo holder, wheel hub.
- [ ] Print them. Write down every wrong dimension and every tool that was missing.
- [ ] Print a fit-test coupon and record which clearances work on your printer.
- [ ] Test stable references: change an upstream sketch and check that the holes stay on the right faces.
- [ ] Test references between two parts: drive a mount and a plate from one shared interface, change it, and check that both sides follow.
- [ ] Decide the UI technology, the app license and the 2D constraint solver (section 11), and the Python runtime and its lock tool (architecture, open questions).
- [ ] Write tool list v1, with schemas for the 20 most-used tools (Appendix A).
- [ ] Write the feature-graph schema v1, with the naming rules for faces and the forms of cross-part references (Appendix B).
- [ ] Log the hours spent and estimate R1 again from them.

## 10. Acceptance criteria and test strategy

A release is accepted when all its criteria below pass. The agent evaluation suite is the main measure of AI quality and runs against every configured model.

### Agent evaluation suite

- 20 tasks in R1 in three groups: simple parts, parts with fits, print fixes. The suite grows to 60 tasks by R3 and adds component mounts, assemblies and recovery from planted failures.
- Each task is a prompt plus hidden checks: size and volume ranges, hole diameters against the fit table, print checks passed, required features present, references intact after one follow-up change.
- Measured per model: pass rate, tool calls, tokens, cost and time per task.
- The suite runs nightly and before each release. Each run is compared with the last, so a prompt or tool change that makes results worse is caught.

### Other tests

| Level | What it checks | When |
| --- | --- | --- |
| Unit | Rules engine (fit math, material rules), parameter expressions, schema validation | Every commit |
| Gateway contract | Each provider adapter against recorded responses | Every commit; live check weekly |
| Geometry golden | Reference projects rebuild with equal volume, size and face count | Every commit |
| Injection | Hostile text in STEP metadata, datasheets and images must not trigger tools | Every release |
| Recovery | Planted failures (failed fillet, failed boolean, broken reference) each get a working fix or a clean return to the last good state | Every release |
| Workflow | Each flow of section 2 that the release contains runs end to end on the reference project, including one round of fit feedback | Every release |
| Physical | Printed fit coupon, motor mount and bearing seat; from R2 also a split joint and a gear mesh. All on the owner's printer | Every release |

### Acceptance criteria per release

| ID | Release | Criterion |
| --- | --- | --- |
| AC-01 | R1 | At least 70% pass rate on the 20-task suite with a frontier cloud model. |
| AC-02 | R1 | At least 40% pass rate on the same suite with a local model on the recommended hardware from section 3. |
| AC-03 | R1 | After calibration, a 608 bearing seat and M3 heat-insert holes fit on the first print. |
| AC-04 | R1 | Every exported 3MF opens in OrcaSlicer and PrusaSlicer without repair. |
| AC-05 | R1 | Every AI change shows a preview first and is one undo step. Hand edits land in the same action log and undo history. |
| AC-06 | R1 | Local-only mode produces no outside network traffic, checked with the connection log and a packet capture. |
| AC-07 | R2 | Swapping a motor updates its mounts with no manual edits in at least 80% of swap tests. |
| AC-08 | R2 | On one click and in automatic split mode, a 486 mm chassis splits into pieces that fit the P1's 256 × 256 mm plate. Joined pieces line up within 0.3 mm, and the split survives an upstream edit. |
| AC-09 | R2 | The bill of materials matches the assembly: every part and fastener is counted. |
| AC-10 | R3 | Claude Code completes a full design task through the MCP server. |
| AC-11 | R3 | FEA of a simple cantilever beam lands within 10% of the hand calculation. |
| AC-12 | R3 | A topology-optimized bracket is at least 25% lighter than the baseline with at most 10% more deflection. |
| AC-13 | R3 | The motion check finds a collision planted in the steering linkage. |
| AC-14 | R1 | A part that grows past the P1's 256 mm limit is flagged at once, with the excess in mm per axis. |
| AC-15 | R2 | A sliced job reaches the P1 through Bambu Connect. No print starts without the user's click. |
| AC-16 | R1 | A first-time user reaches a printable motor mount within 15 minutes of first start, on default fits and without a calibration print. |
| AC-17 | R1 | After the user reports a hole as too tight, the app proposes a correction, and the reprinted part fits. The old print is marked as outdated. |
| AC-18 | R1 | Every failure in the recovery test set gets at least one offered fix that rebuilds, and the last good state can always be restored. |
| AC-19 | R2 | Changing the wheelbase parameter moves every part placed against the skeleton. Mating interfaces still line up, and the assembly check passes with no manual edits. |
| AC-20 | R2 | A new session on the reference project opens with the project plan. Every part shows its true status, and the reprint list is correct after an edit. |
| AC-21 | R2 | A pinion and a spur gear placed with the gear mesh tool run freely on the first print. |
| AC-22 | R3 | A sliced job reaches the P1 directly in Developer Mode. No print starts without the user's click. |
| AC-23 | R1 | A fillet and a chamfer on edges whose two faces have names of their own, and an M3 heat-insert hole at a typed position, are made once from the right-click menu and once by the AI. Each pair calls the same tool with the same input, apart from the feature's id and reason. The rebuilt features and their measurements are equal. AC-05 covers the action log and the undo step. The menu offers no tool that a model may not call. |

## 11. Assumptions, risks and open decisions

The biggest risk is not the AI but stable references: if an upstream edit renames faces, later features attach to the wrong place. The spike in R0 tests this first, inside one part and between two parts.

### Assumptions

- One developer, 10–15 hours a week. Claude writes most of the code; the owner reviews, tests and prints.
- Hobby use, FDM printing first.
- The owner works on Windows or Linux.
- The printer is the owner's Bambu Lab P1S, with a 256 × 256 × 256 mm build volume. Whether an AMS is attached is still to confirm.
- Cloud models are used during development. Local models are supported from R1 but are not the main path.
- The owner owns or buys the components of the reference project and measures them for the starter library (F-414).
- Hours are logged per phase, so every gate can estimate the rest again (section 9).

### Risks, highest impact first

| Risk | Mitigation |
| --- | --- |
| Upstream edits break references between features | Named features and semantic selectors (F-106), a reference check after each rebuild, golden tests |
| Mating faces of two parts drift apart after a change | Skeleton and interfaces (F-117 to F-119), a list of affected parts before each change, AC-19 |
| The plan is larger than the available time | R1 cut to the single-part loop, a new estimate at every gate from logged hours, Should items move out first (section 9) |
| The AI gets geometry wrong: wrong dimensions, misused tools | Typed tools, clarify step, numeric checks, preview before apply, evaluation suite |
| Local models are too weak for reliable tool calling | Capability detection, routing per role, model benchmark; offline mode runs fewer steps automatically |
| Kernel failures on complex fillets and booleans | Fail at the feature with a clear message, guided recovery with offered fixes (F-214), retry strategies (smaller fillet, other order), simple loft sections for bodywork |
| Scope creep toward a full Fusion replacement | Non-goals, release gates; new ideas go to R4 unless the F1 reference project needs them |
| Every part fits, but the car does not drive | Gear mesh tool, layout parameters and reference layouts (F-410, F-411, F-413); steering and suspension geometry in R3 (F-412) |
| The component library stays empty because specs are slow to enter | Starter library for the reference project (F-414), AI-proposed specs from STEP and datasheet (F-403), component packs (F-408) |
| Default fits are off for the owner's printer, and the first part does not fit | Parts on default fits are flagged, the coupon is step 4 of the first run, fit feedback corrects the table (F-501, F-904) |
| Bundling Python inside a Rust app: install size, start time, packaging per OS | A pinned standalone Python managed by the app, a worker kept warm, start time measured (NF-06) |
| Bambu Lab changes its access rules for outside software again | Three connection paths (section 4.8); file handoff and Bambu Connect do not depend on Developer Mode |
| Viewport speed differs between system webviews, especially on Linux | Mesh simplification and level of detail, test on every OS, native wgpu viewer as fallback |
| Cloud cost | Budgets (F-305), compact context (F-307), cheaper models for simple roles |
| Licenses of called tools and imported models | Separate processes (NF-25), license tracking (F-709) |
| Curved F1 bodywork is hard to express as features | Lofts through scaled sections from blueprints; a simplified body is acceptable |

### Open decisions

All except the product name should be settled during the R0 spike.

| Decision | Recommendation | Reason |
| --- | --- | --- |
| Printer for development and tests | Bambu Lab P1S, decided. Still to confirm: whether an AMS is attached | Its 256 mm plate sets the size and split tests (AC-08, AC-14) |
| Daily printer connection path | Bambu Connect; Developer Mode only if the owner accepts losing Bambu cloud and the Handy app | Keeps cloud features unless the owner opts out |
| UI technology | Tauri with a web viewport (Three.js), decided | Mature 3D viewer, fast UI work, Rust backend; native egui and wgpu is the fallback |
| Source of truth for parts | Typed feature graph in JSON (section 5) | Tools can validate and edit it safely |
| App license | Apache 2.0 with the Commons Clause, decided | Anyone may use, change and share the app for free, also at work, and nobody else may sell it. With the clause it is source-available, not open source as the Open Source Initiative defines it. What checking the shipped parts against it found is in the architecture, "The app's license" |
| Target hardware for local models | 16–24 GB VRAM class | Sets the bar for AC-02 |
| 2D constraint solver for the sketch editor (F-108) | planegcs from FreeCAD | Comes from FreeCAD under LGPL; no solver is written in-house, and GPL code is never linked (NF-25) |
| Reference layout for the F1 car (F-413) | Rear-motor pan car with a direct-drive rear axle | Fewest drivetrain parts for a first build; common in RC Formula cars |
| Release cut of version 0.2 | R1 is the single-part loop; the moved items are listed in section 0 | Keeps every gate reachable. The owner can move items back in the tables |
| First UI language | English first, German translation files from day one | Most CAD terms and model training data are English |
| Claude on the user's plan in release builds (F-313) | Only for the owner's own use; the API key stays the default for anyone else | AD-22 covers the owner's own use. Offering it to other people needs Anthropic's terms checked first |
| Product name | Open | Needed before the first public release |

## 12. Glossary

| Term | Meaning |
| --- | --- |
| 3MF | Print file format that holds geometry plus materials, plates and settings |
| AMS | Bambu Lab's automatic material system, which feeds several spools into one printer |
| B-rep | Boundary representation: exact solids made of faces, edges and vertices, as used by real CAD; meshes only approximate them |
| Bambu Connect | Bambu Lab's tool that passes print jobs from outside software to the printer |
| build123d | Python CAD library built on OpenCascade, used by the geometry worker |
| Design intent | The reason behind a feature, stored with it |
| Developer Mode | A Bambu Lab printer setting, available in LAN Only Mode, that opens direct local control to outside software |
| FDM | Fused deposition modelling: printing with melted plastic filament |
| FEA | Finite element analysis: computes stress and deflection under load |
| Feature | One modeling step in a part's history, such as an extrude or a hole |
| Fit | The planned gap or overlap between two parts: press, sliding or loose |
| Fit table | Press, sliding and loose clearances and the hole shrink per printer and material, in mm per side; default values until the printer is calibrated |
| Heat-set insert | A brass thread pressed into plastic with a soldering iron |
| Hole shrink | How much smaller a printed hole comes out than designed, in mm per side. Calibration measures it with a steel pin on the fit-test coupon |
| Interface | A mating definition shared by two parts: outline, hole pattern, joint kind and fit |
| Keep-out zone | Space around a component that other parts must leave free |
| Lastenheft, Pflichtenheft | The customer's requirements, and the contractor's answer on what is built and how |
| Manufacturing target | The printer, nozzle, plate and material a part is designed for |
| MCP | Model Context Protocol: a standard way for AI apps to call tools |
| OpenCascade (OCCT) | Open-source geometry kernel behind build123d and FreeCAD |
| Parametric | Geometry driven by named values, so a change rebuilds the model |
| Part lifecycle | The status path of every part: planned, modeled, checked, print-ready, printed, fit confirmed |
| Print record | The stored fact that one version of a part was printed, with target, material, result and fit feedback |
| Project memory | What the user decided for the whole project, such as "always M3": a list only the user fills, which every turn of the assistant starts with |
| Project plan | The work breakdown of a whole build, kept across sessions |
| Reference layout | A proven starting arrangement of components, interfaces and rules, such as a rear-motor pan car |
| Skeleton | Shared planes, axes and points that parts and components are placed against |
| STEP | Exchange format for exact CAD geometry |
| STL | Mesh format made of triangles, without exact geometry |
| Tool call | A structured request from the AI to run one app function |
| Topological naming problem | References break when faces are renumbered after an upstream edit |
| Topology optimization | Removing material where the loads do not need it |
