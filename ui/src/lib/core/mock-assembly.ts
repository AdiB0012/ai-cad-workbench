// The skeleton and the places as the mocked core works them out (F-111,
// F-117, F-119), after crates/acw-core/src/assembly.rs. What parts share is
// in ./mock-interfaces. It is test data, not
// CAD: a part is a box here, so only a box's faces can hold it. It is just
// enough for the window to show parts that move when their layout does.
import type { MockCable } from './mock-balance';
import { mockSide, type MockBox } from './mock-mesh';
import { resolve } from './mock-model';
import type {
  ElementChange,
  ElementView,
  FieldChange,
  Frame,
  InputValue,
  IntentView,
  ParameterView,
  PartView,
  PlaceChange,
  PlaceView,
  Pose,
  ShockView,
  ToolError,
  Vec3,
} from './types';

type Input = Record<string, InputValue>;

/** The layout of a mocked project: what an edit changes and undo puts back. */
export interface MockLayout {
  skeleton: Record<string, { input: Input; intent: IntentView | null }>;
  /** What parts share where they meet (F-118). */
  interfaces?: Record<string, { input: Input; intent: IntentView | null }>;
  places: Record<string, { part: string; input: Input; intent: IntentView | null; shock?: ShockView }>;
  /** What turns, slides or swings between them (F-111): see ./mock-moving. */
  joints?: Record<string, { input: Input; intent: IntentView | null }>;
  /** The calls that made the car's steerings, by name (F-412): see ./mock-steering. */
  steerings?: Record<string, Input>;
  /** The air the user wants between two placed parts (F-112). */
  clearance_mm?: number;
  /** What is connected by a cable, by the cable's name (F-406): see ./mock-balance. */
  cables?: Record<string, MockCable>;
}

export const NO_LAYOUT: MockLayout = { skeleton: {}, places: {} };

/** The model a layout is worked out in. */
export interface Around {
  parts: PartView[];
  parameters: ParameterView[];
  /** The boxes that stand for the parts, by id. */
  boxes: Map<string, MockBox>;
}

type Matrix = Pose['rotation'];
export type Refused = Pick<ToolError, 'code' | 'message' | 'field' | 'reference' | 'part'>;

const AXES: Record<string, Vec3> = { X: [1, 0, 0], Y: [0, 1, 0], Z: [0, 0, 1] };
/** The way each base plane looks. */
const NORMALS: Record<string, Vec3> = { XY: [0, 0, 1], XZ: [0, -1, 0], YZ: [1, 0, 0] };
export const AS_MODELED: Matrix = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

const map = (f: (i: 0 | 1 | 2) => number): Vec3 => [f(0), f(1), f(2)];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const times = (m: Matrix, v: Vec3): Vec3 => map((i) => dot(m[i], v));
const matrix = (f: (i: 0 | 1 | 2, j: 0 | 1 | 2) => number): Matrix => [map((j) => f(0, j)), map((j) => f(1, j)), map((j) => f(2, j))];
const product = (a: Matrix, b: Matrix): Matrix => matrix((i, j) => a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]);
const negative = (v: Vec3): Vec3 => map((i) => -v[i]);

/** The turn about X (0), Y (1) or Z (2). */
function about(axis: 0 | 1 | 2, degrees: number): Matrix {
  const [sin, cos] = [Math.sin((degrees * Math.PI) / 180), Math.cos((degrees * Math.PI) / 180)];
  const [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
  return matrix((i, j) => {
    if (i === axis || j === axis) return i === j ? 1 : 0;
    if (i === j) return cos;
    return i === u && j === v ? -sin : sin;
  });
}

/** The shortest turn from `from` to `to`, unit vectors; half a turn is about Z, or about X for one along Z. */
export function shortestTurn(from: Vec3, to: Vec3): Matrix {
  const cos = dot(from, to);
  if (cos < -1 + 1e-9) return about(Math.abs(from[2]) > 0.5 ? 0 : 2, 180);
  const w: Vec3 = [from[1] * to[2] - from[2] * to[1], from[2] * to[0] - from[0] * to[2], from[0] * to[1] - from[1] * to[0]];
  const cross: Matrix = [[0, -w[2], w[1]], [w[2], 0, -w[0]], [-w[1], w[0], 0]];
  const twice = product(cross, cross);
  return matrix((i, j) => (i === j ? 1 : 0) + cross[i][j] + twice[i][j] / (1 + cos));
}

/** Three quantities, or the index of the first that does not evaluate. */
function three(value: InputValue | undefined, parameters: ParameterView[]): Vec3 | number {
  if (value === undefined) return [0, 0, 0];
  const all = (Array.isArray(value) ? value : []).map((v) => resolve(v, parameters));
  const bad = [0, 1, 2].findIndex((i) => (all[i] ?? null) === null);
  return bad >= 0 ? bad : (all as Vec3);
}

/** Where an element is, or which of its values does not evaluate. */
export function frameOf(input: Input, parameters: ParameterView[]): Frame | { field: string } {
  const plane = input.plane as Input | undefined;
  const axis = input.axis as Input | undefined;
  const space = input.space as Input | undefined;
  if (plane) {
    const direction = NORMALS[String(plane.plane)]!;
    const offset = plane.offset_mm === undefined ? 0 : resolve(plane.offset_mm, parameters);
    return offset === null ? { field: 'plane.offset_mm' } : { kind: 'plane', point: map((i) => direction[i] * offset), direction };
  }
  if (axis) {
    const point = three(axis.through_mm, parameters);
    return typeof point === 'number' ? { field: `axis.through_mm[${point}]` } : { kind: 'axis', point, direction: AXES[String(axis.axis)]! };
  }
  if (space) {
    const [from, to] = [three(space.from_mm, parameters), three(space.to_mm, parameters)];
    if (typeof from === 'number') return { field: `space.from_mm[${from}]` };
    if (typeof to === 'number') return { field: `space.to_mm[${to}]` };
    return { kind: 'space', point: [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2, from[2]], size: map((i) => to[i] - from[i]) };
  }
  const point = three(input.point_mm, parameters);
  return typeof point === 'number' ? { field: `point_mm[${point}]` } : { kind: 'point', point };
}

const kindOf = (input: Input): Frame['kind'] => (input.plane ? 'plane' : input.axis ? 'axis' : input.space ? 'space' : 'point');
export const unread = (field: string) => `${field} does not evaluate`;

/** The middle of an interface with the ways its X and Y run, or why it lies nowhere (F-118). */
export function middleOf(input: Input, layout: MockLayout, parameters: ParameterView[]): { point: Vec3; direction: Vec3; x: Vec3; y: Vec3 } | string {
  const name = String((input.on as Input | undefined)?.skeleton);
  const element = layout.skeleton[name];
  if (!element) return `the skeleton has no ${JSON.stringify(name)}`;
  const on = frameOf(element.input, parameters);
  if ('field' in on) return unread(on.field);
  const plane = String((element.input.plane as Input).plane);
  const [across, up] = [AXES[plane[0]!]!, AXES[plane[1]!]!];
  const [dx, dy] = ((input.at_mm ?? [0, 0]) as InputValue[]).map((value) => resolve(value, parameters));
  const turn = input.turn_deg === undefined ? 0 : resolve(input.turn_deg, parameters);
  if (dx == null || dy == null || turn === null) return unread('at_mm');
  const [sin, cos] = [Math.sin((turn * Math.PI) / 180), Math.cos((turn * Math.PI) / 180)];
  return {
    point: map((i) => on.point[i] + across[i] * dx + up[i] * dy),
    direction: on.direction!,
    x: map((i) => across[i] * cos + up[i] * sin),
    y: map((i) => up[i] * cos - across[i] * sin),
  };
}

/** What a place stands on: an element of the skeleton, or the middle of an interface. */
function standsOn(input: Input, part: string, layout: MockLayout, parameters: ParameterView[]): Frame | Refused {
  const { skeleton, interface: shared } = (input.on ?? {}) as { skeleton?: string; interface?: string };
  if (shared !== undefined) {
    const entry = layout.interfaces?.[shared];
    if (!entry) return { code: 'REF_NOT_FOUND', message: `the project has no interface ${JSON.stringify(shared)}`, part, reference: shared, field: 'on' };
    const lies = middleOf(entry.input, layout, parameters);
    return typeof lies === 'string' ? { code: 'INVALID_INPUT', message: lies, part, field: 'on' } : { kind: 'plane', point: lies.point, direction: lies.direction };
  }
  const name = String(skeleton);
  const element = layout.skeleton[name];
  if (!element) return { code: 'REF_NOT_FOUND', message: `the skeleton has no ${JSON.stringify(name)}`, part, reference: name, field: 'on' };
  const on = frameOf(element.input, parameters);
  return 'field' in on ? { code: 'INVALID_INPUT', message: unread(on.field), part, field: 'on' } : on;
}

/** What of the part a placement holds it by, in the part's own space. */
function anchorOf(part: string, input: Input, boxes: Map<string, MockBox>): Frame | Refused {
  const anchor = input.anchor as { face?: string; axis?: string } | undefined;
  if (anchor?.axis) return { kind: 'axis', point: [0, 0, 0], direction: AXES[anchor.axis]! };
  if (!anchor?.face) return { kind: 'point', point: [0, 0, 0] };
  const box = boxes.get(part);
  const side = box && mockSide(box, anchor.face);
  if (!side) return { code: 'REF_NOT_FOUND', message: `no feature made a face with this name`, part, reference: anchor.face, field: 'anchor' };
  const [axis, way] = side;
  return {
    kind: 'plane',
    point: map((i) => (i === axis ? (way === 1 ? box.max : box.min)[i] : 0)),
    direction: map((i) => (i === axis ? way : 0)),
  };
}

/** Where the part of a place stands, or why it stands nowhere. */
export function poseOf(part: string, input: Input, layout: MockLayout, { parameters, boxes }: Around): Pose | Refused {
  const on = standsOn(input, part, layout, parameters);
  if ('code' in on) return on;
  const [offset, turn] = [three(input.offset_mm, parameters), three(input.turn_deg, parameters)];
  if (typeof offset === 'number') return { code: 'INVALID_INPUT', message: unread(`offset_mm[${offset}]`), part, field: `offset_mm[${offset}]` };
  if (typeof turn === 'number') return { code: 'INVALID_INPUT', message: unread(`turn_deg[${turn}]`), part, field: `turn_deg[${turn}]` };
  const anchor = anchorOf(part, input, boxes);
  if ('code' in anchor) return anchor;
  let rotation = AS_MODELED;
  if (anchor.direction && on.direction) {
    const against = anchor.kind === 'plane' && on.kind === 'plane';
    rotation = shortestTurn(anchor.direction, against !== (input.flip === true) ? negative(on.direction) : on.direction);
  }
  for (const axis of [0, 1, 2] as const) rotation = product(about(axis, turn[axis]), rotation);
  const held = times(rotation, anchor.point);
  return { rotation, move_mm: map((i) => on.point[i] + offset[i] - held[i]) };
}

/** The skeleton slice, by name. */
export function mockSkeleton(layout: MockLayout, parameters: ParameterView[]): ElementView[] {
  return Object.entries(layout.skeleton)
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([name, { input, intent }]) => {
      const frame = frameOf(input, parameters);
      const lost = 'field' in frame;
      return { name, kind: kindOf(input), input, frame: lost ? null : frame, error: lost ? unread(frame.field) : null, intent };
    });
}

/** The plane `name` that parts are mirrored across: one of the skeleton, or one through the project's origin. */
export function across(name: string, { skeleton }: MockLayout, parameters: ParameterView[]): { point: Vec3; normal: Vec3 } | null {
  if (NORMALS[name]) return { point: [0, 0, 0], normal: NORMALS[name] };
  const plane = skeleton[name]?.input.plane ? frameOf(skeleton[name].input, parameters) : null;
  return plane && !('field' in plane) ? { point: plane.point, normal: plane.direction! } : null;
}

/** Where the mirror image of what stands at a place stands (F-111). */
function imageOf(on: NonNullable<PlaceView['mirrors']>, part: string, layout: MockLayout, around: Around): Pose | Refused {
  const other = layout.places[on.mirrored];
  const plane = across(on.across, layout, around.parameters);
  if (!other || !plane) return { code: 'REF_NOT_FOUND', message: `there is no ${JSON.stringify(other ? on.across : on.mirrored)} to mirror`, part };
  const there = poseOf(other.part, other.input, layout, around);
  if ('code' in there) return there;
  const flip = (n: Vec3): Matrix => matrix((i, j) => (i === j ? 1 : 0) - 2 * n[i] * n[j]);
  const off = dot(map((i) => there.move_mm[i] - plane.point[i]), plane.normal);
  return { rotation: product(product(flip(plane.normal), there.rotation), flip(NORMALS[on.plane]!)), move_mm: map((i) => there.move_mm[i] - 2 * off * plane.normal[i]) };
}

/** The places slice, by name. A place waits for nothing here: the mocked parts are ready at once. */
export function mockPlaces(layout: MockLayout, around: Around): PlaceView[] {
  return Object.entries(layout.places)
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([place, { part, input, intent, shock }]) => {
      const mirrors = (input.on as { mirrored?: string } | undefined)?.mirrored === undefined ? undefined : (input.on as NonNullable<PlaceView['mirrors']>);
      const pose = mirrors ? imageOf(mirrors, part, layout, around) : poseOf(part, input, layout, around);
      const why = 'code' in pose ? { code: pose.code, detail: pose.message } : null;
      const { on: _, ...own } = input;
      return { place, part, input: { part, ...(mirrors ? own : input) }, ...(mirrors && { mirrors }), pose: 'code' in pose ? null : pose, waits: false, error: why, intent, ...(shock && { shock }) };
    });
}

/** What `set_skeleton`, `set_interface` or `place_part` makes of `layout`, and of the parts where they change, with what it measures, or why it is refused. */
export type LaidOut = { layout: MockLayout; parts?: PartView[]; measure: Record<string, unknown>; affected: string[] } | Refused;

export function intentOf(args: Input, was: IntentView | null | undefined, at: string): IntentView | null {
  return typeof args.intent === 'string' ? { text: args.intent, author: 'user', at } : (was ?? null);
}

/** `set_skeleton@1`: an element comes, changes or goes. */
export function mockSetSkeleton(args: Input, layout: MockLayout, parameters: ParameterView[], at: string): LaidOut {
  const { name, intent: _, ...input } = args;
  if (typeof name !== 'string' || !/^[a-z][a-z0-9_]*$/.test(name)) {
    return { code: 'INVALID_INPUT', message: 'a name is lower case letters, digits and _', field: 'name' };
  }
  const was = layout.skeleton[name];
  const places = Object.entries(layout.places).filter(([, p]) => (p.input.on as Input).skeleton === name).map(([place]) => place);
  const shared = Object.entries(layout.interfaces ?? {}).filter(([, i]) => (i.input.on as Input).skeleton === name).map(([id]) => id);
  if (Object.keys(input).length === 0) {
    if (was && shared.length > 0) {
      const message = `the interface ${shared.join(', ')} lies on "${name}": put it on another plane first`;
      return { code: 'REF_NOT_FOUND', message, reference: name, field: 'name' };
    }
    if (!was) return { code: 'INVALID_INPUT', message: `the skeleton has no ${JSON.stringify(name)} to remove`, field: 'name' };
    if (places.length > 0) {
      const [first] = places;
      const [stand, them] = places.length === 1 ? [`${first} stands`, 'it'] : [`${places.join(', ')} stand`, 'them'];
      const message = `${stand} on "${name}": place ${them} on another element first, or take ${them} out`;
      return { code: 'REF_NOT_FOUND', message, reference: name, field: 'name' };
    }
    const { [name]: gone, ...skeleton } = layout.skeleton;
    void gone;
    return { layout: { ...layout, skeleton }, measure: { name, places }, affected: [] };
  }
  const frame = frameOf(input, parameters);
  if ('field' in frame) return { code: 'INVALID_INPUT', message: unread(frame.field), field: frame.field };
  if (frame.size?.some((length) => length <= 0)) {
    return { code: 'INVALID_INPUT', message: 'a space runs from its smallest corner to its largest', field: 'space.to_mm' };
  }
  const element = { input, intent: intentOf(args, was?.intent, at) };
  return {
    layout: { ...layout, skeleton: { ...layout.skeleton, [name]: element } },
    measure: { name, kind: frame.kind, point_mm: frame.point, direction_unit: frame.direction, places },
    affected: [],
  };
}

/** `place_part@1`: a part comes to a place, moves there, or leaves it. */
export function mockPlacePart(args: Input, layout: MockLayout, around: Around, at: string): LaidOut {
  const { part, place: named, intent: _, ...input } = args;
  if (typeof part !== 'string' || !around.parts.some((p) => p.id === part)) {
    return { code: 'INVALID_INPUT', message: `there is no part ${JSON.stringify(part)}`, field: 'part' };
  }
  const place = typeof named === 'string' ? named : part;
  const was = layout.places[place];
  if (was && was.part !== part) {
    return { code: 'INVALID_INPUT', message: `"${place}" is where ${was.part} stands; give the place another name`, field: 'place', part };
  }
  if (input.on === undefined) {
    const joints = Object.entries(layout.joints ?? {}).filter(([, joint]) => joint.input.moves === place || joint.input.on === place);
    if (was && joints.length > 0) {
      const names = joints.map(([joint]) => joint).join(', ');
      const [the, it] = joints.length === 1 ? ['the moving joint', 'it'] : ['the moving joints', 'them'];
      return { code: 'REF_NOT_FOUND', message: `"${place}" is in use by ${the} ${names}: change or remove ${it} with set_moving_joint first`, reference: place, field: 'place', part };
    }
    if (!was) return { code: 'INVALID_INPUT', message: `${part} has no place "${place}" to leave`, field: 'place', part };
    const { [place]: gone, ...places } = layout.places;
    void gone;
    return { layout: { ...layout, places }, measure: { place, part }, affected: [part] };
  }
  const pose = poseOf(part, input, layout, around);
  if ('code' in pose) return pose;
  return {
    layout: { ...layout, places: { ...layout.places, [place]: { part, input, intent: intentOf(args, was?.intent, at) } } },
    measure: { place, part, origin_mm: pose.move_mm },
    affected: [part],
  };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function moved(a: Pose | null, b: Pose | null): boolean {
  const near = (u: Vec3, v: Vec3) => u.every((n, i) => Math.abs(n - v[i]!) < 1e-6);
  return a !== null && b !== null && !(near(a.move_mm, b.move_mm) && a.rotation.every((row, i) => near(row, b.rotation[i]!)));
}

/** The places whose part stands elsewhere (F-119). */
export function mockMoves(before: PlaceView[], after: PlaceView[]): { place: string; part: string }[] {
  return after
    .filter((now) => moved(before.find((was) => was.place === now.place)?.pose ?? null, now.pose))
    .map(({ place, part }) => ({ place, part }));
}

export function mockFieldChanges(before: Input, after: Input): FieldChange[] {
  return [...new Set([...Object.keys(before), ...Object.keys(after)])]
    .filter((field) => !same(before[field], after[field]))
    .map((field) => ({ field, before: before[field] ?? null, after: after[field] ?? null }));
}

/** Each name in either list with its item before and after. */
export function pairs<T>(before: T[], after: T[], name: (item: T) => string): [string, T | undefined, T | undefined][] {
  const names = [...new Set([...before, ...after].map(name))].sort();
  return names.map((n) => [n, before.find((i) => name(i) === n), after.find((i) => name(i) === n)]);
}

/** The preview's skeleton rows: each element that differs (F-205). */
export function mockElementChanges(before: ElementView[], after: ElementView[]): ElementChange[] {
  return pairs(before, after, (e) => e.name).flatMap(([name, was, now]) => {
    if (was && now && same(was.input, now.input) && same(was.frame, now.frame)) return [];
    const change = !was ? 'added' : !now ? 'removed' : 'changed';
    return [{ name, change, fields: was && now ? mockFieldChanges(was.input, now.input) : [], before: was?.frame ?? null, after: now?.frame ?? null }];
  });
}

/** The preview's places: each place that differs or whose part moves (F-119, F-205). */
export function mockPlaceChanges(before: PlaceView[], after: PlaceView[]): PlaceChange[] {
  return pairs(before, after, (p) => p.place).flatMap(([place, was, now]) => {
    const moves = moved(was?.pose ?? null, now?.pose ?? null);
    if (was && now && !moves && same(was.input, now.input)) return [];
    const change = !was ? 'added' : !now ? 'removed' : 'changed';
    const listed = was && now ? mockFieldChanges(was.input, now.input) : [];
    return [{ place, part: (now ?? was)!.part, change, fields: listed, moves, before: was?.pose ?? null, after: now?.pose ?? null }];
  });
}
