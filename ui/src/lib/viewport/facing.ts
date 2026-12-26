// Finds where two bodies touch with flat faces, so the user need not hide a
// piece to pick the two sides of a cut (F-507). It only picks faces, as a
// click does: whether a joint fits there is the core's to say.
import type { LoadedBody } from './loader';
import type { ParsedMesh } from './mesh';

type Vec3 = [number, number, number];

/** How far two faces may be apart, or a flat one from its plane, and still touch. */
const TOUCH_MM = 0.05;
/** How far a normal may turn from the plane's: the cosine of about a degree. */
const FLAT_COS = 0.9998;
/** Points per side of the grid that measures how much two faces share. */
const GRID = 48;

const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];

function vertex(values: Float32Array, i: number): Vec3 {
  return [values[3 * i]!, values[3 * i + 1]!, values[3 * i + 2]!];
}

/** Whether every corner of the face's triangles passes `test`. */
function every(mesh: ParsedMesh, face: number, test: (vertex: number) => boolean): boolean {
  for (let i = 3 * mesh.faceStart[face]!; i < 3 * mesh.faceStart[face + 1]!; i += 1) {
    if (!test(mesh.triangles[i]!)) return false;
  }
  return true;
}

/** A plane: its outward normal and how far it is along it. */
export interface FacePlane {
  normal: Vec3;
  at: number;
}

/** Whether the whole face lies on `plane` and looks the way it does. */
function liesOn(mesh: ParsedMesh, face: number, { normal, at }: FacePlane): boolean {
  return every(
    mesh,
    face,
    (i) => dot(vertex(mesh.normals, i), normal) >= FLAT_COS && Math.abs(dot(vertex(mesh.positions, i), normal) - at) <= TOUCH_MM,
  );
}

/** The plane of a flat face, or `null` for one that is round or empty. */
export function planeOf(mesh: ParsedMesh, face: number): FacePlane | null {
  const first = mesh.triangles[3 * (mesh.faceStart[face] ?? NaN)];
  if (first === undefined || mesh.faceStart[face] === mesh.faceStart[face + 1]) {
    return null;
  }
  const normal = vertex(mesh.normals, first);
  const plane = { normal, at: dot(vertex(mesh.positions, first), normal) };
  return liesOn(mesh, face, plane) ? plane : null;
}

/** Whether a face is flat, as a joint needs it. */
export function flat(mesh: ParsedMesh, face: number): boolean {
  return planeOf(mesh, face) !== null;
}

/** Where a face begins and ends along each of two axes. */
function span(mesh: ParsedMesh, face: number, axes: [Vec3, Vec3]): [number, number, number, number] {
  const box: [number, number, number, number] = [Infinity, -Infinity, Infinity, -Infinity];
  every(mesh, face, (i) => {
    const at = vertex(mesh.positions, i);
    const [u, v] = [dot(at, axes[0]), dot(at, axes[1])];
    box[0] = Math.min(box[0], u);
    box[1] = Math.max(box[1], u);
    box[2] = Math.min(box[2], v);
    box[3] = Math.max(box[3], v);
    return true;
  });
  return box;
}

/** Two axes on a plane, and a box along them: from and to on the first, then on the second. */
interface Window {
  axes: [Vec3, Vec3];
  box: [number, number, number, number];
}

/** Which points of a grid over `window` lie on the face. */
function cover(mesh: ParsedMesh, face: number, { axes, box: [u0, u1, v0, v1] }: Window): Uint8Array {
  const covered = new Uint8Array(GRID * GRID);
  const [du, dv] = [(u1 - u0) / GRID, (v1 - v0) / GRID];
  /** The grid lines between two places on an axis, both inside the window. */
  const lines = (from: number, to: number, start: number, step: number): [number, number] => [
    Math.max(Math.ceil((from - start) / step - 0.5), 0),
    Math.min(Math.floor((to - start) / step - 0.5), GRID - 1),
  ];
  for (let i = mesh.faceStart[face]!; i < mesh.faceStart[face + 1]!; i += 1) {
    const [a, b, c] = [0, 1, 2].map((k) => {
      const at = vertex(mesh.positions, mesh.triangles[3 * i + k]!);
      return [dot(at, axes[0]), dot(at, axes[1])] as const;
    }) as [readonly [number, number], readonly [number, number], readonly [number, number]];
    const side = (p: readonly [number, number], q: readonly [number, number], u: number, v: number) =>
      (q[0] - p[0]) * (v - p[1]) - (q[1] - p[1]) * (u - p[0]);
    const [ku, lu] = lines(Math.min(a[0], b[0], c[0]), Math.max(a[0], b[0], c[0]), u0, du);
    const [kv, lv] = lines(Math.min(a[1], b[1], c[1]), Math.max(a[1], b[1], c[1]), v0, dv);
    for (let row = kv; row <= lv; row += 1) {
      for (let column = ku; column <= lu; column += 1) {
        const [u, v] = [u0 + (column + 0.5) * du, v0 + (row + 0.5) * dv];
        const [x, y, z] = [side(a, b, u, v), side(b, c, u, v), side(c, a, u, v)];
        if ((x >= 0 && y >= 0 && z >= 0) || (x <= 0 && y <= 0 && z <= 0)) covered[row * GRID + column] = 1;
      }
    }
  }
  return covered;
}

/** One face of one body, as it was modeled. */
export interface BodyFace {
  part: string;
  /** The body's mesh. */
  handle: string;
  face: number;
}

/** Two faces that lie against each other. */
export interface Contact {
  a: BodyFace;
  b: BodyFace;
}

/**
 * Where one of the faces `from` lies against a face of another one of
 * `bodies`: both flat, on the same plane, and looking at each other. Among
 * several it is the pair that shares most. `null` when nothing touches them.
 * A standard part is only there for reference, so it is none of the two.
 */
export function touching(from: BodyFace[], bodies: LoadedBody[]): Contact | null {
  const pieces = bodies.filter((body) => !body.standard);
  let best: { contact: Contact; shared: number } | null = null;
  for (const a of from) {
    const own = pieces.find((body) => body.handle === a.handle)?.mesh;
    const plane = own ? planeOf(own, a.face) : null;
    if (!own || !plane) continue;
    const { normal, at } = plane;
    const u = cross(normal, Math.abs(normal[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]);
    const axes: [Vec3, Vec3] = [u, cross(normal, u)];
    const [u0, u1, v0, v1] = span(own, a.face, axes);
    const back: FacePlane = { normal: [-normal[0], -normal[1], -normal[2]], at: -at };
    for (const { part, handle, mesh } of pieces) {
      if (handle === a.handle) continue;
      for (let face = 0; face + 1 < mesh.faceStart.length; face += 1) {
        if (!liesOn(mesh, face, back)) continue;
        const box = span(mesh, face, axes);
        const window: Window = { axes, box: [Math.max(u0, box[0]), Math.min(u1, box[1]), Math.max(v0, box[2]), Math.min(v1, box[3])] };
        const [across, along] = [window.box[1] - window.box[0], window.box[3] - window.box[2]];
        // The box both lie in is the most they can share.
        if (across <= 0 || along <= 0 || across * along <= (best?.shared ?? 0)) continue;
        // A ring and a plug in its middle lie in one box and touch nowhere.
        const [one, other] = [cover(own, a.face, window), cover(mesh, face, window)];
        const both = one.reduce((sum, covered, i) => sum + (covered & other[i]!), 0);
        const shared = (across * along * both) / (GRID * GRID);
        if (shared > (best?.shared ?? 0)) {
          best = { contact: { a, b: { part, handle, face } }, shared };
        }
      }
    }
  }
  return best?.contact ?? null;
}
