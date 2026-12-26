import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { faceLook, lighterLook } from './scene';
import { at, axisOf, clipPlane, flipped, hides, kept, KEPT_MM, sectionAt, share, sideTowards, snapped, stepFor, wayOf } from './section';

describe('the section slider', () => {
  it('steps by 1, 2 or 5 times a power of ten', () => {
    expect([110, 8, 40, 1000, 0.5, 0].map(stepFor)).toEqual([0.5, 0.02, 0.1, 2, 0.01, 0.01]);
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

  it('draws a line between smooth faces lighter than a sharp edge, also while its part waits', () => {
    expect(lighterLook(false)).toEqual({ transparent: true, opacity: 0.3, depthWrite: false });
    expect(lighterLook(true).opacity).toBeCloseTo(0.12);
  });
});
