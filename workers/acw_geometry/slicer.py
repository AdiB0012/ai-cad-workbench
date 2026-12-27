"""What a request for a slicer's 3MF says of the plate: the `print` field of
an `export` (F-509), and the pieces and metadata of an `export_plate` (F-511;
architecture, "Worker API").

The core decides every number and every word: the point of the plate the
part is centred on, how a piece is turned there, and the metadata the file
carries, such as the target's material and the suggested settings (AD-04). The worker only checks their
form, places the bodies and writes the file.

This module needs no kernel, so the message loop checks a request before
the kernel has loaded.
"""

from __future__ import annotations

import math
import re
from typing import Any

# A metadata name: lowercase words joined by underscores, which every XML
# reader takes as part of a qualified name.
_NAME = re.compile(r"[a-z][a-z0-9]*(?:_[a-z0-9]+)*")
# XML 1.0 has no form for these characters, so no value may hold them.
_NOT_XML = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]")
# More than any target needs; a longer list or value is a malformed request.
MAX_ENTRIES = 64
MAX_TEXT = 512
# More than a plate of any printer holds, and than the core sends.
MAX_PIECES = 300


def print_layout(value: object) -> dict[str, Any]:
    """The checked `print` field: `plate_center_mm`, two finite numbers in
    millimetres, and `metadata`, names to text. Raises `ValueError` with the
    reason otherwise."""
    if not isinstance(value, dict) or set(value) != {"plate_center_mm", "metadata"}:
        raise ValueError("print takes plate_center_mm and metadata")
    return {"plate_center_mm": _point(value["plate_center_mm"], "print.plate_center_mm"),
            "metadata": _metadata(value["metadata"], "print.metadata")}


def _point(value: object, field: str) -> list[float]:
    if not isinstance(value, list) or len(value) != 2 or not all(
            isinstance(n, (int, float)) and not isinstance(n, bool) and math.isfinite(n)
            for n in value):
        raise ValueError(f"{field} is two finite numbers")
    return [float(n) for n in value]


def _is_text(value: object) -> bool:
    return isinstance(value, str) and len(value) <= MAX_TEXT and not _NOT_XML.search(value)


def _metadata(value: object, field: str) -> dict[str, str]:
    if not isinstance(value, dict) or len(value) > MAX_ENTRIES:
        raise ValueError(f"{field} maps at most {MAX_ENTRIES} names to text")
    for name, text in value.items():
        if not isinstance(name, str) or not _NAME.fullmatch(name):
            raise ValueError(f"{field}: {name!r} is not lowercase words joined by '_'")
        if not _is_text(text):
            raise ValueError(f"{field}.{name} is text of at most {MAX_TEXT} characters")
    return dict(value)


def plate_request(params: object) -> None:
    """Raises `ValueError` with the reason unless `params` are those of an
    `export_plate`, as far as they concern the plate: `parts`, each part once
    with a `name` and its `pieces`, and `metadata`. A piece has a `center_mm`
    and is turned by `turn_deg`, a quarter turn or several."""
    if not isinstance(params, dict) or not isinstance(params.get("parts"), list) \
            or not params["parts"]:
        raise ValueError("export_plate takes parts, metadata and a folder")
    _metadata(params.get("metadata"), "metadata")
    seen = set()
    count = 0
    for i, part in enumerate(params["parts"]):
        if not isinstance(part, dict) or not isinstance(part.get("part"), str) \
                or not isinstance(part.get("features"), list):
            raise ValueError(f"parts[{i}] takes a part id, a feature list, a name and pieces")
        if part["part"] in seen:
            raise ValueError(f"parts[{i}]: {part['part']!r} is there twice")
        seen.add(part["part"])
        if not _is_text(part.get("name")):
            raise ValueError(f"parts[{i}].name is text of at most {MAX_TEXT} characters")
        pieces = part.get("pieces")
        if not isinstance(pieces, list) or not pieces:
            raise ValueError(f"parts[{i}].pieces is a list of pieces")
        count += len(pieces)
        for n, piece in enumerate(pieces):
            field = f"parts[{i}].pieces[{n}]"
            if not isinstance(piece, dict) or set(piece) != {"center_mm", "turn_deg"}:
                raise ValueError(f"{field} takes center_mm and turn_deg")
            _point(piece["center_mm"], f"{field}.center_mm")
            turn = piece["turn_deg"]
            if isinstance(turn, bool) or turn not in (0, 90, 180, 270):
                raise ValueError(f"{field}.turn_deg is 0, 90, 180 or 270")
    if count > MAX_PIECES:
        raise ValueError(f"a plate holds at most {MAX_PIECES} pieces")
