// Finds where two bodies touch with flat faces, so the user need not hide a
// piece to pick the two sides of a cut (F-507). It only picks faces, as a
// click does: whether a joint fits there is the core's to say.
import type { ParsedMesh } from './mesh';
import type { FaceAt } from './scene';

type Vec3 = [number, number, number];

/** How far two faces may be apart, or a flat one from its plane, and still touch. */
const TOUCH_MM = 0.05;
/** How far a normal may turn from the plane's: the cosine of about a degree. */
const FLAT_COS = 0.9998;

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
interface Plane {
  normal: Vec3;
  at: number;
}

/** Whether the whole face lies on `plane` and looks the way it does. */
function liesOn(mesh: ParsedMesh, face: number, { normal, at }: Plane): boolean {
  return every(
    mesh,
    face,
    (i) => dot(vertex(mesh.normals, i), normal) >= FLAT_COS && Math.abs(dot(vertex(mesh.positions, i), normal) - at) <= TOUCH_MM,
  );
}

/** The plane of a flat face, or `null` for one that is round or empty. */
function planeOf(mesh: ParsedMesh, face: number): Plane | null {
  const first = mesh.triangles[3 * (mesh.faceStart[face] ?? NaN)];
  if (first === undefined || mesh.faceStart[face] === mesh.faceStart[face + 1]) {
    return null;
  }
  const normal = vertex(mesh.normals, first);
  const plane = { normal, at: dot(vertex(mesh.positions, first), normal) };
  return liesOn(mesh, face, plane) ? plane : null;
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

/** Two faces that lie against each other. */
export interface Contact {
  a: FaceAt;
  b: FaceAt;
}

/**
 * Where one of the faces `from` lies against a face of another one of
 * `bodies`: both flat, on the same plane, and looking at each other. Among
 * several it is the pair that shares most. `null` when nothing touches them.
 */
export function touching(from: FaceAt[], bodies: { handle: string; mesh: ParsedMesh }[]): Contact | null {
  let best: { contact: Contact; shared: number } | null = null;
  for (const a of from) {
    const own = bodies.find((body) => body.handle === a.handle)?.mesh;
    const plane = own ? planeOf(own, a.face) : null;
    if (!own || !plane) continue;
    const { normal, at } = plane;
    const u = cross(normal, Math.abs(normal[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]);
    const axes: [Vec3, Vec3] = [u, cross(normal, u)];
    const [u0, u1, v0, v1] = span(own, a.face, axes);
    const back: Plane = { normal: [-normal[0], -normal[1], -normal[2]], at: -at };
    for (const { handle, mesh } of bodies) {
      if (handle === a.handle) continue;
      for (let face = 0; face + 1 < mesh.faceStart.length; face += 1) {
        if (!liesOn(mesh, face, back)) continue;
        const box = span(mesh, face, axes);
        const [across, along] = [Math.min(u1, box[1]) - Math.max(u0, box[0]), Math.min(v1, box[3]) - Math.max(v0, box[2])];
        const shared = Math.max(across, 0) * Math.max(along, 0);
        if (shared > (best?.shared ?? 0)) {
          best = { contact: { a, b: { handle, face } }, shared };
        }
      }
    }
  }
  return best?.contact ?? null;
}
