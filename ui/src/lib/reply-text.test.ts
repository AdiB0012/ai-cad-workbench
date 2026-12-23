import { describe, expect, it } from 'vitest';
import { textBlocks } from './reply-text';

const line = (chars: number) => `${'x'.repeat(chars - 1)}\n`;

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
