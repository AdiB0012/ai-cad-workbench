r"""R0 spike smoke test for ACW-13: create, query and export a part over MCP.

Starts the pinned build123d-mcp server the same way Claude does (stdio, from
mcp.json), builds a 60 x 40 x 6 mm plate with two 5 mm through holes, checks
the measured volume and size, and exports STEP and STL to out/.

Run from the repository root:

    uv run --frozen --project spike/build123d-mcp \
        python spike/build123d-mcp/smoke_test.py

Spike code only. It is never shipped and is not a pattern for the app.
"""

from __future__ import annotations

import asyncio
import json
import math
import sys
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"
CONFIG = HERE / "mcp.json"
REPO_ROOT = HERE.parent.parent

PLATE_X_MM = 60.0
PLATE_Y_MM = 40.0
PLATE_T_MM = 6.0
HOLE_D_MM = 5.0
HOLE_PITCH_MM = 40.0

PLATE_CODE = f"""
from build123d import *

plate = Box({PLATE_X_MM}, {PLATE_Y_MM}, {PLATE_T_MM})
plate -= Pos(-{HOLE_PITCH_MM / 2}, 0, 0) * Cylinder({HOLE_D_MM / 2}, {PLATE_T_MM})
plate -= Pos({HOLE_PITCH_MM / 2}, 0, 0) * Cylinder({HOLE_D_MM / 2}, {PLATE_T_MM})
show(plate, "plate")
"""

EXPECTED_VOLUME_MM3 = (
    PLATE_X_MM * PLATE_Y_MM * PLATE_T_MM
    - 2 * math.pi * (HOLE_D_MM / 2) ** 2 * PLATE_T_MM
)
REL_TOL = 1e-4  # 0.01 %, the golden-test tolerance from NF-09


def server_params() -> StdioServerParameters:
    """Read the server entry from mcp.json, so the test starts what Claude starts."""
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    entry = config["mcpServers"]["build123d"]
    return StdioServerParameters(
        command=entry["command"], args=entry["args"], cwd=str(REPO_ROOT)
    )


def text_of(result: object) -> str:
    """Join the text blocks of a tool result."""
    blocks = getattr(result, "content", [])
    return "\n".join(b.text for b in blocks if getattr(b, "type", "") == "text")


def first_json(text: str) -> dict:
    """Return the first JSON object in a tool's text output."""
    start = text.find("{")
    if start < 0:
        raise ValueError(f"no JSON object in tool output: {text[:200]!r}")
    obj, _ = json.JSONDecoder().raw_decode(text[start:])
    return obj


async def call(session: ClientSession, name: str, args: dict) -> str:
    result = await session.call_tool(name, args)
    text = text_of(result)
    # execute() reports a failed script as text, not as an MCP error.
    if result.is_error or text.lstrip().startswith("Error"):
        raise RuntimeError(f"{name} failed: {text}")
    return text


async def run() -> list[str]:
    failures: list[str] = []
    for stale in ("plate.step", "plate.stl"):
        (OUT / stale).unlink(missing_ok=True)

    async with stdio_client(server_params()) as (read, write):
        async with ClientSession(read, write) as session:
            init = await session.initialize()
            print(f"server: {init.server_info.name} {init.server_info.version}")

            tools = {t.name for t in (await session.list_tools()).tools}
            print(f"tools: {len(tools)}")
            for needed in ("execute", "measure", "validate", "export"):
                if needed not in tools:
                    failures.append(f"tool {needed!r} missing")

            # Create
            print(await call(session, "execute", {"code": PLATE_CODE}))

            # Query
            measured = first_json(
                await call(session, "measure", {"object_name": "plate"})
            )
            volume = float(measured["volume"])
            bbox = measured["bbox"]
            size_mm = [float(bbox[k]) for k in ("xsize", "ysize", "zsize")]
            faces = measured["topology"]["faces"]
            openings = measured["topology"]["through_openings"]
            hole_d_mm = [
                f["diameter"]
                for f in measured["face_inventory"]
                if f["type"] == "Cylinder"
            ]
            print(f"volume {volume:.3f} mm3 (expected {EXPECTED_VOLUME_MM3:.3f})")
            print(f"size {size_mm} mm, faces {faces}, through openings {openings}")
            if not math.isclose(volume, EXPECTED_VOLUME_MM3, rel_tol=REL_TOL):
                failures.append(f"volume {volume} != {EXPECTED_VOLUME_MM3}")
            want_mm = [PLATE_X_MM, PLATE_Y_MM, PLATE_T_MM]
            if not all(
                math.isclose(g, w, rel_tol=REL_TOL)
                for g, w in zip(size_mm, want_mm, strict=True)
            ):
                failures.append(f"size {size_mm} != {want_mm}")
            if faces != 8:  # 6 box faces + 2 hole walls
                failures.append(f"face count {faces} != 8")
            if openings != 2:
                failures.append(f"through openings {openings} != 2")
            if hole_d_mm != [HOLE_D_MM]:
                failures.append(f"hole diameters {hole_d_mm} != [{HOLE_D_MM}]")

            verdict = await call(session, "validate", {"object_name": "plate"})
            summary, _, report = verdict.partition("\n")
            print(summary)
            # Read the verdict itself. A FAIL line can still contain the word
            # PASS in its warnings, so a search of the whole text is not enough.
            passed = summary.startswith("Validity gate: PASS")
            if not passed or json.loads(report).get("passes_gate") is not True:
                failures.append(f"validate did not PASS: {summary}")

            # Export. The server's working directory is out/ (see mcp.json).
            print(
                await call(
                    session,
                    "export",
                    {"filename": "plate", "format": "step,stl", "object_name": "plate"},
                )
            )

    for name in ("plate.step", "plate.stl"):
        path = OUT / name
        if not path.is_file() or path.stat().st_size == 0:
            failures.append(f"{path.relative_to(REPO_ROOT)} not written")
        else:
            print(f"wrote {path.relative_to(REPO_ROOT)} ({path.stat().st_size} bytes)")
    return failures


def main() -> int:
    failures = asyncio.run(run())
    if failures:
        print("FAIL", *failures, sep="\n  ")
        return 1
    print("PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
