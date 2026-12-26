// A lid of 3 mm screwed on a block of 30 x 20 x 10 mm, as the geometry worker
// wrote it: the block's hole, 4.372 mm wide and 8 mm deep, holds a heat insert
// from 4.3 to 10 mm, and the screw ends at 5 mm. All stand around the Z axis.
import { parseMesh, type ParsedMesh } from '../mesh';
import screwedLid from './screwed-lid.json';

export interface LidBody {
  part: string;
  body: string;
  /** The names of each face. */
  faces: string[][];
  mesh: ParsedMesh;
}

/** The body `body` of `part`: `main`, `insert` or `screw`. */
export function lidBody(part: 'base' | 'lid', body: string): LidBody {
  const found = screwedLid.parts.find((p) => p.part === part)!.bodies.find((b) => b.body === body)!;
  const bytes = Uint8Array.from(atob(found.bytes), (c) => c.charCodeAt(0));
  return { part, body, faces: found.faces, mesh: parseMesh(bytes.buffer) };
}

/** The number of the face called `name`. */
export function faceNamed({ faces }: LidBody, name: string): number {
  const face = faces.findIndex((names) => names.includes(name));
  if (face < 0) throw new Error(`no face ${name}`);
  return face;
}
