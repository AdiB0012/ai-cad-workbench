import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { MeshError, edgeLines, parseMesh } from './mesh';

/** A mesh as the geometry worker wrote it. */
function fixture(name: string): ArrayBuffer {
  const bytes = readFileSync(new URL(`./fixtures/${name}.bin`, import.meta.url));
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
}

/** A plate with a hole, 60 × 40 × 6 mm. */
const workerPlate = () => fixture('plate-with-hole');
/** The plate `golden/shapes/requests/rounded_plate.json` makes: round corners, and a rounded edge around its top. */
const roundedPlate = () => fixture('rounded-plate');

/** Every triangle's winding normal, dotted with the way out of the box's middle. */
function outward(mesh: ReturnType<typeof parseMesh>, centre: [number, number, number]): number[] {
  const p = (i: number) => [0, 1, 2].map((k) => mesh.positions[3 * i + k]!);
  const out: number[] = [];
  for (let t = 0; t < mesh.triangles.length; t += 3) {
    const [a, b, c] = [p(mesh.triangles[t]!), p(mesh.triangles[t + 1]!), p(mesh.triangles[t + 2]!)];
    const u = [b[0]! - a[0]!, b[1]! - a[1]!, b[2]! - a[2]!];
    const v = [c[0]! - a[0]!, c[1]! - a[1]!, c[2]! - a[2]!];
    const n = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!];
    const mid = [0, 1, 2].map((k) => (a[k]! + b[k]! + c[k]!) / 3 - centre[k]!);
    out.push(n[0]! * mid[0]! + n[1]! * mid[1]! + n[2]! * mid[2]!);
  }
  return out;
}

describe('parseMesh', () => {
  it('reads a mesh the geometry worker wrote', () => {
    const mesh = parseMesh(workerPlate());
    expect(mesh.faceStart.length - 1).toBe(7);
    expect(mesh.triangles.length / 3).toBe(160);
    expect(mesh.faceStart.at(-1)).toBe(160);
    // The plate spans 60 × 40 × 6 mm.
    const xs = mesh.positions.filter((_, i) => i % 3 === 0);
    const zs = mesh.positions.filter((_, i) => i % 3 === 2);
    expect([Math.min(...xs), Math.max(...xs)]).toEqual([0, 60]);
    expect([Math.min(...zs), Math.max(...zs)]).toEqual([0, 6]);
    // The hole's seam lies between its wall and itself.
    const pairs = Array.from({ length: mesh.edgeFaces.length / 2 }, (_, i) => [mesh.edgeFaces[2 * i], mesh.edgeFaces[2 * i + 1]]);
    expect(pairs).toContainEqual([6, 6]);
  });

  it('reads the mocked core\'s box, wound outward', () => {
    const mesh = parseMesh(boxMesh([0, 0, 0], [10, 20, 4]));
    expect(mesh.faceStart.length - 1).toBe(6);
    expect(mesh.triangles.length / 3).toBe(12);
    expect(mesh.edgeFaces.length / 2).toBe(12);
    expect(outward(mesh, [5, 10, 2]).every((d) => d > 0)).toBe(true);
    // Each edge lies between two different faces.
    for (let i = 0; i < mesh.edgeFaces.length; i += 2) {
      expect(mesh.edgeFaces[i]).not.toBe(mesh.edgeFaces[i + 1]);
    }
  });

  it('refuses bytes that are not a whole mesh', () => {
    const good = boxMesh([0, 0, 0], [1, 1, 1]);
    const broken = (change: (bytes: DataView) => void, size = good.byteLength) => {
      const copy = good.slice(0, size);
      change(new DataView(copy));
      return () => parseMesh(copy);
    };
    expect(() => parseMesh(new ArrayBuffer(8))).toThrow(MeshError);
    expect(broken((b) => b.setUint8(0, 0x58))).toThrow('not a mesh file');
    expect(broken((b) => b.setUint32(4, 1, true))).toThrow('layout 1');
    expect(broken(() => {}, good.byteLength - 4)).toThrow('cut short');
    // A triangle that points past the vertices.
    const vertices = 24;
    expect(broken((b) => b.setUint32(32 + 2 * 4 * 3 * vertices, 999, true))).toThrow('vertex');
    const longer = new Uint8Array(good.byteLength + 4);
    longer.set(new Uint8Array(good));
    expect(() => parseMesh(longer.buffer)).toThrow('after its last section');
  });
});

describe('edgeLines', () => {
  it('turns each edge polyline into line segments, and names the edge of each', () => {
    const box = parseMesh(boxMesh([0, 0, 0], [1, 1, 1]));
    // Twelve sharp edges of two points: one segment each.
    const { points, edges } = edgeLines(box, false);
    expect(points.length).toBe(12 * 6);
    expect(Array.from(edges)).toEqual([...Array(12).keys()]);
    expect(edgeLines(box, true)).toEqual({ points: new Float32Array(), edges: new Uint32Array() });
  });

  it('leaves out the seam that closes the hole, also from the smooth edges', () => {
    const plate = parseMesh(workerPlate());
    const seams = Array.from(plate.edgeSmooth.keys()).filter((i) => plate.edgeFaces[2 * i] === plate.edgeFaces[2 * i + 1]);
    expect(seams).toHaveLength(1);
    expect(plate.edgeSmooth[seams[0]!]).toBe(1);
    const { points, edges } = edgeLines(plate, false);
    expect(new Set(edges)).toEqual(new Set(Array.from(plate.edgeSmooth.keys()).filter((i) => i !== seams[0])));
    expect(points.length).toBe(edges.length * 6);
    expect(edgeLines(plate, true).edges).toHaveLength(0);
  });

  it('tells the borders of a rounding from the sharp edges', () => {
    const plate = parseMesh(roundedPlate());
    const heights = (smooth: boolean) => {
      const { points } = edgeLines(plate, smooth);
      return new Set(Array.from(points).filter((_, i) => i % 3 === 2).map((z) => Math.round(z * 100) / 100));
    };
    // The bottom of the plate is sharp, and so is the 3 mm hole in the
    // middle of a side. Its top, at 6 mm, is flat inside its rounded edge.
    expect([Math.min(...heights(false)), Math.max(...heights(false))]).toEqual([0, 4.5]);
    expect(heights(true)).toContain(6);
    const [sharp, smooth] = [edgeLines(plate, false), edgeLines(plate, true)];
    expect([new Set(sharp.edges).size, new Set(smooth.edges).size]).toEqual([10, 32]);
  });
});

describe('faceOf', () => {
  it('finds the face a triangle belongs to', async () => {
    const { faceOf } = await import('./scene');
    const box = parseMesh(boxMesh([0, 0, 0], [1, 1, 1]));
    // Two triangles per face of a box.
    expect([0, 1, 2, 3, 11].map((t) => faceOf(box.faceStart, t))).toEqual([0, 0, 1, 1, 5]);
    const plate = parseMesh(workerPlate());
    for (let f = 0; f + 1 < plate.faceStart.length; f += 1) {
      for (let t = plate.faceStart[f]!; t < plate.faceStart[f + 1]!; t += 1) {
        expect(faceOf(plate.faceStart, t)).toBe(f);
      }
    }
  });
});
