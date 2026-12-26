#!/usr/bin/env bash
# Gets a fresh cloud container ready to build, test and drive the app: the
# Linux packages CI installs, a window manager with tools to click and take
# pictures, and the UI's packages. It takes about a minute, once.
#
#     bash tools/cloud_setup.sh
set -euo pipefail
cd "$(dirname "$0")/.."

# One list for CI and for here.
packages=$(sed -n 's/^ *TAURI_LINUX_PACKAGES: //p' .github/workflows/ci.yml)
[ -n "$packages" ] || { echo "no TAURI_LINUX_PACKAGES in .github/workflows/ci.yml" >&2; exit 1; }

log=$(mktemp)
trap 'echo "failed; the end of the output:" >&2; tail -n 30 "$log" >&2' ERR
export DEBIAN_FRONTEND=noninteractive
apt-get update >"$log" 2>&1
# shellcheck disable=SC2086 # a list of packages
apt-get install -y --no-install-recommends $packages xvfb openbox xdotool imagemagick >>"$log" 2>&1
(cd ui && npm ci --no-audit --no-fund) >>"$log" 2>&1
echo "Ready: the Linux packages and the UI's packages are installed."
