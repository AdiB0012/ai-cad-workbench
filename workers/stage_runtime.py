"""Stage the Python runtime that ships inside the installer (ACW-71, AD-19).

    python stage_runtime.py --target x86_64-unknown-linux-gnu --out DIR

Steps:

1. Download the standalone CPython archive named in `runtime.toml`, or take
   it from the download cache. Refuse it unless its SHA-256 matches.
2. Unpack it to `DIR/python` and remove what the worker never loads: Tk,
   IDLE and turtle, and Berkeley DB on Linux (the `prune` list of the
   target). Tk would also pull its Tcl libraries into the Linux AppImage.
3. Install the packages from `uv.lock` into it: hashes required, wheels only,
   no dependencies beyond the lock file (NF-14).
4. Copy the worker packages in and compile everything to bytecode. The
   installed app may sit in a read-only folder, and compiled files start
   faster.
5. Check the licence of every installed package. GPL and AGPL code is never
   linked into the app (NF-25), so it fails the run, and so does a package
   whose metadata names no licence. A package checked by hand is listed in
   `[[licences.reviewed]]` in `runtime.toml`, for one version. The metadata
   does not name the native libraries inside a wheel: check those by hand
   when a wheel is added or updated.
6. Start the geometry worker's self-test with the staged Python.
7. Write `DIR/runtime.json`: versions, size and file count, for the
   installer job's record.

It runs with Python 3.11.4 or newer (for tar extraction filters) and needs
`uv` on the PATH. It stages
for the machine it runs on: Windows wheels are installed on Windows.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
# The worker packages that go into the runtime, by their folder name here.
WORKER_PACKAGES = ("acw_geometry",)
# Licence words that fail the run, matched in lower case anywhere in the
# licence expression, the whole License field and the classifiers. LGPL is
# allowed: OpenCascade is LGPL 2.1 with an exception and loads as a shared
# library (security rules). Its names are taken out first, longest first.
ALLOWED = (
    "gnu library or lesser general public licen",
    "gnu lesser general public licen",
    "gnu library general public licen",
    "lgpl",
)
FORBIDDEN = ("gpl", "general public licen", "affero")
# License field values that name no licence.
NO_LICENCE = ("", "unknown", "none")


def sha256_of(path: Path) -> str:
    """The SHA-256 of a file, as lowercase hex."""
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(url: str, sha256: str, cache: Path) -> Path:
    """The archive at `url`, from the cache or downloaded, checked by hash."""
    cache.mkdir(parents=True, exist_ok=True)
    name = urllib.parse.unquote(url.rsplit("/", 1)[-1])
    path = cache / name
    if path.exists() and sha256_of(path) == sha256:
        print(f"cached: {name}")
        return path
    print(f"download: {url}")
    partial = path.with_suffix(path.suffix + ".part")
    with urllib.request.urlopen(url, timeout=120) as response, partial.open("wb") as out:
        shutil.copyfileobj(response, out)
    actual = sha256_of(partial)
    if actual != sha256:
        partial.unlink()
        raise SystemExit(f"{name}: SHA-256 {actual} does not match the pinned {sha256}")
    partial.replace(path)
    return path


def unpack(archive: Path, out: Path) -> None:
    """Unpack the archive into `out`, refusing links and paths that leave it."""
    with tarfile.open(archive) as tar:
        tar.extractall(out, filter="data")


def run(*args: str | Path, **kwargs: object) -> subprocess.CompletedProcess[str]:
    """Run a command, echo it, and stop on failure."""
    printable = " ".join("<script>" if "\n" in str(a) else str(a) for a in args)
    print(f"$ {printable}")
    return subprocess.run([str(a) for a in args], check=True, text=True, **kwargs)  # type: ignore[call-overload]


def install_packages(python: Path, work: Path) -> None:
    """Install the locked packages into the runtime: hashes, wheels only."""
    requirements = work / "requirements.txt"
    run(
        "uv", "export", "--project", HERE, "--frozen", "--no-dev", "--no-emit-project",
        "--format", "requirements-txt", "--output-file", requirements,
    )
    run(
        "uv", "pip", "install", "--python", python, "--break-system-packages",
        "--require-hashes", "--no-deps", "--no-build", "--no-cache",
        "--requirements", requirements,
    )


def sysconfig_path(python: Path, name: str) -> Path:
    """One of the runtime's own install paths, such as `stdlib` or `purelib`."""
    out = run(python, "-I", "-c", f"import sysconfig; print(sysconfig.get_path({name!r}))",
              capture_output=True)
    return Path(out.stdout.strip())


def prune(root: Path, patterns: list[str]) -> list[str]:
    """Remove the files and folders under `root` that match `patterns`.

    Every pattern must match: one that matches nothing means the archive
    changed, and the list in `runtime.toml` needs a look.
    """
    removed = []
    for pattern in patterns:
        matches = sorted(root.glob(pattern))
        if not matches:
            raise SystemExit(f"prune: {pattern!r} matches nothing; update runtime.toml")
        for path in matches:
            if path.is_dir() and not path.is_symlink():
                shutil.rmtree(path)
            else:
                path.unlink()
            removed.append(path.relative_to(root).as_posix())
    return removed


def copy_workers(target: Path) -> None:
    """Copy the worker packages in, without caches."""
    for name in WORKER_PACKAGES:
        dest = target / name
        if dest.exists():
            shutil.rmtree(dest)
        shutil.copytree(HERE / name, dest, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))


LICENCES = r"""
import json
from importlib import metadata
rows = []
for dist in metadata.distributions():
    meta = dist.metadata
    rows.append({
        "name": meta["Name"],
        "version": meta["Version"],
        "expression": meta.get("License-Expression") or "",
        "licence": meta.get("License") or "",
        "classifiers": [c for c in (meta.get_all("Classifier") or []) if c.startswith("License ::")],
    })
print(json.dumps(sorted(rows, key=lambda r: r["name"].lower())))
"""


def normalise(name: str) -> str:
    """A package name as Python packaging compares it."""
    return re.sub(r"[-_.]+", "-", name).lower()


def licence_words(row: dict[str, Any]) -> str:
    """Everything the package says about its licence, in lower case, with the
    LGPL names taken out."""
    text = " ".join([row["expression"], row["licence"], *row["classifiers"]]).lower()
    text = " ".join(text.split())
    for allowed in ALLOWED:
        text = text.replace(allowed, " ")
    return text


def names_a_licence(row: dict[str, Any]) -> bool:
    """Whether the metadata names any licence at all."""
    specific = [c for c in row["classifiers"] if c.strip() != "License :: OSI Approved"]
    return bool(row["expression"].strip() or specific
                or row["licence"].strip().lower() not in NO_LICENCE)


def shown(row: dict[str, Any]) -> str:
    """A short form of the licence for the log and `runtime.json`."""
    if row["expression"].strip():
        return row["expression"].strip()
    first = row["licence"].strip().splitlines()[0] if row["licence"].strip() else ""
    if first and first.lower() not in NO_LICENCE:
        return first[:80]
    classifiers = [c.split(" :: ")[-1] for c in row["classifiers"]]
    return ", ".join(classifiers) or "(none given)"


def audit(rows: list[dict[str, Any]], reviewed: list[dict[str, str]]) -> list[dict[str, str]]:
    """The licence of every package: `ok`, or `reviewed` for one checked by
    hand. A GPL or AGPL package, a package that names no licence and a
    review that matches no installed package stop the run (NF-25)."""
    by_key = {(normalise(r["name"]), r["version"]): r for r in reviewed}
    used = set()
    record, forbidden, unknown = [], [], []
    for row in rows:
        key = (normalise(row["name"]), row["version"])
        review = by_key.get(key)
        if review is not None:
            used.add(key)
            verdict, licence = "reviewed", review["licence"]
        elif any(word in licence_words(row) for word in FORBIDDEN):
            verdict, licence = "forbidden", shown(row)
            forbidden.append(f"{row['name']} {row['version']}")
        elif not names_a_licence(row):
            verdict, licence = "unknown", shown(row)
            unknown.append(f"{row['name']} {row['version']}")
        else:
            verdict, licence = "ok", shown(row)
        print(f"  {row['name']} {row['version']}: {licence} [{verdict}]")
        record.append({"name": row["name"], "version": row["version"],
                       "licence": licence, "audit": verdict})
    stale = [f"{r['name']} {r['version']}" for r in reviewed
             if (normalise(r["name"]), r["version"]) not in used]
    problems = []
    if forbidden:
        problems.append("GPL or AGPL in the licence: " + ", ".join(forbidden))
    if unknown:
        problems.append("no licence in the metadata: " + ", ".join(unknown))
    if stale:
        problems.append("reviewed in runtime.toml but not installed: " + ", ".join(stale))
    if problems:
        raise SystemExit("licence audit (NF-25): " + "; ".join(problems)
                         + ". Check each by hand and list it in [[licences.reviewed]].")
    return record


def check_licences(python: Path, reviewed: list[dict[str, str]]) -> list[dict[str, str]]:
    """Read every installed package's licence from the runtime and audit it."""
    out = run(python, "-I", "-c", LICENCES, capture_output=True)
    return audit(json.loads(out.stdout), reviewed)


def folder_size(path: Path) -> tuple[int, int]:
    """Bytes and file count under `path`."""
    size = files = 0
    for root, _dirs, names in os.walk(path):
        for name in names:
            file = Path(root) / name
            if not file.is_symlink():
                size += file.stat().st_size
                files += 1
    return size, files


def main(argv: list[str] | None = None) -> int:
    """Stage the runtime for one target."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--target", required=True, help="a target in runtime.toml")
    parser.add_argument("--out", required=True, type=Path, help="the folder to stage into")
    parser.add_argument("--cache", type=Path, default=None,
                        help="where downloads are kept (default: OUT/../python-download)")
    args = parser.parse_args(argv)

    settings = tomllib.loads((HERE / "runtime.toml").read_text(encoding="utf-8"))
    config = settings["python"]
    reviewed = settings.get("licences", {}).get("reviewed", [])
    target = config["targets"].get(args.target)
    if target is None:
        known = ", ".join(sorted(config["targets"]))
        raise SystemExit(f"unknown target {args.target!r}; runtime.toml has: {known}")

    out: Path = args.out.resolve()
    cache: Path = (args.cache or out.parent / "python-download").resolve()
    url = "/".join([config["source"], config["release"], urllib.parse.quote(target["archive"])])
    archive = fetch(url, target["sha256"], cache)

    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    unpack(archive, out)
    python = out / "python" / target["python"]
    if not python.exists():
        raise SystemExit(f"the archive has no {target['python']}")
    removed = prune(out / "python", target.get("prune", []))
    print(f"pruned: {', '.join(removed)}")

    with tempfile.TemporaryDirectory() as work:
        install_packages(python, Path(work))
    copy_workers(sysconfig_path(python, "purelib"))
    # The standard library and site-packages; the rest of the tree is not
    # Python code.
    run(python, "-I", "-m", "compileall", "-q", "-j", "0", sysconfig_path(python, "stdlib"))

    print("licences:")
    licences = check_licences(python, reviewed)

    check = run(python, "-I", "-m", "acw_geometry", "--self-test", capture_output=True)
    report = json.loads(check.stdout)
    print(f"self-test: {json.dumps(report)}")

    size, files = folder_size(out / "python")
    record = {
        "target": args.target,
        "python": config["version"],
        "release": config["release"],
        "archive_sha256": target["sha256"],
        "self_test": report,
        "size_bytes": size,
        "files": files,
        "packages": licences,
    }
    (out / "runtime.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    print(f"staged {args.target}: {size / 1e6:.0f} MB in {files} files at {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
