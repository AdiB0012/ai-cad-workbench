import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { flat, touching, type BodyFace } from './facing';
import type { LoadedBody } from './loader';
import { parseMesh, type ParsedMesh } from './mesh';

type Vec3 = [number, number, number];
const box = (handle: string, from: Vec3, to: Vec3): LoadedBody => ({ part: handle, handle, mesh: parseMesh(boxMesh(from, to)), waiting: false, standard: false });

/** The face of a box whose outward normal is `normal`. */
function side(mesh: ParsedMesh, normal: Vec3): number {
  for (let face = 0; face + 1 < mesh.faceStart.length; face += 1) {
    const corner = mesh.triangles[3 * mesh.faceStart[face]!]!;
    if (normal.every((n, i) => Math.abs(mesh.normals[3 * corner + i]! - n) < 1e-6)) return face;
  }
  throw new Error('no such side');
}

/** The face that lies against `face`. */
const facing = (face: BodyFace, bodies: Parameters<typeof touching>[1]) => touching([face], bodies)?.b ?? null;

// Two halves of a plate that meet at x = 60.
const front = box('front', [0, 0, 0], [60, 80, 5]);
const rear = box('rear', [60, 0, 0], [120, 80, 5]);
const right = { part: 'front', handle: 'front', face: side(front.mesh, [1, 0, 0]) };
const left = { part: 'rear', handle: 'rear', face: side(rear.mesh, [-1, 0, 0]) };

describe('the face against another one (F-507)', () => {
  it('is the other side of a cut, from both sides', () => {
    expect(facing(right, [front, rear])).toEqual(left);
    expect(facing(left, [front, rear])).toEqual(right);
  });

  it('is the one that shares most with it', () => {
    const small = box('small', [60, 70, 0], [90, 80, 5]);
    expect(facing(right, [front, small, rear])).toEqual(left);
    expect(facing(right, [front, small])).toEqual({ part: 'small', handle: 'small', face: side(small.mesh, [-1, 0, 0]) });
  });

  it('is found from all faces of a piece, with the side of the piece it lies against', () => {
    const all = Array.from({ length: 6 }, (_, face) => ({ part: 'front', handle: 'front', face }));
    expect(touching(all, [front, rear])).toEqual({ a: right, b: left });
    // A lug that stands on the plate touches it with less than the cut does.
    const lug = box('lug', [0, 0, 5], [10, 10, 20]);
    expect(touching(all, [front, lug, rear])).toEqual({ a: right, b: left });
    expect(touching(all, [front, lug])?.b.handle).toBe('lug');
    expect(touching(all, [front])).toBeNull();
    expect(touching([], [front, rear])).toBeNull();
  });

  it('is none where nothing touches it', () => {
    // A bought part stands there for reference only (F-401).
    expect(facing(right, [front, { ...rear, standard: true }])).toBeNull();
    expect(facing(left, [front, { ...rear, standard: true }])).toBeNull();
    expect(facing(right, [front])).toBeNull();
    // 0.2 mm apart, beside it on the same plane, and on the plane but looking the same way.
    expect(facing(right, [front, box('gap', [60.2, 0, 0], [120, 80, 5])])).toBeNull();
    expect(facing(right, [front, box('beside', [60, 80, 0], [120, 160, 5])])).toBeNull();
    expect(facing(right, [front, box('inside', [10, 10, 1], [60, 20, 4])])).toBeNull();
    expect(facing({ part: 'gone', handle: 'gone', face: 0 }, [front, rear])).toBeNull();
  });

  it('takes a hair of a gap as touching', () => {
    expect(facing(right, [front, box('rear', [60.01, 0, 0], [120, 80, 5])])).toEqual(left);
  });

  it('is none where only the boxes around two faces overlap', () => {
    // The cut of an L: the triangles of the front's face leave out a corner, where the other body lies.
    const cut = box('front', [0, 0, 0], [60, 80, 5]);
    const first = cut.mesh.faceStart[right.face]!;
    const corners = [0, 1, 2].map((k) => [1, 2].map((axis) => cut.mesh.positions[3 * cut.mesh.triangles[3 * first + k]! + axis]!));
    // The far corner of the face's first triangle is the one its second triangle does not have.
    cut.mesh.triangles.copyWithin(3 * (first + 1), 3 * first, 3 * (first + 1));
    const [y, z] = [0, 1].map((axis) => corners.reduce((sum, corner) => sum + corner[axis]!, 0) / 3) as [number, number];
    const on = box('other', [60, y - 2, z - 0.2], [90, y + 2, z + 0.2]);
    const off = box('other', [60, 80 - y - 2, 5 - z - 0.2], [90, 80 - y + 2, 5 - z + 0.2]);
    expect(facing(right, [cut, on])?.handle).toBe('other');
    expect(facing(right, [cut, off])).toBeNull();
    // The larger box does not win over the larger contact.
    const beside = box('beside', [60, 0, 0], [90, 80, 5]);
    expect(facing(right, [cut, off, beside])?.handle).toBe('beside');
  });

  it('is none for a round face', () => {
    // One corner of the face leans away, as on a curved one.
    const bent = box('front', [0, 0, 0], [60, 80, 5]);
    const corner = bent.mesh.triangles[3 * bent.mesh.faceStart[right.face]! + 1]!;
    expect(flat(bent.mesh, right.face)).toBe(true);
    bent.mesh.normals.set([0.8, 0.6, 0], 3 * corner);
    expect(flat(bent.mesh, right.face)).toBe(false);
    expect(facing(right, [bent, rear])).toBeNull();
    expect(facing(left, [bent, rear])).toBeNull();
  });
});
