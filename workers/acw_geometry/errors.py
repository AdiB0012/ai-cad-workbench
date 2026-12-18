"""The error that stops a rebuild, with a fixed tool error code (F-214).

The codes are the tool layer's (`docs/architecture.md`, "Tool layer
contract"). The worker reports where the rebuild stopped: the feature, and
the reference when one did not resolve.
"""

from __future__ import annotations

from typing import Any

# The codes a rebuild can stop with.
CODES = ("INVALID_INPUT", "REF_NOT_FOUND", "REF_AMBIGUOUS", "KERNEL_FAILED")


class RebuildError(Exception):
    """The rebuild stops at `feature` with `code`."""

    def __init__(self, code: str, feature: str, detail: str, reference: str | None = None) -> None:
        if code not in CODES:
            raise ValueError(f"unknown error code {code!r}")
        where = f"feature {feature!r}" + (f", reference {reference!r}" if reference else "")
        super().__init__(f"{code} in {where}: {detail}")
        self.code = code
        self.feature = feature
        self.reference = reference
        self.detail = detail

    def data(self) -> dict[str, Any]:
        """The JSON-RPC error's `data`: code, feature, reference and message."""
        out: dict[str, Any] = {"code": self.code, "feature": self.feature, "message": self.detail}
        if self.reference is not None:
            out["reference"] = self.reference
        return out
