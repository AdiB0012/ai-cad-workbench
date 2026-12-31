"""Where the worker may write: a project's `.cache/`, or the `.cache/` in the
app's own cache folder for work outside a project (architecture, "Runtime
processes").

This module needs no kernel, so the message loop checks a request's folder
before the kernel has loaded.
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

# The cache folder of each kind of file, under the project (architecture,
# "Files"): display meshes and exported files. Solids and pictures of a
# datasheet's pages are kept in the app's own cache folder only.
MESH = "mesh"
EXPORT = "export"
BREP = "brep"
CACHE = ".cache"
IMPORT = "import"
PAGE = "page"
# The folder in a project that keeps its imported files (architecture,
# "Files").
REFERENCES = "references"
# The formats `export` writes, by their file extension: a part's bodies, or
# the outline of one of its flat faces.
OUTLINE_FORMATS = ("dxf", "svg")
EXPORT_FORMATS = ("step", "3mf", "stl", *OUTLINE_FORMATS)
# The file every project folder holds (spec section 5).
PROJECT_FILE = "project.toml"
# A temporary file older than this was left by a worker that was killed
# while it wrote: a write takes milliseconds.
STALE_PART_S = 600.0

# The app's own cache folder, which the core names when it starts the
# worker. Work outside a project, such as the calibration coupon (F-501),
# writes to the `.cache/` inside it, as a project's work does to its own.
_app_cache: Path | None = None


def set_app_cache(value: str | None) -> None:
    """Name the app's own cache folder: an absolute path without `..`, or
    None for none. Raises `ValueError` otherwise."""
    global _app_cache  # noqa: PLW0603 - set once, from the command line
    if value is None:
        _app_cache = None
        return
    folder = Path(value)
    if not value or not folder.is_absolute() or ".." in folder.parts:
        raise ValueError("the app's cache folder must be an absolute path without '..'")
    _app_cache = folder


def _linked(path: Path) -> bool:
    """Whether `path` is a symbolic link or, on Windows, a junction."""
    return path.is_symlink() or path.is_junction()


def cache_folder(value: object, kind: str, field: str) -> Path:
    """The folder of `kind` named by a request's `field`: an absolute path
    without `..` that ends in `.cache/<kind>`, in a project folder, which
    holds `project.toml`, or in the app's own cache folder. Neither
    `.cache` nor the folder itself may be a link, which could lead the
    writes elsewhere. Raises `ValueError` with the reason otherwise."""
    ending = (CACHE, kind)
    if not isinstance(value, str) or not value:
        raise ValueError(f"{field} is the path of a project's {'/'.join(ending)} folder")
    folder = Path(value)
    if not folder.is_absolute() or folder.parts[-2:] != ending:
        raise ValueError(f"{field} must be an absolute path ending in {'/'.join(ending)}")
    if ".." in folder.parts:
        raise ValueError(f"{field} must not climb out of a folder with '..'")
    root = folder.parent.parent
    if root != _app_cache and not (root / PROJECT_FILE).is_file():
        raise ValueError(f"{field} must lie in a project folder, which holds {PROJECT_FILE}")
    if _linked(folder.parent) or _linked(folder):
        raise ValueError(f"{field} must not pass through a link")
    return folder


def mesh_folder(value: object) -> Path:
    """The folder a request's `mesh_dir` names (see `cache_folder`)."""
    return cache_folder(value, MESH, "mesh_dir")


def export_folder(value: object) -> Path:
    """The folder a request's `out_dir` names (see `cache_folder`)."""
    return cache_folder(value, EXPORT, "out_dir")


def page_folder(value: object) -> Path:
    """The folder a request's `picture_dir` names (see `cache_folder`)."""
    return cache_folder(value, PAGE, "picture_dir")


def brep_folder() -> Path | None:
    """The folder for kept solids, `.cache/brep` in the app's own cache
    folder. None when the core named no such folder, or when a link leads
    out of it."""
    if _app_cache is None:
        return None
    try:
        return cache_folder(str(_app_cache / CACHE / BREP), BREP, "--app-cache")
    except ValueError as err:
        print(f"no solids are kept on the disk: {err}", file=sys.stderr, flush=True)
        return None


# The folder that holds the imported files of the request that runs (F-700).
_files: tuple[Path, ...] = ()


def files_folder(value: object) -> Path:
    """A folder a request's `files_dirs` names, which this worker only reads:
    a project's `references`, or its `.cache/import`, where a file waits that
    was not imported yet. Raises `ValueError` otherwise."""
    if isinstance(value, str) and value and Path(value).name == REFERENCES:
        folder = Path(value)
        if not folder.is_absolute() or ".." in folder.parts:
            raise ValueError("files_dirs must be absolute paths without '..'")
        if not (folder.parent / PROJECT_FILE).is_file():
            raise ValueError(f"files_dirs must lie in a project folder, which holds {PROJECT_FILE}")
        if _linked(folder):
            raise ValueError("files_dirs must not be links")
        return folder
    return cache_folder(value, IMPORT, "files_dirs")


def set_files(value: object) -> None:
    """Name the folders with imported files for the request that runs next, in
    the order they are searched; None for none."""
    global _files  # noqa: PLW0603 - set once for each request
    _files = ()
    if value is None:
        return
    if not isinstance(value, list):
        raise ValueError("files_dirs must be a list of folders")
    _files = tuple(files_folder(folder) for folder in value)


def files() -> tuple[Path, ...]:
    """The folders with the imported files of the request that runs."""
    return _files


def sweep(folder: Path, now: float | None = None) -> None:
    """Delete temporary files a killed worker left in `folder`. Files
    younger than `STALE_PART_S` may still be written by another worker."""
    now = time.time() if now is None else now
    for leftover in folder.glob(".*.part"):
        try:
            if now - leftover.stat().st_mtime > STALE_PART_S:
                leftover.unlink()
        except OSError:
            pass  # Gone already, or still open on Windows: the next sweep.
