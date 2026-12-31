"""The worker's message loop: `rebuild_part`, `query`, `check`, `collide`,
`apart`, `motion`, `export`, `export_plate`, `export_sizes`, `read_import`,
`read_drawing`, `measure_component`, `read_datasheet`, `health` and `shutdown`
(Worker API).

The protocol has the pipe to itself. At start the worker keeps a private copy
of standard output for messages and points file descriptor 1, and on Windows
the process's standard output handle, at standard error, which the
supervisor sends to the worker's log file. A `print` in
Python or in the kernel's C++ code then lands in the log and can never
corrupt a reply.

All but `health` and `shutdown` wait until the kernel has loaded.
`preview_change` follows; until then it answers "method not found".

The core may name the app's own cache folder with `--app-cache`. Work
outside a project, such as the calibration coupon (F-501), writes to the
`.cache/` inside it, and so do the solids it keeps for the next rebuild
(`acw_geometry.kept`).
"""

from __future__ import annotations

import argparse
import faulthandler
import json
import os
import platform
import sys
import threading
import time
import traceback
from collections.abc import Callable
from importlib import metadata
from typing import Any, BinaryIO

from acw_geometry import __version__, frame
from acw_geometry import cache
from acw_geometry.cache import (
    EXPORT_FORMATS,
    OUTLINE_FORMATS,
    brep_folder,
    export_folder,
    mesh_folder,
    page_folder,
    set_files,
)
from acw_geometry.kept import KEPT, OCP_DISTRIBUTION
from acw_geometry.resolution import resolution_request
from acw_geometry.slicer import cut_request, plate_request, print_layout

# JSON-RPC 2.0 error codes.
PARSE_ERROR = -32700
INVALID_REQUEST = -32600
METHOD_NOT_FOUND = -32601
INVALID_PARAMS = -32602
# A rebuild or a query that stopped: `data` holds the tool error code, the
# feature and the reference (F-214).
REBUILD_FAILED = -32000

# How many pages of a datasheet one request draws.
MAX_PICTURES = 8

# The most resolutions one `export_sizes` works out.
MAX_RESOLUTIONS = 8

# Windows' STD_OUTPUT_HANDLE, (DWORD)-11.
STD_OUTPUT_HANDLE = 0xFFFFFFF5


class Kernel:
    """build123d and OpenCascade, loaded in the background.

    Loading takes seconds on a cold start. The worker answers `health` while
    it loads, so the supervisor's heartbeat never kills a worker that is
    still warming up.
    """

    def __init__(self) -> None:
        # The state and, after a failure, its reason. One tuple, replaced in
        # one step, so a `health` answer never shows "failed" without why.
        self._status: tuple[str, str | None] = ("loading", None)
        self._ready = threading.Event()

    def status(self) -> tuple[str, str | None]:
        """The state (`loading`, `ready` or `failed`) and the failure's reason."""
        return self._status

    def start(self) -> None:
        """Load the kernel on a background thread."""
        threading.Thread(target=self._load, name="kernel-load", daemon=True).start()

    def wait(self, seconds: float | None = None) -> bool:
        """Wait until loading has ended, either way."""
        return self._ready.wait(seconds)

    def _load(self) -> None:
        try:
            self_test()
            self._status = ("ready", None)
        except Exception as err:  # noqa: BLE001 - any failure is reported, not raised
            traceback.print_exc()
            self._status = ("failed", f"{type(err).__name__}: {err}")
        finally:
            self._ready.set()


def self_test() -> None:
    """Load the kernel, build a 10 mm cube and check its volume.

    Raises when the kernel cannot load or measures wrong.
    """
    from build123d import Box  # noqa: PLC0415 - loading late is the point

    volume = Box(10, 10, 10).volume
    if abs(volume - 1000.0) > 1e-6:
        raise RuntimeError(f"a 10 mm cube measured {volume} mm³")


def versions() -> dict[str, str]:
    """The worker build and the versions its results depend on."""
    return {
        "worker": __version__,
        "python": platform.python_version(),
        "build123d": metadata.version("build123d"),
        "ocp": metadata.version(OCP_DISTRIBUTION),
    }


def health(kernel: Kernel) -> dict[str, Any]:
    """The `health` result: versions and the kernel's state."""
    state, reason = kernel.status()
    result: dict[str, Any] = {**versions(), "kernel": state}
    if reason is not None:
        result["kernel_error"] = reason
    return result


def error(id_: Any, code: int, message: str, data: Any = None) -> dict[str, Any]:
    """A JSON-RPC error reply."""
    body: dict[str, Any] = {"code": code, "message": message}
    if data is not None:
        body["data"] = data
    return {"jsonrpc": "2.0", "id": id_, "error": body}


def worker_bug(err: Exception) -> str:
    """The message for a failure nobody expected. Where it happened goes to
    the log, for a problem report."""
    traceback.print_exception(err)
    return f"the worker failed: {type(err).__name__}: {err}"


def out_of_memory(id_: Any) -> dict[str, Any]:
    """The reply of a worker that ran short of memory, maybe because of the
    others beside it. That says nothing about the part (AD-12, NF-09)."""
    data = {"code": "WORKER_CRASHED", "feature": None, "message": "the worker ran out of memory"}
    return error(id_, REBUILD_FAILED, data["message"], data)


def _orientation_refused(params: dict[str, Any]) -> str | None:
    """Why the `orientation` of `params` is not one, or None. The kernel has
    loaded."""
    from acw_geometry.orient import orientation_request  # noqa: PLC0415 - after the kernel

    if params.get("orientation") is None:
        return None
    return orientation_request(params["orientation"])


def _cut_refused(params: dict[str, Any]) -> str | None:
    """Why the `cut` of `params` is not one, or None (F-513)."""
    return cut_request(params["cut"]) if "cut" in params else None


def rebuild(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `rebuild_part`: the result, or the error that stopped it."""
    if not isinstance(params, dict) or not isinstance(params.get("part"), str) \
            or not isinstance(params.get("features"), list):
        return error(id_, INVALID_PARAMS, "rebuild_part takes a part id and a feature list")
    for i, f in enumerate(params["features"]):
        if not isinstance(f, dict) or not isinstance(f.get("id"), str) \
                or not isinstance(f.get("type"), str):
            return error(id_, INVALID_PARAMS,
                         f"features[{i}] is not an object with a string id and type")
    if params.get("mesh_dir") is not None:
        # It names where this worker may write (architecture rule 7).
        try:
            mesh_folder(params["mesh_dir"])
        except ValueError as err:
            return error(id_, INVALID_PARAMS, str(err))
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        data = {"code": "KERNEL_FAILED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.errors import RebuildError  # noqa: PLC0415 - after the kernel
    from acw_geometry.rebuild import rebuild_part  # noqa: PLC0415 - after the kernel

    refused = _orientation_refused(params) or _cut_refused(params)
    if refused:
        return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": rebuild_part(params)}
    except RebuildError as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except MemoryError:
        return out_of_memory(id_)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def measure(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `query`: `measure@1` on the part the call carries
    (F-109), or the error that stopped it."""
    if not isinstance(params, dict) or not isinstance(params.get("part"), str) \
            or not isinstance(params.get("features"), list):
        return error(id_, INVALID_PARAMS, "query takes a part id, a feature list and a measure")
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        data = {"code": "KERNEL_FAILED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.errors import RebuildError  # noqa: PLC0415 - after the kernel
    from acw_geometry.query import QueryError, check, query  # noqa: PLC0415 - after the kernel

    refused = check(params.get("measure"))
    if refused:
        return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": query(params)}
    except (RebuildError, QueryError) as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except MemoryError:
        return out_of_memory(id_)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def printability(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `check`: the printability checks the call names, on the
    part it carries (F-504), or the error that stopped them."""
    if not isinstance(params, dict) or not isinstance(params.get("part"), str) \
            or not isinstance(params.get("features"), list):
        return error(id_, INVALID_PARAMS, "check takes a part id, a feature list and checks")
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        # The worker's own failure, not the check's: the next run tries again.
        data = {"code": "WORKER_CRASHED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.checks import check, check_request  # noqa: PLC0415 - after the kernel
    from acw_geometry.errors import RebuildError  # noqa: PLC0415 - after the kernel
    from acw_geometry.query import QueryError  # noqa: PLC0415 - after the kernel

    refused = check_request(params.get("checks")) or _orientation_refused(params) \
        or _cut_refused(params)
    if refused:
        return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": check(params)}
    except (RebuildError, QueryError) as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except MemoryError:
        return out_of_memory(id_)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def collisions(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `collide`: what the pairs of parts the call carries come
    to (F-112), or the error that stopped it."""
    if not isinstance(params, dict):
        return error(id_, INVALID_PARAMS, "collide takes parts and pairs")
    folder = None
    if params.get("mesh_dir") is not None:
        # It names where this worker may write (architecture rule 7).
        try:
            folder = mesh_folder(params["mesh_dir"])
        except ValueError as err:
            return error(id_, INVALID_PARAMS, str(err))
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        # The worker's own failure, not the parts': the next run tries again.
        data = {"code": "WORKER_CRASHED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.collide import collide, request  # noqa: PLC0415 - after the kernel
    from acw_geometry.query import QueryError  # noqa: PLC0415 - after the kernel

    refused = request(params)
    if refused:
        return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": collide(params, folder)}
    except QueryError as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except MemoryError:
        return out_of_memory(id_)
    except OSError as err:
        # No path in the message: it may hold a user name (NF-13).
        data = {"code": "WORKER_CRASHED", "feature": None,
                "message": f"a mesh could not be written: {err.strerror or type(err).__name__}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def ways_apart(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `apart`: what stands in the way when the assembly is taken
    apart, for each pair of parts the call asks about (F-112), or the error
    that stopped it."""
    def load() -> Any:
        from acw_geometry import apart  # noqa: PLC0415 - after the kernel

        return apart.request, apart.apart

    return _of_parts(id_, params, kernel, load)


def on_the_way(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `motion`: where pairs of parts first run into each other
    while a joint moves, and how near they come (F-113), or the error that
    stopped it."""
    def load() -> Any:
        from acw_geometry import motion  # noqa: PLC0415 - after the kernel

        return motion.request, motion.motion

    return _of_parts(id_, params, kernel, load)


def _of_parts(id_: Any, params: Any, kernel: Kernel, load: Callable[[], Any]) -> dict[str, Any]:
    """The reply with what a module that `load` brings says of several parts.
    It brings two functions: why a request is none, and the answer."""
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        # The worker's own failure, not the parts': the next run tries again.
        data = {"code": "WORKER_CRASHED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.query import QueryError  # noqa: PLC0415 - after the kernel

    request, found = load()
    refused = request(params)
    if refused:
        return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": found(params)}
    except QueryError as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except MemoryError:
        return out_of_memory(id_)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def export(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `export`: the part's bodies (F-702) or the outline of one
    of its faces (F-703) as one file in the cache folder the call names, or
    the error that stopped it."""
    if not isinstance(params, dict) or not isinstance(params.get("part"), str) \
            or not isinstance(params.get("features"), list):
        return error(id_, INVALID_PARAMS,
                     "export takes a part id, a feature list, a format and a folder")
    if params.get("format") not in EXPORT_FORMATS:
        return error(id_, INVALID_PARAMS, f"format is one of {', '.join(EXPORT_FORMATS)}")
    try:
        # It names where this worker may write (architecture rule 7).
        export_folder(params.get("out_dir"))
        if "print" in params:
            # A 3MF for a slicer (F-509): the core's placement and metadata.
            print_layout(params["print"])
            if params["format"] != "3mf":
                raise ValueError("print takes the 3mf format")
        if "resolution" in params:
            resolution_request(params["resolution"])
        _outline_request(params)
    except ValueError as err:
        return error(id_, INVALID_PARAMS, str(err))
    return _written(id_, params, kernel, [params], "export_part")


def _outline_request(params: dict[str, Any]) -> None:
    """Raises `ValueError` when a call of `export` names a face without a
    format for its outline, or the other way round, or asks of an outline
    what only a solid has."""
    formats = " or ".join(OUTLINE_FORMATS)
    if params["format"] not in OUTLINE_FORMATS:
        if "face" in params:
            raise ValueError(f"face takes the format {formats}")
        return
    if not isinstance(params.get("face"), str):
        raise ValueError(f"the format {formats} takes the name of a face")
    extra = [key for key in ("cut", "orientation", "print", "resolution")
             if params.get(key) is not None]
    if extra:
        raise ValueError(f"an outline takes no {' and no '.join(extra)}")


def export_plate(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `export_plate`: the parts of a plate as one 3MF for a
    slicer in the cache folder the call names (F-511), or the error that
    stopped it."""
    try:
        plate_request(params)
        # It names where this worker may write (architecture rule 7).
        export_folder(params.get("out_dir"))
        if "resolution" in params:
            resolution_request(params["resolution"])
    except ValueError as err:
        return error(id_, INVALID_PARAMS, str(err))
    return _written(id_, params, kernel, params["parts"], "export_plate")


def _written(id_: Any, params: dict[str, Any], kernel: Kernel, parts: list[dict[str, Any]],
             function: str) -> dict[str, Any]:
    """The reply with what the `function` of `export.py` made of `params`,
    which hold `parts`: a file, or what files would come to."""
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        # The worker's own failure, not a finding about the part or its file.
        data = {"code": "WORKER_CRASHED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry import export as files  # noqa: PLC0415 - after the kernel
    from acw_geometry.errors import RebuildError  # noqa: PLC0415 - after the kernel

    for part in parts:
        refused = _orientation_refused(part)
        if refused:
            return error(id_, INVALID_PARAMS, refused)
    try:
        return {"jsonrpc": "2.0", "id": id_, "result": getattr(files, function)(params)}
    except RebuildError as err:
        return error(id_, REBUILD_FAILED, str(err), err.data())
    except OSError as err:
        # No path in the message: it may hold a user name (NF-13).
        data = {"code": "KERNEL_FAILED", "feature": None,
                "message": f"the file could not be written: {err.strerror or type(err).__name__}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    except Exception as err:  # noqa: BLE001 - a worker bug must not end the loop
        data = {"code": "WORKER_CRASHED", "feature": None,
                "message": worker_bug(err)}
        return error(id_, REBUILD_FAILED, data["message"], data)


def sizes(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `export_sizes`: what the part comes to at each resolution
    the call names (F-702), or the error that stopped it."""
    if not isinstance(params, dict) or not isinstance(params.get("part"), str) \
            or not isinstance(params.get("features"), list):
        return error(id_, INVALID_PARAMS, "export_sizes takes a part id, a feature list and resolutions")
    asked = params.get("resolutions")
    if not isinstance(asked, list) or not 1 <= len(asked) <= MAX_RESOLUTIONS:
        return error(id_, INVALID_PARAMS, f"resolutions is a list of 1 to {MAX_RESOLUTIONS}")
    try:
        for value in asked:
            resolution_request(value)
    except ValueError as err:
        return error(id_, INVALID_PARAMS, str(err))
    return _written(id_, params, kernel, [params], "export_sizes")


def look(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `read_import`: what a file with a model holds (F-700), or
    why it cannot be used."""
    if not isinstance(params, dict) or not isinstance(params.get("file"), str):
        return error(id_, INVALID_PARAMS, "read_import takes a file")
    folder = None
    if params.get("mesh_dir") is not None:
        # It names where this worker may write (architecture rule 7).
        try:
            folder = mesh_folder(params["mesh_dir"])
        except ValueError as err:
            return error(id_, INVALID_PARAMS, str(err))

    def read() -> dict[str, Any]:
        from acw_geometry.imported import look as opened  # noqa: PLC0415 - after the kernel

        return opened(params, folder)

    return _of_a_file(id_, kernel, read)


def outlines(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `read_drawing`: the closed outlines of an SVG or DXF file
    for a sketch, and what it cannot use of the file (F-701)."""
    if (not isinstance(params, dict) or not isinstance(params.get("file"), str)
            or not isinstance(params.get("frame", True), bool)):
        return error(id_, INVALID_PARAMS, "read_drawing takes a file, and whether it keeps its frame")

    def read() -> dict[str, Any]:
        from acw_geometry import imported  # noqa: PLC0415 - after the kernel

        return imported.outlines(params["file"], frame=params.get("frame", True))

    return _of_a_file(id_, kernel, read)


def component(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `measure_component`: what a maker's STEP file says of a
    bought component (F-403), or why it cannot be used."""
    if not isinstance(params, dict) or not isinstance(params.get("file"), str):
        return error(id_, INVALID_PARAMS, "measure_component takes a file")

    def read() -> dict[str, Any]:
        from acw_geometry import bought, imported  # noqa: PLC0415 - after the kernel

        return bought.measure(imported.opened_step(params["file"]))

    return _of_a_file(id_, kernel, read)


def datasheet(id_: Any, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to `read_datasheet`: the text of a PDF's pages, or some of
    them as pictures (F-403), or why it cannot be used."""
    if not isinstance(params, dict) or not isinstance(params.get("file"), str):
        return error(id_, INVALID_PARAMS, "read_datasheet takes a file")
    pictures = params.get("pictures")
    if pictures is not None and not (
            isinstance(pictures, list) and 0 < len(pictures) <= MAX_PICTURES
            and all(type(n) is int and n >= 1 for n in pictures)):
        return error(id_, INVALID_PARAMS,
                     f"pictures is a list of 1 to {MAX_PICTURES} page numbers")
    folder = None
    if pictures is not None:
        # It names where this worker may write (architecture rule 7).
        try:
            folder = page_folder(params.get("picture_dir"))
        except ValueError as err:
            return error(id_, INVALID_PARAMS, str(err))

    def read() -> dict[str, Any]:
        from acw_geometry import datasheet as sheets  # noqa: PLC0415 - after the kernel

        if folder is None:
            return sheets.pages(params["file"])
        return {"pictures": sheets.drawn(params["file"], params["pictures"], folder)}

    return _of_a_file(id_, kernel, read)


def _of_a_file(id_: Any, kernel: Kernel, read: Callable[[], dict[str, Any]]) -> dict[str, Any]:
    """The reply with what `read` finds in a file of the user's, or why it
    cannot be used."""
    kernel.wait()
    state, reason = kernel.status()
    if state != "ready":
        data = {"code": "WORKER_CRASHED", "feature": None, "message": f"the kernel did not load: {reason}"}
        return error(id_, REBUILD_FAILED, data["message"], data)
    from acw_geometry.imported import Unreadable  # noqa: PLC0415 - after the kernel

    try:
        return {"jsonrpc": "2.0", "id": id_, "result": read()}
    except Unreadable as err:
        data = {"code": "INVALID_INPUT", "feature": None, "message": str(err), "why": err.why}
    except MemoryError:
        data = {"code": "INVALID_INPUT", "feature": None, "why": "large",
                "message": "the file needs more memory than there is"}
    except OSError as err:
        # No path in the message: it may hold a user name (NF-13).
        data = {"code": "WORKER_CRASHED", "feature": None,
                "message": f"what was read could not be written: {err.strerror or type(err).__name__}"}
    except Exception as err:  # noqa: BLE001 - the kernel fails on some broken files
        # What the kernel says may quote the file (NF-12): it goes to the log.
        worker_bug(err)
        data = {"code": "INVALID_INPUT", "feature": None, "why": "broken",
                "message": "the kernel cannot read the file"}
    return error(id_, REBUILD_FAILED, data["message"], data)


def answer(id_: Any, method: str, params: Any, kernel: Kernel) -> dict[str, Any]:
    """The reply to a request that is no `health` and no `shutdown`. It may
    name the folders with the project's imported files as `files_dirs`
    (F-700)."""
    # Looked up at each request, so a test can put a function of its own in
    # the place of one here.
    methods: dict[str, Callable[[Any, Any, Kernel], dict[str, Any]]] = {
        "rebuild_part": rebuild,
        "query": measure,
        "check": printability,
        "collide": collisions,
        "apart": ways_apart,
        "motion": on_the_way,
        "export": export,
        "export_plate": export_plate,
        "export_sizes": sizes,
        "read_import": look,
        "read_drawing": outlines,
        "measure_component": component,
        "read_datasheet": datasheet,
    }
    if method not in methods:
        return error(id_, METHOD_NOT_FOUND, f"method not found: {method}")
    try:
        set_files(params.get("files_dirs") if isinstance(params, dict) else None)
    except ValueError as err:
        return error(id_, INVALID_PARAMS, str(err))
    return methods[method](id_, params, kernel)


def serve(inp: BinaryIO, out: BinaryIO, kernel: Kernel) -> int:
    """Answer messages until `shutdown` or the end of input. Returns the exit code."""
    while True:
        try:
            body = frame.read_body(inp)
        except frame.FrameError as err:
            print(f"protocol error: {err}", file=sys.stderr, flush=True)
            return 2
        if body is None:
            return 0
        try:
            message = json.loads(body)
        except (UnicodeDecodeError, json.JSONDecodeError) as err:
            frame.write(out, error(None, PARSE_ERROR, f"the body is not JSON: {err}"))
            continue
        if not isinstance(message, dict) or message.get("jsonrpc") != "2.0" \
                or not isinstance(message.get("method"), str):
            id_ = message.get("id") if isinstance(message, dict) else None
            frame.write(out, error(id_, INVALID_REQUEST, "not a JSON-RPC 2.0 request"))
            continue
        if "id" not in message:
            continue  # a notification: no reply
        id_, method = message["id"], message["method"]
        if method == "health":
            frame.write(out, {"jsonrpc": "2.0", "id": id_, "result": health(kernel)})
        elif method == "shutdown":
            frame.write(out, {"jsonrpc": "2.0", "id": id_, "result": {}})
            return 0
        else:
            frame.write(out, answer(id_, method, message.get("params"), kernel))


def claim_stdout() -> BinaryIO:
    """Keep standard output for messages and send everything else to the log.

    The message stream is buffered: a buffered write goes on until every
    byte is out, where a raw write to a pipe may stop part way and cut a
    message in two. `frame.write` flushes after each message.
    """
    sys.stdout.flush()
    protocol = os.fdopen(os.dup(1), "wb")
    os.dup2(2, 1)
    if sys.platform == "win32":
        _std_output_to_log()
    sys.stdout = sys.stderr
    return protocol


def _std_output_to_log() -> None:
    """Windows: point the process's standard output handle at the log too.

    `dup2` moves the C runtime's descriptor 1. Native code that writes
    through `GetStdHandle(STD_OUTPUT_HANDLE)`, or a DLL with its own C
    runtime, would still reach the pipe. The kernel's DLLs load after this,
    so they start with the log as their standard output.
    """
    import ctypes  # noqa: PLC0415 - Windows only
    import msvcrt  # noqa: PLC0415 - Windows only
    from ctypes import wintypes  # noqa: PLC0415 - Windows only

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)  # type: ignore[attr-defined]
    set_std_handle = kernel32.SetStdHandle
    set_std_handle.argtypes = (wintypes.DWORD, wintypes.HANDLE)
    set_std_handle.restype = wintypes.BOOL
    log = msvcrt.get_osfhandle(2)  # type: ignore[attr-defined]
    if not set_std_handle(STD_OUTPUT_HANDLE, log):
        raise ctypes.WinError(ctypes.get_last_error())  # type: ignore[attr-defined]


def start_log() -> None:
    """Say in the log that a worker starts, and have a crash of the kernel's
    C++ code leave the Python line that called it there. Without this a
    segmentation fault leaves nothing but an exit code.
    """
    now = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    print(f"{now} geometry worker {__version__}, process {os.getpid()}",
          file=sys.stderr, flush=True)
    faulthandler.enable(sys.stderr)


def main(argv: list[str] | None = None) -> int:
    """Run the worker, or with `--self-test` load the kernel and print versions."""
    parser = argparse.ArgumentParser(prog="python -m acw_geometry")
    parser.add_argument("--self-test", action="store_true",
                        help="load the kernel, build a cube, print versions as JSON and exit")
    parser.add_argument("--app-cache", metavar="FOLDER",
                        help="the app's own cache folder, for work outside a project")
    args = parser.parse_args(argv)
    try:
        cache.set_app_cache(args.app_cache)
    except ValueError as err:
        parser.error(str(err))

    if args.self_test:
        self_test()
        print(json.dumps({**versions(), "kernel": "ready"}, sort_keys=True))
        return 0

    protocol = claim_stdout()
    start_log()
    solids = brep_folder()
    if solids is not None:
        KEPT.open(solids)
    kernel = Kernel()
    kernel.start()
    return serve(sys.stdin.buffer, protocol, kernel)
