"""Where the worker may write: the project's `.cache/` (architecture, "Runtime processes").

This module needs no kernel, so the message loop checks a request's folder
before the kernel has loaded.
"""

from __future__ import annotations

from pathlib import Path

# The folder meshes go to, under the project (architecture, "Files").
MESH_FOLDER = (".cache", "mesh")


def mesh_folder(value: object) -> Path:
    """The folder named by a request's `mesh_dir`: an absolute path that ends
    in `.cache/mesh`, inside a folder that exists. Raises `ValueError` with
    the reason otherwise."""
    if not isinstance(value, str) or not value:
        raise ValueError("mesh_dir is the path of a project's .cache/mesh folder")
    folder = Path(value)
    if not folder.is_absolute() or folder.parts[-2:] != MESH_FOLDER:
        raise ValueError(f"mesh_dir must be an absolute path ending in {'/'.join(MESH_FOLDER)}")
    if not folder.parent.parent.is_dir():
        raise ValueError("mesh_dir must lie in a project folder that exists")
    return folder
