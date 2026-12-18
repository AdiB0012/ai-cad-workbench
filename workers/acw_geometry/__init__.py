"""The geometry worker (architecture, "Runtime processes" and "Worker API").

It speaks JSON-RPC 2.0 over standard input and output, one length-prefixed
message at a time, and keeps no model between calls (AD-15). The kernel,
build123d on OpenCascade, loads in the background at start, so the worker
answers `health` at once and the first rebuild finds the kernel warm.
"""

__version__ = "0.1.0"
