import { Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { directionOf, showing, STANDARD_VIEWS, turnedTo, VIEW_KEYS, viewOf, type StandardView } from './views';

/** Where the axis `axis` points on the screen of a camera in `view`: [right, up, towards the user]. */
function onScreen(view: StandardView, axis: [number, number, number]): number[] {
  const turn = turnedTo(directionOf(view)).invert();
  return new Vector3(...axis)
    .applyQuaternion(turn)
    .toArray()
    .map((c) => Math.round(c * 1000) / 1000 + 0);
}

describe('the standard views (F-109)', () => {
  it('look at the model from the side they are named for, with Z up', () => {
    // The front looks along +Y: X points right, Z up, and Y away from the user.
    expect(onScreen('front', [1, 0, 0])).toEqual([1, 0, 0]);
    expect(onScreen('front', [0, 0, 1])).toEqual([0, 1, 0]);
    expect(onScreen('front', [0, 1, 0])).toEqual([0, 0, -1]);
    expect(onScreen('back', [1, 0, 0])).toEqual([-1, 0, 0]);
    expect(onScreen('back', [0, 0, 1])).toEqual([0, 1, 0]);
    // From the right, the front of the model is on the left of the screen.
    expect(onScreen('right', [1, 0, 0])).toEqual([0, 0, 1]);
    expect(onScreen('right', [0, 1, 0])).toEqual([1, 0, 0]);
    expect(onScreen('left', [1, 0, 0])).toEqual([0, 0, -1]);
    expect(onScreen('left', [0, 1, 0])).toEqual([-1, 0, 0]);
  });

  it('point X to the right from above and from below', () => {
    expect(onScreen('top', [1, 0, 0])).toEqual([1, 0, 0]);
    expect(onScreen('top', [0, 1, 0])).toEqual([0, 1, 0]);
    expect(onScreen('top', [0, 0, 1])).toEqual([0, 0, 1]);
    expect(onScreen('bottom', [1, 0, 0])).toEqual([1, 0, 0]);
    expect(onScreen('bottom', [0, 1, 0])).toEqual([0, -1, 0]);
    expect(onScreen('bottom', [0, 0, 1])).toEqual([0, 0, -1]);
  });

  it('iso shows the front, the right and the top', () => {
    const towards = directionOf('iso');
    expect(towards.x).toBeGreaterThan(0);
    expect(towards.y).toBeLessThan(0);
    expect(towards.z).toBeGreaterThan(0);
    expect(towards.length()).toBeCloseTo(1);
  });

  it('are told from the way the camera is turned, and a turned camera shows none', () => {
    for (const view of STANDARD_VIEWS) {
      const turn = turnedTo(directionOf(view));
      expect(viewOf(turn)).toBe(view);
      // The same turn, written the other way round.
      expect(viewOf(new Quaternion(-turn.x, -turn.y, -turn.z, -turn.w))).toBe(view);
      // A tenth of a degree, less than a drag of one pixel turns.
      const off = new Quaternion().setFromAxisAngle(new Vector3(0, 0, 1), Math.PI / 1800);
      expect(viewOf(off.multiply(turn))).toBeNull();
    }
  });

  it('each has a key of its own', () => {
    expect(new Set(STANDARD_VIEWS.map((view) => VIEW_KEYS[view])).size).toBe(STANDARD_VIEWS.length);
  });
});

describe('looking at faces (F-504)', () => {
  const iso = directionOf('iso');
  const down = new Vector3(0, 0, -1);

  it('keeps the direction while it shows any of them', () => {
    expect(showing(iso, [new Vector3(0, 0, 1)])).toBe(iso);
    // The wall of a hole faces every way.
    expect(showing(iso, [down, new Vector3(0, -1, 0)])).toBe(iso);
    expect(showing(iso, [])).toEqual(iso);
  });

  it('goes to the other side of an underside', () => {
    const below = showing(iso, [down, down]);
    expect(below.length()).toBeCloseTo(1, 9);
    expect(below.dot(down)).toBeGreaterThan(0.45);
    // It still looks from the front and the right.
    expect(below.x).toBeGreaterThan(0.5);
    expect(below.y).toBeLessThan(-0.5);
  });

  it('turns to a face it sees from its edge', () => {
    const front = directionOf('front');
    const from = showing(front, [new Vector3(2, 0, 0)]);
    expect(from.x).toBeGreaterThan(0.4);
    expect(from.y).toBeLessThan(-0.8);
  });
});
