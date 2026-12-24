import { readFileSync } from 'node:fs';
import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, MeshBasicMaterial, Raycaster, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { Cover, type Vec3 } from './cover';
import { parseMesh, type ParsedMesh } from './mesh';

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

  it('holds a mesh without a triangle', () => {
    expect(new Cover({ positions: new Float32Array(), triangles: new Uint32Array() }).crosses([0, 0, 1], [0, 0, 0], 1)).toBe(false);
  });
});
