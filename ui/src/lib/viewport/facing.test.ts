import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { touching } from './facing';
import { parseMesh, type ParsedMesh } from './mesh';
import type { FaceAt } from './scene';

type Vec3 = [number, number, number];
const box = (handle: string, from: Vec3, to: Vec3) => ({ handle, mesh: parseMesh(boxMesh(from, to)) });

/** The face of a box whose outward normal is `normal`. */
function side(mesh: ParsedMesh, normal: Vec3): number {
  for (let face = 0; face + 1 < mesh.faceStart.length; face += 1) {
    const corner = mesh.triangles[3 * mesh.faceStart[face]!]!;
    if (normal.every((n, i) => Math.abs(mesh.normals[3 * corner + i]! - n) < 1e-6)) return face;
  }
  throw new Error('no such side');
}

/** The face that lies against `face`. */
const facing = (face: FaceAt, bodies: Parameters<typeof touching>[1]) => touching([face], bodies)?.b ?? null;

// Two halves of a plate that meet at x = 60.
const front = box('front', [0, 0, 0], [60, 80, 5]);
const rear = box('rear', [60, 0, 0], [120, 80, 5]);
const right = { handle: 'front', face: side(front.mesh, [1, 0, 0]) };
const left = { handle: 'rear', face: side(rear.mesh, [-1, 0, 0]) };

describe('the face against another one (F-507)', () => {
  it('is the other side of a cut, from both sides', () => {
    expect(facing(right, [front, rear])).toEqual(left);
    expect(facing(left, [front, rear])).toEqual(right);
  });

  it('is the one that shares most with it', () => {
    const small = box('small', [60, 70, 0], [90, 80, 5]);
    expect(facing(right, [front, small, rear])).toEqual(left);
    expect(facing(right, [front, small])).toEqual({ handle: 'small', face: side(small.mesh, [-1, 0, 0]) });
  });

  it('is found from all faces of a piece, with the side of the piece it lies against', () => {
    const all = Array.from({ length: 6 }, (_, face) => ({ handle: 'front', face }));
    expect(touching(all, [front, rear])).toEqual({ a: right, b: left });
    // A lug that stands on the plate touches it with less than the cut does.
    const lug = box('lug', [0, 0, 5], [10, 10, 20]);
    expect(touching(all, [front, lug, rear])).toEqual({ a: right, b: left });
    expect(touching(all, [front, lug])?.b.handle).toBe('lug');
    expect(touching(all, [front])).toBeNull();
    expect(touching([], [front, rear])).toBeNull();
  });

  it('is none where nothing touches it', () => {
    expect(facing(right, [front])).toBeNull();
    // 0.2 mm apart, beside it on the same plane, and on the plane but looking the same way.
    expect(facing(right, [front, box('gap', [60.2, 0, 0], [120, 80, 5])])).toBeNull();
    expect(facing(right, [front, box('beside', [60, 80, 0], [120, 160, 5])])).toBeNull();
    expect(facing(right, [front, box('inside', [10, 10, 1], [60, 20, 4])])).toBeNull();
    expect(facing({ handle: 'gone', face: 0 }, [front, rear])).toBeNull();
  });

  it('takes a hair of a gap as touching', () => {
    expect(facing(right, [front, box('rear', [60.01, 0, 0], [120, 80, 5])])).toEqual(left);
  });

  it('is none for a round face', () => {
    // One corner of the face leans away, as on a curved one.
    const bent = box('front', [0, 0, 0], [60, 80, 5]);
    const corner = bent.mesh.triangles[3 * bent.mesh.faceStart[right.face]! + 1]!;
    bent.mesh.normals.set([0.8, 0.6, 0], 3 * corner);
    expect(facing(right, [bent, rear])).toBeNull();
    expect(facing(left, [bent, rear])).toBeNull();
  });
});
