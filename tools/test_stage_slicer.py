"""Tests of tools/stage_slicer.py, with a small file in place of the slicer.
They download nothing."""

from __future__ import annotations

import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import stage_slicer

# What unpacks as the release does: a program that writes `squashfs-root`.
RELEASE = b"""#!/bin/sh
[ "$1" = --appimage-extract ] || exit 1
mkdir squashfs-root && echo '#!/bin/sh' > squashfs-root/AppRun
"""


class Stage(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.out = self.dir / "slicer"
        release = self.dir / "release.AppImage"
        release.write_bytes(RELEASE)
        for name, value in (("URL", release.as_uri()), ("SHA256", hashlib.sha256(RELEASE).hexdigest())):
            patch = mock.patch.object(stage_slicer, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    @unittest.skipUnless(stage_slicer.supported(), "the release runs on 64-bit Linux alone")
    def test_it_unpacks_the_release_once(self) -> None:
        program = stage_slicer.stage(self.out)
        self.assertEqual(program, self.out / "app" / "orca-slicer")
        self.assertEqual(program.resolve().name, "AppRun")
        self.assertFalse((self.out / "slicer.AppImage").exists())
        with mock.patch.object(stage_slicer, "fetch", side_effect=AssertionError("downloaded again")):
            self.assertEqual(stage_slicer.stage(self.out), program)
        # Another pinned release takes its place.
        (self.out / "app" / stage_slicer.STAMP).write_text("of another release", encoding="utf-8")
        (self.out / "app" / "old").touch()
        stage_slicer.stage(self.out)
        self.assertFalse((self.out / "app" / "old").exists())

    def test_a_file_with_another_hash_is_never_run(self) -> None:
        got = self.dir / "got"
        with self.assertRaisesRegex(SystemExit, "does not match the pinned"):
            stage_slicer.fetch(stage_slicer.URL, "0" * 64, got)
        self.assertFalse(got.exists())


if __name__ == "__main__":
    unittest.main()
