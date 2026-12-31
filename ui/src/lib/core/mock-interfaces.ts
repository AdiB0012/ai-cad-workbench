// The interfaces between parts as the mocked core keeps them (F-118), after
// crates/acw-core/src/interface.rs and crates/acw-tools/src/interfaces.rs. It
// is test data, not CAD: a part that takes a side gets its holes where they
// lie in the project, so that it rebuilds when one of them moves.
import {
  AS_MODELED,
  intentOf,
  middleOf,
  mockFieldChanges,
  pairs,
  poseOf,
  unread,
  type Around,
  type LaidOut,
  type MockLayout,
  type Refused,
} from './mock-assembly';
import { resolve } from './mock-model';
import type { FeatureView, InputValue, InterfaceChange, InterfaceSide, InterfaceView, ParameterView, PartView, Pose, Vec3 } from './types';

type Input = Record<string, InputValue>;
/** What a hole or a pin of a part takes from an interface, instead of points of its own (Appendix B, 5.3). */
type Side = { interface: string; item: 'hole_points'; side: InterfaceSide };

const map = (f: (i: 0 | 1 | 2) => number): Vec3 => [f(0), f(1), f(2)];
const holesOf = (input: Input) => (input.holes ?? []) as { id: string; at_mm: InputValue[]; toward_deg?: InputValue }[];
/** Whether what stands at a place of the joint points a way. */
const points = (joint: InputValue | undefined) => !['screws', 'pins'].includes(String((joint as Input | undefined)?.kind ?? 'screws'));

/** The side of an interface `feature` takes, or `null`. */
function sideOf({ inputs }: FeatureView): Side | null {
  const at = inputs.at as Partial<Side> | undefined;
  return typeof at?.interface === 'string' ? (at as Side) : null;
}

/** Whether the sketch `feature` draws the outline of the interface `name`. */
function draws({ inputs }: FeatureView, name: string): boolean {
  const entities = (Array.isArray(inputs.entities) ? inputs.entities : []) as { outline?: { interface?: string } }[];
  return entities.some((entity) => entity.outline?.interface === name);
}

function takenBy(name: string, parts: PartView[]): InterfaceView['taken'] {
  return parts.flatMap((part) =>
    part.features.flatMap((f): InterfaceView['taken'] => {
      const at = sideOf(f);
      if (at?.interface === name) return [{ part: part.id, feature: f.id, side: at.side }];
      return draws(f, name) ? [{ part: part.id, feature: f.id, side: null }] : [];
    }),
  );
}

/** Where each hole of an interface lies in the project, or why it lies nowhere. */
function holesAt(input: Input, layout: MockLayout, parameters: ParameterView[]): InterfaceView['holes'] | string {
  const lies = middleOf(input, layout, parameters);
  if (typeof lies === 'string') return lies;
  const out = [];
  for (const { id, at_mm, toward_deg = 0 } of holesOf(input)) {
    const [x, y] = at_mm.map((value) => resolve(value, parameters));
    if (x == null || y == null) return unread(`holes[${id}].at_mm`);
    const way = ((resolve(toward_deg, parameters) ?? 0) * Math.PI) / 180;
    const toward = points(input.joint) && { toward: map((i) => lies.x[i] * Math.cos(way) + lies.y[i] * Math.sin(way)) };
    out.push({ id, at_mm: map((i) => lies.point[i] + lies.x[i] * x + lies.y[i] * y), ...toward });
  }
  return out;
}

/** The interfaces slice, by name. */
export function mockInterfaces(layout: MockLayout, parts: PartView[], parameters: ParameterView[]): InterfaceView[] {
  return Object.entries(layout.interfaces ?? {})
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([name, { input, intent }]) => {
      const holes = holesAt(input, layout, parameters);
      const lost = typeof holes === 'string';
      return { name, input, holes: lost ? [] : holes, taken: takenBy(name, parts), error: lost ? holes : null, intent };
    });
}

/**
 * `parts` with the points of the interfaces they take, each from the middle
 * of the part's box, as a hole with points of its own has them.
 */
export function seatedParts(parts: PartView[], layout: MockLayout, around: Around): PartView[] {
  return parts.map((part) => {
    if (!part.features.some((f) => sideOf(f) !== null)) return part;
    const place = Object.values(layout.places).find((p) => p.part === part.id);
    const stands = place && poseOf(part.id, place.input, layout, around);
    const pose: Pose = !stands || 'code' in stands ? { rotation: AS_MODELED, move_mm: [0, 0, 0] } : stands;
    const box = around.boxes.get(part.id);
    const features = part.features.map((f) => {
      const side = sideOf(f);
      const input = side && layout.interfaces?.[side.interface]?.input;
      const holes = input ? holesAt(input, layout, around.parameters) : 'gone';
      if (typeof holes === 'string') return f;
      const at = holes.map(({ id, at_mm }) => {
        const from = map((i) => at_mm[i] - pose.move_mm[i]);
        const own = map((i) => from[0] * pose.rotation[0][i] + from[1] * pose.rotation[1][i] + from[2] * pose.rotation[2][i]);
        return { id, at_mm: ([0, 1] as const).map((i) => own[i] - (box ? (box.min[i] + box.max[i]) / 2 : 0)) };
      });
      return { ...f, inputs: { ...f.inputs, at } };
    });
    return { ...part, features };
  });
}

/** The feature that makes each joint but screws, and what its two ends are called: in the base, on the attached part. */
const ENDS: Record<string, { kind: string; ends: [string, string]; more?: Input }> = {
  pins: { kind: 'pin', ends: ['hole', 'pin'] },
  snap_fit: { kind: 'snap_fit', ends: ['catch', 'hook'] },
  dovetail: { kind: 'dovetail', ends: ['slot', 'tail'] },
  // The core makes a second feature for what clicks in.
  slide_catch: { kind: 'dovetail', ends: ['slot', 'tail'] },
  v_guide: { kind: 'split_joint', ends: ['socket', 'plug'], more: { shape: 'v' } },
};

/** What the side of a joint has, as the inputs of the feature that makes it. */
function madeBy(joint: Input, side: InterfaceSide): { kind: string; inputs: Input } {
  const { kind: name, ...sizes } = joint;
  const made = ENDS[String(name)];
  if (!made) return { kind: 'hole', inputs: { kind: side === 'base' ? 'clearance' : joint.into!, size: joint.size! } };
  return { kind: made.kind, inputs: { end: made.ends[side === 'base' ? 0 : 1], ...sizes, ...made.more } };
}

/** `set_interface@1`: an interface comes, changes or goes, and what takes a side of it follows. */
export function mockSetInterface(args: Input, layout: MockLayout, { parts, parameters }: Around, at: string): LaidOut {
  const { name, intent: _, ...given } = args;
  if (typeof name !== 'string' || !/^[a-z][a-z0-9_]*$/.test(name)) {
    return { code: 'INVALID_INPUT', message: 'a name is lower case letters, digits and _', field: 'name' };
  }
  const interfaces = layout.interfaces ?? {};
  const was = interfaces[name];
  const taken = takenBy(name, parts);
  const places = Object.entries(layout.places).filter(([, p]) => (p.input.on as Input).interface === name).map(([place]) => place);
  if (Object.keys(given).length === 0) {
    if (!was) return { code: 'INVALID_INPUT', message: `the project has no interface "${name}" to remove`, field: 'name' };
    const users = [...taken.map((t) => `${t.feature} of ${t.part}`), ...places.map((place) => `the place ${place}`)];
    if (users.length > 0) {
      const message = `"${name}" is in use by ${users.join(', ')}: delete those features, and place the parts elsewhere first`;
      return { code: 'REF_NOT_FOUND', message, reference: name, field: 'name' };
    }
    const { [name]: gone, ...left } = interfaces;
    void gone;
    return { layout: { ...layout, interfaces: left }, measure: { name, used_by: [], places: [] }, affected: [] };
  }
  // What a call leaves out stays, and an empty list or group takes it away.
  const input: Input = { ...was?.input, ...given };
  if (holesOf(input).length === 0) {
    delete input.holes;
    delete input.joint;
  }
  if (input.outline && Object.keys(input.outline).length === 0) delete input.outline;
  const joint = input.joint as Input | undefined;
  if (joint?.kind === 'screws' && !/^M(2|2\.5|3|4|5|6)$/.test(String(joint.size))) {
    return { code: 'INVALID_INPUT', message: `no screw of size "${String(joint.size)}"; the app knows M2, M2.5, M3, M4, M5 and M6`, field: 'joint.size' };
  }
  const [before, after] = [(was?.input.joint as Input | undefined)?.kind, joint?.kind];
  const first = taken.find((t) => t.side !== null);
  if (first && before !== after) {
    const message = `${first.feature} of ${first.part} makes what "${name}" asks for now, ${String(before)}, and each kind of joint has features of its own: delete the features that take a side of it first`;
    return { code: 'INVALID_INPUT', message, part: first.part, field: after === undefined ? 'holes' : 'joint.kind' };
  }
  const element = layout.skeleton[String((input.on as Input | undefined)?.skeleton)];
  if (element && !element.input.plane) {
    return { code: 'INVALID_INPUT', message: 'an interface lies on a plane of the skeleton', field: 'on' };
  }
  const next = { ...layout, interfaces: { ...interfaces, [name]: { input, intent: intentOf(args, was?.intent, at) } } };
  const lies = middleOf(input, next, parameters);
  const holes = holesAt(input, next, parameters);
  if (typeof lies === 'string' || typeof holes === 'string') return { code: 'INVALID_INPUT', message: String(typeof lies === 'string' ? lies : holes), field: 'at_mm' };
  const follow = (f: FeatureView): FeatureView => {
    const side = sideOf(f);
    return side?.interface === name && joint ? { ...f, inputs: { ...f.inputs, ...madeBy(joint, side.side).inputs } } : f;
  };
  return {
    layout: next,
    parts: parts.map((part) => (taken.some((t) => t.part === part.id) ? { ...part, features: part.features.map(follow) } : part)),
    measure: { name, origin_mm: lies.point, used_by: taken.map((t) => `${t.part}/${t.feature}`), places },
    affected: [...new Set(taken.map((t) => t.part))],
  };
}

/** The call that makes a side of an interface in a part, and the place of a part that stood nowhere. */
export function mockTakeSide(args: Input, layout: MockLayout): { tool: string; input: Input; layout: MockLayout } | Refused {
  const { side, on, item, interface: name, at_mm: _, ...more } = args as Input & { side: InterfaceSide };
  const entry = layout.interfaces?.[String(name)];
  if (!entry) return { code: 'REF_NOT_FOUND', message: `the project has no interface "${String(name)}"`, field: 'interface' };
  const joint = entry.input.joint as Input | undefined;
  const part = String(more.part);
  const stands = Object.values(layout.places).some((place) => place.part === part);
  const placed = { part, input: { on: { interface: String(name) } }, intent: null };
  const next = stands ? layout : { ...layout, places: { ...layout.places, [part]: placed } };
  if (item === 'outline') {
    if (!entry.input.outline) return { code: 'INVALID_INPUT', message: `"${String(name)}" has no outline`, field: 'item' };
    return { tool: 'add_sketch', input: { ...more, on: on!, entities: [{ id: 'o', outline: { interface: name! } }] }, layout: next };
  }
  if (!joint) return { code: 'INVALID_INPUT', message: `"${String(name)}" has no holes`, field: 'item' };
  const { kind, inputs } = madeBy(joint, side);
  const face = String((on as Input).face);
  return { tool: `add_${kind}`, input: { ...more, face, ...inputs, at: { interface: name!, item: 'hole_points', side } }, layout: next };
}

/** The preview's interfaces: each one that differs, with a hole that moves as one field, and the way it points as another (F-205). */
export function mockInterfaceChanges(before: InterfaceView[], after: InterfaceView[]): InterfaceChange[] {
  const flat = ({ input: { holes: _, ...rest }, input }: InterfaceView): Input => ({
    ...rest,
    ...Object.fromEntries(holesOf(input).map(({ id, at_mm }) => [`holes.${id}`, at_mm])),
    ...Object.fromEntries(holesOf(input).flatMap(({ id, toward_deg }) => (toward_deg === undefined ? [] : [[`toward_deg.${id}`, toward_deg]]))),
  });
  return pairs(before, after, (i) => i.name).flatMap(([name, was, now]): InterfaceChange[] => {
    const fields = was && now ? mockFieldChanges(flat(was), flat(now)) : [];
    if (was && now && fields.length === 0) return [];
    return [{ name, change: !was ? 'added' : !now ? 'removed' : 'changed', fields }];
  });
}
