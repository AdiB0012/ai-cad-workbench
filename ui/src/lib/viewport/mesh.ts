// A body's mesh as the geometry worker writes it (docs/architecture.md,
// "Caches and meshes"). The viewport draws it as it comes; it computes no
// geometry of its own and takes exact sizes from the worker, not from here.

/** The file starts with `ACWM`, the layout version and seven counts. */
const MAGIC = 0x4d574341; // "ACWM", read little-endian
const VERSION = 2;
const HEADER_BYTES = 32;

/** The sections of a mesh file, as views on its bytes. Lengths are millimetres (NF-21). */
export interface ParsedMesh {
  /** x, y, z of each vertex. */
  positions: Float32Array;
  /** The outward normal at each vertex. */
  normals: Float32Array;
  /** Three vertex indices per triangle, counter-clockwise seen from outside. */
  triangles: Uint32Array;
  /** The first triangle of each face, then the triangle count: face `f` is a range. */
  faceStart: Uint32Array;
  /** The two faces each edge lies between. */
  edgeFaces: Uint32Array;
  /** 1 for each edge its two faces meet at without a crease, else 0. The worker measures it. */
  edgeSmooth: Uint32Array;
  /** The first point of each edge, then the point count. */
  edgeStart: Uint32Array;
  /** x, y, z of each edge point. */
  edgePoints: Float32Array;
}

/** Why a buffer is not a mesh this UI can draw. */
export class MeshError extends Error {}

/** Typed arrays read the platform's byte order; the file is little-endian. */
const LITTLE_ENDIAN = new Uint8Array(new Uint32Array([1]).buffer)[0] === 1;

/**
 * Reads a mesh file. The arrays are views on `buffer`, not copies, so a
 * large mesh costs no second copy. Throws {@link MeshError} when the bytes
 * do not hold what the header says.
 */
export function parseMesh(buffer: ArrayBuffer): ParsedMesh {
  if (!LITTLE_ENDIAN) {
    throw new MeshError('this platform is big-endian');
  }
  if (buffer.byteLength < HEADER_BYTES) {
    throw new MeshError('too short for a mesh');
  }
  const header = new DataView(buffer, 0, HEADER_BYTES);
  if (header.getUint32(0, true) !== MAGIC) {
    throw new MeshError('not a mesh file');
  }
  const version = header.getUint32(4, true);
  if (version !== VERSION) {
    throw new MeshError(`mesh layout ${version} is not known`);
  }
  const [v, t, f, e, p] = [8, 12, 16, 20, 24].map((at) => header.getUint32(at, true)) as [number, number, number, number, number];
  let at = HEADER_BYTES;
  const take = <A extends Float32Array | Uint32Array>(make: new (b: ArrayBuffer, o: number, n: number) => A, count: number): A => {
    if (at + count * 4 > buffer.byteLength) {
      throw new MeshError('the mesh is cut short');
    }
    const view = new make(buffer, at, count);
    at += count * 4;
    return view;
  };
  const mesh: ParsedMesh = {
    positions: take(Float32Array, 3 * v),
    normals: take(Float32Array, 3 * v),
    triangles: take(Uint32Array, 3 * t),
    faceStart: take(Uint32Array, f + 1),
    edgeFaces: take(Uint32Array, 2 * e),
    edgeSmooth: take(Uint32Array, e),
    edgeStart: take(Uint32Array, e + 1),
    edgePoints: take(Float32Array, 3 * p),
  };
  if (at !== buffer.byteLength) {
    throw new MeshError('the mesh has bytes after its last section');
  }
  if (mesh.faceStart[f] !== t || mesh.edgeStart[e] !== p) {
    throw new MeshError('the face or edge ranges do not match the counts');
  }
  for (const index of mesh.triangles) {
    if (index >= v) {
      throw new MeshError('a triangle names a vertex the mesh does not have');
    }
  }
  return mesh;
}

/** The face a triangle belongs to: the range of `faceStart` it falls in. */
export function faceOf(faceStart: Uint32Array, triangle: number): number {
  let low = 0;
  let high = faceStart.length - 2;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (faceStart[middle]! <= triangle) {
      low = middle;
    } else {
      high = middle - 1;
    }
  }
  return low;
}

/**
 * How the view draws the borders between smoothly joined faces, such as
 * those of a rounding (F-109): like sharp edges, lighter, or not at all.
 */
export const SMOOTH_LINES = ['sharp', 'lighter', 'hidden'] as const;
export type SmoothLines = (typeof SMOOTH_LINES)[number];

/**
 * How strongly a lighter line shows beside a sharp edge. WebGL draws every
 * line one pixel wide, so it is lighter, not thinner.
 */
export const LIGHTER_SHARE = 0.3;

/** Edges as line segments for Three.js `LineSegments`. */
export interface EdgeLines {
  /** x, y, z of the two ends of each segment. */
  points: Float32Array;
  /** The edge each segment belongs to: a picked segment names its edge, and so its two faces. */
  edges: Uint32Array;
}

/**
 * The sharp edges of a mesh as lines, or with `smooth` the edges two faces
 * meet at without a crease. A polyline of n points becomes n - 1 segments.
 * A seam, an edge with the same face on both sides such as the one that
 * closes a cylinder, is left out of both: it is no line the part has.
 */
export function edgeLines(mesh: ParsedMesh, smooth: boolean): EdgeLines {
  const { edgeFaces, edgePoints, edgeSmooth, edgeStart } = mesh;
  const drawn: number[] = [];
  let segments = 0;
  for (let i = 0; i + 1 < edgeStart.length; i += 1) {
    const seam = edgeFaces[2 * i] === edgeFaces[2 * i + 1];
    if (!seam && (edgeSmooth[i] === 1) === smooth) {
      drawn.push(i);
      segments += Math.max(edgeStart[i + 1]! - edgeStart[i]! - 1, 0);
    }
  }
  // Written into arrays of their size at once: a car has some 100,000 segments.
  const points = new Float32Array(6 * segments);
  const edges = new Uint32Array(segments);
  let at = 0;
  for (const i of drawn) {
    for (let k = edgeStart[i]!; k + 1 < edgeStart[i + 1]!; k += 1) {
      for (let c = 0; c < 6; c += 1) points[6 * at + c] = edgePoints[3 * k + c]!;
      edges[at] = i;
      at += 1;
    }
  }
  return { points, edges };
}
