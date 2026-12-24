import { describe, expect, it } from 'vitest';
import type { Spread } from './apart.svelte';
import { TrailLayer } from './trails';

const cover: Spread = { keys: ['c'], by: [0, 0, 80], from: [0, 0, 0], middle: [10, 0, 5] };
/** Comes off the cover, and goes along with it. */
const knob: Spread = { keys: ['k'], by: [20, 0, 80], from: [0, 0, 80], middle: [10, 0, 12] };
const base: Spread = { keys: ['b'], by: [0, 0, 0], from: [0, 0, 0], middle: [0, 0, 0] };

/** The ends of each line. */
function ends(layer: TrailLayer): number[][] {
  const at = [...layer.lines.geometry.getAttribute('position').array];
  return Array.from({ length: at.length / 6 }, (_, i) => at.slice(6 * i, 6 * i + 6));
}

describe('the lines back to where the parts came off (F-109)', () => {
  it('lead from what a part comes off to the part, and the one that stays has none', () => {
    const layer = new TrailLayer();
    layer.set([base, cover, knob], 1, 200);
    expect(layer.lines.visible).toBe(true);
    expect(ends(layer)).toEqual([
      [10, 0, 5, 10, 0, 85],
      [10, 0, 92, 30, 0, 92],
    ]);
  });

  it('grow with the slider, and go with it', () => {
    const layer = new TrailLayer();
    layer.set([base, cover], 0.5, 200);
    expect(ends(layer)).toEqual([[10, 0, 5, 10, 0, 45]]);
    layer.set([base, cover], 0, 200);
    expect(layer.lines.visible).toBe(false);
    layer.set([], 0, 0);
    expect(layer.lines.visible).toBe(false);
  });
});
