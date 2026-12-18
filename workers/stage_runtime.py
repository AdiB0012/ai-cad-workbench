"""Stage the Python runtime that ships inside the installer (ACW-71, AD-19).

    python stage_runtime.py --target x86_64-unknown-linux-gnu --out DIR

Steps:

1. Download the standalone CPython archive named in `runtime.toml`, or take
   it from the download cache. Refuse it unless its SHA-256 matches.
2. Unpack it to `DIR/python`.
3. Install the packages from `uv.lock` into it: hashes required, wheels only,
   no dependencies beyond the lock file (NF-14).
4. Copy the worker packages in and compile everything to bytecode. The
   installed app may sit in a read-only folder, and compiled files start
   faster.
5. Check the licence of every installed package. GPL and AGPL code is never
   linked into the app (NF-25), so it fails the run.
6. Start the geometry worker's self-test with the staged Python.
7. Write `DIR/runtime.json`: versions, size and file count, for the
   installer job's record.

It runs with any Python 3.11 or newer and needs `uv` on the PATH. It stages
for the machine it runs on: Windows wheels are installed on Windows.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.parse
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
# The worker packages that go into the runtime, by their folder name here.
WORKER_PACKAGES = ("acw_geometry",)
# Licence words that fail the run. LGPL is allowed: OpenCascade is LGPL 2.1
# with an exception and loads as a shared library (security rules).
FORBIDDEN = ("GPL", "AGPL", "GNU General Public", "GNU Affero")
ALLOWED = ("LGPL", "GNU Lesser", "GNU Library")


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
    printable = " ".join(str(a) for a in args)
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


def site_packages(python: Path) -> Path:
    """The runtime's own site-packages folder."""
    out = run(python, "-I", "-c", "import sysconfig; print(sysconfig.get_path('purelib'))",
              capture_output=True)
    return Path(out.stdout.strip())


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
    classifiers = [c.split(" :: ")[-1] for c in (meta.get_all("Classifier") or [])
                   if c.startswith("License ::")]
    licence = meta.get("License-Expression") or meta.get("License") or ""
    licence = licence.strip().splitlines()[0] if licence.strip() else ""
    rows.append({"name": meta["Name"], "version": meta["Version"],
                 "licence": licence, "classifiers": classifiers})
print(json.dumps(sorted(rows, key=lambda r: r["name"].lower())))
"""


def check_licences(python: Path) -> list[dict[str, object]]:
    """Every installed package with its licence. GPL or AGPL fails the run."""
    out = run(python, "-I", "-c", LICENCES, capture_output=True)
    rows: list[dict[str, object]] = json.loads(out.stdout)
    bad = []
    for row in rows:
        words = " ".join([str(row["licence"]), *map(str, row["classifiers"])])  # type: ignore[arg-type]
        cleaned = words
        for allowed in ALLOWED:
            cleaned = cleaned.replace(allowed, "")
        if any(word in cleaned for word in FORBIDDEN):
            bad.append(row)
        shown = row["licence"] or ", ".join(map(str, row["classifiers"])) or "(none given)"  # type: ignore[arg-type]
        print(f"  {row['name']} {row['version']}: {shown}")
    if bad:
        names = ", ".join(str(r["name"]) for r in bad)
        raise SystemExit(f"GPL or AGPL packages in the runtime (NF-25): {names}")
    return rows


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

    config = tomllib.loads((HERE / "runtime.toml").read_text(encoding="utf-8"))["python"]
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

    with tempfile.TemporaryDirectory() as work:
        install_packages(python, Path(work))
    copy_workers(site_packages(python))
    run(python, "-I", "-m", "compileall", "-q", "-j", "0", out / "python")

    print("licences:")
    licences = check_licences(python)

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
