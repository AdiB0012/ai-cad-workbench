// Mesh files for the mocked core: a box, written in the layout the geometry
// worker uses (docs/architecture.md, "Caches and meshes"). The app never
// runs this; the real meshes come from the worker.
import { madeBy } from '../fits';
import type { KeptComponents } from './mock-components';
import { importBoxes } from './mock-imports';
import { mockMirrored } from './mock-mirror';
import { mockSlice } from './mock-split';
import { overBox } from './mock-over';
import { brokenInput, outlineOf, resolve } from './mock-model';
import type { BodyMesh, EditResult, Failure, InputValue, ParameterView, PartMesh, PartView, PlaceView, Pose, SelectTarget, Selected } from './types';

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
 * extrusion, or around what it turns first. Each standard part is a small box on top of it, at the first
 * point of its feature, and each component of `kept` a box of its body's
 * size, also in a part that has nothing else yet; an import is a box too, at a
 * scale of 1 to `oneTo` where its file is as large as the real thing. A hole by kind on top of the box is a flat mark at
 * each of its points, since a box has nothing round: the mark carries the
 * name of the hole's wall, so a click finds the hole. A later extrusion of
 * a sketch on top of the box is a box there too, flat where it cuts. The
 * parts stand side by side. A part whose sketch is off the origin stands where it was
 * sketched, as in the core, so parts can overlap; two of one shape there
 * share a mesh. With `asSketched` every part does, also one sketched around
 * the origin, so a part's place in the project starts from there (F-111).
 * A piece of a split part is a slice of that part's box, where it stands (F-803).
 * Each mesh's bytes go into `files` under its handle, for {@link Core.mesh}.
 */
export function partMeshes(
  parts: PartView[],
  parameters: ParameterView[],
  files: Map<string, ArrayBuffer>,
  boxes: Map<string, MockBox> = new Map(),
  asSketched = false,
  kept: KeptComponents = {},
  oneTo = 1,
): PartMesh[] {
  boxes.clear();
  let x = 0;
  const meshOf = (body: string, low: Vec3, high: Vec3, faces: string[][], standard_part: boolean, shape?: unknown, more: Mark[] = []): BodyMesh => {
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
  /** The piece of a split part, once its whole box is known. */
  const pieceOf = ({ id, piece }: PartView): PartMesh => {
    const box = boxes.get(piece!.of);
    const cuts = parts.find((part) => part.id === piece!.of)?.cuts;
    if (!box || !cuts) return { part: id, state: 'ready', bodies: [], error: null };
    const { min, max } = mockSlice(box, piece!.number!, cuts, parameters);
    boxes.set(id, { feature: box.feature, min, max, holes: new Map(), bought: [] });
    return { part: id, state: 'ready', bodies: [meshOf('main', min, max, boxFaceNames(box.feature), false, id)], error: null };
  };
  const meshes = parts.filter(({ piece }) => piece?.number === undefined).map(mockMirrored).map((part): PartMesh => {
    const broken = brokenInput(part, parameters);
    if (broken) {
      return { part: part.id, state: 'failed', bodies: [], error: `${broken[0]}: ${broken[2]}` };
    }
    const extrude = part.features.find((f) => (f.kind === 'extrude' || f.kind === 'revolve') && !f.suppressed);
    const sketch = part.features.find((f) => f.id === extrude?.inputs.profile);
    const drawn = outlineOf(sketch?.inputs.entities, parameters);
    // What turns around the Z axis is as wide as it reaches on both sides, and as high as its profile.
    const turned = extrude?.kind === 'revolve' && drawn ? 2 * (drawn.centre[0] + drawn.size[0] / 2) : null;
    const outline: typeof drawn = turned === null ? drawn : { size: [turned, turned], centre: [0, 0], area: 0 };
    const depth = turned === null ? resolve(extrude?.inputs.distance_mm, parameters) : drawn!.size[1];
    if (!extrude || !outline || depth === null) {
      const origin: Vec3 = [x, 0, 0];
      const bodies = [...componentBoxes(part, kept, origin, parameters), ...importBoxes(part, oneTo, origin, parameters)].map(({ id, low, high, faces }) =>
        meshOf(id, low, high, faces, true),
      );
      const laid = overBox(part, origin, parameters);
      if (laid) {
        boxes.set(part.id, { feature: laid.id, min: laid.low, max: laid.high, holes: new Map(), bought: [] });
        bodies.unshift(meshOf('main', laid.low, laid.high, boxFaceNames(laid.id), false));
      }
      return { part: part.id, state: 'ready', bodies, error: null };
    }
    const { size: [w, h], centre: [cx, cy] } = outline;
    const placed = asSketched || cx !== 0 || cy !== 0;
    const min: Vec3 = placed ? [cx - w / 2, cy - h / 2, 0] : [x, -h / 2, 0];
    const max: Vec3 = [min[0] + w, min[1] + h, depth];
    if (!placed) x += w + GAP_MM;
    const marked = holeMarks(part, extrude.id, min, max, parameters);
    const bought: NonNullable<MockBox['bought']> = [];
    boxes.set(part.id, { feature: extrude.id, min, max, holes: new Map(marked.map(({ name, hole }) => [name, hole])), bought });
    // The box shows no rounding, but the shape is another one, as in the core.
    const rounding = part.features
      .filter((f) => f.kind === 'fillet' && !f.suppressed)
      .map((f) => resolve(f.inputs.radius_mm, parameters));
    const bodies = [meshOf('main', min, max, boxFaceNames(extrude.id), false, rounding, [
      ...extrudeMarks(part, extrude.id, min, max, parameters),
      ...marked,
    ])];
    for (const placed of part.features.filter((f) => f.kind === 'standard_part' && !f.suppressed)) {
      const at = firstPoint(placed.inputs.at, parameters);
      if (at) {
        const [across, high] = STANDARD_PART_MM;
        const low: Vec3 = [min[0] + w / 2 + at.x - across / 2, min[1] + h / 2 + at.y - across / 2, depth];
        const top: Vec3 = [low[0] + across, low[1] + across, depth + high];
        const side = [`${placed.id}[${at.id}].outer`];
        const faces = [[`${placed.id}[${at.id}].bottom`], [`${placed.id}[${at.id}].top`], side, side, side, side];
        bodies.push(meshOf(placed.id, low, top, faces, true));
        bought.push({ item: `${placed.id}[${at.id}]`, min: low, max: top, faces: faces.map(([name]) => name!) });
      }
    }
    const top: Vec3 = [min[0] + w / 2, min[1] + h / 2, depth];
    for (const { id, low, high, faces } of [...componentBoxes(part, kept, top, parameters), ...importBoxes(part, oneTo, top, parameters)]) {
      bodies.push(meshOf(id, low, high, faces, true));
      bought.push({ item: id, min: low, max: high, faces: faces.map(([name]) => name!) });
    }
    return { part: part.id, state: 'ready', bodies, error: null };
  });
  return parts.map((part) => meshes.find((mesh) => mesh.part === part.id) ?? pieceOf(part));
}

/** The faces of the box that stands for a component, by the core's names. */
function componentFaces(id: string): string[][] {
  return [[`${id}.seat`], [`${id}.top`], ...['south', 'east', 'north', 'west'].map((side) => [`${id}.side[${side}]`])];
}

/** The body of each component in `part`, on `origin` or below it where the feature turns it round (F-404). */
export function componentBoxes(part: PartView, kept: KeptComponents, origin: Vec3, parameters: ParameterView[]): { id: string; low: Vec3; high: Vec3; faces: string[][] }[] {
  return part.features
    .filter((f) => f.kind === 'component' && !f.suppressed)
    .flatMap(({ id, inputs }) => {
      const body = kept[String(inputs.component)]?.envelope;
      if (!body) return [];
      const size = body.diameter_mm === undefined ? [body.length_mm, body.width_mm ?? 0, body.height_mm ?? 0] : [body.diameter_mm, body.diameter_mm, body.length_mm];
      const [across, deep, tall] = size as Vec3;
      const [dx, dy] = Array.isArray(inputs.at_mm) ? inputs.at_mm.map((v) => resolve(v, parameters) ?? 0) : [0, 0];
      const from = -(body.sinks_mm ?? 0);
      const [bottom, top] = inputs.reverse === true ? [-(from + tall), -from] : [from, from + tall];
      const [cx, cy] = [origin[0] + (dx ?? 0), origin[1] + (dy ?? 0)];
      const low: Vec3 = [cx - across / 2, cy - deep / 2, origin[2] + bottom];
      return [{ id, low, high: [low[0] + across, low[1] + deep, origin[2] + top], faces: componentFaces(id) }];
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

/** A hole as the mocked core measures it: its middle, how high its floor is, and how wide it is. */
interface MockHole {
  at: [number, number];
  from: number;
  d_mm: number;
}

/** The marks of the holes by kind on top of the box that `extrude` makes from `min` to `max`, with the holes they stand for. */
function holeMarks(part: PartView, extrude: string, min: Vec3, max: Vec3, parameters: ParameterView[]): (Mark & { name: string; hole: MockHole })[] {
  const [across, high] = MARK_MM;
  return part.features
    .filter((f) => f.kind === 'hole' && (f.inputs.kind ?? 'plain') !== 'plain' && !f.suppressed && f.inputs.face === `${extrude}.end` && Array.isArray(f.inputs.at))
    .flatMap((hole) =>
      (hole.inputs.at as { id?: string; at_mm?: InputValue[] }[]).flatMap(({ id, at_mm }) => {
        const [dx, dy] = [resolve(at_mm?.[0], parameters) ?? 0, resolve(at_mm?.[1], parameters) ?? 0];
        const [x, y] = [(min[0] + max[0]) / 2 + dx, (min[1] + max[1]) / 2 + dy];
        const low: Vec3 = [x - across / 2, y - across / 2, max[2]];
        if (id === undefined) return [];
        const name = `${hole.id}[${id}].wall`;
        const top: Vec3 = [low[0] + across, low[1] + across, max[2] + high];
        // A screw passes with 0.2 mm on each side, as on the default table of PLA.
        const d_mm = Number(String(hole.inputs.size).replace(/^M/, '')) + 0.4 || across;
        const depth = resolve(hole.inputs.depth_mm, parameters);
        return [{ faces: Array<string[]>(6).fill([name]), low, high: top, name, hole: { at: [x, y] as [number, number], from: depth === null ? min[2] : max[2] - depth, d_mm } }];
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
  /** The holes marked on it, by the names of their walls. */
  holes?: ReadonlyMap<string, MockHole>;
  /** The bought parts in it, each with the names of its faces (F-401, F-404). */
  bought?: { item: string; min: Vec3; max: Vec3; faces: string[] }[];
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
  return { ok: true, measure, warnings: [], affected: [part], rebuilt: [], moves: [], error: null };
}

function refuse(code: string, message: string, reference?: string): EditResult {
  return {
    ok: false,
    measure: {},
    warnings: [],
    affected: [],
    rebuilt: [],
    moves: [],
    error: { code, message, tool: 'measure@1', fixes: [], ...(reference ? { reference } : {}) },
  };
}

/** The axis and side of the box's face `name`, or `undefined` when the box has no such face. */
export function mockSide(box: MockBox, name: string): [0 | 1 | 2, 1 | -1] | undefined {
  return name.startsWith(`${box.feature}.`) ? SIDES[name.slice(box.feature.length + 1)] : undefined;
}

/** A box in space, from `min` to `max`. */
export interface Region {
  min: Vec3;
  max: Vec3;
}

/** What a reference names in the mocked model, where its part stands: where it is, and what it is measured by. */
interface Named extends Region {
  /** The way a flat face looks. */
  normal?: Vec3;
  /** The axis of a hole, and its sizes. */
  hole?: { axis: 0 | 1 | 2; d_mm: number; depth_mm: number };
}

/** `region` where a part that stands at `pose` has it. The mocked parts turn by quarter turns, so a box stays one. */
export function placed({ min, max }: Region, pose: Pose | null): Region {
  if (!pose) return { min, max };
  const ends = [min, max].map((v) => pose.rotation.map((row, i) => row.reduce((sum, c, j) => sum + c * v[j]!, pose.move_mm[i]!)));
  const side = (pick: (a: number, b: number) => number) => [0, 1, 2].map((i) => rounded(pick(ends[0]![i]!, ends[1]![i]!))) as Vec3;
  return { min: side(Math.min), max: side(Math.max) };
}

/** Without the noise of the arithmetic, as the worker answers. */
const rounded = (mm: number) => Math.round(mm * 1e9) / 1e9;

/** How far two boxes are apart, 0 where they touch or overlap. */
function apart(a: Region, b: Region): number {
  return rounded(Math.hypot(...[0, 1, 2].map((i) => Math.max(a.min[i]! - b.max[i]!, b.min[i]! - a.max[i]!, 0))));
}

const sizeOf = ({ min, max }: Region) => max.map((v, i) => rounded(v - min[i]!));
/** The one axis along which `values` differ from zero most. */
const main = (values: number[]) => values.map(Math.abs).reduce((best, v, i, all) => (v > all[best]! ? i : best), 0) as 0 | 1 | 2;

/** What `name` names on `box` standing at `pose`, or `undefined` when the box has no such face. */
function namedOn(box: MockBox, name: string, pose: Pose | null): Named | undefined {
  const turned = (v: number[]) => (pose ? pose.rotation.map((row) => row.reduce((sum, c, j) => sum + c * v[j]!, 0)) : v) as Vec3;
  const hole = box.holes?.get(name);
  if (hole) {
    const [x, y] = hole.at;
    const line: Region = { min: [x, y, hole.from], max: [x, y, box.max[2]] };
    return { ...placed(line, pose), hole: { axis: main(turned([0, 0, 1])), d_mm: hole.d_mm, depth_mm: box.max[2] - hole.from } };
  }
  const side = mockSide(box, name);
  if (!side) return undefined;
  const [axis, way] = side;
  const [min, max]: [Vec3, Vec3] = [[...box.min], [...box.max]];
  if (way === 1) min[axis] = max[axis];
  else max[axis] = min[axis];
  return { ...placed({ min, max }, pose), normal: turned([0, 1, 2].map((i) => (i === axis ? way : 0))) };
}

/** What two faces share: the edge between them. */
function edgeOf(a: Named, b: Named): Region {
  const side = (one: Vec3, other: Vec3, pick: (a: number, b: number) => number) => one.map((v, i) => pick(v, other[i]!)) as Vec3;
  return { min: side(a.min, b.min, Math.max), max: side(a.max, b.max, Math.min) };
}

/** The line that the plane of `cut` leaves on a face, or `null` when it goes past it. The mocked core cuts only along the axes, and no wall of a hole. */
function cutOf({ min, max, hole }: Named, { at_mm, normal_unit }: { at_mm: Vec3; normal_unit: Vec3 }): Named | null {
  const across = main(normal_unit);
  const at = at_mm[across]!;
  if (hole || Math.abs(normal_unit[across]!) < 1 - 1e-9 || at < min[across]! - 1e-6 || at > max[across]! + 1e-6) return null;
  const on = (corner: Vec3) => corner.map((c, i) => (i === across ? at : c)) as Vec3;
  return { min: on(min), max: on(max) };
}

/**
 * `measure@1` and `measure_cut@1` as the mocked core answers them, on the boxes {@link partMeshes}
 * made and the holes marked on them: what the kernel would measure on such
 * parts, as modeled or at their places, alone or between two. A box has no
 * other round thing, so nothing else has a radius.
 */
export function mockMeasure(input: unknown, boxes: Map<string, MockBox>, places: PlaceView[] = []): EditResult {
  const args = (typeof input === 'object' && input !== null ? input : {}) as {
    part?: string;
    place?: string;
    to_part?: string;
    to_place?: string;
    what?: string;
    refs?: { face?: string; edge?: [string, string]; cut?: { at_mm: Vec3; normal_unit: Vec3 } }[];
  };
  const about = (part: string | undefined, place: string | undefined) => {
    const box = boxes.get(part ?? '');
    const pose = place === undefined ? null : places.find((p) => p.place === place && p.part === part)?.pose;
    if (!box || !part) return refuse('INVALID_INPUT', `there is no part ${JSON.stringify(part)}`);
    return pose === undefined ? refuse('INVALID_INPUT', `${part} has no place ${JSON.stringify(place)}`) : { part, box, pose };
  };
  const ofTwo = args.to_part !== undefined || args.to_place !== undefined;
  const one = about(args.part, args.place);
  const other = ofTwo ? about(args.to_part ?? args.part, args.to_place) : one;
  if ('ok' in one) return one;
  if ('ok' in other) return other;
  const said = (measure: Record<string, unknown>) => ({ ...answer(one.part, measure), affected: [...new Set([one.part, other.part])].sort() });
  const [whole, second] = [placed(one.box, one.pose), placed(other.box, other.pose)];

  const refs: Named[] = [];
  for (const [i, ref] of (args.refs ?? []).entries()) {
    const { box, pose } = i === 0 ? one : other;
    const faces: Named[] = [];
    for (const name of ref.edge ?? [ref.face ?? '']) {
      const face = namedOn(box, name, pose);
      if (!face) return refuse('REF_NOT_FOUND', 'no feature made a face with this name', name);
      faces.push(face);
    }
    const [a, b] = faces;
    const cut = ref.cut && cutOf(a!, ref.cut);
    if (cut === null) return refuse('INVALID_INPUT', `the plane does not cut ${ref.face}`, ref.face);
    refs.push(cut ?? (a && b ? edgeOf(a, b) : a!));
  }
  const [a, b] = refs;
  const isEdge = args.refs?.[0]?.edge !== undefined || args.refs?.[0]?.cut !== undefined;
  const label = args.refs?.[0]?.face;
  const areaOf = (size: number[]) => 2 * (size[0]! * size[1]! + size[1]! * size[2]! + size[0]! * size[2]!);
  switch (args.what) {
    case 'area':
      if (!a) return said({ area_mm2: areaOf(sizeOf(whole)) });
      if (a.hole) return said({ area_mm2: Math.PI * a.hole.d_mm * a.hole.depth_mm });
      return said({ area_mm2: sizeOf(a).filter((_, i) => i !== main(a.normal ?? [])).reduce((p, n) => p * n, 1) });
    case 'distance':
      if (!a && ofTwo) return said({ distance_mm: apart(whole, second) });
      if (!a || !b) return refuse('INVALID_INPUT', 'a distance takes two references');
      return said({ distance_mm: rounded(Math.max(0, apart(a, b) - ((a.hole?.d_mm ?? 0) + (b.hole?.d_mm ?? 0)) / 2)) });
    case 'angle': {
      if (!a?.normal || !b?.normal) return refuse('INVALID_INPUT', 'an angle takes two flat faces');
      const cos = a.normal.reduce((sum, c, i) => sum + c * b.normal![i]!, 0);
      return said({ angle_deg: rounded((Math.acos(Math.min(1, Math.max(-1, cos))) * 180) / Math.PI) });
    }
    case 'axis_distance': {
      if (!a || !b || !(a.hole || b.hole)) return refuse('INVALID_INPUT', 'neither has an axis', label);
      const axis = (a.hole ?? b.hole)!.axis;
      const flat = (a.normal ?? b.normal) && main((a.normal ?? b.normal)!);
      if ((a.hole && b.hole && a.hole.axis !== b.hole.axis) || flat === axis) return refuse('INVALID_INPUT', 'the two axes are not parallel', label);
      const middle = ({ min, max }: Region, i: number) => (min[i]! + max[i]!) / 2;
      const along = [0, 1, 2].map((i) => (i === axis || (flat !== undefined && i !== flat) ? 0 : rounded(Math.abs(middle(a, i) - middle(b, i)))));
      return said({ distance_mm: rounded(Math.hypot(...along)), along_mm: along });
    }
    case 'bbox':
      return said({ bbox_mm: { ...(a ? { min: a.min, max: a.max } : whole), size: sizeOf(a ?? whole) } });
    case 'length':
      if (!a || !isEdge) return refuse('INVALID_INPUT', 'a length is of an edge', label);
      return said({ length_mm: Math.max(...sizeOf(a)) });
    case 'radius':
      if (a?.hole) return said({ radius_mm: a.hole.d_mm / 2 });
      return refuse('INVALID_INPUT', 'a radius needs a cylindrical or spherical face, or a circular edge', label);
    case 'diameter':
      if (a?.hole) return said({ diameter_mm: a.hole.d_mm, depth_mm: a.hole.depth_mm });
      return refuse('INVALID_INPUT', 'a diameter needs a hole, a pin or a round edge', label);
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

/** Whether `part` shows a face that `feature` made, or a copy of one. */
function shows(part: PartMesh, feature: string): boolean {
  return part.bodies.some((body) => body.faces.flat().some((name) => madeBy(feature, name)));
}

/** What `target` selects, named as the core names it (F-110), or the failure the core answers. */
export function mockSelect(target: SelectTarget, meshes: PartMesh[]): Selected[] | Failure {
  if ('features' in target) {
    const shown = target.features.filter((at) => meshes.some((m) => m.part === at.part && shows(m, at.feature)));
    return shown.length > 0
      ? shown.map(({ part, feature }) => ({ part, kind: 'feature', reference: { feature } }))
      : { code: 'nothing_shown', detail: 'the view shows nothing these features made' };
  }
  if ('changed' in target) {
    const selected = target.changed.flatMap(({ part, features }): Selected[] => {
      const mesh = meshes.find((m) => m.part === part);
      if (!mesh) return [];
      const shown = features.filter((feature) => shows(mesh, feature));
      return shown.length > 0
        ? shown.map((feature) => ({ part, kind: 'feature', reference: { feature } }))
        : [{ part, kind: 'part', reference: null }];
    });
    return selected.length > 0 ? selected : { code: 'part_gone', detail: 'none of the parts it changed is in the project any more' };
  }
  const one = selectOne(target, meshes);
  return 'code' in one ? one : [one];
}

/** The one thing a click names. */
function selectOne(target: Exclude<SelectTarget, { features: unknown } | { changed: unknown }>, meshes: PartMesh[]): Selected | Failure {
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
  if ('feature' in selected.reference) return shows(part, selected.reference.feature) ? selected : null;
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
