#!/usr/bin/env python3
"""Prints the parts of the documents a task needs, instead of whole files.

The four documents in docs/ hold over 800,000 characters, with lines of up to
3,600, so reading one whole or grepping it fills a session with text it does
not need.

    python3 tools/spec.py F-109 AD-17       the rows of these ids, and which sections name them
    python3 tools/spec.py F-117..119        the same for a range
    python3 tools/spec.py toc [document]    every heading, with its line and its size
    python3 tools/spec.py section "Kept solids"
                                            one section, by its heading or its number, or by
                                            the place the other commands print, file:line
    python3 tools/spec.py section Viewport --with "Section view"
                                            only the paragraphs of it that hold these words
    python3 tools/spec.py find "teardrop"   which sections hold these words, with an excerpt each

A document is `pflichtenheft`, `architecture`, `appendix-a` or `appendix-b`.
Of a section over LONG characters, `section` prints how each paragraph begins,
or its headings alone, unless `--all` or `--with` is given.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterator, Optional, Sequence

DOCS = Path(__file__).resolve().parents[1] / "docs"
FILES = {
    "pflichtenheft": "pflichtenheft.md",
    "architecture": "architecture.md",
    "appendix-a": "appendix-a-tools.md",
    "appendix-b": "appendix-b-feature-graph.md",
}
# Characters a section may have before `section` prints its outline instead.
LONG = 20_000
# Characters an outline may have before the headings alone replace it.
OUTLINE = 20_000
# How much of a paragraph an outline or an excerpt shows.
SHORT = 160

ID = re.compile(r"(F|NF|D|UC|AC|AD)-(\d+)\Z")
RANGE = re.compile(r"(F|NF|D|UC|AC|AD)-(\d+)\.\.(\d+)\Z")
HEADING = re.compile(r"(#{1,6}) (.+?)\s*\Z")


@dataclass
class Section:
    """A heading with the lines up to the next heading of any level."""

    document: str
    line: int
    level: int
    title: str
    lines: list[str] = field(default_factory=list)

    @property
    def size(self) -> int:
        return sum(len(line) + 1 for line in self.lines)

    @property
    def where(self) -> str:
        return f"docs/{FILES[self.document]}:{self.line}"


def sections(document: str, text: str) -> list[Section]:
    found: list[Section] = []
    fenced = False
    for number, line in enumerate(text.splitlines(), 1):
        if line.startswith("```"):
            fenced = not fenced
        heading = None if fenced else HEADING.match(line)
        if heading:
            found.append(Section(document, number, len(heading.group(1)), heading.group(2)))
        if found:
            found[-1].lines.append(line)
    return found


def load(documents: Sequence[str] = ()) -> list[Section]:
    out: list[Section] = []
    for name in documents or FILES:
        out += sections(name, (DOCS / FILES[name]).read_text(encoding="utf-8"))
    return out


def with_children(all_sections: Sequence[Section], index: int) -> list[Section]:
    """The section at `index` with those below it."""
    top = all_sections[index]
    out = [top]
    for other in all_sections[index + 1 :]:
        if other.document != top.document or other.level <= top.level:
            break
        out.append(other)
    return out


def expand(names: Sequence[str]) -> list[str]:
    """The ids that `names` asks for, with ranges written out."""
    out: list[str] = []
    for name in names:
        span = RANGE.match(name)
        if span:
            kind, first, last = span.group(1), span.group(2), int(span.group(3))
            out += [f"{kind}-{n:0{len(first)}d}" for n in range(int(first), last + 1)]
        elif ID.match(name):
            out.append(name)
        else:
            raise SystemExit(f"{name!r} is no id such as F-109, no range such as F-117..119 and no command")
    return out


def show_ids(names: Sequence[str]) -> Iterator[str]:
    everything = load()
    for name in expand(names):
        mention = re.compile(rf"(?<![A-Z\d-]){re.escape(name)}(?!\d)")
        row: Optional[str] = None
        named: dict[str, list[str]] = {}
        for section in everything:
            hits = 0
            for line in section.lines:
                if line.startswith(f"| {name} |"):
                    row = f"{line}\n  in {section.where}, \"{section.title}\""
                elif mention.search(line):
                    hits += 1
            if hits:
                named.setdefault(section.document, []).append(f"{section.title} ({hits})")
        yield row or f"{name}: no such id in docs/"
        for document, titles in named.items():
            yield f"  named in {document}: {'; '.join(titles)}"
        yield ""


def show_toc(documents: Sequence[str]) -> Iterator[str]:
    for section in load(documents):
        if section.level == 1:
            yield f"docs/{FILES[section.document]}"
        else:
            yield f"{section.line:>6} {'  ' * (section.level - 2)}{section.title} ({section.size:,})"


def matching(everything: Sequence[Section], wanted: str) -> list[int]:
    """The sections `wanted` names: by a place such as docs/architecture.md:12,
    else by the exact heading or its number, else by a part of the heading."""
    place = re.fullmatch(r"(docs/[\w-]+\.md):(\d+)", wanted.strip())
    if place:
        before = [
            index
            for index, section in enumerate(everything)
            if f"docs/{FILES[section.document]}" == place.group(1) and section.line <= int(place.group(2))
        ]
        return before[-1:]
    want = wanted.casefold().strip().rstrip(".")
    exact, partly = [], []
    for index, section in enumerate(everything):
        title = section.title.replace("`", "").casefold()
        number = re.match(r"(\d+(?:\.\d+)*)\.? ", title)
        bare = title[number.end() :] if number else title
        if want in (title, bare) or (number and want == number.group(1)):
            exact.append(index)
        elif want in title:
            partly.append(index)
    return exact or partly


def show_section(wanted: str, documents: Sequence[str], words: Optional[str], whole: bool) -> Iterator[str]:
    everything = load(documents)
    found = matching(everything, wanted)
    if not found:
        raise SystemExit(f"no heading holds {wanted!r}: `toc` lists them, `find` searches the text")
    if len(found) > 1:
        yield f"{len(found)} headings hold {wanted!r}; print one by its place, such as `section {everything[found[0]].where}`:"
        for index in found:
            yield f"  {everything[index].where} {everything[index].title}"
        return
    parts = with_children(everything, found[0])
    size = sum(part.size for part in parts)
    yield f"{parts[0].where} ({size:,} characters)"
    if words:
        for part in parts:
            for offset, line in enumerate(part.lines):
                if words.casefold() in line.casefold():
                    yield f"\n{part.line + offset}: {line}"
    elif size > LONG and not whole:
        yield from outline(parts)
    else:
        for part in parts:
            yield from part.lines


def outline(parts: Sequence[Section]) -> Iterator[str]:
    """How each paragraph and row begins, or the headings alone where that is too long too."""
    lines = [
        f"{part.line + offset:>6} {line[:SHORT]}"
        for part in parts
        for offset, line in enumerate(part.lines)
        if line.strip() and not re.match(r"\|[ :|-]+\|\Z", line)
    ]
    if len(parts) == 1 or sum(map(len, lines)) <= OUTLINE:
        yield 'Its outline, by line. Print a part with --with "<words>", or everything with --all.'
        yield from lines
        return
    yield 'Its headings. Print one by its line, such as `section ' + parts[1].where + '`, or a part with --with "<words>".'
    for part in parts:
        yield f"{part.line:>6} {part.lines[0]} ({part.size:,})"


def excerpt(line: str, at: int, length: int) -> str:
    start = max(0, at - (SHORT - length) // 2)
    end = start + SHORT
    return ("…" if start else "") + line[start:end].strip() + ("…" if end < len(line) else "")


def show_find(words: str, documents: Sequence[str]) -> Iterator[str]:
    want = words.casefold()
    for section in load(documents):
        hits = [(offset, line) for offset, line in enumerate(section.lines) if want in line.casefold()]
        if not hits:
            continue
        offset, line = hits[0]
        yield f"docs/{FILES[section.document]}:{section.line + offset} {section.title} ({len(hits)})"
        yield f"    {excerpt(line, line.casefold().index(want), len(words))}"


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", nargs="+", help="ids, or toc, section or find with its words")
    parser.add_argument("--in", dest="document", choices=FILES, help="only this document")
    parser.add_argument("--with", dest="words", help="with section: only the paragraphs that hold these words")
    parser.add_argument("--all", action="store_true", help="with section: print a long one whole")
    args = parser.parse_args(argv)
    command, rest = args.what[0], args.what[1:]
    documents = [args.document] if args.document else []
    if command == "toc":
        unknown = [name for name in rest if name not in FILES]
        if unknown:
            parser.error(f"no document {unknown[0]!r}; there are: {', '.join(FILES)}")
        lines = show_toc(rest or documents)
    elif command in ("section", "find"):
        if not rest:
            parser.error(f"{command} needs words")
        words = " ".join(rest)
        lines = show_find(words, documents) if command == "find" else show_section(words, documents, args.words, args.all)
    else:
        lines = show_ids(args.what)
    # Windows' console encoding may lack the documents' characters.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    try:
        for line in lines:
            print(line)
        sys.stdout.flush()
    except BrokenPipeError:
        # Cut short on purpose, such as by `head`.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
    return 0


if __name__ == "__main__":
    sys.exit(main())
