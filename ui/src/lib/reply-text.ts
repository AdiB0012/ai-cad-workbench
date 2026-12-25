// What the chat shows of a reply (F-200). Models write bold text, lists,
// headings and code with the signs of Markdown, also when they are asked for
// plain text. This finds those four, and rules between sections, and gives
// back pieces of text with a style each, which `ReplyText.svelte` puts into
// elements of its own. Everything else stays the text the model wrote: HTML,
// links and pictures show as they are written and load nothing (F-810).
//
// A sign counts only where it can be nothing else, since a reply of this app
// is full of sizes and names: `60*40*5 mm`, `a**2`, `motor_mount` and a line
// that starts with `+ 5` stay as they are.

/** Text in one style. `code` is a name or an expression, as written. */
export interface Span {
  text: string;
  bold?: true;
  italic?: true;
  code?: true;
}

export interface ListItem {
  /** The number the model wrote, in a numbered list. */
  number?: number;
  spans: Span[];
  /** The lists below this item. */
  lists: List[];
}

export interface List {
  ordered: boolean;
  items: ListItem[];
}

export type Block =
  /** `joined`: the paragraph goes on from the block before, so no gap shows. */
  | { kind: 'text'; spans: Span[]; joined: boolean }
  | { kind: 'heading'; level: number; spans: Span[] }
  | { kind: 'list'; list: List }
  | { kind: 'code'; pieces: string[] }
  | { kind: 'rule' };

/** A block ends at the first line break after this many characters. */
const BLOCK_CHARS = 400;

/** Lists inside lists, at most: an item further in stands at this depth. */
const MAX_DEPTH = 6;

// Each of these is tried on one line, without the blanks at its end.
const FENCE = /^[ \t]*(`{3,}(?!`)|~{3,}(?!~))[^`]*$/;
const RULE = /^ {0,3}(?:(?:-[ \t]*){3,}|(?:\*[ \t]*){3,}|(?:_[ \t]*){3,})$/;
const HEADING = /^ {0,3}(#{1,6})[ \t]+(\S.*)$/s;
/** `+` starts no item: it reads as a sum. */
const ITEM = /^([ \t]*)(?:[-*]|(\d{1,9})[.)])(?:[ \t]+(\S.*))?$/s;

/** While a reply streams, a last line of such signs alone waits for what comes behind them. */
const HELD = /^[ \t]*(?:-+|\*+|_+|#{1,6}|`{1,2}|~{1,2})$/;

/** Stars right behind one of these are a product or a power, not the start of bold text. */
const FACTOR = /[\p{Script=Latin}\p{Script=Greek}\p{Script=Cyrillic}\p{N})\]]/u;
/** And with one of these behind them they do not end it either: `2**3`, `(a + b)*(c + d)`. */
const TIMES = /[\p{N}(]/u;
/** Behind one of these stands no end of bold text: `exports/*.stl`, `(*.3mf)`. */
const OPENING = /[([{/\\]/;
/** Behind a single star, these make it a star: `*.stl`, `(*)`. */
const ENDING = /[.,;:!?)\]}]/;
const LETTER = /[\p{L}\p{N}]/u;
const BLANK = /\s/;

/**
 * Cuts a text into pieces that show one below the other, each with the line
 * break it ends at, so together they read as the text does.
 *
 * NF-05: the browser lays a piece out again when its text changes. With the
 * whole text in one piece, each part that streams in lays all of it out.
 * A cut depends only on the text before it, so while the text grows only its
 * last piece changes. The last piece may be empty, after a final line break.
 */
export function textBlocks(text: string): string[] {
  const blocks: string[] = [];
  let from = 0;
  for (;;) {
    const at = text.indexOf('\n', from + BLOCK_CHARS);
    if (at < 0) break;
    blocks.push(text.slice(from, at + 1));
    from = at + 1;
  }
  blocks.push(text.slice(from));
  return blocks;
}

/**
 * The text of a paragraph, a heading or an item in its styles, without the
 * signs. A sign that nothing closes is text. In an `open` text, whose end is
 * still to come, it counts up to the end, and a sign at the very end waits.
 */
export function spansOf(text: string, open = false): Span[] {
  const spans: Span[] = [];
  /** The places in `spans` of the signs that nothing has closed yet: each holds its sign as text until then. */
  let bold: number | null = null;
  let italic: number | null = null;
  /** The lengths of the backtick runs that no run further on closes, so each is looked for once. */
  const unclosed = new Set<number>();

  const style = (from: number, as: 'bold' | 'italic') => {
    spans[from]!.text = '';
    for (const span of spans.slice(from + 1)) span[as] = true;
  };
  const closing = (length: number, from: number): number => {
    if (unclosed.has(length)) return -1;
    const runs = /`+/g;
    runs.lastIndex = from;
    for (let run = runs.exec(text); run; run = runs.exec(text)) if (run[0].length === length) return run.index;
    unclosed.add(length);
    return -1;
  };

  const signs = /\\[*_`]?|`+|\*+/g;
  let at = 0;
  /** Behind the last backslash of a path. */
  let path = -1;
  for (let found = signs.exec(text); found; found = signs.exec(text)) {
    const [sign] = found;
    const start = found.index;
    const end = start + sign.length;
    spans.push({ text: text.slice(at, start) });
    at = end;

    if (sign[0] === '\\') {
      // A backslash says that a sign is text. In a path, such as
      // `C:\parts\_old`, it is text itself.
      if (path >= 0 && BLANK.test(text.slice(path, start))) path = -1;
      const inPath = sign.length === 1 || text[start - 1] === ':' || path >= 0;
      if (inPath) path = end;
      spans.push({ text: inPath ? sign : sign.slice(1) });
      continue;
    }

    if (sign[0] === '`') {
      const close = closing(sign.length, end);
      if (close < 0 && !open) {
        spans.push({ text: sign });
        continue;
      }
      const code = text.slice(end, close < 0 ? undefined : close);
      // Blanks on both sides only keep a backtick of the code from the sign.
      const padded = code.startsWith(' ') && code.endsWith(' ') && code.trim() !== '';
      spans.push({ text: padded ? code.slice(1, -1) : code, code: true });
      at = close < 0 ? text.length : close + sign.length;
      signs.lastIndex = at;
      continue;
    }

    const before = text[start - 1] ?? ' ';
    const after = text[end] ?? ' ';
    let left = sign.length;
    const product = left > 3 || (FACTOR.test(before) && TIMES.test(after));
    if (!product && !BLANK.test(before) && !OPENING.test(before)) {
      if (left >= 2 && bold !== null) {
        style(bold, 'bold');
        bold = null;
        left -= 2;
      }
      if (left % 2 === 1 && italic !== null && !LETTER.test(after)) {
        style(italic, 'italic');
        italic = null;
        left -= 1;
      }
    }
    if (!product && left === sign.length && !BLANK.test(after) && !FACTOR.test(before) && !(left === 1 && ENDING.test(after))) {
      // The sign nearest to the one that closes it counts; one before it is text.
      if (left >= 2) bold = spans.push({ text: '**' }) - 1;
      if (left % 2 === 1) italic = spans.push({ text: '*' }) - 1;
      left = 0;
    }
    if (left > 0 && !(open && end === text.length)) spans.push({ text: '*'.repeat(left) });
  }
  spans.push({ text: text.slice(at) });
  if (open && bold !== null) style(bold, 'bold');
  if (open && italic !== null) style(italic, 'italic');

  const shown: Span[] = [];
  for (const span of spans) {
    if (span.text === '') continue;
    const last = shown.at(-1);
    if (last && last.bold === span.bold && last.italic === span.italic && last.code === span.code) last.text += span.text;
    else shown.push(span);
  }
  return shown;
}

/** The line at `at`, without the blanks at its end, and where the next one starts. */
function lineAt(text: string, at: number): { line: string; next: number } {
  const end = text.indexOf('\n', at);
  return end < 0 ? { line: text.slice(at).trimEnd(), next: text.length } : { line: text.slice(at, end).trimEnd(), next: end + 1 };
}

/** Whether the line starts something other than a paragraph. */
const starts = (line: string): boolean => FENCE.test(line) || RULE.test(line) || HEADING.test(line) || ITEM.test(line);

/** How far in a line starts; a tab counts as four blanks. */
const indentOf = (blanks: string): number => blanks.replaceAll('\t', '    ').length;

/** The block that starts at `at`, and where the line after it starts. */
function blockAt(text: string, at: number, open: boolean): { block: Block; end: number } {
  const { line, next } = lineAt(text, at);
  const fence = FENCE.exec(line);
  if (fence) return codeAt(text, next, line.length - line.trimStart().length, fence[1]!);
  if (RULE.test(line)) return { block: { kind: 'rule' }, end: next };
  const heading = HEADING.exec(line);
  if (heading) {
    const [, signs, title] = heading;
    return { block: { kind: 'heading', level: signs!.length, spans: spansOf(title!, open && next === text.length) }, end: next };
  }
  if (ITEM.test(line)) return listAt(text, at, open);

  let end = next;
  while (end < text.length && end - at <= BLOCK_CHARS) {
    const following = lineAt(text, end);
    if (following.line === '' || starts(following.line)) break;
    end = following.next;
  }
  const said = text.slice(at, end).trimEnd();
  return { block: { kind: 'text', spans: spansOf(said, open && end === text.length), joined: false }, end };
}

/** The code from `at` to the line that closes it, or to the end. The lines stand as far in as the sign before them did. */
function codeAt(text: string, at: number, indent: number, fence: string): { block: Block; end: number } {
  const closes = (line: string) => {
    const signs = line.trimStart();
    return signs.length >= fence.length && signs === fence[0]!.repeat(signs.length);
  };
  let code = '';
  let end = at;
  while (end < text.length) {
    const { line, next } = lineAt(text, end);
    const raw = text.slice(end, next);
    end = next;
    if (closes(line)) break;
    code += raw.slice(Math.min(indent, /^[ \t]*/.exec(raw)![0].length));
  }
  return { block: { kind: 'code', pieces: textBlocks(code.replace(/\n$/, '')) }, end };
}

/** The list whose first item starts at `at`. An item is inside the one above it when it starts at least two blanks further in. */
function listAt(text: string, at: number, open: boolean): { block: Block; end: number } {
  /** The lists that the current line may go on, the outermost first. */
  const levels: { indent: number; list: List }[] = [];
  /** Each item with its lines. */
  const items: { item: ListItem; lines: string[] }[] = [];
  let end = at;
  let blank = false;
  while (end < text.length) {
    const { line, next } = lineAt(text, end);
    if (line === '') {
      blank = true;
      end = next;
      continue;
    }
    const rule = RULE.test(line);
    // A number at the end of a numbered list that still streams is the next
    // item's: shown as text, it would jump into the list with its period.
    const numbered = open && next === text.length && levels.some(({ list }) => list.ordered);
    const item = rule ? null : (ITEM.exec(line) ?? (numbered ? /^([ \t]*)(\d{1,9})$/.exec(line) : null));
    if (item) {
      const [, blanks, number, words] = item;
      const indent = indentOf(blanks!);
      const ordered = number !== undefined;
      while (levels.length > 1 && indent < levels.at(-2)!.indent + 2) levels.pop();
      const level = levels.at(-1);
      const inside = level !== undefined && indent >= level.indent + 2 && levels.length < MAX_DEPTH;
      const read: ListItem = { ...(ordered ? { number: Number(number) } : {}), spans: [], lists: [] };
      if (level && !inside && level.list.ordered === ordered) level.list.items.push(read);
      else {
        const list: List = { ordered, items: [read] };
        const parent = inside ? level : levels.at(-2);
        // Another kind of list at the outermost level is a block of its own.
        if (level && !parent) break;
        parent?.list.items.at(-1)!.lists.push(list);
        if (!inside) levels.pop();
        levels.push({ indent, list });
      }
      items.push({ item: read, lines: words === undefined ? [] : [words] });
    } else {
      if (rule || !/^(?: {2}|\t)/.test(line) || starts(line)) break;
      if (blank) items.at(-1)!.lines.push('');
      items.at(-1)!.lines.push(line.trimStart());
    }
    blank = false;
    end = next;
  }
  items.forEach(({ item, lines }, i) => (item.spans = spansOf(lines.join('\n'), open && end === text.length && i === items.length - 1)));
  return { block: { kind: 'list', list: levels[0]!.list }, end };
}

/**
 * Reads a reply as it grows. Each time it gives the blocks of the whole text.
 *
 * NF-05: what is read stays the same object, so a piece that streams in costs
 * the reading of the last two blocks at most, and changes the page only there.
 * A block is kept once the line that starts the next one is whole: from then
 * on nothing that comes can change it.
 */
export class ReplyReader {
  private kept: Block[] = [];
  /** The text of the blocks kept. */
  private read = '';

  /** The blocks of `text`; `open` while its end may be missing. There is always one, so that the end has a place. */
  blocks(text: string, open: boolean): Block[] {
    if (!text.startsWith(this.read)) {
      this.kept = [];
      this.read = '';
    }
    if (open) {
      const last = text.lastIndexOf('\n') + 1;
      if (HELD.test(text.slice(last).trimEnd())) text = text.slice(0, last);
    }
    const blocks = [...this.kept];
    let end = this.read.length;
    let keep = { count: blocks.length, end };
    for (;;) {
      let at = end;
      while (at < text.length) {
        const { line, next } = lineAt(text, at);
        if (line !== '') break;
        at = next;
      }
      if (at >= text.length) break;
      if (text.includes('\n', at)) keep = { count: blocks.length, end };
      const read = blockAt(text, at, open);
      if (read.block.kind === 'text') read.block.joined = at === end && blocks.at(-1)?.kind === 'text';
      blocks.push(read.block);
      end = read.end;
    }
    this.kept = blocks.slice(0, keep.count);
    this.read = text.slice(0, keep.end);
    return blocks.length > 0 ? blocks : [{ kind: 'text', spans: [], joined: false }];
  }
}
