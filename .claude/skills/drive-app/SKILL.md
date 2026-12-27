---
name: drive-app
description: >-
  Start the real AI CAD Workbench app, click and type in it, take pictures of it, run a whole
  assistant turn without a paid model, or slice an exported part. Use when a change needs to be
  seen in the real app, when a pull request or the owner needs screenshots, or when a check on
  Windows is asked for.
---

# Drive the real app

The UI flows (`ui/tests/`) run against a mocked core. What crosses into the core, the geometry worker or a slicer is only proven here.

## In a cloud container

Once: `bash tools/cloud_setup.sh`, then build and stage the worker's Python (run-tests skill). Then:

```bash
app=.claude/skills/drive-app/scripts/app.sh
$app start replies.json      # leave the file out to start without a model
$app shot first              # prints the picture's path; read it before each click
$app click 1254 137          # in the pixels of that picture
$app path /absolute/folder   # answers a folder or file dialog
$app type "Make a plate"; $app key Return
$app stop
```

- A picture is 1440 x 900 pixels. `shot <name> full` is twice as large, for a person.
- Everything lies in `target/app/`. Delete `target/app/home` for a first start with the guide. A project folder has to exist and be empty before "New project…".
- `replies.json` scripts the model, one entry for each request the app sends; the last one repeats. A build needs a plan first (`submit_plan`), then the tool calls, then a closing sentence. `eval/reference/` has whole builds to copy from. The requests of the app are in `target/app/requests/`.
- Without a graphics card a frame takes long: wait a second after a click before the next picture.
- Look at a change in both colour themes and in German when it touches the window.

## A picture for the owner

One to three pictures for a change they can see, at full size, attached to the reply. GitHub's API takes no images, so the pull request describes the change in words.

## On Windows

- Build with `cargo build --workspace`, stage the worker's Python (run-tests skill), run `cd ui && npm run dev`, then start `target\debug\acw-app.exe`.
- To drive it with Playwright, start it with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 --remote-debugging-address=127.0.0.1` and use `connectOverCDP`. WebView2 adds this to the app's own arguments, so the privacy switches stay on. The port lets any local program drive the window and read what is typed: start the app again without it before a key is typed.
- `acw-app --smoke` starts the app, prints the start time and exits; `--check-geometry` does so for the worker. The exit codes are in `crates/acw-app/src/startup.rs`.

## Slice a part

`python3 tools/stage_slicer.py` downloads OrcaSlicer once to `target/slicer`. The way to call it, with settings a slicer accepts, is `crates/acw-print/src/slice/`; the test `print_time` runs it. To see a file in the slicer's window, start `target/slicer/app/orca-slicer` on the screen of `app.sh` (`DISPLAY=:77`).
