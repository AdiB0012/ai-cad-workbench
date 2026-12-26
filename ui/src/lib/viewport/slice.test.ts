import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { Cover, type Vec3 } from './cover';
import { faceNamed, lidBody } from './fixtures/screwed-lid';
import { faceOf, parseMesh, type ParsedMesh } from './mesh';
import { insideSlice, lineOn, onPlane, type Slice, sliceOf } from './slice';

const cut = (mesh: ParsedMesh, normal: Vec3, at: number) => sliceOf(mesh, new Cover(mesh), normal, at);

/** How long the lines are together, all of them or those on `face`. */
function length({ points, faces }: Slice, face?: number): number {
  return [...faces].reduce((sum, on, i) => {
    if (face !== undefined && on !== face) return sum;
    return sum + Math.hypot(...[0, 1, 2].map((k) => points[6 * i + k]! - points[6 * i + 3 + k]!));
  }, 0);
}

describe('sliceOf (F-109)', () => {
  it('goes around a box once, along the four sides the plane meets', () => {
    const slice = cut(parseMesh(boxMesh([0, 0, 0], [30, 20, 10])), [0, 0, 1], 4);
    expect(length(slice)).toBeCloseTo(100, 4);
    expect(new Set(slice.faces).size).toBe(4);
    expect([...slice.points].filter((_, i) => i % 3 === 2).every((z) => Math.abs(z - 4) < 1e-5)).toBe(true);
  });

  it('finds the triangles that a look at each one finds, however the plane stands', () => {
    const { mesh } = lidBody('base', 'insert');
    const slanted = Math.SQRT1_2;
    for (const [normal, at] of [[[0, 1, 0], 0.3], [[0, 0, 1], 7], [[slanted, 0, slanted], 5], [[1, 0, 0], 2.1]] as [Vec3, number][]) {
      const past = (corner: number) => normal.reduce((sum, n, k) => sum + n * mesh.positions[3 * mesh.triangles[corner]! + k]!, 0) - at > 0;
      const each: number[] = [];
      for (let triangle = 0; triangle < mesh.triangles.length / 3; triangle += 1) {
        const sides = [0, 1, 2].map((k) => past(3 * triangle + k));
        if (new Set(sides).size === 2) each.push(faceOf(mesh.faceStart, triangle));
      }
      expect(each.length).toBeGreaterThan(10);
      expect([...cut(mesh, normal, at).faces].sort()).toEqual(each.sort());
    }
  });

  it('is empty beside the body, and on a side that the plane only touches', () => {
    const box = parseMesh(boxMesh([0, 0, 0], [30, 20, 10]));
    expect(cut(box, [0, 0, 1], 12).faces).toHaveLength(0);
    // The sides of the box end on the plane, and nothing of it lies past.
    expect(cut(box, [0, 0, 1], 10).faces).toHaveLength(0);
  });

  it('closes: every end of a line is the end of one other line, to the last bit', () => {
    const { points, faces } = cut(lidBody('lid', 'screw').mesh, [0, 1, 0], 0.4);
    const ends = new Map<string, number>();
    for (let i = 0; i < 2 * faces.length; i += 1) {
      const key = points.slice(3 * i, 3 * i + 3).join();
      ends.set(key, (ends.get(key) ?? 0) + 1);
    }
    expect(faces.length).toBeGreaterThan(10);
    expect([...ends.values()].every((count) => count === 2)).toBe(true);
  });
});

describe('insideSlice', () => {
  const block = lidBody('base', 'main');
  const slice = cut(block.mesh, [0, 1, 0], 0);

  it('tells the wall from the air in the hole', () => {
    expect(insideSlice(slice, [0, 1, 0], [8, 0, 5])).toBe(true);
    expect(insideSlice(slice, [0, 1, 0], [0, 0, 5])).toBe(false);
    // The 2 mm of floor below the hole, and what lies beside the block.
    expect(insideSlice(slice, [0, 1, 0], [0, 0, 1])).toBe(true);
    expect(insideSlice(slice, [0, 1, 0], [20, 0, 5])).toBe(false);
    expect(insideSlice(slice, [0, 1, 0], [8, 0, 11])).toBe(false);
  });
});

describe('onPlane', () => {
  it('gives right and up as seen from where the normal points, up where the plane goes up', () => {
    for (const normal of [[0, 0, 1], [0, 0, -1], [0, 1, 0], [-1, 0, 0], [0.6, 0, 0.8], [0.36, 0.48, 0.8]] as Vec3[]) {
      const [right, up] = onPlane(normal);
      const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
      for (const [a, b, value] of [[right, up, 0], [right, normal, 0], [up, normal, 0], [right, right, 1], [up, up, 1]] as const) expect(dot(a, b)).toBeCloseTo(value, 9);
      expect(up[2]).toBeGreaterThanOrEqual(0);
      // Right cross up comes back to the viewer.
      const [x, y, z] = [0, 1, 2].map((i) => right[(i + 1) % 3]! * up[(i + 2) % 3]! - right[(i + 2) % 3]! * up[(i + 1) % 3]!);
      expect(dot([x!, y!, z!], normal)).toBeCloseTo(1, 9);
    }
  });
});

describe('lineOn', () => {
  const block = lidBody('base', 'main');
  const slice = cut(block.mesh, [0, 1, 0], 0);
  const wall = faceNamed(block, 'seat[a].wall');

  it('takes the side of a hole next to the click, and all of it', () => {
    const right = lineOn(slice, wall, [2.3, 0, 6])!;
    expect(right.at[0]).toBeCloseTo(2.186, 2);
    expect(right.at[2]).toBeCloseTo(6, 5);
    // The wall is 8 mm deep, and the plane meets it on both sides.
    const along = (points: number[]) => points.filter((_, i) => i % 3 === 2);
    expect(Math.max(...along(right.points)) - Math.min(...along(right.points))).toBeCloseTo(8, 5);
    expect(right.points.filter((_, i) => i % 3 === 0).every((x) => x > 0)).toBe(true);
    const left = lineOn(slice, wall, [-2.3, 0, 6])!;
    expect(left.at[0]).toBeCloseTo(-2.186, 2);
    expect(left.points.filter((_, i) => i % 3 === 0).every((x) => x < 0)).toBe(true);
  });

  it('stays on the line when the click lies past its end', () => {
    expect(lineOn(slice, wall, [2.186, 0, 30])!.at[2]).toBeCloseTo(10, 5);
  });

  it('takes the whole round of a hole cut across', () => {
    const across = cut(block.mesh, [0, 0, 1], 5);
    const { points } = lineOn(across, wall, [3, 0, 5])!;
    expect(points.length / 6).toBe([...across.faces].filter((face) => face === wall).length);
  });

  it('is none on a face the plane does not go through', () => {
    expect(lineOn(slice, faceNamed(block, 'block.side[e_front]'), [0, 0, 5])).toBeNull();
  });
});
