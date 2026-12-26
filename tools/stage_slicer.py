#!/usr/bin/env python3
"""Gets a real slicer for the tests of the print time (F-510, ACW-136).

    python tools/stage_slicer.py [--out target/slicer]

It downloads OrcaSlicer's own Linux release, checks it against the pinned
SHA-256 and unpacks it, about 600 MB. The tests run it as a separate program
and it ships with nothing (NF-25: OrcaSlicer is AGPL 3.0). It needs the
Linux packages the app is built with (.github/workflows/ci.yml), and no
display. tools/run_tests.py calls this when a suite needs a slicer.
"""

from __future__ import annotations

import argparse
import hashlib
import platform
import shutil
import subprocess
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target" / "slicer"

VERSION = "2.5.4"
URL = (
    "https://github.com/OrcaSlicer/OrcaSlicer/releases/download/"
    f"v{VERSION}/OrcaSlicer_Linux_AppImage_Ubuntu2404_V{VERSION}.AppImage"
)
SHA256 = "aea86c5739040cec064a9e39b60ed3ac2eaa9e8955d2f5a72a2dc021cb91f594"

# The name its packages give the program, by which the app knows it.
PROGRAM = "orca-slicer"
# Beside the program: the release it was unpacked from.
STAMP = "staged-from.txt"


def supported() -> bool:
    """Whether the pinned release runs on this computer."""
    return platform.system() == "Linux" and platform.machine().lower() in ("x86_64", "amd64")


def fetch(url: str, sha256: str, to: Path) -> None:
    """Downloads `url` to the file `to`, unless its hash is not `sha256`."""
    digest = hashlib.sha256()
    with urllib.request.urlopen(url, timeout=120) as response, to.open("wb") as out:
        while block := response.read(1 << 20):
            digest.update(block)
            out.write(block)
    if digest.hexdigest() != sha256:
        to.unlink()
        raise SystemExit(f"{url}: SHA-256 {digest.hexdigest()} does not match the pinned {sha256}")


def stage(out: Path = OUT) -> Path:
    """The slicer's program under `out`, unpacked there unless it already is."""
    app = out / "app"
    program = app / PROGRAM
    if program.exists() and (app / STAMP).exists() and (app / STAMP).read_text(encoding="utf-8").strip() == SHA256:
        return program
    if not supported():
        raise SystemExit("the pinned slicer runs on 64-bit Linux alone: set ACW_SLICER to an installed one")
    # A run that was stopped halfway leaves none of these behind.
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    image = out / "slicer.AppImage"
    print(f"\n== downloading a slicer for the tests: {URL}", flush=True)
    fetch(URL, SHA256, image)
    image.chmod(0o755)
    # The release unpacks itself, to a folder of a fixed name.
    subprocess.run([str(image), "--appimage-extract"], cwd=out, check=True, stdout=subprocess.DEVNULL)
    image.unlink()
    (out / "squashfs-root").rename(app)
    program.symlink_to("AppRun")
    (app / STAMP).write_text(SHA256 + "\n", encoding="utf-8")
    return program


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path, default=OUT, help="the folder to unpack it in")
    print(stage(parser.parse_args().out.absolute()))


if __name__ == "__main__":
    main()
