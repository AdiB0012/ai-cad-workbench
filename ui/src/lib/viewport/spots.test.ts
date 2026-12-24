import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import type { Vec3 } from './cover';
import { parseMesh, type ParsedMesh } from './mesh';
import { edgeSpots, faceSpots } from './spots';

/** A plate with a hole through its middle, 60 × 40 × 6 mm from the origin, as the geometry worker wrote it. */
function plateWithHole(): ParsedMesh {
  const bytes = readFileSync(new URL('./fixtures/plate-with-hole.bin', import.meta.url));
  return parseMesh(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

const near = (a: Vec3, b: Vec3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
/** The mesh's face of these triangles that looks along `way` everywhere, or the round one. */
const faceBy = (mesh: ParsedMesh, test: (normals: Vec3[]) => boolean) =>
  Array.from({ length: mesh.faceStart.length - 1 }, (_, face) => face).find((face) => test(faceSpots(mesh, face).map((s) => s.normal!)))!;

describe('faceSpots', () => {
  it('starts in the middle of a flat face and spreads over it', () => {
    const mesh = parseMesh(boxMesh([0, 0, 0], [60, 40, 6]));
    // The box's second face is its top.
    const spots = faceSpots(mesh, 1);
    expect(near(spots[0]!.at, [30, 20, 6])).toBeLessThan(1e-4);
    expect(spots.length).toBeGreaterThan(5);
    for (const { at, normal } of spots) {
      expect(at[2]).toBeCloseTo(6, 5);
      expect(near(normal!, [0, 0, 1])).toBeLessThan(1e-6);
    }
    // Something on the middle of the face leaves a spot near each corner.
    for (const corner of [[0, 0, 6], [60, 0, 6], [60, 40, 6], [0, 40, 6]] as Vec3[]) {
      expect(Math.min(...spots.map((s) => near(s.at, corner)))).toBeLessThan(20);
    }
  });

  it('never points into a hole', () => {
    const mesh = plateWithHole();
    const top = faceBy(mesh, (normals) => normals.every((n) => n[2] > 0.99));
    const wall = faceBy(mesh, (normals) => normals.every((n) => Math.abs(n[2]) < 0.01) && new Set(normals.map((n) => n[0].toFixed(1))).size > 2);
    const holeAt = faceSpots(mesh, wall).map((s) => s.at);
    // The wall's spots look to its axis from all round.
    const [x, y] = [0, 1].map((axis) => (Math.min(...holeAt.map((p) => p[axis]!)) + Math.max(...holeAt.map((p) => p[axis]!))) / 2);
    const radius = Math.max(...holeAt.map((p) => Math.hypot(p[0] - x!, p[1] - y!)));
    expect(faceSpots(mesh, wall).some((s) => s.normal![0] > 0.5) && faceSpots(mesh, wall).some((s) => s.normal![0] < -0.5)).toBe(true);
    for (const { at } of faceSpots(mesh, top)) {
      expect(Math.hypot(at[0] - x!, at[1] - y!)).toBeGreaterThan(radius * 0.9);
    }
  });

  it('has none for a face the mesh does not have', () => {
    expect(faceSpots(plateWithHole(), 99)).toEqual([]);
  });
});

describe('edgeSpots', () => {
  it('lie on the edges between the two faces, the middle one first', () => {
    const mesh = parseMesh(boxMesh([0, 0, 0], [60, 40, 6]));
    // The top and the front.
    const spots = edgeSpots(mesh, [1], [2]);
    expect(near(spots[0]!.at, [30, 0, 6])).toBeLessThan(1e-4);
    expect(spots.every(({ at, normal }) => at[1] === 0 && at[2] === 6 && normal === null)).toBe(true);
    expect(edgeSpots(mesh, [2], [1])).toEqual(spots);
    // The top and the bottom share none.
    expect(edgeSpots(mesh, [1], [0])).toEqual([]);
  });
});
