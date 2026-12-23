// Where two pieces touch, by the names of their faces (F-507). It looks at
// the parts as they were modeled, not at their places in an assembly, as the
// core does when it measures the cut.
import type { PartMesh } from '../core/types';
import { flat, touching, type BodyFace } from '../viewport/facing';
import type { LoadedBody } from '../viewport/loader';
import { refFor } from '../viewport/measure';
import type { JointPick, JointStart, Piece } from './pieces';

/** The faces of `part` that carry `name`, or all of its faces with `null`. */
function facesOf(part: string, name: string | null, meshes: PartMesh[]): BodyFace[] {
  const bodies = meshes.find((m) => m.part === part)?.bodies ?? [];
  return bodies.flatMap(({ handle, faces }) =>
    faces.flatMap((names, face) => (name === null || names.includes(name) ? [{ part, handle, face }] : [])),
  );
}

/** A face by its name, or `null` for one without a name of its own. */
function named({ part, handle, face }: BodyFace, meshes: PartMesh[]): Piece | null {
  const body = meshes.find((m) => m.part === part)?.bodies.find((b) => b.handle === handle);
  const ref = body && refFor(body.faces, face);
  return ref ? { part, face: ref.face } : null;
}

/** The two faces where a piece touches another one, also a hidden one: the sides of a cut do. */
export function contactOf(start: JointStart, meshes: PartMesh[], loaded: LoadedBody[]): JointPick | null {
  const from = 'part' in start ? facesOf(start.part, null, meshes) : facesOf(start.a.part, start.a.face, meshes);
  const contact = touching(from, loaded);
  const [a, b] = contact ? [named(contact.a, meshes), named(contact.b, meshes)] : [];
  return a && b ? { a, b } : null;
}

/** Whether a piece's face is flat. One whose mesh is not loaded counts as flat, since the core decides. */
export function isFlat(piece: Piece, meshes: PartMesh[], loaded: LoadedBody[]): boolean {
  return facesOf(piece.part, piece.face, meshes).every(({ handle, face }) => {
    const body = loaded.find((b) => b.handle === handle);
    return !body || flat(body.mesh, face);
  });
}
