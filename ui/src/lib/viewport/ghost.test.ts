import { describe, expect, it } from 'vitest';
import { Box3, type Mesh } from 'three';
import { boxMesh } from '../core/mock-mesh';
import { GhostLayer } from './ghost';
import { parseMesh } from './mesh';
import type { SceneBody } from './scene';

/** A body of the ghost: a box `size` mm across, from the origin. */
function body(handle: string, size: number, waiting = false): SceneBody {
  return { key: handle, pose: null, waiting, standard: false, mesh: parseMesh(boxMesh([0, 0, 0], [size, size, size])) };
}

/** Counts the geometries the layer lets go of. */
function disposals(layer: GhostLayer): () => number {
  let count = 0;
  layer.group.traverse((object) => {
    const geometry = (object as Mesh).geometry;
    geometry?.addEventListener('dispose', () => (count += 1));
  });
  return () => count;
}

describe('the ghost of a waiting change (F-205)', () => {
  it('draws each body once, and keeps a body drawn before', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10), body('b', 20)]);
    expect(layer.size).toBe(2);
    expect(layer.group.children.map((g) => g.name)).toEqual(['ghost:a', 'ghost:b']);
    const kept = layer.group.children[0];
    layer.set([body('a', 10)]);
    expect(layer.group.children).toEqual([kept]);
    expect(layer.expand(new Box3()).max.x).toBe(10);
  });

  it('lets go of the geometry of every body an empty list takes away', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10), body('b', 20)]);
    const disposed = disposals(layer);
    layer.set([]);
    // The faces, the sharp edges and the smooth ones of two bodies.
    expect(disposed()).toBe(6);
    expect(layer.size).toBe(0);
    expect(layer.group.children).toEqual([]);
    expect(layer.expand(new Box3()).isEmpty()).toBe(true);
  });

  it('draws a part that waits for its rebuild fainter, until it is built', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10, true), body('b', 10)]);
    expect(layer.waiting).toBe(1);
    const [a, b] = layer.group.children.map((g) => g.children[0] as Mesh);
    const opacity = (m: Mesh) => (m.material as { opacity: number }).opacity;
    expect(opacity(a!)).toBeLessThan(opacity(b!));
    // The same mesh, now built: drawn as the rest of the ghost.
    layer.set([body('a', 10), body('b', 10)]);
    expect(layer.waiting).toBe(0);
    expect(opacity(a!)).toBe(opacity(b!));
  });

  it('hides the bodies of a hidden part, takes no room for them, and shows them again (F-109)', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10), body('b', 20, true)]);
    const dash = layer.dash;
    layer.setHidden(['b']);
    expect(layer.group.children.map((g) => g.visible)).toEqual([true, false]);
    expect([layer.size, layer.waiting]).toEqual([1, 0]);
    expect(layer.expand(new Box3()).max.x).toBe(10);
    expect(layer.dash).toBeLessThan(dash);
    // Drawn again with the same meshes, it stays hidden.
    layer.set([body('a', 10), body('b', 20, true)]);
    expect(layer.size).toBe(1);
    layer.setHidden([]);
    expect([layer.size, layer.waiting]).toEqual([2, 1]);
    expect(layer.dash).toBe(dash);
  });

  it('draws the lines between smooth faces lighter, like its sharp edges, or not at all (F-109)', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10), body('b', 10, true)]);
    const look = (index: number) => {
      const [, sharp, smooth] = layer.group.children[index]!.children as Mesh[];
      const opacity = (m: Mesh) => (m.material as { opacity: number }).opacity;
      return { visible: smooth!.visible, share: opacity(smooth!) / opacity(sharp!) };
    };
    // As much lighter for a part that waits, whose edges are faint already.
    for (const index of [0, 1]) {
      expect(look(index).visible).toBe(true);
      expect(look(index).share).toBeCloseTo(0.3);
    }
    layer.setSmoothLines('sharp');
    expect([look(0), look(1)]).toEqual([{ visible: true, share: 1 }, { visible: true, share: 1 }]);
    layer.setSmoothLines('hidden');
    expect([look(0).visible, look(1).visible]).toEqual([false, false]);
    // A body that arrives later follows the setting.
    layer.set([body('c', 10)]);
    expect(look(0).visible).toBe(false);
  });

  it('dashes its edges in proportion to its size', () => {
    const layer = new GhostLayer();
    layer.set([body('small', 6)]);
    const small = layer.dash;
    layer.set([body('large', 60)]);
    expect(layer.dash).toBeCloseTo(small * 10, 6);
  });

  it('lets go of everything when the viewport closes', () => {
    const layer = new GhostLayer();
    layer.set([body('a', 10)]);
    const disposed = disposals(layer);
    layer.dispose();
    expect(disposed()).toBe(3);
    expect(layer.size).toBe(0);
  });
});
