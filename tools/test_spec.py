"""Tests of tools/spec.py, on small documents and on the real ones."""

from __future__ import annotations

import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import spec

PFLICHTENHEFT = """# Spec

## 4. Requirements

### 4.1 Modeling

| ID | Requirement |
| --- | --- |
| F-10 | A project is a folder. |
| F-11 | Undo, also after F-10. |
| NF-10 | It is fast. |
"""
ARCHITECTURE = """# Architecture

## Data

### Rules

- A folder holds the parts (F-10, NF-10).
- F-101 is another id.

```
## Not a heading
```

## Tests

### Rules

What a test may do.
"""


REAL_DOCS = spec.DOCS


def run(*argv: str) -> str:
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        spec.main(argv)
    return out.getvalue()


class Lookup(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        for name in spec.FILES:
            text = {"pflichtenheft": PFLICHTENHEFT, "architecture": ARCHITECTURE}.get(name, "# Appendix\n")
            (Path(folder.name) / spec.FILES[name]).write_text(text, encoding="utf-8")
        patch = mock.patch.object(spec, "DOCS", Path(folder.name))
        patch.start()
        self.addCleanup(patch.stop)

    def test_an_id_gives_its_row_and_where_it_is_named(self) -> None:
        out = run("F-10")
        self.assertIn("| F-10 | A project is a folder. |", out)
        self.assertIn('docs/pflichtenheft.md:5, "4.1 Modeling"', out)
        self.assertIn("named in architecture: Rules (1)", out)
        # Neither the row of NF-10 nor F-101 is about F-10.
        self.assertNotIn("It is fast", out)

    def test_a_range_gives_each_id(self) -> None:
        out = run("F-10..12")
        self.assertIn("A project is a folder", out)
        self.assertIn("Undo", out)
        self.assertIn("F-12: no such id", out)

    def test_a_section_goes_by_number_heading_or_place(self) -> None:
        for wanted in ("4.1", "Modeling", "docs/pflichtenheft.md:5"):
            self.assertIn("### 4.1 Modeling", run("section", wanted), wanted)

    def test_a_section_brings_those_below_it(self) -> None:
        out = run("section", "Data")
        self.assertIn("A folder holds the parts", out)
        self.assertIn("## Not a heading", out)
        self.assertNotIn("What a test may do", out)

    def test_two_headings_alike_are_listed_with_their_places(self) -> None:
        out = run("section", "Rules")
        self.assertIn("docs/architecture.md:5", out)
        self.assertIn("docs/architecture.md:16", out)
        self.assertIn("What a test may do", run("section", "docs/architecture.md:16"))

    def test_a_long_section_shows_its_outline(self) -> None:
        with mock.patch.object(spec, "LONG", 10):
            self.assertIn("Its outline", run("section", "Data"))
            self.assertNotIn("Its outline", run("section", "Data", "--all"))
            some = run("section", "Data", "--with", "another ID")
        self.assertIn("8: - F-101 is another id.", some)
        self.assertNotIn("A folder holds", some)

    def test_a_section_with_a_long_outline_shows_its_headings(self) -> None:
        with mock.patch.object(spec, "LONG", 60), mock.patch.object(spec, "OUTLINE", 60):
            out = run("section", "Data")
        self.assertIn("Its headings", out)
        self.assertRegex(out, r"5 ### Rules \(\d+\)")
        self.assertNotIn("F-101", out)
        self.assertIn("section docs/architecture.md:5", out)

    def test_no_section_of_the_real_documents_floods_a_session(self) -> None:
        with mock.patch.object(spec, "DOCS", REAL_DOCS):
            everything = spec.load()
            for section in everything:
                size = len(run("section", section.where))
                self.assertLess(size, 1.6 * spec.LONG, section.where)

    def test_find_names_the_sections_with_an_excerpt(self) -> None:
        out = run("find", "FOLDER")
        self.assertIn("docs/pflichtenheft.md:9 4.1 Modeling (1)", out)
        self.assertIn("docs/architecture.md:7 Rules (1)", out)

    def test_what_is_not_there_says_so(self) -> None:
        for argv in (("section", "nothing"), ("F-1x",)):
            with self.assertRaises(SystemExit):
                run(*argv)


class RealDocuments(unittest.TestCase):
    def test_every_document_is_read(self) -> None:
        documents = {section.document for section in spec.load()}
        self.assertEqual(documents, set(spec.FILES))
        self.assertIn("| F-100 |", run("F-100"))
        self.assertIn("| AD-01 |", run("AD-01"))


if __name__ == "__main__":
    unittest.main()
