import { describe, expect, it } from 'vitest';
import type { ShockView } from '../core';
import type { ParsedMesh } from './mesh';
import { stretched } from './stroke';

// Three faces along X, each of one triangle: the housing from 0 to 10, the
// spring from 10 to 50 and the rod from 40 to 60. An edge runs along each.
const [housing, spring, rod] = [[0, 10], [10, 50], [40, 60]] as const;
const line = ([from, to]: readonly [number, number]) => [from, 0, 0, to, 0, 0];
const mesh = {
  positions: Float32Array.from([housing, spring, rod].flatMap(([from, to]) => [from, 1, 0, (from + to) / 2, 0, 1, to, 1, 0])),
  triangles: Uint32Array.from([0, 1, 2, 3, 4, 5, 6, 7, 8]),
  faceStart: Uint32Array.from([0, 1, 2, 3]),
  edgePoints: Float32Array.from([housing, spring, rod].flatMap(line)),
  edgeStart: Uint32Array.from([0, 2, 4, 6]),
  edgeFaces: Uint32Array.from([0, 0, 1, 1, 2, 2]),
} as ParsedMesh;
const names = [['damper.body'], ['damper.spring'], ['damper.rod', 'damper[m2].wall']];
const shock: ShockView = { rod: 'shock/damper', length_mm: 60, shortest_mm: 40, longest_mm: 70, rod_faces: ['.rod', '[m2].wall'], spring_faces: ['.spring'] };
const along = (points: Float32Array) => [...points].filter((_, i) => i % 3 === 0);

describe('a shock at another length', () => {
  it('slides its rod, and the spring gets shorter between the two ends', () => {
    const short = stretched(mesh, names, shock, -20);
    expect(along(short.positions)).toEqual([0, 5, 10, 10, 20, 30, 20, 30, 40]);
    expect(along(short.edgePoints)).toEqual([0, 10, 10, 30, 20, 40]);
    expect(along(stretched(mesh, names, shock, 10).positions)).toEqual([0, 5, 10, 10, 35, 60, 50, 60, 70]);
  });

  it('leaves the loaded mesh, and all that is not a place along it, as it is', () => {
    const before = [...mesh.positions];
    const { triangles, positions } = stretched(mesh, names, shock, -20);
    expect([...mesh.positions]).toEqual(before);
    expect(triangles).toBe(mesh.triangles);
    expect([...positions].filter((_, i) => i % 3 !== 0)).toEqual(before.filter((_, i) => i % 3 !== 0));
  });
});
