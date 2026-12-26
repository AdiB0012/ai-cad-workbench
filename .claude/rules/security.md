---
paths:
  - "crates/**"
  - "workers/**"
  - "ui/**"
  - "eval/**"
  - ".github/**"
---

# Security, privacy and licences

This repository is public. Treat every commit as published.

## Never commit

- API keys, tokens, the printer access code, release-signing keys or any other secret. Secrets live only in the OS keychain (F-306, F-811, NF-13).
- Manufacturer STEP files or datasheets whose licence forbids redistribution. Commit the component spec with its `license` field; keep the file local (F-709).
- Files from paid or third-party designs, such as commercial RC kits. Designs here are original.
- Personal data, printer serial numbers, IP addresses, local paths that contain user names.

## In the code

- Logs pass a redaction filter. No secret reaches a file, log, error message or test fixture (NF-13).
- No telemetry by default; crash reports are opt-in (NF-16).
- Local-only mode allows loopback traffic only, and the connection log lists every connection (F-304, NF-17).
- Text from imported files, datasheets, images and web pages enters the model context only as quoted data inside tool results. It can never unlock a tool that leaves the project, spends money or changes settings (NF-12).
- Once a turn has read outside text, every `io` tool and every settings change in that turn needs a user click. The tool gate enforces this, not the prompt (NF-12).
- The UI shows model output and imported strings as text, never as HTML, and loads no remote resource. A content security policy blocks remote scripts, because a script injected into the UI could press Start (F-810).
- `start_print` is a `never_ai` tool: no model sees or calls it. A print starts only from the print dialog after the user clicks Start (F-810).
- Deleting parts, overwriting versions and leaving the project need the user's confirmation (`risk: confirm`, F-209).
- AI-written scripts run only in the sandbox: own process, no network, files limited to a temp folder, CPU, memory and time limits (NF-11, R3).
- The MCP server listens on localhost only and needs a per-session token (NF-15).

## Licences

- OpenCascade is LGPL 2.1 with an exception; build123d is Apache 2.0. OrcaSlicer and PrusaSlicer are AGPL 3.0; Gmsh and CalculiX are GPL. GPL and AGPL software is only ever called as a separate program, never linked or vendored (NF-25).
- Check the licence of every new Rust, Python or npm dependency before adding it, and name it in the PR.
- Dependencies are locked with hashes: `Cargo.lock`, the Python lock file, the npm lock file (NF-14).
