import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import type { PartMesh } from '../core/types';
import type { LoadedBody } from '../viewport/loader';
import { parseMesh, type ParsedMesh } from '../viewport/mesh';
import { contactOf, isFlat } from './contact';

type Vec3 = [number, number, number];

/** A box as a part, its faces named after the way they look: `right`, `left`, and `f0` on for the others. */
function part(id: string, from: Vec3, to: Vec3, handle = id): { mesh: PartMesh; loaded: LoadedBody } {
  const parsed = parseMesh(boxMesh(from, to));
  const names = Array.from({ length: 6 }, (_, face) => [{ 1: 'right', [-1]: 'left' }[acrossX(parsed, face)] ?? `f${face}`]);
  return {
    mesh: {
      part: id,
      state: 'ready',
      error: null,
      bodies: [{ body: 'main', handle, triangles: 12, faces: names, edges: [], standard_part: false }],
    },
    loaded: { part: id, handle, mesh: parsed, waiting: false, standard: false },
  };
}

/** How far a face of a box looks along X: 1, -1 or 0. */
function acrossX(mesh: ParsedMesh, face: number): number {
  return Math.round(mesh.normals[3 * mesh.triangles[3 * mesh.faceStart[face]!]!]!);
}

const front = part('front', [0, 0, 0], [60, 80, 5]);
const rear = part('rear', [60, 0, 0], [120, 80, 5]);
const meshes = [front.mesh, rear.mesh];
const loaded = [front.loaded, rear.loaded];
const CUT = { a: { part: 'front', face: 'right' }, b: { part: 'rear', face: 'left' } };

describe('where two pieces touch (F-507)', () => {
  it('is found from a face and from a whole part, by the names of both faces', () => {
    expect(contactOf({ a: CUT.a, b: null }, meshes, loaded)).toEqual(CUT);
    expect(contactOf({ part: 'front' }, meshes, loaded)).toEqual(CUT);
    expect(contactOf({ part: 'rear' }, meshes, loaded)).toEqual({ a: CUT.b, b: CUT.a });
  });

  it('is nowhere for another face, a gap, or a part that is gone', () => {
    expect(contactOf({ a: { part: 'front', face: 'left' }, b: null }, meshes, loaded)).toBeNull();
    const away = part('rear', [61, 0, 0], [120, 80, 5]);
    expect(contactOf({ part: 'front' }, [front.mesh, away.mesh], [front.loaded, away.loaded])).toBeNull();
    expect(contactOf({ part: 'gone' }, meshes, loaded)).toBeNull();
  });

  it('is nowhere while the meshes are not the ones of the model', () => {
    // A rebuild gave the rear half a new mesh that is not loaded yet.
    const rebuilt = part('rear', [60, 0, 0], [120, 80, 5], 'newer');
    expect(contactOf({ part: 'front' }, [front.mesh, rebuilt.mesh], loaded)).toBeNull();
    expect(contactOf({ part: 'front' }, meshes, [])).toBeNull();
  });

  it('names the part it started from when two parts share a mesh', () => {
    const twin = part('twin', [0, 0, 0], [60, 80, 5], 'front');
    const all = [twin.mesh, ...meshes];
    expect(contactOf({ part: 'front' }, all, [twin.loaded, ...loaded])?.a?.part).toBe('front');
    expect(contactOf({ part: 'twin' }, all, [twin.loaded, ...loaded])?.a?.part).toBe('twin');
  });

  it('knows a flat face, and leaves one without a mesh to the core', () => {
    expect(isFlat(CUT.a, meshes, loaded)).toBe(true);
    const bent = part('front', [0, 0, 0], [60, 80, 5]);
    const { mesh } = bent.loaded;
    const right = bent.mesh.bodies[0]!.faces.findIndex(([name]) => name === 'right');
    mesh.normals.set([0.8, 0.6, 0], 3 * mesh.triangles[3 * mesh.faceStart[right]! + 1]!);
    expect(isFlat(CUT.a, meshes, [bent.loaded])).toBe(false);
    expect(isFlat(CUT.a, meshes, [])).toBe(true);
  });
});
