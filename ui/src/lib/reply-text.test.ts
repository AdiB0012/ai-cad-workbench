import { describe, expect, it } from 'vitest';
import { ReplyReader, spansOf, textBlocks, type Block, type List, type Span } from './reply-text';

const line = (chars: number) => `${'x'.repeat(chars - 1)}\n`;

/** Spans in short: `B`, `I` and `C` say what is bold, italic and code. */
const short = (spans: Span[]) =>
  spans.map(({ text, bold, italic, code }) => {
    const as = `${bold ? 'B' : ''}${italic ? 'I' : ''}${code ? 'C' : ''}`;
    return as === '' ? text : `${as}(${text})`;
  }).join('');
const said = (text: string, open = false) => short(spansOf(text, open));

const listed = ({ ordered, items }: List): unknown[] =>
  items.map(({ number, spans, lists }) => {
    const words = `${ordered ? `${number}.` : '•'} ${short(spans)}`.trim();
    return lists.length === 0 ? words : [words, ...lists.map(listed)];
  });
const shown = (block: Block): unknown => {
  switch (block.kind) {
    case 'text':
      return `${block.joined ? '+' : ''}${short(block.spans)}`;
    case 'heading':
      return `h${block.level} ${short(block.spans)}`;
    case 'list':
      return listed(block.list);
    case 'code':
      return { code: block.pieces.join('') };
    case 'rule':
      return '---';
  }
};
const read = (text: string, open = false) => new ReplyReader().blocks(text, open).map(shown);

describe('textBlocks (NF-05)', () => {
  it('keeps the whole text, with its line breaks', () => {
    for (const text of ['', 'One line.', '\n', 'a\n\nb\n', line(400), line(401), `${line(900)}\n${line(80).repeat(20)}end`]) {
      expect(textBlocks(text).join('')).toBe(text);
    }
  });

  it('ends a block at the first line break after 400 characters', () => {
    expect(textBlocks('Short.\n\nAlso short.\n')).toEqual(['Short.\n\nAlso short.\n']);
    expect(textBlocks(`${line(80).repeat(12)}end`)).toEqual([line(80).repeat(6), line(80).repeat(6), 'end']);
    // A text that ends at a cut leaves an empty block, as its last line is.
    expect(textBlocks(line(500))).toEqual([line(500), '']);
    // A long line has no break to cut at: a cut elsewhere would show, and copy as a line break.
    expect(textBlocks('x'.repeat(5000))).toEqual(['x'.repeat(5000)]);
  });

  it('changes only the last block while the text grows', () => {
    const text = `${line(80).repeat(7)}\n${line(300)}- a\n- b\n${line(700)}${'y'.repeat(500)}\n\nend`;
    let before = textBlocks('');
    for (let length = 1; length <= text.length; length += 1) {
      const blocks = textBlocks(text.slice(0, length));
      expect(blocks.slice(0, before.length - 1)).toEqual(before.slice(0, -1));
      before = blocks;
    }
    expect(before.length).toBeGreaterThan(3);
  });
});

describe('spansOf (F-200)', () => {
  it('finds bold, italic and code, and leaves their signs out', () => {
    expect(said('The link is **79 mm** long.')).toBe('The link is B(79 mm) long.');
    expect(said('**Length:** 79 mm, **width**: 12 mm')).toBe('B(Length:) 79 mm, B(width): 12 mm');
    expect(said('Set `base_t` to *5 mm*.')).toBe('Set C(base_t) to I(5 mm).');
    expect(said('***Both*** and **bold with *both* in it** and *a **b***')).toBe('BI(Both) and B(bold with )BI(both)B( in it) and I(a )BI(b)');
    expect(said('**`base_t`** (**"M3"**)/**x**')).toBe('BC(base_t) (B("M3"))/B(x)');
    expect(said('**two\nlines**')).toBe('B(two\nlines)');
    // Between letters of a script that sets no blanks.
    expect(said('壁厚**重点**説明')).toBe('壁厚B(重点)説明');
  });

  it('shows code as written', () => {
    expect(said('`**a** * 2` and ``a ` b`` and `` `x` ``')).toBe('C(**a** * 2) and C(a ` b) and C(`x`)');
    expect(said('`  ` and ` a`')).toBe('C(  ) and C( a)');
  });

  it('keeps the signs of sizes, sums and names', () => {
    for (const text of [
      '60*40*5 mm',
      '60 * 40 * 5 mm',
      '2 * plate_t, 3 * wall',
      'a**2 + b**2 = c**2',
      '(a + b)**2 * (c + d)**2',
      'x[1]*y[2]*z',
      '*approx.',
      'Use **kwargs',
      'The ` sign',
      'motor_mount and _base_ and __init__',
      '5 ** 3 **',
      '****',
      '** spaced **',
      'C:\\parts\\mount',
      'C:\\Users\\me\\_drafts\\*.stl and C:\\_old',
      'files *.step, exports/*.stl',
      '*.stl, *.step and (*.3mf)',
      '*approx. (w-2)*(h-2)',
      'M3 (*) and M4 (*)',
    ]) {
      expect(said(text)).toBe(text);
    }
    // Nor does a power end bold text: the number would be another one.
    expect(said('**Width: 2**3 mm**')).toBe('B(Width: 2**3 mm)');
    expect(said('**Area = r**2**, *A = (w-2)*(h-2)*')).toBe('B(Area = r**2), I(A = (w-2)*(h-2))');
    expect(said('**5**mm, **Wall:**2 mm, (**a**)')).toBe('B(5)mm, B(Wall:)2 mm, (B(a))');
    // Bold text may hold a product.
    expect(said('**60*40 mm** and *60*40 mm*')).toBe('B(60*40 mm) and I(60*40 mm)');
    // The sign nearest to the one that closes it counts.
    expect(said('**kwargs and **bold**')).toBe('**kwargs and B(bold)');
    // A sign with a backslash is meant as text.
    expect(said('5 \\* 3, motor\\_mount, \\`x\\`')).toBe('5 * 3, motor_mount, `x`');
    expect(said('C:\\parts and 5 \\* 3')).toBe('C:\\parts and 5 * 3');
  });

  it('shows HTML, links and pictures as the text they are (F-810)', () => {
    for (const text of [
      '<b>bold</b> <script>alert(1)</script>',
      '<img src=x onerror=alert(1)>',
      '[the plan](https://example.com/a) and https://example.com/b',
      '![a picture](https://example.com/c.png)',
      '&lt;b&gt; &amp;',
    ]) {
      expect(said(text)).toBe(text);
      expect(read(text)).toEqual([text]);
    }
    expect(said('**<b>x</b>** `<i>y</i>`')).toBe('B(<b>x</b>) C(<i>y</i>)');
  });

  it('counts a sign up to the end while the text is open, and holds one at the very end back', () => {
    expect(said('It is **79 m', true)).toBe('It is B(79 m)');
    expect(said('It is **79 mm*', true)).toBe('It is B(79 mm)');
    expect(said('It is **', true)).toBe('It is ');
    expect(said('It is 60*', true)).toBe('It is 60');
    expect(said('It is 60*40', true)).toBe('It is 60*40');
    expect(said('The `base_', true)).toBe('The C(base_)');
    expect(said('The `', true)).toBe('The ');
    // The end came: what nothing closed is text.
    expect(said('It is **79 m')).toBe('It is **79 m');
    expect(said('It is **')).toBe('It is **');
  });
});

describe('ReplyReader (F-200, NF-05)', () => {
  it('reads paragraphs, headings, lists, code and rules', () => {
    expect(
      read(
        [
          '## The **link**',
          'Built as planned:',
          '- 79 mm long',
          '- eyes of **9 mm**',
          '',
          'All hold.',
          'Accept it?',
          '',
          '---',
          '```json',
          '{ "a": "**b**" }',
          '',
          '# not a heading',
          '```',
          'End.',
        ].join('\n'),
      ),
    ).toEqual([
      'h2 The B(link)',
      'Built as planned:',
      ['• 79 mm long', '• eyes of B(9 mm)'],
      'All hold.\nAccept it?',
      '---',
      { code: '{ "a": "**b**" }\n\n# not a heading' },
      'End.',
    ]);
  });

  it('reads lists inside lists, and what an item goes on with', () => {
    expect(
      read(
        ['1. **Base**', '   - 5 mm thick', '   - 60 mm wide', '     * in PLA', '2. Wall', '', '   It stands on the base.', '', '3) Holes', '   on the wall', 'Then print it.'].join('\n'),
      ),
    ).toEqual([
      [
        ['1. B(Base)', ['• 5 mm thick', ['• 60 mm wide', ['• in PLA']]]],
        '2. Wall\n\nIt stands on the base.',
        '3. Holes\non the wall',
      ],
      'Then print it.',
    ]);
    // Two blanks are enough below a number, and an item less far in goes back out.
    expect(read('1. a\n  - b\n    - c\n  - d\n2. e')).toEqual([[['1. a', [['• b', ['• c']], '• d']], '2. e']]);
    // Another kind of list is a list of its own, at the outermost level and below an item.
    expect(read('1. a\n- b\n2. c')).toEqual([['1. a'], ['• b'], ['2. c']]);
    expect(read('- a\n  - b\n  1. c')).toEqual([[['• a', ['• b'], ['1. c']]]]);
  });

  it('keeps the numbers of a list that code cuts in two', () => {
    expect(read('1. Run\n   ```\n   a\n     b\n   ```\n2. Look')).toEqual([['1. Run'], { code: 'a\n  b' }, ['2. Look']]);
  });

  it('leaves lines that only look like a list or a heading', () => {
    for (const text of ['-5 mm', '+ 5 mm', '#5 screws', '3.5 mm', '1.', '*approx.', 'M3 - 5 mm', '| a | b |', '> quoted']) {
      expect(read(text)).toEqual([text === '1.' ? ['1.'] : text]);
    }
  });

  it('goes on with a paragraph that is cut, without a gap', () => {
    const text = `${line(80).repeat(7)}end\n\n${line(80)}`;
    const [first, second, third] = read(text) as string[];
    expect(first).toBe(line(80).repeat(6).trimEnd());
    expect(second).toBe(`+${line(80)}end`);
    expect(third).toBe(line(80).trimEnd());
  });

  it('takes a number below a numbered list for the next item while its period is still to come', () => {
    expect(read('1. a\n2', true)).toEqual([['1. a', '2.']]);
    expect(read('1. a\n   - b\n2', true)).toEqual([[['1. a', ['• b']], '2.']]);
    expect(read('1. a\n2')).toEqual([['1. a'], '2']);
    expect(read('- a\n2', true)).toEqual([['• a'], '2']);
  });

  it('has a place for the end of a reply without words', () => {
    for (const text of ['', '\n \n']) expect(read(text, true)).toEqual(['']);
  });

  const reply = [
    '## Result\n\nThe link is **79 mm** long, not `70 mm`:\n\n',
    '- **Length:** 79 mm, *measured*\n- **Eyes:** 9 mm\n  - with `eye_d`\n\n',
    '1. Accept the change\n2. Export it:\n\n```sh\n# all of it\nexport **all**\n```\n\n3. Print it\n\n---\n\n',
    `___\n\n~~~\nx\n~~~\n\n**Then:** ${'print it, look at it, and print it again. '.repeat(12)}\nEnd of ***it***.`,
  ].join('');

  it('shows no sign at any moment while a reply streams', () => {
    for (let length = 0; length <= reply.length; length += 1) {
      for (const block of new ReplyReader().blocks(reply.slice(0, length), true)) {
        if (block.kind === 'code') continue;
        // The letters that `shown` marks styles with are words here, so what is left are the signs.
        expect(JSON.stringify(shown(block)).replace(/^"---"$/, ''), reply.slice(0, length)).not.toMatch(/[*`#~]|"- |\d\.\d\.|--|"_/);
      }
    }
  });

  it('reads a growing reply as it reads the whole one, and keeps the blocks that are read', () => {
    const texts = [
      reply,
      reply.replaceAll('\n\n', '\n'),
      `${line(80).repeat(20)}- a\n1. b\n2`,
      'a\n```\nb\n\n\n```\n```\nc',
      // Lines that look like a rule and a fence until their end comes.
      'a\n_ _ _ b\nc\n```x`y` z\nd',
    ];
    for (const text of texts) {
      for (const step of [1, 3, 7]) {
        const reader = new ReplyReader();
        let before: Block[] = [];
        for (let length = 0; length <= text.length; length += step) {
          const part = text.slice(0, length);
          const blocks = reader.blocks(part, true);
          expect(blocks).toEqual(new ReplyReader().blocks(part, true));
          // All but the last two stay the same objects, so the page does not touch them.
          for (const [i, block] of before.slice(0, -2).entries()) expect(blocks[i]).toBe(block);
          before = blocks;
        }
        expect(reader.blocks(text, false)).toEqual(new ReplyReader().blocks(text, false));
        // Another text starts over.
        expect(reader.blocks('**x**', false).map(shown)).toEqual(['B(x)']);
      }
    }
  });

  it('stays quick with a text made of signs', () => {
    // Read again and again from each sign, any of these would take minutes.
    const many = 60_000;
    for (const piece of ['**a ', '*a ', '` `` ', '**a*b', '- ', '* * ', '# ', '\\*', ' ', '\t', '```', '1. ', 'a*', '***', '\\', '\\_', '~', '_ ']) {
      const text = `${piece.repeat(many)}\``;
      for (const open of [true, false]) expect(new ReplyReader().blocks(text, open).length).toBeGreaterThan(0);
    }
    const deep = Array.from({ length: 2000 }, (_, i) => `${' '.repeat(2 * i)}- a`).join('\n');
    expect(JSON.stringify(read(deep)).match(/\[/g)?.length).toBeLessThan(20);
  });
});
