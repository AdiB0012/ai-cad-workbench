#!/usr/bin/env bash
# Starts the real app of a debug build on a screen of its own in a cloud
# container, and clicks, types and takes pictures there. Everything it makes
# lies in target/app/: the app's home folder, the logs and the pictures.
#
#     app.sh start [replies.json]   the app, with a stand-in model when given its replies
#     app.sh click <x> <y>          a click, in the pixels of the picture `shot` makes
#     app.sh type <text>            types into what has the focus
#     app.sh key <key>              a key, such as Return, Escape or ctrl+z
#     app.sh path <path>            answers an open folder or file dialog with an absolute path
#     app.sh shot <name>            target/app/<name>.png, half as large as the screen
#     app.sh shot <name> full       the same at full size, for a person to look at
#     app.sh stop                   ends what `start` started
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
out="$root/target/app"
export DISPLAY=:77

run() { # run <name> <command...>: in the background, with a log and a pid file
  local name=$1
  shift
  # setsid: the program outlives the shell call that started it.
  setsid "$@" >"$out/$name.log" 2>&1 </dev/null &
  echo $! >"$out/$name.pid"
}

wait_for() { # wait_for <what> <command...>: for up to 30 seconds
  local what=$1
  shift
  for _ in $(seq 60); do
    if "$@" >/dev/null 2>&1; then return; fi
    sleep 0.5
  done
  echo "$what did not come up; the logs are in $out" >&2
  exit 1
}

start() {
  local replies=${1:-} python="$root/target/python-runtime/python/bin/python3"
  [ -x "$root/target/debug/acw-app" ] || { echo "build the app first: cargo build --workspace --locked" >&2; exit 1; }
  [ -x "$python" ] || { echo "stage the worker's Python first: the run-tests skill says how" >&2; exit 1; }
  mkdir -p "$out/home"
  stop
  run xvfb Xvfb "$DISPLAY" -screen 0 2880x1800x24
  wait_for "the screen" xdotool getmouselocation
  # Without a window manager no key reaches the window.
  run openbox openbox
  (cd "$root/ui" && run vite node node_modules/vite/bin/vite.js --port 5173 --strictPort)
  wait_for "the window's page" curl -sf http://localhost:5173/
  # Requests and the model of an earlier start would read as this one's.
  rm -rf "${out:?}/requests"
  use_model "$replies"
  if [ -n "$replies" ]; then
    run model python3 "$here/stand_in_model.py" "$replies" "$out/requests"
  fi
  HOME="$out/home" GDK_SCALE=2 LIBGL_ALWAYS_SOFTWARE=1 ACW_PYTHON="$python" run app "$root/target/debug/acw-app"
  wait_for "the app's window" xdotool search --onlyvisible --name "AI CAD Workbench"
  echo "The app runs. Take a picture: $0 shot first"
}

use_model() { # the app's settings, with the stand-in as its model, or without it when $1 is empty
  local id
  id=$(sed -n 's/^ *"identifier": "\(.*\)",*$/\1/p' "$root/crates/acw-app/tauri.conf.json")
  python3 - "$out/home/.config/$id/settings.json" "$1" <<'P'
import json, pathlib, sys
file = pathlib.Path(sys.argv[1])
if not sys.argv[2]:
    if file.exists():
        settings = json.loads(file.read_text())
        models = settings.get("models", {})
        if models.get("openai_compatible", {}).get("model") == "stand-in:8b":
            models["provider"] = None
            file.write_text(json.dumps(settings))
    sys.exit()
file.parent.mkdir(parents=True, exist_ok=True)
settings = json.loads(file.read_text()) if file.exists() else {"schema_version": 9, "local_only": False}
models = settings.setdefault("models", {"anthropic": {"model": "claude-sonnet-5-5"}, "claude_code": {"model": "claude-sonnet-5-5"}})
models["provider"] = "openai_compatible"
models["openai_compatible"] = {"base_url": "http://127.0.0.1:11434/v1", "model": "stand-in:8b"}
settings.setdefault("limits", {"tool_calls": 50, "minutes": 15, "tokens": 1000000, "cost_usd": 2.0})
file.write_text(json.dumps(settings))
P
}

stop() {
  local name pid
  if [ -f "$out/app.pid" ]; then
    # Closed as a user would, so that the next start reports no crash.
    # It fills the screen, and its close button is at the top right.
    xdotool mousemove 2868 10 click 1 >/dev/null 2>&1 || true
    for _ in $(seq 20); do
      # An ended program may stay as a zombie, which `kill -0` takes for alive.
      grep -qs '^State:[[:space:]]*[^Z]' "/proc/$(cat "$out/app.pid")/status" || break
      sleep 0.5
    done
  fi
  for name in app model vite openbox xvfb; do
    [ -f "$out/$name.pid" ] || continue
    pid=$(cat "$out/$name.pid")
    # The whole group, so that the app's workers end too.
    kill -- "-$pid" 2>/dev/null || kill "$pid" 2>/dev/null || true
    rm -f "${out:?}/${name:?}.pid"
  done
  # The next start needs the screen's number free again.
  for _ in $(seq 20); do
    [ -e "/tmp/.X${DISPLAY#:}-lock" ] || break
    sleep 0.25
  done
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command" in
  start) start "$@" ;;
  stop) stop ;;
  # The screen has two pixels for each of the picture's.
  click) xdotool mousemove $(($1 * 2)) $(($2 * 2)) click 1 ;;
  type) xdotool type --delay 20 -- "$1" ;;
  key) xdotool key "$1" ;;
  # The dialog opens its field for a path at the "/" and loses what comes
  # before the field is there.
  path)
    xdotool type /
    sleep 1
    xdotool type --delay 20 -- "${1#/}"
    sleep 1
    xdotool key Return
    ;;
  shot)
    if [ "${2:-}" = full ]; then
      import -window root "$out/$1.png"
    else
      import -window root -resize 50% "$out/$1.png"
    fi
    echo "$out/$1.png"
    ;;
  *) sed -n '2,/^set -/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2 ;;
esac
