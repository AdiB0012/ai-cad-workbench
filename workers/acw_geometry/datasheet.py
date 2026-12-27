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
field, and no error quotes it. What a reader of the page would not see is left
out, such as white letters on white paper: the page is drawn, and each letter
has to show where it stands. A word goes whole, so that no number loses a
digit. The words a scanner put behind its picture of the page stand there only
roughly: they stay when something is drawn at most of them, and so would words
hidden behind a photo.
"""

from __future__ import annotations

import itertools
import math
import struct
import unicodedata
import zlib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import numpy as np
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
# How much of 255 a colour has to differ where a letter stands, and the last
# sign that is drawn on every computer, also without its font: the Latin ones.
FAINT = 16
LATIN = 0x24F
# PDFium's word for a document that wants a password, and for letters that are
# there without being drawn.
PASSWORD = 4
NO_INK = 3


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
    # Whether they are there without being drawn, as a scanner's words are.
    bare: bool = False
    # The places in `text` of letters that do not show on the page.
    hidden: list[int] = field(default_factory=list)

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
        text = page.get_textpage()
        runs = _runs(text, _Paper(page)) if text.count_chars() else []
    except (pdfium.PdfiumError, Unreadable):
        return ""
    return "\n".join(_lines(runs))[:MAX_LETTERS]


class _Paper:
    """A page as it is shown."""

    def __init__(self, page: pdfium.PdfPage) -> None:
        # In quarter turns clockwise.
        self.turned = page.get_rotation() // 90
        # In colour: dark red on dark blue is one shade of grey.
        self.dots = _dots_of(page, grey=False)
        self.left, low, right, self.high = _shown(page.get_bbox(), self.turned)
        high, wide = self.dots.shape[:2]
        self.scale = wide / (right - self.left), high / (self.high - low)

    def shows(self, box: tuple[float, float, float, float]) -> bool:
        """Whether something is drawn in a `box` of the file."""
        left, low, right, high = _shown(box, self.turned)
        across, down = self.scale
        x0, x1 = _between((left - self.left) * across, (right - self.left) * across)
        y0, y1 = _between((self.high - high) * down, (self.high - low) * down)
        dots = self.dots[max(y0, 0):max(y1, 0), max(x0, 0):max(x1, 0)]
        if dots.size == 0:
            return False
        lightest, darkest = dots.max(axis=(0, 1)).astype(int), dots.min(axis=(0, 1))
        return bool((lightest - darkest).max() >= FAINT)


def _between(start: float, end: float) -> tuple[int, int]:
    """The dots between two places: only whole ones, so that the letter beside
    this one does not count, unless a small letter has hardly any."""
    first, last = math.ceil(start), math.floor(end)
    return (first, last) if last - first > 2 else (math.floor(start), math.ceil(end))


def _hidden(text: pdfium.PdfTextPage, i: int, letter: str, paper: _Paper) -> bool:
    """Whether a letter or a digit is in the file and not on the paper. One
    whose font the file lacks may be missing on this computer only."""
    if not letter.isalnum():
        return False
    # As wide as the room it takes in its line, since its own box can be a
    # little beside what is drawn, and as high as it is itself.
    box, room = list(text.get_charbox(i)), text.get_charbox(i, loose=True)
    lies = round(raw.FPDFText_GetCharAngle(text, i) / math.tau * 4) % 2 == 0
    along = slice(0, 4, 2) if lies else slice(1, 4, 2)
    box[along] = room[along]
    if paper.shows((box[0], box[1], box[2], box[3])):
        return False
    if ord(letter) <= LATIN:
        return True
    font = raw.FPDFTextObj_GetFont(raw.FPDFText_GetTextObject(text, i))
    return raw.FPDFFont_GetIsEmbedded(font) == 1


def _runs(text: pdfium.PdfTextPage, paper: _Paper) -> list[_Run]:
    """The letters that show on `paper`, as far as each follows the one
    before."""
    turned = paper.turned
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
            bare = raw.FPDFTextObj_GetTextRenderMode(raw.FPDFText_GetTextObject(text, i)) == NO_INK
            if run is None or bare != run.bare or not _follows(run, left, low, right, high, way):
                run = _Run(left, low, right, high, letter, way, bare)
                runs.append(run)
            else:
                run.text += (" " if space else "") + letter
                run.left, run.low = min(run.left, left), min(run.low, low)
                run.right, run.high = max(run.right, right), max(run.high, high)
            if _hidden(text, i, letter, paper):
                run.hidden.append(len(run.text) - 1)
            space = False
    for run in runs:
        run.text = unicodedata.normalize("NFC", _on_paper(run))
    return [run for run in runs if run.text]


def _on_paper(run: _Run) -> str:
    """The words of `run` that a reader sees."""
    if not run.hidden:
        return run.text
    if run.bare:
        letters = sum(letter.isalnum() for letter in run.text)
        return run.text if 2 * len(run.hidden) <= letters else ""
    words, start = [], 0
    for word in run.text.split(" "):
        end = start + len(word)
        if not any(start <= at < end for at in run.hidden):
            words.append(word)
        start = end + 1
    # A dash between hidden words says nothing by itself.
    return " ".join(words) if any(map(str.isalnum, "".join(words))) else ""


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
        shades = _dots_of(document[number - 1], grey=True)[:, :, 0]
    except pdfium.PdfiumError:
        raise Unreadable("the page cannot be drawn") from None
    high, wide = shades.shape
    rows = b"".join(b"\0" + shades[y].tobytes() for y in range(high))
    head = struct.pack(">IIBBBBB", wide, high, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + b"".join(
        struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
        for kind, body in ((b"IHDR", head), (b"IDAT", zlib.compress(rows)), (b"IEND", b"")))


def _dots_of(page: pdfium.PdfPage, grey: bool) -> np.ndarray:
    """The page as it is shown: its rows of dots, with each colour's part of
    255 or the one shade of grey."""
    size = max(page.get_size())
    if not size > 0:
        raise Unreadable("the page has no size")
    dots = page.render(scale=PICTURE_DOTS / size, grayscale=grey).to_numpy()
    return dots.reshape(*dots.shape[:2], -1)
