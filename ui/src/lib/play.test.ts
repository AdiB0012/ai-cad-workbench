import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Track } from './play.svelte';
import { View } from './view.svelte';

// A frame every 50 ms, given out by hand.
let waiting: FrameRequestCallback[] = [];
let now = 0;
function frames(count: number, ms = 50) {
  for (let i = 0; i < count; i++) {
    const [next] = waiting;
    waiting = [];
    now += ms;
    next?.(now);
  }
}
beforeEach(() => {
  waiting = [];
  now = 0;
  vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => waiting.push(next));
  vi.stubGlobal('cancelAnimationFrame', () => (waiting = []));
});
afterEach(() => vi.unstubAllGlobals());

function playing(more: Partial<Track> = {}) {
  const view = new View();
  view.mode = 'assemble';
  const seen: number[] = [];
  const go = (to: number) => {
    seen.push(to);
    view.moveJoint('steer', [to]);
  };
  view.player.play('steer', { lowest: -30, highest: 30, free: false, at: 0, go, reached: () => null, ...more });
  return { view, seen };
}

describe('a joint that goes back and forth by itself (F-113)', () => {
  it('goes to one end, back to the other, and never past them', () => {
    const { view, seen } = playing();
    // The first frame only starts the clock; then 1.5° each.
    frames(3);
    expect(seen).toEqual([0, 1.5, 3]);
    frames(18);
    expect(seen.at(-1)).toBe(30);
    frames(40);
    expect(seen.at(-1)).toBe(-30);
    frames(1);
    expect(seen.at(-1)).toBe(-28.5);
    expect(Math.max(...seen)).toBe(30);
    expect(view.player.what).toBe('steer');
    view.player.stop();
    frames(3);
    expect(view.player.what).toBeNull();
    expect(seen.at(-1)).toBe(-28.5);
  });

  it('goes on round and round when it is free', () => {
    const { seen } = playing({ lowest: -180, highest: 180, free: true, at: 175.5 });
    frames(4);
    expect(seen).toEqual([175.5, 180, -175.5, -171]);
  });

  it('does not jump after the window stood still', () => {
    const { seen } = playing();
    frames(2);
    frames(1, 5000);
    expect(seen.at(-1)).toBe(4.5);
  });

  it('turns back where the other joints of its loop stop it', () => {
    let last = 0;
    const { view, seen } = playing({ reached: () => ({ asked: last, got: Math.min(last, 12) }) });
    for (let i = 0; i < 40; i++) {
      last = seen.at(-1) ?? 0;
      frames(1);
    }
    // One step past the end is asked for, and from then on it stays within.
    expect(Math.max(...seen)).toBeLessThanOrEqual(13.5);
    expect(seen.at(-1)).toBeLessThan(0);
    for (let i = 0; i < 60; i++) {
      last = seen.at(-1)!;
      frames(1);
    }
    expect(Math.max(...seen.slice(40))).toBe(12);
    expect(view.player.what).toBe('steer');
  });

  it('ends when anything else moves the parts or another mode shows', () => {
    const by = playing();
    frames(3);
    by.view.moveJoint('bump', [2]);
    frames(2);
    expect([by.view.player.what, by.seen.length]).toEqual([null, 3]);
    const away = playing();
    frames(2);
    away.view.mode = 'print';
    frames(2);
    expect(away.view.player.what).toBeNull();
  });

  it('takes one joint in place of another', () => {
    const { view, seen } = playing();
    frames(2);
    const other: number[] = [];
    view.player.play('bump', { lowest: 0, highest: 10, free: false, at: 10, go: (to) => other.push(to), reached: () => null });
    frames(3);
    expect(seen).toHaveLength(2);
    expect(other).toEqual([10, 9.75, 9.5]);
    expect(view.player.what).toBe('bump');
  });
});
