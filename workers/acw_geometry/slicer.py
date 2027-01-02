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
    millimetres, `metadata`, names to text, and `turn_deg`, 0 when it is left
    out. Raises `ValueError` with the reason otherwise."""
    if not isinstance(value, dict) \
            or set(value) | {"turn_deg"} != {"plate_center_mm", "metadata", "turn_deg"}:
        raise ValueError("print takes plate_center_mm and metadata, and may take turn_deg")
    return {"plate_center_mm": _point(value["plate_center_mm"], "print.plate_center_mm"),
            "turn_deg": _turn(value.get("turn_deg", 0), "print.turn_deg"),
            "metadata": _metadata(value["metadata"], "print.metadata")}


def _point(value: object, field: str) -> list[float]:
    if not isinstance(value, list) or len(value) != 2 or not all(
            isinstance(n, (int, float)) and not isinstance(n, bool) and math.isfinite(n)
            for n in value):
        raise ValueError(f"{field} is two finite numbers")
    return [float(n) for n in value]


def _turn(value: object, field: str) -> int:
    """How far something is turned about Z, in whole degrees."""
    if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value < 360:
        raise ValueError(f"{field} is a whole number from 0 to 359")
    return value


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


def cut_request(value: object) -> str | None:
    """Why `value`, a request's `cut`, is not one, or None: the block round
    the hole or joint `feature`, at its `point`, with `side_mm` beside it,
    `under_mm` below it and `most_mm` of its length (F-513, `cutout.py`)."""
    if not isinstance(value, dict) or not isinstance(value.get("feature"), str) \
            or set(value) - {"feature", "point", "side_mm", "under_mm", "most_mm"}:
        return "cut takes a feature, and point, side_mm, under_mm and most_mm"
    if not isinstance(value.get("point", ""), str):
        return "cut.point is the id of a point"
    for key, least in (("side_mm", 0.0), ("under_mm", 0.0), ("most_mm", 1.0)):
        length = value.get(key, least if key == "most_mm" else None)
        if not isinstance(length, (int, float)) or isinstance(length, bool) \
                or not math.isfinite(length) or length < least:
            return f"cut.{key} is a length of at least {least:g} mm"
    return None


def piece_key(part: dict[str, Any]) -> tuple[str, ...]:
    """What tells an entry of a plate's `parts` from the others: the part,
    and for a block cut out of it the feature and its point."""
    cut = part.get("cut")
    if cut is None:
        return (part["part"],)
    return (part["part"], cut["feature"], cut.get("point", ""))


def plate_request(params: object) -> None:
    """Raises `ValueError` with the reason unless `params` are those of an
    `export_plate`, as far as they concern the plate: `parts`, each part once
    with a `name` and its `pieces`, and `metadata`. A piece has a `center_mm`
    and is turned by `turn_deg`, in whole degrees. With a `cut`, an
    entry is a block of the part, so the part may be there for each of its
    blocks. With `supports`, true or false, an entry says whether its pieces
    get them, and then each entry does."""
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
        if "cut" in part and (refused := cut_request(part["cut"])):
            raise ValueError(f"parts[{i}].{refused}")
        if piece_key(part) in seen:
            raise ValueError(f"parts[{i}]: {part['part']!r} is there twice")
        seen.add(piece_key(part))
        if not _is_text(part.get("name")):
            raise ValueError(f"parts[{i}].name is text of at most {MAX_TEXT} characters")
        if ("supports" in part) != ("supports" in params["parts"][0]) \
                or not isinstance(part.get("supports", False), bool):
            raise ValueError(f"parts[{i}].supports is true or false, for each part or for none")
        pieces = part.get("pieces")
        if not isinstance(pieces, list) or not pieces:
            raise ValueError(f"parts[{i}].pieces is a list of pieces")
        count += len(pieces)
        for n, piece in enumerate(pieces):
            field = f"parts[{i}].pieces[{n}]"
            if not isinstance(piece, dict) or set(piece) != {"center_mm", "turn_deg"}:
                raise ValueError(f"{field} takes center_mm and turn_deg")
            _point(piece["center_mm"], f"{field}.center_mm")
            _turn(piece["turn_deg"], f"{field}.turn_deg")
    if count > MAX_PIECES:
        raise ValueError(f"a plate holds at most {MAX_PIECES} pieces")
