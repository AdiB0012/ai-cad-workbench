import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { faceLook, lighterLook, shareOfOne } from './scene';
import { at, axisOf, clipPlane, flipped, hides, kept, KEPT_MM, placeText, sectionAt, share, sideTowards, snapped, stepFor, wayOf } from './section';

describe('the section slider', () => {
  it('steps by 1, 2 or 5 times a power of ten', () => {
    expect([110, 8, 40, 1000, 0.5, 0].map(stepFor)).toEqual([0.5, 0.02, 0.1, 2, 0.01, 0.01]);
  });

  it('names no place below zero that rounds to it', () => {
    expect([-1e-7, -0, 0.004, -0.02, 12.5].map(placeText)).toEqual(['0.00', '0.00', '0.00', '-0.02', '12.50']);
  });

  it('keeps the cut on its steps and inside the model', () => {
    expect(snapped(29.92, [0, 110])).toBe(30);
    expect(snapped(-5, [0, 110])).toBe(0);
    expect(snapped(500, [0, 110])).toBe(110);
    // 0.3 to 8.3 in steps of 0.02: the top is 400 steps up.
    expect(snapped(9, [0.3, 8.3])).toBe(8.3);
    expect(snapped(4.311, [0.3, 8.3])).toBe(4.32);
  });

  it('keeps its share of the model on another axis, or after an edit', () => {
    expect(share(30, [0, 120])).toBe(0.25);
    expect(at(0.25, [0, 8])).toBe(2);
    expect(at(share(5, [0, 4]), [0, 4])).toBe(4);
    expect(share(3, [3, 3])).toBe(0.5);
  });
});

describe('the plane', () => {
  it('runs along an axis of the model wherever it stands across one', () => {
    expect(sectionAt([3, 4, 5], [0, 0, 1])).toEqual({ way: [0, 0, 1], at: 5, hidden: 'past' });
    // A face that looks down hides what lies below it.
    expect(sectionAt([3, 4, 5], [0, 0, -2])).toEqual({ way: [0, 0, 1], at: 5, hidden: 'before' });
    expect(axisOf(sectionAt([3, 4, 5], [1e-7, 1, 0]))).toBe('y');
    const slanted = sectionAt([10, 0, 5], [3, 0, 4]);
    expect(slanted.at).toBeCloseTo(10);
    expect(axisOf(slanted)).toBeNull();
  });

  it('hides one side, and the other once flipped, but nothing that lies on it', () => {
    const section = sectionAt([0, 0, 5], [0, 0, 1]);
    const [above, on, below] = [6, 5, 4].map((z) => ({ x: 1, y: 2, z }));
    expect([above, on, below].map((p) => hides(section, p!))).toEqual([true, false, false]);
    expect([above, on, below].map((p) => hides(flipped(section), p!))).toEqual([false, false, true]);
    for (const one of [section, flipped(section)]) expect(clipPlane(one).distanceToPoint(new Vector3(1, 2, 5))).toBeCloseTo(KEPT_MM, 9);
  });

  it('hides the side the viewer looks from', () => {
    expect(sideTowards([0, 0, 1], [0.5, -0.5, 0.7])).toBe('past');
    expect(sideTowards([0, 1, 0], [0.5, -0.5, 0.7])).toBe('before');
    expect(sideTowards([1, 0, 0], [0, -1, 0])).toBe('past');
  });

  it('stays at its very place while the model still reaches there', () => {
    expect(kept(6.123, [0, 14])).toBe(6.123);
    expect(kept(6.123, [0, 4])).toBe(4);
    expect(kept(6.123, [8, 12])).toBe(8);
  });
});

describe('the scene', () => {
  it('cuts away what lies above the cut', () => {
    for (const axis of ['x', 'y', 'z'] as const) {
      const plane = clipPlane({ way: wayOf(axis), at: 2, hidden: 'past' });
      const point = (v: number) => new Vector3(...(['x', 'y', 'z'] as const).map((a) => (a === axis ? v : 0)));
      // Three.js clips what lies on the plane's negative side.
      expect(plane.distanceToPoint(point(3))).toBeLessThan(0);
      expect(plane.distanceToPoint(point(1))).toBeGreaterThan(0);
    }
  });

  it('lets what lies behind a see-through face show', () => {
    expect(faceLook(false, false)).toEqual({ transparent: false, opacity: 1, depthWrite: true });
    expect(faceLook(true, false)).toEqual({ transparent: true, opacity: 0.3, depthWrite: false });
    expect(faceLook(false, true)).toEqual({ transparent: true, opacity: 0.4, depthWrite: false });
    expect(faceLook(true, true).opacity).toBeCloseTo(0.12);
  });

  it('hides as much behind several bodies that stand aside as behind one', () => {
    expect(shareOfOne(0.4, 1)).toBeCloseTo(0.4);
    for (const bodies of [2, 4, 12]) {
      const each = shareOfOne(0.4, bodies);
      expect(1 - (1 - each) ** bodies).toBeCloseTo(0.4);
    }
  });

  it('draws a line between smooth faces lighter than a sharp edge, also while its part waits', () => {
    expect(lighterLook(false)).toEqual({ transparent: true, opacity: 0.3, depthWrite: false });
    expect(lighterLook(true).opacity).toBeCloseTo(0.12);
  });
});
