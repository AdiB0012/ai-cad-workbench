import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { Cover, type Vec3 } from './cover';
import { parseMesh, type ParsedMesh } from './mesh';
import { edgeSpots, faceSpots } from './spots';

/** A mesh as the geometry worker wrote it. */
function fixture(name: string): ParsedMesh {
  const bytes = readFileSync(new URL(`./fixtures/${name}.bin`, import.meta.url));
  return parseMesh(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

/** A plate with a hole through its middle, 60 × 40 × 6 mm from the origin. */
const plateWithHole = () => fixture('plate-with-hole');
/** A block of 60 × 40 × 20 mm from the origin with a hole of 3.4 mm through its middle, as a screw M3 goes through. */
const blockWithNarrowHole = () => fixture('block-with-narrow-hole');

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

  it('lie at the mouth of a narrow hole too, all of its wall that shows from a corner of the view', () => {
    const mesh = blockWithNarrowHole();
    const wall = faceBy(mesh, (normals) => normals.every((n) => Math.abs(n[2]) < 0.01) && new Set(normals.map((n) => n[0].toFixed(1))).size > 2);
    const cover = new Cover(mesh);
    /** The spots of the wall that show from `eye`. */
    const seen = (eye: Vec3) =>
      faceSpots(mesh, wall).filter(({ at, normal }) => {
        const way = at.map((c, i) => c - eye[i]!);
        return normal!.reduce((sum, n, i) => sum + n * way[i]!, 0) < 0 && !cover.crosses(eye, at, 0.9995);
      });
    for (const eye of [[230, -180, 210], [-170, 220, 210], [230, -180, -190]] as Vec3[]) {
      const mouth = eye[2] > 0 ? 20 : 0;
      expect(seen(eye).length, eye.join()).toBeGreaterThan(2);
      for (const { at } of seen(eye)) expect(Math.abs(at[2] - mouth)).toBeLessThan(2.4);
    }
    // From the side the block hides all of it.
    expect(seen([30, -300, 10])).toEqual([]);
    // One that looks into the hole is still pointed at inside it, not at its rim.
    expect(Math.abs(seen([30, 20, 300])[0]!.at[2] - 10)).toBeLessThan(5);
  });

  it('are none on a face that something covers up to its rim', () => {
    const mesh = parseMesh(boxMesh([0, 0, 0], [60, 40, 6]));
    const lid = new Cover(parseMesh(boxMesh([0, 0, 6], [60, 40, 10])));
    const eye: Vec3 = [230, -180, 210];
    expect(faceSpots(mesh, 1).filter(({ at }) => !lid.crosses(eye, at, 0.9995))).toEqual([]);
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
