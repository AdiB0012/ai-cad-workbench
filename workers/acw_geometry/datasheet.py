"""A maker's datasheet, page by page, for the assistant that points at a
component's values in it (F-403; architecture, "A component from its files").

A PDF says where each run of letters stands and not what belongs together. A
table read in the order of the file often gives all its names first and then
all its numbers. So the runs are put back into lines by where they stand on
the page, with a wide gap between columns.

Many a maker has the dimensions in a drawing, whose numbers are lines or a
picture and no text. A page can therefore be asked for as a picture too, for
a model that reads images.

What a page says is outside text (NF-12): it goes back as the value of a
field, with every sign taken out that a reader of the page would not see. No
error quotes it.
"""

from __future__ import annotations

import itertools
import math
import struct
import unicodedata
import zlib
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pypdfium2 as pdfium
from pypdfium2 import raw

from acw_geometry.imported import Unreadable, bytes_of
from acw_geometry.mesh import write_file

PDF = "pdf"

# The most pages that are read, and the most letters of one page. A motor's
# datasheet has 1 to 10 pages.
MAX_PAGES = 200
MAX_LETTERS = 20_000
# How many dots the longer side of a page's picture gets: what the models take
# without making it smaller.
PICTURE_DOTS = 1568
# The widest gap within a word, and between two words of one column, as a share
# of the height of a line.
SAME_WORD = 0.15
WORD_GAP = 1.0
# PDFium's word for a document that wants a password.
PASSWORD = 4


@dataclass
class _Run:
    """Letters that stand together, where they stand on the page as it is
    shown."""

    left: float
    low: float
    right: float
    high: float
    text: str
    # Which way the letters go, in quarter turns from left to right.
    way: int

    @property
    def tall(self) -> float:
        return self.high - self.low if self.way % 2 == 0 else self.right - self.left

    @property
    def middle(self) -> float:
        return (self.low + self.high) / 2


def pages(file: str) -> dict[str, Any]:
    """How many pages the PDF named `file` has, and the text of each of the
    first `MAX_PAGES`."""
    document = _opened(file)
    try:
        count = len(document)
        return {"page_count": count,
                "pages": [_text(document, i) for i in range(min(count, MAX_PAGES))]}
    finally:
        document.close()


def drawn(file: str, numbers: list[int], folder: Path) -> list[str]:
    """The pages with these `numbers`, the first being 1, as PNG files in
    `folder`; their handles."""
    document = _opened(file)
    try:
        return [write_file(_picture(document, number), folder, ".png") for number in numbers]
    finally:
        document.close()


def _opened(file: str) -> pdfium.PdfDocument:
    data = bytes_of(file, (PDF,))
    try:
        return pdfium.PdfDocument(data)
    except pdfium.PdfiumError as err:
        if err.err_code == PASSWORD:
            raise Unreadable("the PDF wants a password", "locked") from None
        raise Unreadable("it is no PDF, or it is broken") from None


# ---- The text ----------------------------------------------------------------


def _text(document: pdfium.PdfDocument, index: int) -> str:
    """The lines of a page. One that cannot be read has none, and the rest of
    the document is read all the same."""
    try:
        page = document[index]
        runs = _runs(page.get_textpage(), page.get_rotation() // 90)
    except pdfium.PdfiumError:
        return ""
    return "\n".join(_lines(runs))[:MAX_LETTERS]


def _runs(text: pdfium.PdfTextPage, turned: int) -> list[_Run]:
    """The letters of a page that is shown `turned`, in quarter turns
    clockwise, as far as each follows the one before."""
    runs: list[_Run] = []
    run: _Run | None = None
    space = False
    for i in range(min(text.count_chars(), MAX_LETTERS)):
        code = raw.FPDFText_GetUnicode(text, i)
        letter = chr(code) if code < 0x110000 else ""
        if letter in "\r\n":
            run = None
        elif letter.isspace():
            space = True
        elif _seen(letter):
            box = text.get_charbox(i, loose=True)
            # PDFium's angle turns clockwise, as the page does.
            way = (-round(raw.FPDFText_GetCharAngle(text, i) / math.tau * 4) - turned) % 4
            left, low, right, high = _shown(box, turned)
            if run is None or not _follows(run, left, low, right, high, way):
                run = _Run(left, low, right, high, letter, way)
                runs.append(run)
            else:
                run.text += (" " if space else "") + letter
                run.left, run.low = min(run.left, left), min(run.low, low)
                run.right, run.high = max(run.right, right), max(run.high, high)
            space = False
    for run in runs:
        run.text = unicodedata.normalize("NFC", run.text)
    return runs


def _shown(box: tuple[float, float, float, float], turned: int) -> tuple[float, ...]:
    """A box of the file where it stands on the page as it is shown."""
    left, low, right, high = box
    return ((left, low, right, high), (low, -right, high, -left),
            (-right, -high, -left, -low), (-high, left, -low, right))[turned % 4]


def _follows(run: _Run, left: float, low: float, right: float, high: float, way: int) -> bool:
    """Whether a letter goes on where `run` ends. A power does not, nor does
    the next column of a table."""
    if way != run.way:
        return False
    across, along = ((low + high) / 2 - run.middle, (left - run.right, right - run.right))
    if way == 2:
        along = run.left - right, run.left - left
    elif way % 2:
        across = (left + right - run.left - run.right) / 2
        along = ((low - run.high, high - run.high) if way == 1
                 else (run.low - high, run.low - low))
    tall = run.tall or 1.0
    return (abs(across) < 0.2 * tall and along[0] < WORD_GAP * tall
            and along[1] > -0.5 * tall)


def _seen(letter: str) -> bool:
    """Whether a reader sees `letter`. Control and format signs, such as those
    that turn the direction, and signs no font has are not seen."""
    return unicodedata.category(letter) not in ("Cc", "Cf", "Cn", "Co", "Cs")


def _lines(runs: list[_Run]) -> list[str]:
    """The runs as lines from the top down, each from left to right. A
    dimension that stands on its side in a drawing has a line of its own."""
    lines: list[list[_Run]] = []
    for run in sorted((r for r in runs if r.way == 0), key=lambda r: (-r.middle, r.left)):
        # On the line above when the middle of either lies within the other.
        # A small sign, such as a power, goes with the letters beside it.
        for line in reversed(lines[-3:]):
            first = max(line, key=lambda r: r.tall)
            if (first.low <= run.middle <= first.high or run.low <= first.middle <= run.high) \
                    and not any(_over(run, other) for other in line):
                line.append(run)
                break
        else:
            lines.append([run])
    said = []
    for line in lines:
        line.sort(key=lambda r: r.left)
        text = line[0].text
        for before, run in itertools.pairwise(line):
            gap, tall = run.left - before.right, max(before.tall, run.tall)
            text += ("   " if gap > WORD_GAP * tall else " " if gap > SAME_WORD * tall
                     else "") + run.text
        said.append(text)
    return said + [r.text for r in runs if r.way != 0]


def _over(a: _Run, b: _Run) -> bool:
    """Whether one stands on the other, rather than beside it."""
    return min(a.right, b.right) - max(a.left, b.left) > 0.5 * min(a.right - a.left,
                                                                   b.right - b.left)


# ---- The pictures ------------------------------------------------------------


def _picture(document: pdfium.PdfDocument, number: int) -> bytes:
    """A page in shades of grey, as a PNG file."""
    if number > len(document):
        raise Unreadable("the PDF has no such page", "missing")
    try:
        page = document[number - 1]
        size = max(page.get_size())
        if not size > 0:
            raise Unreadable("the page has no size")
        shades = page.render(scale=PICTURE_DOTS / size, grayscale=True).to_numpy()
    except pdfium.PdfiumError:
        raise Unreadable("the page cannot be drawn") from None
    high, wide = shades.shape[:2]
    rows = b"".join(b"\0" + shades[y].tobytes() for y in range(high))
    head = struct.pack(">IIBBBBB", wide, high, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + b"".join(
        struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
        for kind, body in ((b"IHDR", head), (b"IDAT", zlib.compress(rows)), (b"IEND", b"")))
