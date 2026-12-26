import { Euler, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { Vec3 } from './cover';
import { shapeOf } from './face-shape';
import { faceNamed, lidBody } from './fixtures/screwed-lid';
import type { ParsedMesh } from './mesh';

/** A mesh of one face: `point` at each share of the turn and of the height, with its normal. */
function face(point: (turn: number, height: number) => { at: Vec3; normal: Vec3 }, turns = 1): ParsedMesh {
  const [around, up] = [24, 6];
  const [positions, normals, triangles]: number[][] = [[], [], []];
  for (let j = 0; j <= up; j += 1) {
    for (let i = 0; i <= around; i += 1) {
      const { at, normal } = point((2 * Math.PI * turns * i) / around, j / up);
      const length = Math.hypot(...normal);
      positions!.push(...at);
      normals!.push(...normal.map((c) => c / length));
      const k = j * (around + 1) + i;
      if (i < around && j < up) triangles!.push(k, k + 1, k + around + 1, k + 1, k + around + 2, k + around + 1);
    }
  }
  return {
    positions: Float32Array.from(positions!),
    normals: Float32Array.from(normals!),
    triangles: Uint32Array.from(triangles!),
    faceStart: Uint32Array.from([0, triangles!.length / 3]),
  } as ParsedMesh;
}

/** `mesh` turned and moved, as a part drawn on a slant. */
function moved(mesh: ParsedMesh, matrix: Matrix4): ParsedMesh {
  const turned = (values: Float32Array, how: (v: Vector3) => Vector3) =>
    Float32Array.from(Array.from({ length: values.length / 3 }, (_, i) => how(new Vector3().fromArray(values, 3 * i)).toArray()).flat());
  return { ...mesh, positions: turned(mesh.positions, (v) => v.applyMatrix4(matrix)), normals: turned(mesh.normals, (v) => v.transformDirection(matrix)) };
}

/** How far the axis lies from the line through `point` along `way`. */
function off(shape: ReturnType<typeof shapeOf>, point: Vec3, way: Vec3): number {
  if (shape?.kind !== 'round') throw new Error('no axis');
  const along = new Vector3(...way).normalize();
  const axis = new Vector3(...shape.axis);
  const beside = new Vector3(...shape.point).sub(new Vector3(...point));
  return Math.max(beside.cross(along).length(), axis.cross(along).length());
}

const cylinder = (radius: number, turns = 1) => face((turn, h) => ({ at: [radius * Math.cos(turn), radius * Math.sin(turn), 10 * h], normal: [Math.cos(turn), Math.sin(turn), 0] }), turns);

describe('shapeOf (F-109)', () => {
  it('gives the plane of a flat face', () => {
    const block = lidBody('base', 'main');
    const top = shapeOf(block.mesh, faceNamed(block, 'block.end'));
    expect(top?.kind).toBe('flat');
    if (top?.kind !== 'flat') return;
    expect(top.point[2]).toBeCloseTo(10, 5);
    top.normal.forEach((c, i) => expect(c).toBeCloseTo([0, 0, 1][i]!, 6));
  });

  it("gives the axis of a hole, a screw's shank and a countersink the worker made", () => {
    const [block, screw] = [lidBody('base', 'main'), lidBody('lid', 'screw')];
    expect(off(shapeOf(block.mesh, faceNamed(block, 'seat[a].wall')), [0, 0, 0], [0, 0, 1])).toBeLessThan(1e-4);
    expect(off(shapeOf(screw.mesh, faceNamed(screw, 'screw[a].shank')), [0, 0, 0], [0, 0, 1])).toBeLessThan(1e-4);
  });

  it('gives the axis on a slant, of a cone, and of a rounding of a quarter turn', () => {
    const where = new Matrix4().makeRotationFromEuler(new Euler(0.4, -0.7, 0.2)).setPosition(40, -12, 8);
    const [point, way] = [new Vector3(0, 0, 0).applyMatrix4(where).toArray(), new Vector3(0, 0, 1).transformDirection(where).toArray()];
    const cone = face((turn, h) => ({ at: [(6 - 3 * h) * Math.cos(turn), (6 - 3 * h) * Math.sin(turn), 5 * h], normal: [5 * Math.cos(turn), 5 * Math.sin(turn), 3] }));
    for (const mesh of [cylinder(4), cylinder(3, 0.25), cone]) expect(off(shapeOf(moved(mesh, where), 0), point, way)).toBeLessThan(1e-3);
  });

  it('gives none for a ball, a free form and a face that hardly bends', () => {
    const ball = face((turn, h) => {
      const at: Vec3 = [8 * Math.cos(turn) * Math.sin(0.3 + h), 8 * Math.sin(turn) * Math.sin(0.3 + h), 8 * Math.cos(0.3 + h)];
      return { at, normal: at };
    });
    // Its normals are those of a cylinder, but its corners lie on an oval.
    const oval = face((turn, h) => ({ at: [9 * Math.cos(turn), 4 * Math.sin(turn), 10 * h], normal: [4 * Math.cos(turn), 9 * Math.sin(turn), 0] }));
    for (const mesh of [ball, oval, cylinder(400, 0.01)]) expect(shapeOf(mesh, 0)).toBeNull();
  });
});
