"""Tests of tools/check_rules.py, on a small repository of their own."""

from __future__ import annotations

import subprocess
import tempfile
import unittest
from pathlib import Path

import check_rules
import spec

CLAUDE = """# Rules

- Read `docs/architecture.md`, "Tests", for F-100.

## 0. Where the truth lives

## 2. Changing these rules
"""
RULE = """---
paths:
  - "crates/**"
---

# Rust

- A crate lives in `crates/`.
"""
SKILL = """---
name: ticket
description: >-
  Take a ticket to the merge.
  Use when a ticket is started.
---

# A ticket
"""


class Repository(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        for file in spec.FILES.values():
            self.write(f"docs/{file}", "# Document\n\n## Tests\n\n| F-100 | A project is a folder. |\n")
        self.write("CLAUDE.md", CLAUDE)
        self.write(".claude/rules/rust.md", RULE)
        self.write(".claude/skills/ticket/SKILL.md", SKILL)
        self.write("crates/acw-core/src/lib.rs", "// CLAUDE.md §2\n")

    def write(self, path: str, text: str) -> None:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def problems(self) -> list[str]:
        return check_rules.check(self.root)

    def only(self, *words: str) -> None:
        problems = self.problems()
        self.assertEqual(len(problems), 1, problems)
        for word in words:
            self.assertIn(word, problems[0])

    def test_a_repository_in_order_has_no_problem(self) -> None:
        self.assertEqual(self.problems(), [])

    def test_a_file_over_its_budget(self) -> None:
        self.write("CLAUDE.md", CLAUDE + "- one more line\n" * check_rules.CLAUDE_MD[0])
        self.only("CLAUDE.md has", "its budget is")

    def test_long_lines_do_not_get_round_the_budget(self) -> None:
        self.write(".claude/rules/rust.md", RULE + "x" * check_rules.RULE[1])
        self.only(".claude/rules/rust.md has")

    def test_a_rule_that_would_load_into_every_session(self) -> None:
        self.write(".claude/rules/rust.md", "# Rust\n")
        self.only("no `paths:`")

    def test_a_pattern_that_matches_no_file(self) -> None:
        self.write(".claude/rules/rust.md", RULE.replace("crates/**", "crate/**"))
        self.only("'crate/**' matches no file")

    def test_a_skill_that_does_not_say_when(self) -> None:
        self.write(".claude/skills/ticket/SKILL.md", SKILL.replace("Use when a ticket is started.", ""))
        self.only("says when to use it")

    def test_a_path_a_heading_or_an_id_that_is_not_there(self) -> None:
        for old, new, word in (
            ("`docs/architecture.md`", "`docs/layout.md`", "`docs/layout.md`, which does not exist"),
            ('"Tests"', '"Testing"', 'the heading "Testing"'),
            ("F-100", "F-999", "F-999, which no document defines"),
        ):
            self.write("CLAUDE.md", CLAUDE.replace(old, new))
            self.only(word)

    def test_a_citation_of_a_section_that_is_not_there(self) -> None:
        # In two pieces, since the check reads this file too.
        self.write("crates/acw-core/src/lib.rs", "// CLAUDE.md " + "§7\n")
        self.only("cites CLAUDE.md " + "§7")

    def test_notes_and_change_tables_do_not_come_back(self) -> None:
        self.write("memory.md", "# Memory\n")
        self.only("memory.md is back")
        (self.root / "memory.md").unlink()
        self.write("docs/architecture.md", "# Document\n\n## Tests\n\n### Changes in version 0.9\n\n| F-100 | x |\n")
        self.only("docs/architecture.md has a change table")


class ThisRepository(unittest.TestCase):
    def test_its_instructions_are_in_order(self) -> None:
        self.assertEqual(check_rules.check(), [])


if __name__ == "__main__":
    unittest.main()
