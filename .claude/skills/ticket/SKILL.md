---
name: ticket
description: >-
  Take a ticket of the Jira project ACW from the board to the merge: read what it touches, branch,
  build, check, open the pull request, have it reviewed, fix the findings, merge and close it. Use
  when a ticket such as ACW-150 is to be started, resumed, shipped or stopped, or when a pull
  request of it needs its next step.
---

# A ticket, from the board to the merge

CLAUDE.md, "Workflow" is the rule; this is the procedure.

## 1. Take it

- Read the ticket with its comments. Its scope bounds the change: what goes beyond it becomes a ticket of its own.
- Move it to In Progress, with a one-line comment that names the branch.
- Start the branch from the newest `origin/main`. To resume one, merge `origin/main` into it first.

## 2. Read what it touches, once

- `python3 tools/spec.py <every ID the ticket names>`, then the sections it lists that bear on the change.
- If the session has notes from earlier tickets, read the ones on this subject, two or three and not all.
- Then open the code. If neither the documents nor one search in the code gives the answer, say what is missing on the ticket instead of searching on.

## 3. Build it

- The rules load with the files you open. Every change comes with the tests that would catch its failure.
- Change the documents in the same branch, in the section that has the subject (`.claude/rules/specification.md`).
- Where the ticket leaves a choice open that is easy to change later, take the published practice, go on, and write the choice down for step 7. Ask the owner only when the choice changes what they get, costs money or cannot be undone.
- Checks while you build, and how to wait for them: the run-tests skill. A change of the window is looked at once in the real app: the drive-app skill.

## 4. Open the pull request

- Merge `origin/main`, then run the lint layer and the layers the change touches.
- Fill in every section of `.github/pull_request_template.md`. Say in it what was not checked.
- Move the ticket to In Review with the link, and tell the owner that it is open.

## 5. Review

- Start one review agent on a Sonnet model that knows nothing of this conversation. Its whole task: "Review pull request <n>. Follow `.claude/skills/review-pr/SKILL.md`. Write the review to <folder>/pr-<n>.md."
- Fix every finding, with a test where one was missing. Answer each comment in a sentence or two, with the commit, and resolve its thread. A finding that is wrong gets the reason instead.

## 6. Merge

- Run the whole commit set once on the finished version.
- If `origin/main` moves after that run, merge it and run the lint and unit layers and the tests of what both changes touch. Run everything again only if both changed the same core piece, such as the geometry worker or the command path.
- The whole set also runs on `main` at the end of each working day. What it finds is fixed before a new ticket starts.
- Squash-merge as soon as the findings are fixed and the checks pass.

## 7. Close the ticket

Move it to Done with one closing comment:

- what the app does now, in two or three sentences, and the pull request;
- **For the owner**, only what is there: *To check* gives the steps in the app on Windows, with what should show; *Chosen for you* gives each choice from step 3 as a rule, so that they can change it; *Waiting for you* gives open questions, prints and paid runs.

If the project keeps a list of open checks outside the repository, add the ticket to it. Notes for later work name traps and where things are, not what the code or the documents say.

## When the owner says stop

Commit and push the work in progress to its branch, comment on the ticket what is done, what is not and what comes next, and stop.
