// The two pieces a joint connects (F-507), by the flat faces where they
// meet, as `suggest_joints` and `add_joint` take them (Appendix A, 2.23).
import type { MenuTool, PartMesh, Selected } from '../core/types';

/** A piece, by its face at the cut. */
export interface Piece {
  part: string;
  face: string;
}

/** The joint being made: its two pieces, each once it is picked. */
export interface JointPick {
  a: Piece | null;
  b: Piece | null;
}

/** What a joint starts from: a face of a piece, both faces, or a whole part. */
export type JointStart = { a: Piece; b: Piece | null } | { part: string };

/** Every body of `meshes` that a tool changes, as part and body. */
function changeable(meshes: PartMesh[]): string[] {
  return meshes.flatMap((m) => m.bodies.filter((body) => !body.standard_part).map((body) => `${m.part}/${body.body}`));
}

/** The part and the body `face` lies on, or `null` when it lies on none that a tool changes. */
function bodyWith({ part, face }: Piece, meshes: PartMesh[]): string | null {
  const bodies = meshes.find((m) => m.part === part)?.bodies ?? [];
  const body = bodies.find((b) => !b.standard_part && b.faces.some((names) => names.includes(face)));
  return body ? `${part}/${body.body}` : null;
}

/** Whether two faces lie on two pieces: on different parts, or on different bodies of one. */
export function apart(a: Piece, b: Piece, meshes: PartMesh[]): boolean {
  const [one, other] = [bodyWith(a, meshes), bodyWith(b, meshes)];
  return one !== null && other !== null && one !== other;
}

/**
 * Why a clicked face is none for the joint being made, or `null` when it is
 * one: `unfit` for one that is not flat or belongs to a standard part, and
 * `same` for one on the first piece.
 */
export function wrongFace(piece: Piece, a: Piece | null, meshes: PartMesh[], flat: boolean): 'unfit' | 'same' | null {
  if (!flat || bodyWith(piece, meshes) === null) return 'unfit';
  return a && !apart(a, piece, meshes) ? 'same' : null;
}

/** Whether the core offers the tools the picker needs. */
export function offersJoints(tools: MenuTool[]): boolean {
  return ['suggest_joints', 'add_joint'].every((name) => tools.some((tool) => tool.name === name));
}

/**
 * What the selection starts a joint from, for the menu's entry: two faces
 * on two pieces, or one face or one whole part while the model has another
 * piece to pick. `null` when no joint can start from it, as from a face
 * that `flat` says is round.
 */
export function startOf(selection: Selected[], meshes: PartMesh[], flat: (piece: Piece) => boolean = () => true): JointStart | null {
  const [only] = selection;
  if (only?.kind === 'part' && selection.length === 1) {
    const pieces = changeable(meshes);
    return pieces.length > 1 && pieces.some((piece) => piece.startsWith(`${only.part}/`)) ? { part: only.part } : null;
  }
  const faces = selection.flatMap(({ part, reference }) => (reference && 'face' in reference ? [{ part, face: reference.face }] : []));
  const [a, b] = faces;
  if (!a || faces.length !== selection.length || faces.length > 2 || !faces.every(flat)) {
    return null;
  }
  if (b) {
    return apart(a, b, meshes) ? { a, b } : null;
  }
  return bodyWith(a, meshes) !== null && changeable(meshes).length > 1 ? { a, b: null } : null;
}
