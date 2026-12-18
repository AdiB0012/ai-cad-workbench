# Memory

What a new session needs that the documents, the code and Jira do not say: how the owner wants agents to work, owner decisions not yet in the documents, questions that wait on the owner, and where work stands.

- Point, don't copy. Once a decision is in the documents, delete it here.
- Update this file in the pull request whose work changes it, and update its date.
- The repository is public: no secrets, no personal data, no local paths.

Updated Dec 18, 2026.

## How the owner wants agents to work

- Work through the Jira board `ACW`. When a ticket is done, take the next one and keep going until the owner says stop.
- Every ticket that touches code gets a pull request. Notify the owner when it opens.
- A separate review agent reviews each pull request and posts one review with inline comments. It writes the review to a new file named after the pull request and checks that the commit is the pull request's head.
- Fix every finding, reply to each comment, resolve its thread, then merge. Fixes do not get a second review unless the owner asks.
- Move the ticket from In Progress to In Review to Done, with a comment at each step.
- Owner decisions often arrive in chat. Record each on its Jira ticket, and in the documents with the next pull request that touches them (architecture AD table, spec section 11).
- When the owner says stop, commit and push the work in progress to its branch, comment on the ticket and stop.
- The UI mockups set the direction, not the rules: [mockups](https://claude.ai/artifact/DrU5sC6wtKvjRiVRybpWGB). Where they conflict with the documents, the documents win. Record each difference on the ticket and in the pull request.

## Owner decisions not yet in the documents

| Decision | Ticket | Goes into |
| --- | --- | --- |
| Python runtime: CPython 3.12 from python-build-standalone, locked with uv and hashes | ACW-71 | Architecture: new AD, and the open question on Python closes |
| HTTPS in `acw-net`: reqwest with rustls and the ring provider; no native-tls, no aws-lc-rs | ACW-45 | Architecture: new AD |
| Data for fits, materials and printers may come from vendor sites (Bambu Lab, filament datasheets). Every value cites its source | ACW-55, ACW-60, ACW-54 | The data files' source fields. The cloud environment must allow those hosts |

## Waiting on the owner

- ACW-14: which motor, servo and wheel the three spike parts are designed for.
- ACW-15: print the three spike parts and log every wrong dimension and missing tool (after ACW-14).
- ACW-16: print the fit coupon, which is ready, and record the working clearances.
- ACW-19: the app licence, the licence of the planegcs port, P1P or P1S, and whether an AMS is attached.
- ACW-22: logged hours.
- Installer signing (NF-14): a Windows code-signing certificate and a key for the Linux packages.
- The bundle identifier `org.aicadworkbench.desktop` decides the app-data folder: confirm it before the first public release.
- Proposed, not decided: for the F1 body, a deviation check against a reference mesh, and loft sections sliced from a mesh (both Should, R2).

## Where work stands

- ACW-69, app shell: pull request #19, in review.
- ACW-25, parameters: in review until the rebuild is wired to it.
- Next on the board: ACW-72 main window, ACW-73 language switch, ACW-30 viewport, ACW-71 Python runtime, ACW-45 `acw-net`.

## Session notes

- Building `acw-app` on Linux needs the WebKitGTK packages listed in `.github/workflows/ci.yml`. Use `xvfb-run` to start it without a display.
- In a cloud container, Playwright uses the preinstalled browser: `ACW_CHROMIUM=/opt/pw-browsers/chromium npm run test:ui`.
- `acw-app --smoke` starts the app, prints the start time and exits: 0 within 5 s, 3 over budget, 4 the UI never became ready.
