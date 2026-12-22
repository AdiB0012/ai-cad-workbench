"""The `print` field of an `export` request: how a 3MF for a slicer places
the part and what it records (F-509; architecture, "Worker API").

The core decides every number and every word: the point of the plate the
part is centred on, and the metadata the file carries, such as the target's
material and the suggested settings (AD-04). The worker only checks their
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


def print_layout(value: object) -> dict[str, Any]:
    """The checked `print` field: `plate_center_mm`, two finite numbers in
    millimetres, and `metadata`, names to text. Raises `ValueError` with the
    reason otherwise."""
    if not isinstance(value, dict) or set(value) != {"plate_center_mm", "metadata"}:
        raise ValueError("print takes plate_center_mm and metadata")
    centre = value["plate_center_mm"]
    if not isinstance(centre, list) or len(centre) != 2 or not all(
            isinstance(n, (int, float)) and not isinstance(n, bool) and math.isfinite(n)
            for n in centre):
        raise ValueError("print.plate_center_mm is two finite numbers")
    metadata = value["metadata"]
    if not isinstance(metadata, dict) or len(metadata) > MAX_ENTRIES:
        raise ValueError(f"print.metadata maps at most {MAX_ENTRIES} names to text")
    for name, text in metadata.items():
        if not _NAME.fullmatch(name):
            raise ValueError(f"print.metadata: {name!r} is not lowercase words joined by '_'")
        if not isinstance(text, str) or len(text) > MAX_TEXT or _NOT_XML.search(text):
            raise ValueError(f"print.metadata.{name} is text of at most {MAX_TEXT} characters")
    return {"plate_center_mm": [float(n) for n in centre], "metadata": dict(metadata)}
