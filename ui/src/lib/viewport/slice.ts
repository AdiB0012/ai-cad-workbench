// Where a plane cuts a body's mesh (docs/architecture.md, "Section view"):
// the lines around the cut and the face each belongs to. The view draws and
// picks them. Like the mesh, they are for the eye: an exact length on a cut
// comes from the geometry worker (F-109).
import type { Cover, Vec3 } from './cover';
import { faceOf, type ParsedMesh } from './mesh';

/** The lines of one body's cut, in the body's own coordinates. */
export interface Slice {
  /** x, y, z of the two ends of each line. */
  points: Float32Array;
  /** The face each line lies on. */
  faces: Uint32Array;
}

/** Cuts a mesh with the plane across `normal`, of length 1, at `at` along it. */
export function sliceOf(mesh: ParsedMesh, cover: Cover, normal: Vec3, at: number): Slice {
  const points: number[] = [];
  const faces: number[] = [];
  const { positions, triangles, faceStart } = mesh;
  cover.cut(normal, at, (triangle, past) => {
    const ends: number[] = [];
    for (let side = 0; side < 3; side += 1) {
      const other = (side + 1) % 3;
      if (past[side]! > 0 === past[other]! > 0) continue;
      const [one, two] = [triangles[3 * triangle + side]!, triangles[3 * triangle + other]!];
      // Worked out the same way round in both triangles beside the edge, so their lines meet in the very same point.
      const [a, b, from, to] = one < two ? [3 * one, 3 * two, past[side]!, past[other]!] : [3 * two, 3 * one, past[other]!, past[side]!];
      const share = from / (from - to);
      for (let axis = 0; axis < 3; axis += 1) ends.push(to === 0 ? positions[b + axis]! : positions[a + axis]! + share * (positions[b + axis]! - positions[a + axis]!));
    }
    // A corner that only touches the plane gives a line without length.
    if (ends.length !== 6 || Math.hypot(ends[3]! - ends[0]!, ends[4]! - ends[1]!, ends[5]! - ends[2]!) === 0) return;
    points.push(...ends);
    faces.push(faceOf(faceStart, triangle));
  });
  return { points: Float32Array.from(points), faces: Uint32Array.from(faces) };
}

/** Right and up on the plane across `normal` as someone sees them whom `normal` points at, each of length 1. The second runs up where the plane does. */
export function onPlane(normal: Vec3): [Vec3, Vec3] {
  const [x, y, z] = normal;
  const level = Math.hypot(x, y);
  // On a level plane, Y runs up, as the top view shows it.
  if (level < 1e-6) return [[Math.sign(z), 0, 0], [0, 1, 0]];
  const across: Vec3 = [-y / level, x / level, 0];
  // `normal` cross `across`.
  return [across, [0 - z * across[1], z * across[0], x * across[1] - y * across[0]]];
}

const dot = (a: Vec3, b: ArrayLike<number>, i = 0): number => a[0] * b[i]! + a[1] * b[i + 1]! + a[2] * b[i + 2]!;

/** Whether `point`, on the plane across `normal`, lies in the material the slice goes around. */
export function insideSlice({ points }: Slice, normal: Vec3, point: Vec3): boolean {
  const [right, up] = onPlane(normal);
  const [u, v] = [dot(right, point), dot(up, point)];
  // A way out to the right crosses the lines an odd number of times.
  let inside = false;
  for (let i = 0; i < points.length; i += 6) {
    const [v1, v2] = [dot(up, points, i), dot(up, points, i + 3)];
    if (v1 > v === v2 > v) continue;
    const [u1, u2] = [dot(right, points, i), dot(right, points, i + 3)];
    if (u1 + ((v - v1) / (v2 - v1)) * (u2 - u1) > u) inside = !inside;
  }
  return inside;
}

/** The line around a cut on one face: the pieces that hang together, x, y, z of both ends of each. */
export interface CutLine {
  points: number[];
  /** The point of it nearest to where it was asked for. */
  at: Vec3;
}

/** The point between `a` and `b` next to `point`. */
function nextTo(point: Vec3, a: Vec3, b: Vec3): Vec3 {
  const way = b.map((c, i) => c - a[i]!) as Vec3;
  const share = dot(way, point.map((c, i) => c - a[i]!)) / dot(way, way);
  return a.map((c, i) => c + Math.min(Math.max(share, 0), 1) * way[i]!) as Vec3;
}

/** The line of `slice` on `face` that is nearest to `point`, or `null` when the plane does not go through the face. */
export function lineOn({ points, faces }: Slice, face: number, point: Vec3): CutLine | null {
  const end = (i: number, other: 0 | 1): Vec3 => [...points.subarray(6 * i + 3 * other, 6 * i + 3 * other + 3)] as Vec3;
  let best: { piece: number; at: Vec3; away: number } | null = null;
  /** The pieces on the face by their ends. */
  const meeting = new Map<string, number[]>();
  for (const [piece, on] of faces.entries()) {
    if (on !== face) continue;
    const ends = [end(piece, 0), end(piece, 1)] as const;
    for (const key of ends.map(String)) meeting.set(key, [...(meeting.get(key) ?? []), piece]);
    const at = nextTo(point, ...ends);
    const away = Math.hypot(...at.map((c, i) => c - point[i]!));
    if (!best || away < best.away) best = { piece, at, away };
  }
  if (!best) return null;
  const line = new Set([best.piece]);
  for (const piece of line) {
    for (const key of [end(piece, 0), end(piece, 1)].map(String)) meeting.get(key)!.forEach((next) => line.add(next));
  }
  return { at: best.at, points: [...line].flatMap((piece) => [...end(piece, 0), ...end(piece, 1)]) };
}
