# build123d-mcp for the R0 spike

Ticket ACW-13. Spike code only: never shipped, and not a pattern for the app.

This folder pins [build123d-mcp](https://github.com/pzfreo/build123d-mcp), an existing MCP server for build123d, and connects Claude to it. The spike parts of ACW-14 are designed through it. Findings go on the tickets, not here.

## Versions

| Item | Version | Licence |
| --- | --- | --- |
| build123d-mcp | 0.3.92 | Apache 2.0 |
| build123d | 0.13.0 | Apache 2.0 |
| OCP (cadquery-ocp-novtk) | 8.0.1.1.0 | Apache 2.0 bindings around OpenCascade (LGPL 2.1 with exception) |
| MCP Python SDK (mcp) | 2.3.0 | MIT |
| VTK, for renders | 9.7.2 | BSD |
| Python | 3.12 | PSF |
| uv, which installs and runs it | 0.11.32 | Apache 2.0 or MIT |
| Claude Code, as the MCP client | 2.1.351 | Anthropic terms |

`uv.lock` pins all 104 packages with hashes for Windows, Linux and macOS. None of them is GPL or AGPL.

uv is used here for the spike only. The Python runtime and lock tool for the app are still an open R0 decision (`docs/architecture.md`, "Open questions").

## Set up

1. Install [uv](https://docs.astral.sh/uv/getting-started/installation/).
2. From the repository root, install the locked environment. uv downloads Python 3.12 if it is missing.

   ```bash
   uv sync --frozen --project spike/build123d-mcp
   ```

3. Check that the server starts. It prints `build123d-mcp 0.3.92`.

   ```bash
   uv run --frozen --project spike/build123d-mcp build123d-mcp --version
   ```

4. Run the smoke test. It starts the server from `mcp.json`, as Claude does, then builds a 60 × 40 × 6 mm plate with two 5 mm holes. It checks volume, size, face count and validity, and exports STEP and STL to `out/`. It ends with `PASS`.

   ```bash
   uv run --frozen --project spike/build123d-mcp python spike/build123d-mcp/smoke_test.py
   ```

## Connect Claude

### Claude Code

Start Claude Code from the repository root with the server config:

```bash
claude --mcp-config spike/build123d-mcp/mcp.json
```

The tools appear as `mcp__build123d__*`. A good first prompt: "Use the build123d MCP tools to make a 60 × 40 × 6 mm plate with two 5 mm through holes 40 mm apart. Measure it, run validate, and export STEP and STL."

The same check runs headless. With built-in tools switched off, Claude can reach only the CAD server:

```bash
claude -p "Use the build123d MCP tools to make a 60 x 40 x 6 mm plate with two 5 mm through holes 40 mm apart. Measure it, run validate, and export STEP and STL as mounting_plate." --mcp-config spike/build123d-mcp/mcp.json --strict-mcp-config --tools "" --allowedTools mcp__build123d
```

### Claude Desktop

Not tested yet. Claude Desktop does not start in the repository, so the folder must be an absolute path. Add this to `claude_desktop_config.json` and restart Claude Desktop:

```json
{
  "mcpServers": {
    "build123d": {
      "command": "uv",
      "args": ["run", "--frozen", "--directory", "<repository>/spike/build123d-mcp/out", "build123d-mcp"]
    }
  }
}
```

## Where files go

The server runs in `out/`, which git ignores. It reads and writes only under its working folder and the system temp folder, so exports land in `out/`. It needs no network: the smoke test passes with networking switched off.

## Know before you use it

- `execute()` runs Python that the model writes. Its sandbox is an import allowlist and restricted builtins inside the worker process; it is not the sandbox NF-11 asks of the app. Use it on your own machine with your own prompts, and do not give it files or pages from outside.
- `execute()` reports a failed script as text, not as an MCP error. Read the result before the next step.
- `export` adds each format's extension to the file name. `export("plate.step", "step,stl")` writes `plate.step` and `plate.step.stl`. Pass the name without an extension.
- `install_skill` writes to `out/.claude/skills/`, where Claude Code does not load it. Its skills are not used in this setup.

## Change the pin

Edit the version in `pyproject.toml`, run `uv lock --project spike/build123d-mcp`, run the smoke test, and update the table above.
