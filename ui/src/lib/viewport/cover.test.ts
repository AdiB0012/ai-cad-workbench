import { readFileSync } from 'node:fs';
import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, MeshBasicMaterial, Raycaster, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { Cover, type Vec3 } from './cover';
import { faceOf, parseMesh, type ParsedMesh } from './mesh';

/** A mesh as the geometry worker wrote it. */
function fixture(name: string): ParsedMesh {
  const bytes = readFileSync(new URL(`./fixtures/${name}.bin`, import.meta.url));
  return parseMesh(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

/** The shares of the way at which Three.js's own search meets the mesh. */
function crossings({ positions, triangles }: ParsedMesh, from: Vec3, to: Vec3): number[] {
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', new BufferAttribute(positions, 3));
  geometry.setIndex(new BufferAttribute(triangles, 1));
  const [eye, end] = [new Vector3(...from), new Vector3(...to)];
  const caster = new Raycaster(eye, end.clone().sub(eye).normalize());
  return caster.intersectObject(new Mesh(geometry, new MeshBasicMaterial({ side: DoubleSide }))).map((hit) => hit.distance / eye.distanceTo(end));
}

describe('Cover', () => {
  it('finds what Three.js finds, from every side of a real mesh', () => {
    for (const mesh of [fixture('rounded-plate'), fixture('plate-with-hole')]) {
      const cover = new Cover(mesh);
      let hidden = 0;
      for (let i = 0; i < 400; i += 1) {
        // Spread over a sphere, the same each run.
        const [turn, height] = [i * 2.4, 1 - (2 * i + 1) / 400];
        const round = Math.sqrt(1 - height * height);
        const from: Vec3 = [150 * round * Math.cos(turn), 150 * round * Math.sin(turn), 150 * height];
        const to: Vec3 = [(i % 7) * 11 - 33, (i % 5) * 9 - 18, (i % 4) * 2.1 - 0.15];
        const found = crossings(mesh, from, to).some((share) => share < 0.99);
        expect(cover.crosses(from, to, 0.99), `way ${i}`).toBe(found);
        hidden += found ? 1 : 0;
      }
      expect(hidden).toBeGreaterThan(50);
      expect(hidden).toBeLessThan(400);
    }
  });

  it('leaves out what lies past the reach and what is cut off', () => {
    const cover = new Cover(parseMesh(boxMesh([0, 0, 0], [10, 10, 10])));
    const [above, below]: Vec3[] = [
      [5, 5, 110],
      [5, 5, 0],
    ];
    // The top lies 100 of 110 mm along the way.
    expect(cover.crosses(above!, below!, 0.95)).toBe(true);
    expect(cover.crosses(above!, below!, 0.9)).toBe(false);
    expect(cover.crosses(above!, below!, 0.95, (share) => 110 - share * 110 > 5)).toBe(false);
    // The back of a face hides too: a cut shows the inside of the far side.
    expect(cover.crosses([5, 5, 5], [5, 5, 60], 1)).toBe(true);
    // Beside the box, and along one of its sides.
    expect(cover.crosses([20, 5, 110], [20, 5, 0], 1)).toBe(false);
  });

  it('finds the first face a click meets as Three.js does, from every side of a real mesh (F-110)', () => {
    for (const mesh of [fixture('rounded-plate'), fixture('plate-with-hole')]) {
      const geometry = new BufferGeometry();
      geometry.setAttribute('position', new BufferAttribute(mesh.positions, 3));
      geometry.setIndex(new BufferAttribute(mesh.triangles, 1));
      const body = new Mesh(geometry, new MeshBasicMaterial());
      const cover = new Cover(mesh);
      let met = 0;
      for (let i = 0; i < 400; i += 1) {
        const [turn, height] = [i * 2.4, 1 - (2 * i + 1) / 400];
        const round = Math.sqrt(1 - height * height);
        const from = new Vector3(150 * round * Math.cos(turn), 150 * round * Math.sin(turn), 150 * height);
        // Off the edges of the plate, where the last digits decide.
        const way = new Vector3((i % 7) * 11 - 32.83, (i % 5) * 9 - 17.71, (i % 4) * 2.1 - 0.15).sub(from).normalize();
        const hit = new Raycaster(from, way).intersectObject(body)[0];
        const found = cover.first(from.toArray(), way.toArray(), Infinity);
        expect(found?.share, `way ${i}`).toEqual(hit && expect.closeTo(hit.distance, 3));
        // On an edge between two triangles either may be the first.
        if (hit && found) expect(faceOf(mesh.faceStart, found.triangle)).toBe(faceOf(mesh.faceStart, hit.faceIndex!));
        met += hit ? 1 : 0;
      }
      expect(met).toBeGreaterThan(50);
      expect(met).toBeLessThan(400);
    }
  });

  it('gives no face from behind, past the reach or cut off as the first', () => {
    const cover = new Cover(parseMesh(boxMesh([0, 0, 0], [10, 10, 10])));
    const down: Vec3 = [0, 0, -1];
    expect(cover.first([5, 5, 110], down, Infinity)?.share).toBeCloseTo(100);
    expect(cover.first([5, 5, 110], down, 99)).toBeNull();
    // From inside, the bottom shows its back.
    expect(cover.first([5, 5, 5], down, Infinity)).toBeNull();
    expect(cover.first([5, 5, 110], down, Infinity, (share) => share < 105)).toBeNull();
  });

  it('holds a mesh without a triangle', () => {
    const empty = new Cover({ positions: new Float32Array(), triangles: new Uint32Array() });
    expect(empty.crosses([0, 0, 1], [0, 0, 0], 1)).toBe(false);
    expect(empty.first([0, 0, 1], [0, 0, -1], 1)).toBeNull();
  });
});
