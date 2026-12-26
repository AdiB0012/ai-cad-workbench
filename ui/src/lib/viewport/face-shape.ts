// What a face gives the section view to stand on (F-109): the plane of a
// flat one, or the axis of a round one, such as a hole's middle. Both are
// read off the mesh's corners, which lie on the kernel's own surface, and
// they only place a view setting: a size still comes from the worker.
import type { Vec3 } from './cover';
import { planeOf } from './facing';
import type { ParsedMesh } from './mesh';

export type FaceShape =
  | { kind: 'flat'; point: Vec3; normal: Vec3 }
  /** A cylinder or a cone: a point on its axis, and the axis's way. */
  | { kind: 'round'; point: Vec3; axis: Vec3 };

/** How far the normals of a round face may be from one angle to its axis, as a cosine. */
const SAME_ANGLE = 2e-3;
/** The least turn of a face whose axis can be told: about 6 degrees. */
const LEAST_TURN = 0.1;
/** How far a normal may pass beside the axis, as a share of the face's size, and at least, in mm. */
const BESIDE = 1e-3;
const BESIDE_MM = 0.005;

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => {
  const length = Math.hypot(...a);
  return [a[0] / length, a[1] / length, a[2] / length];
};

/** The plane or the axis of face `face`, or `null` for one that has neither, such as a sphere or a free form. */
export function shapeOf(mesh: ParsedMesh, face: number): FaceShape | null {
  const plane = planeOf(mesh, face);
  if (plane) {
    const { normal, at } = plane;
    return { kind: 'flat', normal, point: [normal[0] * at, normal[1] * at, normal[2] * at] };
  }
  return roundOf(mesh, face);
}

function roundOf({ positions, normals, triangles, faceStart }: ParsedMesh, face: number): FaceShape | null {
  const corners = new Set(triangles.subarray(3 * (faceStart[face] ?? 0), 3 * (faceStart[face + 1] ?? 0)));
  const at = (values: Float32Array, i: number): Vec3 => [values[3 * i]!, values[3 * i + 1]!, values[3 * i + 2]!];
  const points = [...corners].map((i) => ({ point: at(positions, i), normal: at(normals, i) }));
  const [first] = points;
  if (!first) return null;

  // The normals of a cylinder and of a cone lie on a circle around the axis.
  // Three of them, far from each other, tell its plane, and so the axis.
  const farthest = (how: (normal: Vec3) => number) => points.reduce((best, { normal }) => (how(normal) > how(best) ? normal : best), first.normal);
  const second = farthest((n) => Math.hypot(...sub(n, first.normal)));
  const side = sub(second, first.normal);
  const third = farthest((n) => Math.hypot(...cross(side, sub(n, first.normal))));
  const turned = cross(side, sub(third, first.normal));
  if (Math.hypot(...side) < LEAST_TURN || Math.hypot(...turned) < LEAST_TURN ** 3 / 8) return null;
  const axis = unit(turned);
  const angle = dot(first.normal, axis);
  if (points.some(({ normal }) => Math.abs(dot(normal, axis) - angle) > SAME_ANGLE)) return null;

  // Seen along the axis, every normal points away from its middle or to it.
  const right = unit(cross(axis, Math.abs(axis[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]));
  const up = cross(axis, right);
  const flat = points.map(({ point, normal }) => {
    const [x, y, u, v] = [dot(point, right), dot(point, up), dot(normal, right), dot(normal, up)];
    const length = Math.hypot(u, v);
    return { x, y, u: u / length, v: v / length };
  });
  // The middle [cx, cy] with (x - cx) v - (y - cy) u = 0 for all, by least squares.
  let [uu, uv, vv, gu, gv] = [0, 0, 0, 0, 0];
  for (const { x, y, u, v } of flat) {
    const beside = x * v - y * u;
    uu += u * u;
    uv += u * v;
    vv += v * v;
    gu -= u * beside;
    gv += v * beside;
  }
  const det = uu * vv - uv * uv;
  if (!(det > 1e-9)) return null;
  const cx = (uu * gv + uv * gu) / det;
  const cy = (vv * gu + uv * gv) / det;
  const size = Math.max(...flat.map(({ x, y }) => Math.hypot(x - cx, y - cy)));
  if (flat.some(({ x, y, u, v }) => Math.abs((x - cx) * v - (y - cy) * u) > Math.max(BESIDE * size, BESIDE_MM))) return null;
  const along = dot(first.point, axis);
  const point = [0, 1, 2].map((i) => cx * right[i]! + cy * up[i]! + along * axis[i]!) as Vec3;
  return { kind: 'round', point, axis };
}
