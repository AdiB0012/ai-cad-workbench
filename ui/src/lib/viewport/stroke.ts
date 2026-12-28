// A shock as long as the joints make it (F-111). The core says how far its rod
// goes in or out, and which faces belong to the rod and to the spring, which
// reaches from one end to the other. Only the picture changes: the part keeps
// its shape, and what is measured on it is measured on that.
import type { ShockView } from '../core';
import type { ParsedMesh } from './mesh';

/** A shock lies along X in its part, from its first eye to its second. */
const ALONG = 0;

/** Which of the three solids a face is on: one of the housing stays where it is. */
type Piece = 'housing' | 'spring' | 'rod';

function pieceOf(names: string[], { rod_faces, spring_faces }: ShockView): Piece {
  // What follows the feature's name, such as ".side[rod]" or "[m2].wall".
  const roles = names.map((name) => name.slice(name.search(/[.[]/)));
  if (roles.some((role) => rod_faces.includes(role))) return 'rod';
  return roles.some((role) => spring_faces.includes(role)) ? 'spring' : 'housing';
}

/**
 * `mesh` of the shock `shock` with its rod `by` mm further out, or in for less
 * than 0. `names` are those of each of its faces.
 */
export function stretched(mesh: ParsedMesh, names: string[][], shock: ShockView, by: number): ParsedMesh {
  const pieces = names.map((own) => pieceOf(own, shock));
  const positions = mesh.positions.slice();
  const edgePoints = mesh.edgePoints.slice();
  const vertices = new Map<number, Piece>();
  for (const [face, piece] of pieces.entries()) {
    for (let i = 3 * mesh.faceStart[face]!; i < 3 * mesh.faceStart[face + 1]!; i += 1) vertices.set(mesh.triangles[i]!, piece);
  }
  // The spring stays on the housing at one end and goes with the rod at the other.
  let [near, far] = [Infinity, -Infinity];
  for (const [vertex, piece] of vertices) {
    if (piece !== 'spring') continue;
    const x = mesh.positions[3 * vertex + ALONG]!;
    [near, far] = [Math.min(near, x), Math.max(far, x)];
  }
  const share = (x: number, piece: Piece) => (piece === 'rod' ? 1 : piece === 'housing' || far <= near ? 0 : (x - near) / (far - near));
  const move = (points: Float32Array, point: number, piece: Piece) => {
    const at = 3 * point + ALONG;
    points[at] = points[at]! + by * share(points[at]!, piece);
  };
  for (const [vertex, piece] of vertices) move(positions, vertex, piece);
  for (let edge = 0; edge + 1 < mesh.edgeStart.length; edge += 1) {
    const piece = pieces[mesh.edgeFaces[2 * edge]!] ?? 'housing';
    for (let point = mesh.edgeStart[edge]!; point < mesh.edgeStart[edge + 1]!; point += 1) move(edgePoints, point, piece);
  }
  return { ...mesh, positions, edgePoints };
}
