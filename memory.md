# Memory

What a new session needs that the documents and the code do not say: how the owner wants agents to work, owner decisions not yet in the documents, and questions that wait on the owner. Ticket status lives in Jira, pull requests on GitHub, history in `git log`.

- Point, don't copy. Once a decision is in the documents, or a question is answered, delete it here.
- Update this file in the pull request whose work changes it.
- The repository is public: no secrets, no personal data, no local paths.

## How the owner wants agents to work

Only the owner changes this section. An agent proposes a change and waits (`CLAUDE.md` §2).

- Work through the Jira board `ACW`. When a ticket is done, take the next one and keep going until the owner says stop.
- Every ticket that touches code gets a pull request (names: `.claude/rules/git.md`). Notify the owner when it opens.
- A separate review agent reviews each pull request and posts one review with inline comments. It writes the review to a new file named after the pull request and checks that the commit is the pull request's head.
- Fix every finding, reply to each comment, resolve its thread, then merge. Fixes do not get a second review unless the owner asks.
- Move the ticket from In Progress to In Review to Done, with a comment at each step.
- Owner decisions often arrive in chat. Record each on its Jira ticket, and in the documents with the next pull request that touches them (architecture AD table, spec section 11).
- When the owner says stop, commit and push the work in progress to its branch, comment on the ticket and stop.
- The UI mockups set the direction, not the rules: [mockups](https://claude.ai/artifact/DrU5sC6wtKvjRiVRybpWGB) (public link). Where they conflict with the documents, the documents win. Record each difference on the ticket and in the pull request.

## Owner decisions not yet in the documents

| Decision | Ticket | Goes into |
| --- | --- | --- |
| Windows is checked first. The Linux checks of ACW-30 (the viewport and NF-01) and ACW-45 (AC-06) wait until the owner has a Linux machine | ACW-30, ACW-45 | Spec section 9, the release gates for Windows and Linux |

## Waiting on the owner

- ACW-14: which motor, servo and wheel the three spike parts are designed for.
- ACW-15: print the three spike parts and log every wrong dimension and missing tool (after ACW-14).
- ACW-16: print the fit coupon, which is ready, and record the working clearances and the hole shrink (the steel-pin row).
- ACW-19: the questions asked on the ticket. The planegcs licence question is in `docs/architecture.md`, "Decisions and open questions".
- ACW-22: logged hours.
- Installer signing (NF-14): a Windows code-signing certificate and a key for the Linux packages.
- ACW-31: whether an edge reference takes `expect`. Appendix B and the tool type disagree; the question is in `docs/architecture.md`, "Open questions".
- ACW-45: on Windows, a TLS call to a remote host lets the system's certificate check fetch revocation data outside `acw-net`, so the connection log misses it. Local-only mode is not affected. List it in the log, or turn the check off?
- The bundle identifier in `crates/acw-app/tauri.conf.json` decides the app-data folder: confirm it before the first public release.
- ACW-37 and ACW-38: one request in the app with Claude and the geometry worker on Windows: approve or edit the plan card, watch the build and Verify, check the ghost in the viewport and the Preview list in the card, then Accept, and Undo once.
- ACW-40: in the app on Windows with the geometry worker, stop a build while a part rebuilds (the turn ends at once and keeps nothing), and allow or decline an `export` after attaching an image.
- ACW-49: in the app on Windows with the geometry worker, press Stop while a long reply streams (it stops at once and keeps what came). Then, during a build's tool step, click a part in the project tree and press Stop at once: Stop shows "Stopping…" right away, the turn ends without waiting for the selection, and nothing of the build stays.
- ACW-42: in the app on Windows with the geometry worker, give a fillet a radius that is too large: the card beside the model says what failed, offers fixes, previews one with its ghost, and applies it as one undo step.
- ACW-42: a feature whose record is missing from `intent.jsonl` gets one fix, removing it. May a tool write a placeholder record instead? The question is on the ticket.
- ACW-42: F-214 offers fixes "as previews". When a call of the assistant fails, the model picks the fix, the chat lists what it was offered, and the user previews the finished build. Is that enough, or should the user pick there too?
- ACW-54: in the app on Windows with the geometry worker, Settings > Printers and calibration: save the coupon and open it in Bambu Studio, enter a report and save it, then start the app again and see the table kept.
- ACW-55: in the app on Windows, Settings > Materials: edit a value of PLA, add a copy of ASA, close and start the app again and see both kept, then restore PLA and delete the copy.
- ACW-53: in the app on Windows, Settings > Printers and calibration: import a printer from an installed OrcaSlicer and one from an installed PrusaSlicer and compare size, nozzle and layer heights with the slicer. Pick one for new projects and see a new project start with it, start the app again and see both kept, calibrate one, then remove both.
- ACW-53: an imported printer starts with the default fit tables of the P1S, or of the P1P if it is one, until it is calibrated. An agent chose this to keep going: say if it should be otherwise.
- ACW-46: in the app on Windows with an Anthropic key, Settings > AI providers: set a small monthly budget, such as 0.10 US dollars, and send requests until the warning shows above the message box and then the assistant stops at the budget. See the session's cost in the assistant panel and the month's cost in Settings, start the app again and see the month kept, then raise or clear the budget.
- ACW-52: in the app on Windows with the geometry worker, export a part as 3MF, STEP and STL from its row in the project tree. Open the 3MF in Bambu Studio or OrcaSlicer (no repair message) and the STEP in another CAD tool (right size).
- ACW-50: screws, nuts, inserts, bearings and shafts are references inside a part, not parts of their own. An agent chose this; confirm or change it (Appendix A, open point 5).
- ACW-50: in the app on Windows with the geometry worker, ask Claude for a plate with an M3 hole and a 608 bearing seat, and for the screw and the bearing in them. See both in darker grey, measure from the bearing's outside to the seat, and export the plate: the file holds neither.
- ACW-57: the overhang check uses 45 degrees from the vertical for every printer and material, the low end of Prusa's 45 to 60 degrees; an overhang past it is a warning, never a failure; and a part is checked as modeled, standing on the plate at its lowest point. An agent chose these to keep going: say if any should be otherwise.
- ACW-61: the fit check reads the part's box as modeled and also tries it turned a quarter turn about Z; the excess is given as modeled; and a box that fits but finds no place clear of an exclusion zone, such as the P1S's filament-cutter corner, is a warning, not a failure, since a round part's outline may clear it. An agent chose these to keep going: say if any should be otherwise.
- ACW-61: in the app on Windows with the geometry worker, the Checks tab of the bottom panel: grow a part's parameter past 256 mm across or 250 mm high. "Fits the printer" turns red at once as "Too big for the printer", with the excess along each axis that does not fit. Undo: it turns green. A plate of 250 x 250 mm warns about the filament cutter stopper.
- ACW-57: in the app on Windows with the geometry worker, the Checks tab of the bottom panel: a plain plate shows a green badge for Overhangs. Add a wider slab on top of it, so a ledge hangs over: the part turns yellow with "Overhang 90°" and names the ledge's underside. Click Show: the face is selected and the view turns to it.
- ACW-57: the minimum wall is the material's perimeters times the line width of the target's print settings, and a thinner wall is a warning; the smallest feature is one nozzle diameter, and a thinner detail is a failure; walls are faces within 45 degrees of the vertical, measured level at points 0.5 mm apart (spread out past 20,000 points); a corner blunter than 45 degrees is not a thin wall; a target without print settings, such as an imported printer, leaves the minimum wall not checked; and Verify's `checks_pass` fails on a warning too. An agent chose these to keep going: say if any should be otherwise.
- ACW-57: in the app on Windows with the geometry worker, the Checks tab: a plain plate shows green rows for Minimum wall and Smallest feature. Ask for a 0.6 mm rib on it: the part turns yellow with "Wall 0.60 mm" and names both sides of the rib. Make it 0.3 mm: Smallest feature turns red. Click Show on it: both faces are selected.
- ACW-48: in the app on Windows with Ollama and the geometry worker: on Ollama's default window of 4,096 tokens a message is refused and says the window it needs. Set `OLLAMA_CONTEXT_LENGTH=32768`, restart Ollama, detect again in Settings > AI providers, and a build runs to Verify. Then a long conversation with Claude: every turn starts with the model summary, and Verify still passes. The evaluation comparison (pass rate with sized against larger context) is on ACW-74.
- ACW-59: in the app on Windows, click the "made for" line of a part and give it another material, then click the line at the bottom of the model with nothing selected and change the project's printer. Undo once, start the app again and see both kept.
- ACW-51: in the app on Windows with the geometry worker, see each part's estimated mass under its "made for" line. Export one part as 3MF, slice it in Bambu Studio with the default walls and infill, and compare the filament weight with the app's. Give the part another material and see the mass change; ask the assistant for a thicker part and see the mass before and after in the preview.
- ACW-58: in the app on Windows with the geometry worker, export a part "For the slicer" from its row in the project tree. Open the file in Bambu Studio and in OrcaSlicer: no repair message, the part as modeled in the middle of the plate. Pick the printer, filament and plate the row names, and slice it.
- ACW-78: in the app on Windows with the geometry worker, right-click a face, an edge, a feature and a part. Add a fillet and a chamfer from the menu, change one through Edit, delete a feature and undo it, then delete a part with its question and undo.
- ACW-56: in the app on Windows with the geometry worker, on a part made for PLA on a P1S at least 8 mm thick, right-click its top and add an M3 heat insert, an M3 captive nut and a 608 bearing seat from the menu. Measuring each hole's wall gives a radius of 2.202, 1.9 and 11.038 mm. After the coupon (ACW-16) is calibrated, print one insert hole and one bearing seat and check the fit (AC-03).
- ACW-56: in the app on Windows with the geometry worker, on the same part, right-click its top and add a hole for a 3 mm pin, 5 mm long, with a sliding fit, and a 4 mm alignment pin from the menu, then ask Claude for a dovetail slot 2 mm deep. Measuring the pin hole's wall gives a radius of 1.7 mm, the pin's 2 mm. After the coupon is calibrated, print a pin with its hole and a tail with its slot and check that each slides.
- ACW-56: pins, snap fits, dovetails and alignment pins are defined from published design rules before the first prints. An agent chose this to keep going: say if they should wait for the ACW-15 prints. The rules picked: a pin's hole is wider by the fit on each side and deeper by the fit; alignment pins take the ISO 8734 sizes and chamfers; a dovetail's flanks lean at 60 degrees and it is 4 times as wide as deep, as in PrusaSlicer's and Bambu Studio's cut tool.
- ACW-63: in the app on Windows with the geometry worker, open a project: each part in the project tree shows "Modeled" while it rebuilds, then "Checked" once its checks pass, or "Modeled · 1 warning" with an overhang. An empty new part shows "Planned". Export a checked part "For the slicer": it shows "Print-ready". Edit its geometry: it goes back to "Checked" or "Modeled", and Undo brings "Print-ready" back.
- ACW-63: a part that does not rebuild shows as Planned, with "does not rebuild": the status table has no step for it. A slicer 3MF makes a part Print-ready by its version alone, also after a change of target that keeps the version. A check the target cannot measure, such as the minimum wall on an imported printer, does not keep a part from Checked. An agent chose these to keep going: say if any should be otherwise.
- ACW-67: in the app on Windows with the geometry worker, select a part: the bar of the bottom panel names its next step. With an overhang, click the finding there: the Checks tab opens at its row and the face is selected. Export it "For the slicer", record a failed print, then a good one: the bar asks to print it, names the failed print, then the fit; each click opens the project panel at its record.
- ACW-67: the next step names each finding rather than counting them as the mockup does, a failed print of the part's version blocks Printed, and the bar shows nothing while no part is selected. An agent chose these to keep going: say if any should be otherwise.
- ACW-65: in the app on Windows with the geometry worker, select a part, "Mark as printed…" with a note, then change a parameter it uses: the record shows "Outdated". Undo: it is current again. Start the app again and see the record kept in `prints.jsonl`.
- ACW-65: a print record's result is "ok" or "failed" with a free note, its date is when it is recorded, and it takes the part's version at that click, not the one exported earlier: the form says so. "Mark as printed…" sits in the project panel, not in the right-click menu, since AC-23 keeps `never_ai` tools out of it. An agent chose these to keep going: say if any should be otherwise.
- ACW-80: whether release builds offer Claude on the plan. The question is in spec section 11.
- ACW-83: in the app on Windows with the geometry worker, on "Claude plan": one request, answer its questions, approve the plan, watch the build and Verify, Accept, and Undo once. Then press Stop during a tool step: the turn ends at once, keeps nothing, and no `claude` stays in the Task Manager. `crates/acw-app/tests/live_claude_code.rs` does the first half by itself.
- ACW-44: where detected capabilities live across sessions, and whether the values an adapter decides itself may be set by hand, as F-302 says. Both questions are in `docs/architecture.md`, "Open questions".
- Two proposals for the F1 body, not decided: a deviation check of a part against a reference mesh, and loft sections sliced from a mesh. Both would extend F-704; the second feeds the lofts of F-101. Priority and release are the owner's call.

## Session notes

- Building `acw-app` on Linux needs the WebKitGTK packages listed in `.github/workflows/ci.yml`. Use `xvfb-run` to start it without a display.
- In a cloud container, Playwright uses the preinstalled browser: `ACW_CHROMIUM=/opt/pw-browsers/chromium npm run test:ui`.
- Without Playwright's own browser, as on Windows, point `ACW_CHROMIUM` at an installed Chrome and run `npm run test:ui -- --workers=2`: more parallel Chrome windows time out while loading.
- `acw-app --smoke` starts the app, prints the start time and exits. The exit codes are in `crates/acw-app/src/startup.rs`.
- The geometry worker needs the bundled Python. Stage it with `python3.12 workers/stage_runtime.py --target x86_64-unknown-linux-gnu --out target/python-runtime`, then point a debug build at it with `ACW_PYTHON=target/python-runtime/python/bin/python3`. `cargo test` runs in the crate's folder, so give the tests an absolute path. `acw-app --check-geometry` starts the worker and prints its start time.
- On Windows, stage it with `--target x86_64-pc-windows-msvc` (`uv` comes from `workers/build-tools.txt`) and set `ACW_PYTHON=target\python-runtime\python\python.exe`.
- The real keychain test on Linux needs a Secret Service: install `gnome-keyring` and `dbus`, then under `dbus-run-session` run `printf 'pw\n' | gnome-keyring-daemon --unlock --components=secrets` before `cargo test -p acw-net --test system_keychain -- --ignored`.
- Driving the real app under Xvfb: without a window manager, keys sent with `xdotool` do not reach the window, so click instead. The folder picker starts at Home: start the app with `HOME` set to a scratch folder and pick by clicking.
- Vendor data from a cloud container: the environment allows bambulab.com, polymaker.com and prusa3d.com with their subdomains; another vendor's host needs the owner to allow it. bambulab.com's product pages answer with a JavaScript challenge, but Bambu Lab's wiki (`wiki.bambulab.com`), store (`us.store.bambulab.com`) and PDFs (`cdn1.bambulab.com`) answer plain requests.
- Bambu Studio's slicer data (filament defaults, compensation code) is in its GitHub repository, which `gh` cannot reach from here; `raw.githubusercontent.com` and `git ls-remote` can. Cite it with a commit in the address, so the values stay checkable.
- Driving the real app on Windows: start it with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 --remote-debugging-address=127.0.0.1` and connect Playwright with `connectOverCDP`. WebView2 appends this variable to the app's own arguments, so the privacy switches stay on. The port lets any local program drive the window and read what is typed, so start the app again without it before a key is typed.
