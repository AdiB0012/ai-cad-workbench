/** A block ends at the first line break after this many characters. */
const BLOCK_CHARS = 400;

/**
 * Cuts a message's text into blocks that show one below the other, each
 * with the line break it ends at, so together they read as the text does.
 *
 * NF-05: the browser lays a block out again when its text changes. With the
 * whole reply in one block, each piece that streams in lays all of it out.
 * A cut depends only on the text before it, so while a reply grows only its
 * last block changes. The last block may be empty, after a final line break.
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
