// Mesh files for the mocked core: a box, written in the layout the geometry
// worker uses (docs/architecture.md, "Caches and meshes"). The app never
// runs this; the real meshes come from the worker.
import { brokenInput, resolve } from './mock-model';
import type { InputValue, ParameterView, PartMesh, PartView } from './types';

type Vec3 = [number, number, number];

/** The face names of a box made by feature `id`, in the order {@link boxMesh} writes the faces. */
export function boxFaceNames(id: string): string[][] {
  return [[`${id}.start`], [`${id}.end`], [`${id}.side[front]`], [`${id}.side[right]`], [`${id}.side[back]`], [`${id}.side[left]`]];
}

/** The six faces of a box: four corners each, counter-clockwise seen from outside, and the outward normal. */
function boxFaces([x0, y0, z0]: Vec3, [x1, y1, z1]: Vec3): { corners: Vec3[]; normal: Vec3 }[] {
  return [
    { corners: [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], normal: [0, 0, -1] },
    { corners: [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], normal: [0, 0, 1] },
    { corners: [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], normal: [0, -1, 0] },
    { corners: [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], normal: [1, 0, 0] },
    { corners: [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]], normal: [0, 1, 0] },
    { corners: [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], normal: [-1, 0, 0] },
  ];
}

/** A box from `min` to `max` as the bytes of a mesh file. */
export function boxMesh(min: Vec3, max: Vec3): ArrayBuffer {
  const faces = boxFaces(min, max);
  const positions: number[] = [];
  const normals: number[] = [];
  const triangles: number[] = [];
  const faceStart: number[] = [];
  // Each edge once, keyed by its two corners, with the faces on either side.
  const edges = new Map<string, { points: Vec3[]; faces: number[] }>();
  faces.forEach(({ corners, normal }, f) => {
    faceStart.push(triangles.length / 3);
    const base = positions.length / 3;
    for (const corner of corners) {
      positions.push(...corner);
      normals.push(...normal);
    }
    triangles.push(base, base + 1, base + 2, base, base + 2, base + 3);
    corners.forEach((a, i) => {
      const b = corners[(i + 1) % 4]!;
      const key = [a.join(), b.join()].sort().join('|');
      const edge = edges.get(key) ?? { points: [a, b], faces: [] };
      edge.faces.push(f);
      edges.set(key, edge);
    });
  });
  faceStart.push(triangles.length / 3);
  const edgeFaces: number[] = [];
  const edgeStart: number[] = [];
  const edgePoints: number[] = [];
  for (const { points, faces: between } of edges.values()) {
    edgeFaces.push(between[0]!, between[1] ?? between[0]!);
    edgeStart.push(edgePoints.length / 3);
    for (const point of points) {
      edgePoints.push(...point);
    }
  }
  edgeStart.push(edgePoints.length / 3);

  const counts = [positions.length / 3, triangles.length / 3, faces.length, edges.size, edgePoints.length / 3, 0];
  const sections: [Float32ArrayConstructor | Uint32ArrayConstructor, number[]][] = [
    [Float32Array, positions],
    [Float32Array, normals],
    [Uint32Array, triangles],
    [Uint32Array, faceStart],
    [Uint32Array, edgeFaces],
    [Uint32Array, edgeStart],
    [Float32Array, edgePoints],
  ];
  const size = 32 + sections.reduce((sum, [, values]) => sum + values.length * 4, 0);
  const buffer = new ArrayBuffer(size);
  const header = new DataView(buffer);
  [0x41, 0x43, 0x57, 0x4d].forEach((byte, i) => header.setUint8(i, byte)); // "ACWM"
  header.setUint32(4, 1, true);
  counts.forEach((count, i) => header.setUint32(8 + 4 * i, count, true));
  let at = 32;
  for (const [Make, values] of sections) {
    new Make(buffer, at, values.length).set(values);
    at += values.length * 4;
  }
  return buffer;
}

/**
 * A stand-in for a mesh handle: 64 hex digits that follow the box's size,
 * so a changed part gets a new handle, as a real one would.
 */
export function mockHandle(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, '0').repeat(8);
}

/** The gap between two parts, side by side along X, in mm. */
const GAP_MM = 10;

/** Width and depth of the first shape in a sketch's entities, in mm, or `null`. */
function footprint(entities: InputValue | undefined, parameters: ParameterView[]): [number, number] | null {
  const first = Array.isArray(entities) ? entities[0] : undefined;
  if (typeof first !== 'object' || first === null || Array.isArray(first)) {
    return null;
  }
  const entity = first as Record<string, InputValue>;
  const shape = (entity.rect ?? entity.circle) as Record<string, InputValue> | undefined;
  if (typeof shape !== 'object' || shape === null) {
    return null;
  }
  if (entity.circle) {
    const d = resolve(shape.d_mm, parameters);
    return d === null ? null : [d, d];
  }
  const w = resolve(shape.w_mm, parameters);
  const h = resolve(shape.h_mm, parameters);
  return w === null || h === null ? null : [w, h];
}

/**
 * What the viewport shows of `parts`, as the core's meshes slice: each part
 * that builds is a box over its first extrusion's sketch, as deep as the
 * extrusion. The parts stand side by side. Each mesh's bytes go into
 * `files` under its handle, for {@link Core.mesh}.
 */
export function partMeshes(parts: PartView[], parameters: ParameterView[], files: Map<string, ArrayBuffer>): PartMesh[] {
  let x = 0;
  return parts.map((part) => {
    const broken = brokenInput(part, parameters);
    if (broken) {
      return { part: part.id, state: 'failed', bodies: [], error: `${broken[0]}: ${broken[2]}` };
    }
    const extrude = part.features.find((f) => f.kind === 'extrude' && !f.suppressed);
    const sketch = part.features.find((f) => f.id === extrude?.inputs.profile);
    const size = footprint(sketch?.inputs.entities, parameters);
    const depth = resolve(extrude?.inputs.distance_mm, parameters);
    if (!extrude || !size || depth === null) {
      return { part: part.id, state: 'ready', bodies: [], error: null };
    }
    const [w, h] = size;
    const min: Vec3 = [x, -h / 2, 0];
    const max: Vec3 = [x + w, h / 2, depth];
    x += w + GAP_MM;
    const handle = mockHandle(JSON.stringify([part.id, min, max]));
    if (!files.has(handle)) {
      files.set(handle, boxMesh(min, max));
    }
    return {
      part: part.id,
      state: 'ready',
      bodies: [{ body: extrude.id, handle, triangles: 12, faces: boxFaceNames(extrude.id) }],
      error: null,
    };
  });
}
