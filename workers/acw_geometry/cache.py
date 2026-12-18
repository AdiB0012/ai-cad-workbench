"""Where the worker may write: the project's `.cache/` (architecture,
"Runtime processes").

This module needs no kernel, so the message loop checks a request's folder
before the kernel has loaded.
"""

from __future__ import annotations

from pathlib import Path

# The folder meshes go to, under the project (architecture, "Files").
MESH_FOLDER = (".cache", "mesh")
# The file every project folder holds (spec section 5).
PROJECT_FILE = "project.toml"


def _linked(path: Path) -> bool:
    """Whether `path` is a symbolic link or, on Windows, a junction."""
    return path.is_symlink() or path.is_junction()


def mesh_folder(value: object) -> Path:
    """The folder named by a request's `mesh_dir`: an absolute path without
    `..` that ends in `.cache/mesh`, in a folder that holds `project.toml`.
    Neither `.cache` nor `mesh` may be a link, which could lead the writes
    out of the project. Raises `ValueError` with the reason otherwise."""
    if not isinstance(value, str) or not value:
        raise ValueError("mesh_dir is the path of a project's .cache/mesh folder")
    folder = Path(value)
    if not folder.is_absolute() or folder.parts[-2:] != MESH_FOLDER:
        raise ValueError(f"mesh_dir must be an absolute path ending in {'/'.join(MESH_FOLDER)}")
    if ".." in folder.parts:
        raise ValueError("mesh_dir must not climb out of a folder with '..'")
    project = folder.parent.parent
    if not (project / PROJECT_FILE).is_file():
        raise ValueError(f"mesh_dir must lie in a project folder, which holds {PROJECT_FILE}")
    if _linked(folder.parent) or _linked(folder):
        raise ValueError("mesh_dir must not pass through a link")
    return folder
