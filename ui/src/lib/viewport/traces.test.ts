import { describe, expect, it } from 'vitest';
import type { Mesh } from 'three';
import { LineMaterial } from 'three/addons/lines/LineMaterial.js';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import type { Vec3 } from '../core';
import { TraceLayer } from './traces';

const EDGE: Vec3[] = [[0, 0, 10], [50, 0, 30], [100, 0, 35]];
const lines = (layer: TraceLayer) => layer.group.children.filter((child): child is LineSegments2 => child instanceof LineSegments2);
const color = (line: Mesh) => (line.material as LineMaterial).color.getHexString();

describe('the lines traced on a blueprint, in the view (F-700, F-101)', () => {
  it('draws each with a rim, over the model, and nothing of a line that is none yet', () => {
    const layer = new TraceLayer();
    layer.setColors({ line: '#111111', stands_out: '#222222', wrong: '#333333', behind: '#ffffff' });
    layer.set({ lines: [{ along_mm: EDGE, stands_out: false }, { along_mm: EDGE, stands_out: true }, { along_mm: [[0, 0, 0]], stands_out: true }], dots: null, tags: [] });
    expect(lines(layer).map(color)).toEqual(['ffffff', '111111', 'ffffff', '222222']);
    for (const line of lines(layer)) expect(line.material).toMatchObject({ depthTest: false, depthWrite: false });
    // Two straight steps between three places.
    expect(lines(layer)[0]!.geometry.getAttribute('instanceStart').count).toBe(2);
    // The one that stands out lies over the others, and each over its rim.
    const [rim, plain, , strong] = lines(layer).map((line) => line.renderOrder);
    expect(rim! < plain! && plain! < strong!).toBe(true);
    layer.set({ lines: [], dots: null, tags: [] });
    expect(layer.group.children).toEqual([]);
    layer.dispose();
  });
});
