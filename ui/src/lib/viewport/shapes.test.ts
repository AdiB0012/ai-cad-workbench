import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { parseMesh } from './mesh';
import { type Shape, Shapes } from './shapes';

const box = (size: number) => parseMesh(boxMesh([0, 0, 0], [size, size, size]));

/** Counts the geometries of `shape` that are let go of. */
function watch(shape: Shape): { freed: number } {
  const seen = { freed: 0 };
  for (const geometry of [shape.faces, shape.sharp.geometry, shape.smooth.geometry]) geometry.addEventListener('dispose', () => (seen.freed += 1));
  return seen;
}

describe('Shapes', () => {
  it('gives the bodies of one mesh one shape, until none of them draws it (NF-01)', () => {
    const shapes = new Shapes();
    const [wheel, nose] = [box(10), box(20)];
    const shape = shapes.take(wheel);
    expect(shapes.take(wheel)).toBe(shape);
    expect(shapes.take(nose)).not.toBe(shape);
    const seen = watch(shape);

    shapes.leave(wheel);
    shapes.sweep();
    expect(seen.freed).toBe(0);
    shapes.leave(wheel);
    // Another body takes it before the sweep, as when the mode changes.
    expect(shapes.take(wheel)).toBe(shape);
    shapes.sweep();
    expect(seen.freed).toBe(0);
    shapes.leave(wheel);
    shapes.sweep();
    expect(seen.freed).toBe(3);
    expect([...shapes.all.keys()]).toEqual([nose]);
  });

  it('frees every shape at the end', () => {
    const shapes = new Shapes();
    const seen = watch(shapes.take(box(10)));
    shapes.dispose();
    expect(seen.freed).toBe(3);
    expect(shapes.all.size).toBe(0);
  });

  it('says how far the largest edge reaches', () => {
    const { sharp, smooth } = new Shapes().take(parseMesh(boxMesh([0, 0, 0], [30, 4, 5])));
    expect(sharp.reach).toBeCloseTo(30);
    expect(smooth.reach).toBe(0);
  });
});
