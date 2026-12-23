// Mesh files for the mocked core: a box, written in the layout the geometry
// worker uses (docs/architecture.md, "Caches and meshes"). The app never
// runs this; the real meshes come from the worker.
import { brokenInput, outlineOf, resolve } from './mock-model';
import type { BodyMesh, EditResult, Failure, InputValue, ParameterView, PartMesh, PartView, SelectTarget, Selected } from './types';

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

/** The two faces of each edge of a box, in the order {@link boxMesh} writes the edges. */
export function boxEdges(): [number, number][] {
  const seen = new Map<string, number[]>();
  boxFaces([0, 0, 0], [1, 1, 1]).forEach(({ corners }, f) => {
    corners.forEach((a, i) => {
      const b = corners[(i + 1) % 4]!;
      const key = [a.join(), b.join()].sort().join('|');
      seen.set(key, [...(seen.get(key) ?? []), f]);
    });
  });
  return [...seen.values()].map((faces) => [faces[0]!, faces[1] ?? faces[0]!]);
}

/** A box from `min` to `max` as the bytes of a mesh file, with `marks` as more boxes after it. */
export function boxMesh(min: Vec3, max: Vec3, marks: [Vec3, Vec3][] = []): ArrayBuffer {
  const faces = [[min, max] as [Vec3, Vec3], ...marks].flatMap(([low, high]) => boxFaces(low, high));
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
    // Every edge of a box is sharp.
    [Uint32Array, Array<number>(edges.size).fill(0)],
    [Uint32Array, edgeStart],
    [Float32Array, edgePoints],
  ];
  const size = 32 + sections.reduce((sum, [, values]) => sum + values.length * 4, 0);
  const buffer = new ArrayBuffer(size);
  const header = new DataView(buffer);
  [0x41, 0x43, 0x57, 0x4d].forEach((byte, i) => header.setUint8(i, byte)); // "ACWM"
  header.setUint32(4, 2, true);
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

/** Width and depth, and height, of the box that stands for a standard part, in mm. */
const STANDARD_PART_MM = [10, 6] as const;

/** Width and height of the mark that stands for a hole by kind, in mm. */
const MARK_MM = [4, 0.2] as const;

/** The gap between two parts, side by side along X, in mm. */
const GAP_MM = 10;

/**
 * What the viewport shows of `parts`, as the core's meshes slice: each part
 * that builds is a box over its first extrusion's sketch, as deep as the
 * extrusion. Each standard part is a small box on top of it, at the first
 * point of its feature. A hole by kind on top of the box is a flat mark at
 * each of its points, since a box has nothing round: the mark carries the
 * name of the hole's wall, so a click finds the hole. A later extrusion of
 * a sketch on top of the box is a box there too, flat where it cuts. The
 * parts stand side by side. A part whose sketch is off the origin stands where it was
 * sketched, as in the core, so parts can overlap; two of one shape there
 * share a mesh. With `asSketched` every part does, also one sketched around
 * the origin, so a part's place in the project starts from there (F-111).
 * Each mesh's bytes go into `files` under its handle, for {@link Core.mesh}.
 */
export function partMeshes(
  parts: PartView[],
  parameters: ParameterView[],
  files: Map<string, ArrayBuffer>,
  boxes: Map<string, MockBox> = new Map(),
  asSketched = false,
): PartMesh[] {
  boxes.clear();
  let x = 0;
  return parts.map((part) => {
    const broken = brokenInput(part, parameters);
    if (broken) {
      return { part: part.id, state: 'failed', bodies: [], error: `${broken[0]}: ${broken[2]}` };
    }
    const extrude = part.features.find((f) => f.kind === 'extrude' && !f.suppressed);
    const sketch = part.features.find((f) => f.id === extrude?.inputs.profile);
    const outline = outlineOf(sketch?.inputs.entities, parameters);
    const depth = resolve(extrude?.inputs.distance_mm, parameters);
    if (!extrude || !outline || depth === null) {
      return { part: part.id, state: 'ready', bodies: [], error: null };
    }
    const { size: [w, h], centre: [cx, cy] } = outline;
    const placed = asSketched || cx !== 0 || cy !== 0;
    const min: Vec3 = placed ? [cx - w / 2, cy - h / 2, 0] : [x, -h / 2, 0];
    const max: Vec3 = [min[0] + w, min[1] + h, depth];
    if (!placed) x += w + GAP_MM;
    boxes.set(part.id, { feature: extrude.id, min, max });
    const box = (body: string, low: Vec3, high: Vec3, faces: string[][], standard_part: boolean, shape?: unknown, more: Mark[] = []): BodyMesh => {
      const marks = more.map(({ low, high }): [Vec3, Vec3] => [low, high]);
      const handle = mockHandle(JSON.stringify([low, high, shape, ...marks]));
      if (!files.has(handle)) {
        files.set(handle, boxMesh(low, high, marks));
      }
      const edges = [0, ...more.map((_, i) => 6 * (i + 1))].flatMap((from) => boxEdges().map(([f, g]): [number, number] => [f + from, g + from]));
      return {
        body,
        standard_part,
        handle,
        triangles: 12 * (1 + more.length),
        faces: [...faces, ...more.flatMap((mark) => mark.faces)],
        edges,
      };
    };
    // The box shows no rounding, but the shape is another one, as in the core.
    const rounding = part.features
      .filter((f) => f.kind === 'fillet' && !f.suppressed)
      .map((f) => resolve(f.inputs.radius_mm, parameters));
    const bodies = [box('main', min, max, boxFaceNames(extrude.id), false, rounding, [
      ...extrudeMarks(part, extrude.id, min, max, parameters),
      ...holeMarks(part, extrude.id, min, max, parameters),
    ])];
    for (const placed of part.features.filter((f) => f.kind === 'standard_part' && !f.suppressed)) {
      const at = firstPoint(placed.inputs.at, parameters);
      if (at) {
        const [across, high] = STANDARD_PART_MM;
        const low: Vec3 = [min[0] + w / 2 + at.x - across / 2, min[1] + h / 2 + at.y - across / 2, depth];
        const top: Vec3 = [low[0] + across, low[1] + across, depth + high];
        const side = [`${placed.id}[${at.id}].outer`];
        const faces = [[`${placed.id}[${at.id}].bottom`], [`${placed.id}[${at.id}].top`], side, side, side, side];
        bodies.push(box(placed.id, low, top, faces, true));
      }
    }
    return { part: part.id, state: 'ready', bodies, error: null };
  });
}

/** A box on top of a part's own that stands for one more thing the part has, with the names of its faces. */
interface Mark {
  faces: string[][];
  low: Vec3;
  high: Vec3;
}

/** The marks of the extrusions of sketches on top of the box that `extrude` makes: as high as they stand out of it, and flat for a cut. */
function extrudeMarks(part: PartView, extrude: string, min: Vec3, max: Vec3, parameters: ParameterView[]): Mark[] {
  return part.features
    .filter((f) => f.kind === 'extrude' && f.id !== extrude && !f.suppressed)
    .flatMap(({ id, inputs }): Mark[] => {
      const sketch = part.features.find((f) => f.id === inputs.profile && !f.suppressed);
      const on = sketch?.inputs.on as { face?: string } | undefined;
      const outline = outlineOf(sketch?.inputs.entities, parameters);
      if (on?.face !== `${extrude}.end` || !outline) return [];
      const { size, centre } = outline;
      const low: Vec3 = [(min[0] + max[0] - size[0]) / 2 + centre[0], (min[1] + max[1] - size[1]) / 2 + centre[1], max[2]];
      const rises = inputs.operation === 'cut' ? MARK_MM[1] : (resolve(inputs.distance_mm, parameters) ?? 0);
      return [{ faces: boxFaceNames(id), low, high: [low[0] + size[0], low[1] + size[1], max[2] + rises] }];
    });
}

/** The marks of the holes by kind on top of the box that `extrude` makes from `min` to `max`. */
function holeMarks(part: PartView, extrude: string, min: Vec3, max: Vec3, parameters: ParameterView[]): Mark[] {
  const [across, high] = MARK_MM;
  return part.features
    .filter((f) => f.kind === 'hole' && (f.inputs.kind ?? 'plain') !== 'plain' && !f.suppressed && f.inputs.face === `${extrude}.end` && Array.isArray(f.inputs.at))
    .flatMap((hole) =>
      (hole.inputs.at as { id?: string; at_mm?: InputValue[] }[]).flatMap(({ id, at_mm }): Mark[] => {
        const [dx, dy] = [resolve(at_mm?.[0], parameters) ?? 0, resolve(at_mm?.[1], parameters) ?? 0];
        const [x, y] = [(min[0] + max[0]) / 2 + dx, (min[1] + max[1]) / 2 + dy];
        const low: Vec3 = [x - across / 2, y - across / 2, max[2]];
        return id === undefined ? [] : [{ faces: Array<string[]>(6).fill([`${hole.id}[${id}].wall`]), low, high: [low[0] + across, low[1] + across, max[2] + high] }];
      }),
    );
}

/** The first point a feature's `at` lists, on its face's own axes, in mm. */
function firstPoint(at: InputValue | undefined, parameters: ParameterView[]): { id: string; x: number; y: number } | null {
  const first = Array.isArray(at) ? (at[0] as { id?: string; at_mm?: InputValue[] } | undefined) : undefined;
  const [x, y] = [resolve(first?.at_mm?.[0], parameters), resolve(first?.at_mm?.[1], parameters)];
  return first?.id !== undefined && x !== null && y !== null ? { id: first.id, x, y } : null;
}

/** A part as the mocked core builds it: one box, made by `feature`. */
export interface MockBox {
  feature: string;
  min: Vec3;
  max: Vec3;
}

/** The faces of a box by name: the axis it faces along, and which way. */
const SIDES: Record<string, [0 | 1 | 2, 1 | -1]> = {
  start: [2, -1],
  end: [2, 1],
  'side[front]': [1, -1],
  'side[right]': [0, 1],
  'side[back]': [1, 1],
  'side[left]': [0, -1],
};

function answer(part: string, measure: Record<string, unknown>): EditResult {
  return { ok: true, measure, warnings: [], affected: [part], moves: [], error: null };
}

function refuse(code: string, message: string, reference?: string): EditResult {
  return {
    ok: false,
    measure: {},
    warnings: [],
    affected: [],
    moves: [],
    error: { code, message, tool: 'measure@1', fixes: [], ...(reference ? { reference } : {}) },
  };
}

/** The axis and side of the box's face `name`, or `undefined` when the box has no such face. */
export function mockSide(box: MockBox, name: string): [0 | 1 | 2, 1 | -1] | undefined {
  return name.startsWith(`${box.feature}.`) ? SIDES[name.slice(box.feature.length + 1)] : undefined;
}

/** The box around an edge of `box`, which runs along the axis neither of its faces looks along. */
function edgeBox(box: MockBox, faces: [0 | 1 | 2, 1 | -1][]): { min: number[]; max: number[]; size: number[] } {
  const [min, max] = [[...box.min], [...box.max]];
  for (const [axis, side] of faces) {
    if (side === 1) min[axis] = max[axis]!;
    else max[axis] = min[axis]!;
  }
  return { min, max, size: max.map((v, i) => v - min[i]!) };
}

/**
 * `measure@1` as the mocked core answers it, on the boxes {@link partMeshes}
 * made: the area of a face, the box around an edge, the distance and angle
 * between two faces, and a refusal for a radius, since a box has nothing
 * round.
 */
export function mockMeasure(input: unknown, boxes: Map<string, MockBox>): EditResult {
  const args = (typeof input === 'object' && input !== null ? input : {}) as {
    part?: string;
    what?: string;
    refs?: { face?: string; edge?: [string, string] }[];
  };
  const box = boxes.get(args.part ?? '');
  if (!box || !args.part) {
    return refuse('INVALID_INPUT', `there is no part ${JSON.stringify(args.part)}`);
  }
  const size = [0, 1, 2].map((i) => box.max[i]! - box.min[i]!);
  const faces: [0 | 1 | 2, 1 | -1][] = [];
  for (const name of (args.refs ?? []).flatMap((ref) => ref.edge ?? [ref.face ?? ''])) {
    const side = mockSide(box, name);
    if (!side) {
      return refuse('REF_NOT_FOUND', 'no feature made a face with this name', name);
    }
    faces.push(side);
  }
  const [a, b] = faces;
  const area = ([axis]: [number, number]) => size.filter((_, i) => i !== axis).reduce((p, n) => p * n, 1);
  switch (args.what) {
    case 'area':
      return answer(args.part, { area_mm2: a ? area(a) : 2 * (size[0]! * size[1]! + size[1]! * size[2]! + size[0]! * size[2]!) });
    case 'distance':
      if (!a || !b) return refuse('INVALID_INPUT', 'a distance takes two references');
      return answer(args.part, { distance_mm: a[0] === b[0] && a[1] !== b[1] ? size[a[0]]! : 0 });
    case 'angle':
      if (!a || !b) return refuse('INVALID_INPUT', 'an angle takes two references');
      return answer(args.part, { angle_deg: a[0] !== b[0] ? 90 : a[1] === b[1] ? 0 : 180 });
    case 'bbox':
      return answer(args.part, { bbox_mm: edgeBox(box, faces) });
    case 'radius':
      return refuse('INVALID_INPUT', 'a radius needs a cylindrical or spherical face, or a circular edge', args.refs?.[0]?.face);
    default:
      return refuse('INVALID_INPUT', `the mocked core does not measure ${String(args.what)}`);
  }
}

/** The name for face `face` of a body, as the core picks it: one only it carries, else the one fewest faces share. */
function nameOf(names: string[][], face: number): { name: string; own: boolean } | null {
  const counts = new Map<string, number>();
  for (const list of names) {
    for (const name of new Set(list)) {
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
  }
  const mine = [...(names[face] ?? [])].sort(
    (a, b) => (counts.get(a) ?? 0) - (counts.get(b) ?? 0) || (a < b ? -1 : a > b ? 1 : 0),
  );
  const best = mine[0];
  return best ? { name: best, own: counts.get(best) === 1 } : null;
}

const meet = (edges: [number, number][], a: number, b: number) =>
  edges.some(([f, g]) => (f === a && g === b) || (f === b && g === a));

/** What `target` selects, named as the core names it (F-110), or the failure the core answers. */
export function mockSelect(target: SelectTarget, meshes: PartMesh[]): Selected | Failure {
  const gone: Failure = { code: 'not_shown', detail: 'the view changed before the click arrived; click again' };
  const unnamed: Failure = { code: 'no_name', detail: 'that face has no name, so it cannot be selected' };
  if ('part' in target) {
    return meshes.some((m) => m.part === target.part.part)
      ? { part: target.part.part, kind: 'part', reference: null }
      : gone;
  }
  const { handle, part: named } = 'face' in target ? target.face : target.edge;
  for (const part of meshes.filter((m) => named === undefined || m.part === named)) {
    const body = part.bodies.find((b) => b.handle === handle);
    if (!body) {
      continue;
    }
    if ('face' in target) {
      const named = nameOf(body.faces, target.face.face);
      if (!named) return unnamed;
      return {
        part: part.part,
        kind: 'face',
        reference: named.own ? { face: named.name } : { face: named.name, expect: 'all' },
      };
    }
    const [fa, fb] = target.edge.faces;
    if (fa === fb || !meet(body.edges, fa, fb)) return gone;
    const [a, b] = [nameOf(body.faces, fa), nameOf(body.faces, fb)];
    if (!a?.own || !b?.own) {
      return { code: 'edge_unnamed', detail: 'the faces of that edge share their names with other faces' };
    }
    return { part: part.part, kind: 'edge', reference: { edge: [a.name, b.name] } };
  }
  return gone;
}

/** `selected` as the meshes show the model now, or `null`, by the core's rules. */
export function refreshSelected(selected: Selected, meshes: PartMesh[]): Selected | null {
  const part = meshes.find((m) => m.part === selected.part);
  if (!part) return null;
  if (selected.kind === 'part' || part.state !== 'ready' || !selected.reference) return selected;
  const carrying = (name: string) =>
    part.bodies.flatMap((b) => b.faces.flatMap((names, i) => (names.includes(name) ? [{ body: b, face: i }] : [])));
  if ('face' in selected.reference) {
    const count = carrying(selected.reference.face).length;
    if (count === 0) return null;
    const face = selected.reference.face;
    return { ...selected, reference: count === 1 ? { face } : { face, expect: 'all' } };
  }
  const [a, b] = selected.reference.edge.map(carrying);
  if (a?.length !== 1 || b?.length !== 1 || a[0]!.body !== b[0]!.body) return null;
  return meet(a[0]!.body.edges, a[0]!.face, b[0]!.face) ? selected : null;
}
