import { Group, LineSegments, Mesh, MeshStandardMaterial, Plane, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { ClashLayer, type ClashDrawing } from './clash';
import { parseMesh } from './mesh';

const OVERLAP: ClashDrawing = {
  kind: 'overlap',
  things: [new Set(['a']), new Set(['b'])],
  shape: { mesh: parseMesh(boxMesh([0, 0, 0], [10, 4, 1])), pose: { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [100, 0, 0] } },
  gap: null,
  faces: [],
  at: [105, 2, 0.5],
  reach: 6,
};
const GAP: ClashDrawing = { ...OVERLAP, kind: 'close', shape: null, gap: [[0, 0, 0], [0, 0, 0.3]], at: [0, 0, 0.15], reach: 0.15 };

function drawn(layer: ClashLayer): { meshes: Mesh[]; lines: LineSegments[] } {
  const all: { meshes: Mesh[]; lines: LineSegments[] } = { meshes: [], lines: [] };
  layer.group.traverse((o) => {
    if (o instanceof LineSegments) all.lines.push(o);
    else if (o instanceof Mesh) all.meshes.push(o);
  });
  return all;
}

describe('what the view marks of a collision (F-112)', () => {
  it('draws what two parts share where they stand, over them, in the colour of a failure', () => {
    const layer = new ClashLayer();
    layer.setColors('#ff0000', '#ffaa00', '#ffffff');
    layer.set(OVERLAP);
    const { meshes, lines } = drawn(layer);
    expect([meshes.length, lines.length]).toEqual([1, 1]);
    const at = new Vector3().setFromMatrixPosition(meshes[0]!.parent!.matrix);
    expect(at.toArray()).toEqual([100, 0, 0]);
    expect((meshes[0]!.material as MeshStandardMaterial).color.getHexString()).toBe('ff0000');
    expect(meshes[0]!.renderOrder).toBeGreaterThan(0);
  });

  it('draws the way across a gap, and nothing once it is taken away', () => {
    const layer = new ClashLayer();
    layer.set(GAP);
    const { meshes, lines } = drawn(layer);
    expect([meshes.length, lines.length]).toEqual([0, 1]);
    expect([...lines[0]!.geometry.getAttribute('position').array]).toEqual([0, 0, 0, 0, 0, Math.fround(0.3)]);
    expect(layer.shown).toBe(GAP);
    layer.set(null);
    expect(layer.group.children).toEqual([]);
    expect(layer.shown).toBeNull();
  });

  it('cuts what two parts share as the parts are cut', () => {
    const layer = new ClashLayer();
    const planes = [new Plane()];
    layer.set(OVERLAP);
    layer.setClipping(planes);
    const group = layer.group.children.find((child) => child instanceof Group)!;
    expect(group.children.map((child) => ((child as Mesh).material as MeshStandardMaterial).clippingPlanes)).toEqual([planes, planes]);
  });
});
