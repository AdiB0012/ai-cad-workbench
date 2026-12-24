// What hides a point of the view (docs/architecture.md, "Labels"): whether a
// body's mesh crosses the way from the camera to it. A label asks this for
// each of its spots, over and over while the user turns the view, and a mesh
// may hold a million triangles (NF-01), so the triangles lie in boxes and
// the boxes in larger ones. The geometry worker writes a mesh face by face,
// so triangles that follow each other lie close together: runs of them make
// good boxes without any sorting.
import type { ParsedMesh } from './mesh';

export type Vec3 = [number, number, number];

/** How many triangles the smallest box holds, and how many boxes the next larger one. */
const RUN = 16;
const GROUP = 8;

/** The boxes of one size: six numbers each, the lowest corner and the highest. */
type Boxes = Float32Array;

export class Cover {
  /** The boxes from the smallest to the largest. */
  private readonly levels: Boxes[] = [];

  constructor(private readonly mesh: Pick<ParsedMesh, 'positions' | 'triangles'>) {
    const { positions, triangles } = mesh;
    let count = Math.ceil(triangles.length / 3 / RUN);
    let boxes = emptyBoxes(count);
    for (let i = 0; i < triangles.length; i += 1) {
      const box = 6 * Math.floor(i / 3 / RUN);
      const corner = 3 * triangles[i]!;
      for (let axis = 0; axis < 3; axis += 1) {
        grow(boxes, box + axis, positions[corner + axis]!, positions[corner + axis]!);
      }
    }
    this.levels.push(boxes);
    while (count > GROUP) {
      const smaller = boxes;
      const inside = count;
      count = Math.ceil(inside / GROUP);
      boxes = emptyBoxes(count);
      for (let i = 0; i < inside; i += 1) {
        const box = 6 * Math.floor(i / GROUP);
        for (let axis = 0; axis < 3; axis += 1) {
          grow(boxes, box + axis, smaller[6 * i + axis]!, smaller[6 * i + axis + 3]!);
        }
      }
      this.levels.push(boxes);
    }
  }

  /**
   * Whether a triangle crosses the way from `from` towards `to`, up to the
   * share `reach` of it. `gone` says that what lies at a share of the way is
   * cut off by the section view, so it hides nothing.
   */
  crosses(from: Vec3, to: Vec3, reach: number, gone: (share: number) => boolean = () => false): boolean {
    const way: Vec3 = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    const top = this.levels.length - 1;
    return this.within(top, 0, this.levels[top]!.length / 6, from, way, reach, gone);
  }

  /** The same for the boxes `first` to `last` of one level. */
  private within(level: number, first: number, last: number, from: Vec3, way: Vec3, reach: number, gone: (share: number) => boolean): boolean {
    const boxes = this.levels[level]!;
    for (let i = first; i < last; i += 1) {
      if (!enters(boxes, 6 * i, from, way, reach)) continue;
      if (level > 0) {
        const inside = this.levels[level - 1]!.length / 6;
        if (this.within(level - 1, i * GROUP, Math.min((i + 1) * GROUP, inside), from, way, reach, gone)) return true;
        continue;
      }
      const end = Math.min((i + 1) * RUN, this.mesh.triangles.length / 3);
      for (let triangle = i * RUN; triangle < end; triangle += 1) {
        const share = this.hit(triangle, from, way);
        if (share > 0 && share < reach && !gone(share)) return true;
      }
    }
    return false;
  }

  /** At which share of the way it meets the triangle from either side, or -1 (Möller and Trumbore, 1997). */
  private hit(triangle: number, from: Vec3, way: Vec3): number {
    const { positions: p, triangles } = this.mesh;
    const [a, b, c] = [3 * triangles[3 * triangle]!, 3 * triangles[3 * triangle + 1]!, 3 * triangles[3 * triangle + 2]!];
    const [ax, ay, az] = [p[a]!, p[a + 1]!, p[a + 2]!];
    const [ux, uy, uz] = [p[b]! - ax, p[b + 1]! - ay, p[b + 2]! - az];
    const [vx, vy, vz] = [p[c]! - ax, p[c + 1]! - ay, p[c + 2]! - az];
    const [wx, wy, wz] = way;
    const [hx, hy, hz] = [wy * vz - wz * vy, wz * vx - wx * vz, wx * vy - wy * vx];
    const det = ux * hx + uy * hy + uz * hz;
    if (det === 0) return -1;
    const [sx, sy, sz] = [from[0] - ax, from[1] - ay, from[2] - az];
    const u = (sx * hx + sy * hy + sz * hz) / det;
    if (u < 0 || u > 1) return -1;
    const [qx, qy, qz] = [sy * uz - sz * uy, sz * ux - sx * uz, sx * uy - sy * ux];
    const v = (wx * qx + wy * qy + wz * qz) / det;
    if (v < 0 || u + v > 1) return -1;
    return (vx * qx + vy * qy + vz * qz) / det;
  }
}

function emptyBoxes(count: number): Boxes {
  const boxes = new Float32Array(6 * count);
  for (let i = 0; i < boxes.length; i += 1) boxes[i] = i % 6 < 3 ? Infinity : -Infinity;
  return boxes;
}

/** Makes the box whose lowest value along one axis is at `at` hold `low` to `high` too. */
function grow(boxes: Boxes, at: number, low: number, high: number): void {
  if (low < boxes[at]!) boxes[at] = low;
  if (high > boxes[at + 3]!) boxes[at + 3] = high;
}

/** Whether the way enters the box before the share `reach` of it. */
function enters(boxes: Boxes, box: number, from: Vec3, way: Vec3, reach: number): boolean {
  let [near, far] = [0, reach];
  for (let axis = 0; axis < 3; axis += 1) {
    const [low, high] = [boxes[box + axis]!, boxes[box + axis + 3]!];
    const start = from[axis]!;
    const along = way[axis]!;
    if (along === 0) {
      if (start < low || start > high) return false;
      continue;
    }
    const [a, b] = [(low - start) / along, (high - start) / along];
    near = Math.max(near, Math.min(a, b));
    far = Math.min(far, Math.max(a, b));
    if (near > far) return false;
  }
  return true;
}
