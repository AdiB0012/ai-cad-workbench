// What the graphics card holds of the meshes in view (docs/architecture.md,
// "Viewport"). Bodies of one mesh share it: a wheel that stands at four
// places goes to the card once, and a view that shows the same meshes at
// other places, such as Assemble mode after Design, sends nothing again
// (NF-01).
import { BufferAttribute, BufferGeometry } from 'three';
import { edgeLines, type ParsedMesh } from './mesh';

/** Some of a mesh's edges as lines: the sharp ones, or the smooth ones. */
export interface ShapeEdges {
  geometry: BufferGeometry;
  /** The edge each segment of the lines belongs to. */
  segmentEdge: Uint32Array;
  /** How far the largest of the edges reaches, in mm: seen from so far that this is a few pixels, none of them reads as a line. */
  reach: number;
}

/** A mesh as the scene draws it. */
export interface Shape {
  faces: BufferGeometry;
  sharp: ShapeEdges;
  /** The borders between smoothly joined faces, which the view may draw lighter or not at all (F-109). */
  smooth: ShapeEdges;
}

export class Shapes {
  private readonly held = new Map<ParsedMesh, { shape: Shape; users: number }>();

  /** The shape of `mesh`, for one more body. Each body that took it gives it back with {@link leave}. */
  take(mesh: ParsedMesh): Shape {
    let held = this.held.get(mesh);
    if (!held) {
      held = { shape: made(mesh), users: 0 };
      this.held.set(mesh, held);
    }
    held.users += 1;
    return held.shape;
  }

  /** One body draws `mesh` no more. Its shape stays until {@link sweep}, as another body may take it next. */
  leave(mesh: ParsedMesh): void {
    const held = this.held.get(mesh);
    if (held) held.users -= 1;
  }

  /** Frees every shape that no body draws. */
  sweep(): void {
    for (const [mesh, { users }] of this.held) {
      if (users === 0) this.free(mesh);
    }
  }

  /** Frees every shape, also those that are drawn. */
  dispose(): void {
    for (const mesh of this.held.keys()) this.free(mesh);
  }

  private free(mesh: ParsedMesh): void {
    const { faces, sharp, smooth } = this.held.get(mesh)!.shape;
    for (const geometry of [faces, sharp.geometry, smooth.geometry]) geometry.dispose();
    this.held.delete(mesh);
  }

  /** The shapes on the card, by mesh. */
  get all(): ReadonlyMap<ParsedMesh, Shape> {
    return new Map([...this.held].map(([mesh, { shape }]) => [mesh, shape]));
  }
}

function made(mesh: ParsedMesh): Shape {
  const faces = new BufferGeometry();
  faces.setAttribute('position', new BufferAttribute(mesh.positions, 3));
  faces.setAttribute('normal', new BufferAttribute(mesh.normals, 3));
  faces.setIndex(new BufferAttribute(mesh.triangles, 1));
  faces.computeBoundingSphere();
  const edges = (smooth: boolean): ShapeEdges => {
    const { points, edges: segmentEdge } = edgeLines(mesh, smooth);
    return { geometry: new BufferGeometry().setAttribute('position', new BufferAttribute(points, 3)), segmentEdge, reach: reachOf(points, segmentEdge) };
  };
  return { faces, sharp: edges(false), smooth: edges(true) };
}

/** How far the largest edge of the lines `points` reaches: the diagonal of the box around it. `segmentEdge` says which segments are one edge. */
function reachOf(points: Float32Array, segmentEdge: Uint32Array): number {
  let largest = 0;
  for (let from = 0; from < segmentEdge.length; ) {
    let to = from;
    while (to < segmentEdge.length && segmentEdge[to] === segmentEdge[from]) to += 1;
    let square = 0;
    for (let axis = 0; axis < 3; axis += 1) {
      let [low, high] = [Infinity, -Infinity];
      for (let i = 6 * from + axis; i < 6 * to; i += 3) {
        low = Math.min(low, points[i]!);
        high = Math.max(high, points[i]!);
      }
      square += (high - low) ** 2;
    }
    largest = Math.max(largest, square);
    from = to;
  }
  return Math.sqrt(largest);
}
