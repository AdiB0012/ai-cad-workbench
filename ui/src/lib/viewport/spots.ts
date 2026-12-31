// Where on a face or an edge a label may point (docs/architecture.md,
// "Labels"): a few spots spread over it, the one nearest its middle first,
// and after them a few along the rim of a face. The view points at the first
// one it shows, so a label stays with a face that something covers in part,
// and with the wall of a narrow hole, of which only the mouth is in sight.
// Numbers are in the mesh's own frame.
import type { Vec3 } from './cover';
import type { ParsedMesh } from './mesh';

/** One place a label may point at. */
export interface Spot {
  at: Vec3;
  /** Which way the face looks there, of length 1. An edge has none: it shows from more than one side. */
  normal: Vec3 | null;
}

/** How many spots a face or an edge gets, and as many more along the rim of a face. */
const SPOTS = 24;

/** How far inside a face the spots along its rim lie, in mm: a face that is covered up to its rim shows none. */
const RIM_MM = 0.5;

/** How many places of a face they are picked from: a face of few triangles is divided until it has as many. */
const CANDIDATES = 48;

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const middle = (...points: Vec3[]): Vec3 =>
  [0, 1, 2].map((axis) => points.reduce((sum, p) => sum + p[axis]!, 0) / points.length) as Vec3;
const gap = (a: Vec3, b: Vec3): number => Math.hypot(...sub(a, b));

type Triangle = [Vec3, Vec3, Vec3];

/**
 * The spots of face `face` of `mesh`. The kernel's triangles reach from rim
 * to rim, on a flat face and along the wall of a hole, so their corners lie
 * on its rim, and their middles may all be deep in the hole.
 */
export function faceSpots(mesh: ParsedMesh, face: number): Spot[] {
  const [first, end] = [mesh.faceStart[face], mesh.faceStart[face + 1]];
  if (first === undefined || end === undefined || end <= first) return [];
  const corner = (i: number): Vec3 => {
    const at = 3 * mesh.triangles[i]!;
    return [mesh.positions[at]!, mesh.positions[at + 1]!, mesh.positions[at + 2]!];
  };
  let triangles: Triangle[] = [];
  let [area, centre] = [0, [0, 0, 0] as Vec3];
  // A face of many triangles is read in even steps.
  const step = Math.max(1, (end - first) / (4 * CANDIDATES));
  for (let i = 0; first + Math.floor(i * step) < end; i += 1) {
    const at = 3 * (first + Math.floor(i * step));
    const triangle: Triangle = [corner(at), corner(at + 1), corner(at + 2)];
    const size = Math.hypot(...normalOf(triangle));
    if (size === 0) continue;
    triangles.push(triangle);
    area += size;
    const [x, y, z] = middle(...triangle);
    centre = [centre[0] + size * x, centre[1] + size * y, centre[2] + size * z];
  }
  if (area === 0) return [];
  centre = [centre[0] / area, centre[1] / area, centre[2] / area];
  const holder = triangles.find((triangle) => holds(triangle, centre));
  const rim = triangles.flatMap(insideCorners);
  while (triangles.length < CANDIDATES) triangles = triangles.flatMap(quarters);
  const spots = triangles.map((triangle): Spot => ({ at: middle(...triangle), normal: unit(normalOf(triangle)) }));
  // The very middle of a flat face lies on it, unless there is a hole.
  if (holder) spots.unshift({ at: centre, normal: unit(normalOf(holder)) });
  return [...spread(spots, centre), ...spread(rim, centre)];
}

/** The spots of the edges of `mesh` between a face of `a` and one of `b`. */
export function edgeSpots(mesh: ParsedMesh, a: number[], b: number[]): Spot[] {
  const points: Vec3[] = [];
  const { edgeFaces, edgeStart, edgePoints } = mesh;
  for (let edge = 0; edge + 1 < edgeStart.length; edge += 1) {
    const [f, g] = [edgeFaces[2 * edge]!, edgeFaces[2 * edge + 1]!];
    if (!((a.includes(f) && b.includes(g)) || (a.includes(g) && b.includes(f)))) continue;
    const at = (k: number): Vec3 => [edgePoints[3 * k]!, edgePoints[3 * k + 1]!, edgePoints[3 * k + 2]!];
    for (let k = edgeStart[edge]!; k + 1 < edgeStart[edge + 1]!; k += 1) {
      const [from, to] = [at(k), at(k + 1)];
      const half = middle(from, to);
      points.push(half, middle(from, half), middle(half, to));
    }
  }
  if (points.length === 0) return [];
  const step = Math.max(1, points.length / (4 * CANDIDATES));
  const some = Array.from({ length: Math.ceil(points.length / step) }, (_, i) => points[Math.floor(i * step)]!);
  return spread(some.map((at) => ({ at, normal: null })), middle(...some));
}

/** Picks spots far from each other, from the one nearest `centre` on. */
function spread(spots: Spot[], centre: Vec3): Spot[] {
  const nearest = (from: Vec3) => spots.reduce((best, s) => (gap(s.at, from) < gap(best.at, from) - 1e-9 ? s : best));
  const picked = [nearest(centre)];
  const away = spots.map((s) => gap(s.at, picked[0]!.at));
  while (picked.length < SPOTS) {
    const farthest = away.reduce((best, d, i) => (d > away[best]! + 1e-9 ? i : best), 0);
    if (away[farthest]! < 1e-6) break;
    const next = spots[farthest]!;
    picked.push(next);
    spots.forEach((s, i) => (away[i] = Math.min(away[i]!, gap(s.at, next.at))));
  }
  return picked;
}

/** Twice the triangle's area, along its outward normal. */
function normalOf([a, b, c]: Triangle): Vec3 {
  return cross(sub(b, a), sub(c, a));
}

function unit(v: Vec3): Vec3 {
  const length = Math.hypot(...v);
  return [v[0] / length, v[1] / length, v[2] / length];
}

/** A spot near each corner of a triangle, {@link RIM_MM} towards its middle, or at the middle of a smaller one. */
function insideCorners(triangle: Triangle): Spot[] {
  const [to, normal] = [middle(...triangle), unit(normalOf(triangle))];
  return triangle.map((corner) => {
    const [x, y, z] = sub(to, corner);
    const share = Math.min(1, RIM_MM / Math.hypot(x, y, z));
    return { at: [corner[0] + share * x, corner[1] + share * y, corner[2] + share * z], normal };
  });
}

/** The four triangles between a triangle's corners and the middles of its sides. */
function quarters([a, b, c]: Triangle): Triangle[] {
  const [ab, bc, ca] = [middle(a, b), middle(b, c), middle(c, a)];
  return [
    [a, ab, ca],
    [ab, b, bc],
    [ca, bc, c],
    [ab, bc, ca],
  ];
}

/** Whether `point` lies in the triangle, near enough for mesh numbers. */
function holds(triangle: Triangle, point: Vec3): boolean {
  const normal = normalOf(triangle);
  const size = Math.hypot(...normal);
  const share = (a: Vec3, b: Vec3): number => {
    const [x, y, z] = cross(sub(b, a), sub(point, a));
    return (x * normal[0] + y * normal[1] + z * normal[2]) / (size * size);
  };
  const [a, b, c] = triangle;
  const [x, y, z] = sub(point, a);
  const off = Math.abs(x * normal[0] + y * normal[1] + z * normal[2]) / size;
  return off < 1e-3 * Math.sqrt(size) && [share(a, b), share(b, c), share(c, a)].every((s) => s > -1e-6);
}
