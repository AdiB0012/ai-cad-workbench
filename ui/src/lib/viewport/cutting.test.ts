import { Box3, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { Vec3 } from '../core';
import { spanOf } from './cut';
import { acrossAxis, Cutting } from './cutting.svelte';
import type { ViewportScene } from './scene';

/** A scene that shows one box, looked at from `towards`. */
function scene(from: Vec3 | null, to: Vec3 = [0, 0, 0], towards: Vec3 = [0.58, -0.58, 0.58]): ViewportScene {
  const box = from && new Box3(new Vector3(...from), new Vector3(...to));
  return { towards, extentAlong: (way: Vec3) => box && spanOf(box, way) } as unknown as ViewportScene;
}
const plate = scene([-30, -20, 0], [30, 20, 10]);

describe('Cutting (F-109)', () => {
  it('starts in the middle, with the side towards the viewer hidden', () => {
    const cutting = new Cutting();
    cutting.across(plate, 'x');
    expect(cutting.section).toEqual({ way: [1, 0, 0], at: 0, hidden: 'past' });
    cutting.across(plate, 'y');
    expect(cutting.section).toEqual({ way: [0, 1, 0], at: 0, hidden: 'before' });
  });

  it('keeps its share of the model from axis to axis, and stays inside it', () => {
    const cutting = new Cutting();
    cutting.across(plate, 'x');
    cutting.move(15);
    cutting.across(plate, 'z');
    expect(cutting.section!.at).toBe(7.5);
    cutting.move(40);
    expect(cutting.section!.at).toBe(10);
    cutting.flip();
    expect(cutting.section!.hidden).toBe('before');
  });

  it('stands on a flat face to the last digit, and hides what lies before it', () => {
    const cutting = new Cutting();
    cutting.placing = true;
    cutting.place(plate, { kind: 'flat', point: [3, 3, 6.123], normal: [0, 0, 1] });
    expect(cutting.section).toEqual({ way: [0, 0, 1], at: 6.123, hidden: 'past' });
    expect([cutting.placing, cutting.refused]).toEqual([false, false]);
    // A face that looks the other way hides the other side, and the slider still reads along the axis.
    cutting.place(plate, { kind: 'flat', point: [-12.5, 0, 0], normal: [-1, 0, 0] });
    expect(cutting.section).toEqual({ way: [1, 0, 0], at: -12.5, hidden: 'before' });
  });

  it('goes through the middle of a hole', () => {
    const cutting = new Cutting();
    cutting.place(plate, { kind: 'round', point: [12.34, 5, 99], axis: [0, 0, 1] });
    expect(cutting.section).toEqual({ way: [0, 1, 0], at: 5, hidden: 'before' });
  });

  it('waits for another click after a face with neither', () => {
    const cutting = new Cutting();
    cutting.placing = true;
    cutting.place(plate, null);
    expect([cutting.placing, cutting.refused, cutting.section]).toEqual([true, true, null]);
  });

  it('follows the model: it stays in place, comes back inside, and ends with it', () => {
    const cutting = new Cutting();
    cutting.place(plate, { kind: 'flat', point: [0, 0, 6.123], normal: [0, 0, 1] });
    cutting.follow(scene([-30, -20, 0], [30, 20, 14]), false);
    expect(cutting.section!.at).toBe(6.123);
    cutting.follow(scene([-30, -20, 0], [30, 20, 4]), false);
    expect(cutting.section!.at).toBe(4);
    // The part moved, as on the plate: the cut keeps its share.
    cutting.follow(scene([-30, -20, 50], [30, 20, 54]), true);
    expect(cutting.section!.at).toBe(54);
    cutting.follow(scene(null), false);
    expect([cutting.section, cutting.extent]).toEqual([null, null]);
  });

  it('is read by its axis or its way', () => {
    const cutting = new Cutting();
    expect(cutting.name).toBeUndefined();
    cutting.across(plate, 'z');
    expect(cutting.name).toBe('z:5.00');
    cutting.place(plate, { kind: 'flat', point: [0, 0, 5], normal: [0.6, 0, 0.8] });
    expect(cutting.name).toBe('0.600,0.000,0.800:4.00');
  });
});

describe('acrossAxis', () => {
  it('takes the plane the viewer looks at best, one across an axis of the model first', () => {
    expect(acrossAxis([0, 0, 1], [0.58, -0.58, 0.58])).toEqual([0, -1, 0]);
    expect(acrossAxis([0, 0, 1], [0.9, -0.3, 0.3])).toEqual([1, 0, 0]);
    expect(acrossAxis([0, 0, 1], [-0.9, -0.3, 0.3])).toEqual([-1, 0, 0]);
    expect(acrossAxis([0, 1, 0], [0.1, -0.7, 0.7])).toEqual([0, 0, 1]);
    // Straight down the hole neither is seen: the front.
    expect(acrossAxis([0, 0, 1], [0, 0, 1])).toEqual([0, -1, 0]);
  });

  it('goes through a slanted axis, turned to the viewer', () => {
    const axis: Vec3 = [0.48, 0.64, 0.6];
    for (const towards of [[0, -0.6, 0.8], axis] as Vec3[]) {
      const across = acrossAxis(axis, towards);
      expect(across.reduce((sum, c, i) => sum + c * axis[i]!, 0)).toBeCloseTo(0, 9);
      expect(Math.hypot(...across)).toBeGreaterThan(0.05);
    }
  });
});
