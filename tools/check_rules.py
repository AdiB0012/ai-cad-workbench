#!/usr/bin/env python3
"""Checks the instructions for agents (CLAUDE.md §2): CLAUDE.md, the rules in
.claude/rules/ and the skills in .claude/skills/.

CLAUDE.md loads into every session, and a rules file with the files it
covers, so each line there costs every session that loads it. They also name
paths, headings and requirement ids that can move. This fails on:

1. a file over its budget;
2. a rules file without `paths:`, which would load into every session, or
   with a pattern that matches no file;
3. a skill without a name, or a description that says when to use it;
4. a path in backticks that does not exist;
5. a heading of a document that is named but not there, as in
   `docs/architecture.md`, "Tests";
6. a requirement or decision id that the documents do not have;
7. a citation such as `CLAUDE.md §2`, anywhere in the repository, of a
   section that CLAUDE.md does not have;
8. a memory.md, or a change table in the documents: notes belong on the
   ticket, and git keeps the history (CLAUDE.md §2).

    python3 tools/check_rules.py
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path
from typing import Iterator, Optional

import spec

ROOT = Path(__file__).resolve().parents[1]
# Lines and characters, so that a budget cannot be met by joining lines.
CLAUDE_MD = (120, 10_000)
RULE = (50, 3_000)
SKILL = (120, 9_000)

# The start of a token in backticks that is read as a path of the repository.
PATHS = (".claude/", ".github/", "crates/", "docs/", "eval/", "golden/", "schemas/", "spike/", "tools/", "ui/", "workers/")
# What a run makes, so it need not be there.
MADE = ("ui/dist/", "ui/node_modules/", "tools/__pycache__/")


def tracked(root: Path) -> list[str]:
    """The repository's files, those not committed yet included."""
    out = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    ).stdout
    return [f for f in out.splitlines() if (root / f).is_file()]


def front_matter(text: str) -> Optional[dict[str, list[str]]]:
    """The keys of a file's front matter with their values: the forms the
    rules and skills here use, `key: value`, `key: >-` and a list."""
    lines = text.splitlines()
    if not lines or lines[0] != "---" or "---" not in lines[1:]:
        return None
    out: dict[str, list[str]] = {}
    key = ""
    for line in lines[1 : lines.index("---", 1)]:
        found = re.match(r"([\w-]+):\s*(.*)", line)
        if found:
            key = found.group(1)
            out[key] = [found.group(2)] if found.group(2) not in ("", ">-", ">") else []
        elif key and line.strip():
            out[key].append(re.sub(r"^\s*(?:- )?", "", line).strip("\"' "))
    return out


def pattern(glob: str) -> re.Pattern[str]:
    """A `paths:` pattern: `**/` is any number of folders, `*` a part of a name."""
    out = re.escape(glob).replace(r"\*\*/", "(?:.*/)?").replace(r"\*\*", ".*").replace(r"\*", "[^/]*")
    return re.compile(out + r"\Z")


def over(label: str, text: str, budget: tuple[int, int]) -> Iterator[str]:
    lines, characters = len(text.splitlines()), len(text)
    if lines > budget[0] or characters > budget[1]:
        yield (
            f"{label} has {lines} lines and {characters} characters; its budget is {budget[0]} lines and "
            f"{budget[1]} characters. Make room before you add (CLAUDE.md §2)"
        )


def names(label: str, text: str, root: Path, files: list[str], headings: dict[str, set[str]], ids: set[str]) -> Iterator[str]:
    """What `text` names that is not there."""
    for token in dict.fromkeys(re.findall(r"`([^`\n]+)`", text)):
        path = token.split(" ")[0]
        if not path.startswith(PATHS) or path.startswith(MADE):
            continue
        if any(c in path for c in "*<{"):
            continue
        if not (root / path).exists():
            yield f"{label} names `{path}`, which does not exist"
    for document, title in re.findall(r"`(docs/[\w-]+\.md)`, \"([^\"]+)\"", text):
        if document in headings and title not in headings[document]:
            yield f"{label} names the heading \"{title}\" of {document}, which is not there"
    for found in dict.fromkeys(re.findall(r"\b(?:F|NF|AC|AD|UC|D)-\d{2,3}\b", text)):
        if found not in ids:
            yield f"{label} names {found}, which no document defines"


def check(root: Path = ROOT) -> list[str]:
    files = tracked(root)
    problems: list[str] = []
    headings: dict[str, set[str]] = {}
    ids: set[str] = set()
    for name, file in spec.FILES.items():
        text = (root / "docs" / file).read_text(encoding="utf-8")
        titles = {section.title for section in spec.sections(name, text)}
        headings[f"docs/{file}"] = titles | {re.sub(r"^\d+(?:\.\d+)*\.? ", "", title) for title in titles}
        ids |= set(re.findall(r"^\| ((?:F|NF|D|UC|AC|AD)-\d+) \|", text, re.MULTILINE))
        if re.search(r"^#+ Changes in version", text, re.MULTILINE):
            problems.append(f"docs/{file} has a change table: git keeps the history of a document (CLAUDE.md §2)")
    if "memory.md" in files:
        problems.append("memory.md is back: its notes belong on the ticket (CLAUDE.md §2)")

    claude = (root / "CLAUDE.md").read_text(encoding="utf-8")
    problems += over("CLAUDE.md", claude, CLAUDE_MD)
    problems += names("CLAUDE.md", claude, root, files, headings, ids)
    for file in files:
        rule = re.fullmatch(r"\.claude/rules/.+\.md", file)
        skill = re.fullmatch(r"\.claude/skills/([^/]+)/SKILL\.md", file)
        if not rule and not skill:
            continue
        text = (root / file).read_text(encoding="utf-8")
        head = front_matter(text) or {}
        problems += over(file, text, RULE if rule else SKILL)
        problems += names(file, text, root, files, headings, ids)
        if skill:
            if head.get("name") != [skill.group(1)]:
                problems.append(f"{file} needs `name: {skill.group(1)}` in its front matter")
            if "Use " not in " ".join(head.get("description", [])):
                problems.append(f"{file} needs a description that says when to use it (\"Use when ...\")")
            continue
        if not head.get("paths"):
            problems.append(f"{file} has no `paths:`, so it would load into every session")
        for glob in head.get("paths", []):
            if not any(pattern(glob).match(f) for f in files):
                problems.append(f"{file}: its pattern {glob!r} matches no file")

    numbers = set(re.findall(r"^## (\d+)\. ", claude, re.MULTILINE))
    for file in files:
        if Path(file).suffix not in (".md", ".py", ".rs", ".ts", ".svelte", ".yml", ".toml", ".json"):
            continue
        for number in set(re.findall(r"CLAUDE\.md`? ?§ ?(\d+)", (root / file).read_text(encoding="utf-8", errors="replace"))):
            if number not in numbers:
                problems.append(f"{file} cites CLAUDE.md §{number}, which is not there")
    return problems


def main() -> int:
    problems = check()
    for problem in problems:
        print(f"- {problem}")
    if not problems:
        print("The instructions for agents are within their budgets, and what they name is there.")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
