import { describe, expect, it } from 'vitest';
import { Box3, Group, type LineSegments, Mesh, Vector3 } from 'three';
import type { Frame } from '../core';
import { stand } from './pose';
import { SkeletonLayer } from './skeleton';

const PARTS = new Box3(new Vector3(-200, -100, 0), new Vector3(200, 100, 100));
const mark = (frame: Frame, label: string | null = 'a') => ({ frame, label, accent: false });
const AXLE: Frame = { kind: 'axis', point: [150, 0, 40], direction: [0, 1, 0] };

/** The box around the lines and sheets the layer draws. */
const drawn = (layer: SkeletonLayer) => new Box3().expandByObject(layer.group);

describe('the skeleton in the viewport (F-117)', () => {
  it('draws an axis through its point, a little past the parts', () => {
    const layer = new SkeletonLayer();
    layer.set([mark(AXLE)], PARTS);
    const box = drawn(layer);
    expect([box.min.x, box.max.x, box.min.z, box.max.z]).toEqual([150, 150, 40, 40]);
    expect(box.min.y).toBeCloseTo(-124);
    expect(box.max.y).toBeCloseTo(124);
  });

  it('draws a plane flat at its offset, as wide as the parts', () => {
    const layer = new SkeletonLayer();
    layer.set([mark({ kind: 'plane', point: [0, 0, 20], direction: [0, 0, 1] })], PARTS);
    const box = drawn(layer);
    expect([box.min.z, box.max.z]).toEqual([20, 20]);
    expect(box.min.x).toBeLessThan(-200);
    expect(box.max.y).toBeGreaterThan(100);
    // Its sheet and its outline.
    const [element] = layer.group.children as [Group];
    expect(element.children.filter((c) => c instanceof Mesh)).toHaveLength(1);
  });

  it('draws a point as a cross around it', () => {
    const layer = new SkeletonLayer();
    layer.set([mark({ kind: 'point', point: [10, 20, 30] })], PARTS);
    expect(drawn(layer).getCenter(new Vector3()).distanceTo(new Vector3(10, 20, 30))).toBeCloseTo(0);
  });

  it('gives a point that points a way an arrow that way, past its cross (F-118)', () => {
    const layer = new SkeletonLayer();
    layer.set([mark({ kind: 'point', point: [10, 20, 30] })], PARTS);
    const cross = drawn(layer);
    for (const direction of [[1, 0, 0], [0, 0, -1]] as Frame['direction'][]) {
      layer.set([mark({ kind: 'point', point: [10, 20, 30], direction: direction! })], PARTS);
      const box = drawn(layer);
      const arm = cross.max.x - 10;
      expect(direction![0] === 1 ? box.max.x - 10 : 30 - box.min.z).toBeCloseTo(4 * arm);
      // No longer the other way.
      expect(direction![0] === 1 ? box.min.x : box.max.z).toBeCloseTo(direction![0] === 1 ? cross.min.x : cross.max.z);
    }
  });

  it('draws a space as a box of its own size, whatever parts there are (F-407)', () => {
    const layer = new SkeletonLayer();
    layer.set([mark({ kind: 'space', point: [10, 20, 4], size: [140, 50, 20] })], PARTS);
    const box = drawn(layer);
    expect([...box.min.toArray(), ...box.max.toArray()]).toEqual([-60, -5, 4, 80, 45, 24]);
    // Twelve edges, and no sheet.
    const [element] = layer.group.children as [Group];
    expect((element.children[0] as LineSegments).geometry.getAttribute('position').count).toBe(24);
    expect(element.children.some((c) => c instanceof Mesh)).toBe(false);
    // Without a part, all of it is in view.
    layer.set([mark({ kind: 'space', point: [0, 0, 0], size: [300, 10, 10] })], new Box3());
    expect([layer.box.min.x, layer.box.max.x]).toEqual([-150, 150]);
  });

  it('gives something to look at without a part, and lets go of what it drew', () => {
    const layer = new SkeletonLayer();
    expect(layer.box.isEmpty()).toBe(true);
    layer.set([mark(AXLE)], new Box3());
    expect(layer.box.containsPoint(new Vector3(...AXLE.point))).toBe(true);
    expect(layer.box.getSize(new Vector3()).toArray()).toEqual([100, 100, 100]);
    let disposed = 0;
    layer.group.traverse((o) => (o as LineSegments).geometry?.addEventListener('dispose', () => (disposed += 1)));
    layer.set([], new Box3());
    expect(layer.size).toBe(0);
    expect(disposed).toBe(1);
  });
});

describe('a part at its place (F-111)', () => {
  it('stands where the pose puts it, and as modeled without one', () => {
    const group = new Group();
    const child = new Group();
    child.position.set(1, 2, 3);
    group.add(child);
    // Its Z along the project's Y, 100 mm along X.
    stand(group, { rotation: [[1, 0, 0], [0, 0, 1], [0, -1, 0]], move_mm: [100, 0, 0] });
    expect(child.getWorldPosition(new Vector3()).toArray()).toEqual([101, 3, -2]);
    stand(group, null);
    expect(child.getWorldPosition(new Vector3()).toArray()).toEqual([1, 2, 3]);
  });
});
