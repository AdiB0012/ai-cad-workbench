import { describe, expect, it } from 'vitest';
import { Box3, type LineBasicMaterial, LineDashedMaterial, LineSegments, Mesh, type Object3D } from 'three';
import type { PlateArea } from '../core';
import { PlateLayer } from './plate';

const P1S: PlateArea = {
  size_mm: [256, 250],
  height_mm: 250,
  edge_margin_mm: 5,
  zones: [{ name: 'Filament cutter stopper', min_mm: [0, 0], max_mm: [18, 28] }],
};
const drawing = (area: Partial<PlateArea> = {}) => ({ area: { ...P1S, ...area }, lengths: ['256 mm', '250 mm'] as [string, string] });
const boxOf = (object: Object3D | undefined) => {
  const { min, max } = new Box3().expandByObject(object!);
  return [min.x, min.y, max.x, max.y];
};

describe('the print plate in the viewport (F-801)', () => {
  it('is as large as the area the printer prints on, just below the part', () => {
    const layer = new PlateLayer();
    expect(layer.shown).toBe(false);
    expect(layer.box.isEmpty()).toBe(true);
    layer.set(drawing());
    expect(layer.shown).toBe(true);
    expect([layer.box.min.toArray(), layer.box.max.toArray()]).toEqual([[0, 0, 0], [256, 250, 0]]);
    const drawn = new Box3().expandByObject(layer.group);
    expect(boxOf(layer.group)).toEqual([0, 0, 256, 250]);
    expect(drawn.max.z).toBeLessThan(0);
  });

  it('tints each exclusion zone where it is (F-802), and dashes the margin to keep free', () => {
    const layer = new PlateLayer();
    layer.set(drawing());
    const [, zone, ...more] = layer.group.children.filter((c) => c instanceof Mesh);
    expect(boxOf(zone)).toEqual([0, 0, 18, 28]);
    expect(more).toEqual([]);
    const dashed = () => layer.group.children.filter((c) => c instanceof LineSegments && c.material instanceof LineDashedMaterial);
    expect(dashed().map(boxOf)).toEqual([[5, 5, 251, 245]]);
    layer.set(drawing({ edge_margin_mm: 0, zones: [] }));
    expect(dashed()).toEqual([]);
    expect(layer.group.children.filter((c) => c instanceof Mesh)).toHaveLength(1);
  });

  it('draws again in the colours of another theme, and lets go of what it drew', () => {
    const layer = new PlateLayer();
    layer.set(drawing());
    let disposed = 0;
    const pieces = layer.group.children.length;
    layer.group.traverse((o) => (o as LineSegments).geometry?.addEventListener('dispose', () => (disposed += 1)));
    layer.setColors({ sheet: '#111111', grid: '#222222', edge: '#333333', zone: '#ff0000', text: '#444444', behind: '#000000' });
    expect(disposed).toBe(pieces);
    expect(layer.group.children).toHaveLength(pieces);
    const [, zone] = layer.group.children.filter((c): c is Mesh => c instanceof Mesh);
    expect((zone!.material as LineBasicMaterial).color.getHexString()).toBe('ff0000');
    layer.dispose();
    expect(layer.shown).toBe(false);
    expect(layer.group.children).toEqual([]);
  });
});
