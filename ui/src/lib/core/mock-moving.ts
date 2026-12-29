// The moving joints as the mocked core works them out (F-111), after
// crates/acw-core/src/motion.rs. It is test data, not CAD: a face is one of a
// box, so a joint at a face can only slide, and a joint is refused for the
// few reasons the window's tests need. It is enough for the window to show
// parts that turn, slide and swing with everything that hangs on them. Of
// loops it knows one: two arms of one length that stay side by side, so that
// the part between them goes up and never leans.
import {
  AS_MODELED,
  intentOf,
  type Around,
  frameOf,
  type LaidOut,
  middleOf,
  mockFieldChanges,
  type MockLayout,
  pairs,
  poseOf,
  type Refused,
} from './mock-assembly';
import { mockSide } from './mock-mesh';
import { resolve } from './mock-model';
import type { Asked, InputValue, JointChange, JointsMoved, JointView, LiftTravel, MotionKind, PlaceView, Pose, Stopped, Vec3, WheelAngles } from './types';

type Input = Record<string, InputValue>;
type Axle = NonNullable<JointView['axle']>;

const AXES: Record<string, Vec3> = { X: [1, 0, 0], Y: [0, 1, 0], Z: [0, 0, 1] };
const map = (f: (i: 0 | 1 | 2) => number): Vec3 => [f(0), f(1), f(2)];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const times = (m: Pose['rotation'], v: Vec3): Vec3 => map((i) => dot(m[i], v));

/** `pose` and then `next`. */
function then(pose: Pose, next: Pose): Pose {
  const column = (j: 0 | 1 | 2): Vec3 => map((i) => pose.rotation[i][j]);
  const row = (i: 0 | 1 | 2): Vec3 => map((j) => dot(next.rotation[i], column(j)));
  const move = times(next.rotation, pose.move_mm);
  return { rotation: [row(0), row(1), row(2)], move_mm: map((i) => move[i] + next.move_mm[i]) };
}

/** The turn by `degrees` about the line through `point` along `way`. */
function about({ point, direction: way }: Axle, degrees: number): Pose {
  const [sin, cos] = [Math.sin((degrees * Math.PI) / 180), Math.cos((degrees * Math.PI) / 180)];
  const cross: Pose['rotation'] = [[0, -way[2], way[1]], [way[2], 0, -way[0]], [-way[1], way[0], 0]];
  const row = (i: 0 | 1 | 2): Vec3 => map((j) => (i === j ? cos : 0) + sin * cross[i][j] + (1 - cos) * way[i] * way[j]);
  const rotation: Pose['rotation'] = [row(0), row(1), row(2)];
  const turned = times(rotation, point);
  return { rotation, move_mm: map((i) => point[i] - turned[i]) };
}

/** `way`, or its opposite when that points the positive way of the axis it lies nearest. */
function positive(way: Vec3): Vec3 {
  const most = Math.max(...way.map(Math.abs));
  const first = way.find((c) => Math.abs(c) >= most - 1e-6) ?? 0;
  return map((i) => (first < 0 ? -way[i] : way[i]) + 0);
}

/** Where a joint is with every part in its place, as the part it hangs on says when `on_at` names a spot there, or why it is nowhere. */
function axleOf(input: Input, layout: MockLayout, around: Around): Axle | Refused {
  const at = (input.on_at ?? input.at ?? {}) as { axis?: string; face?: string; skeleton?: string; interface?: string };
  const { part, input: placed } = layout.places[String(input.on_at && input.on !== undefined ? input.on : input.moves)]!;
  const wrong = (field: string, message: string): Refused => ({ code: 'INVALID_INPUT', message, part, field });
  if (at.skeleton !== undefined) {
    const element = layout.skeleton[at.skeleton];
    if (!element) return { code: 'REF_NOT_FOUND', message: 'the skeleton has no such element', part, reference: at.skeleton, field: 'at.skeleton' };
    const frame = frameOf(element.input, around.parameters);
    if ('field' in frame) return wrong('at.skeleton', `${frame.field} does not evaluate`);
    if (input.kind === 'revolute' && frame.kind !== 'axis') return wrong('at.skeleton', 'a part turns about an axis');
    return { point: frame.point, direction: positive(frame.direction ?? AXES.Z!) };
  }
  if (at.interface !== undefined) {
    const shared = layout.interfaces?.[at.interface];
    const lies = shared ? middleOf(shared.input, layout, around.parameters) : 'the project has no such interface';
    return typeof lies === 'string' ? wrong('at.interface', lies) : { point: lies.point, direction: positive(lies.direction) };
  }
  const pose = poseOf(part, placed, layout, around);
  if ('code' in pose) return pose;
  if (at.face !== undefined) {
    const box = around.boxes.get(part);
    const side = box && mockSide(box, at.face);
    if (!side) return { code: 'REF_NOT_FOUND', message: 'the part has no face of this name', part, reference: at.face, field: 'at.face' };
    if (input.kind !== 'slider') return wrong('at.face', 'a part turns about an axis: a round face or an axis of the part, an axis of the skeleton, or an interface');
    const [axis, way] = side;
    const point = map((i) => (i === axis ? (way === 1 ? box.max : box.min)[i] : 0));
    const held = times(pose.rotation, point);
    return { point: map((i) => held[i] + pose.move_mm[i]), direction: positive(times(pose.rotation, map((i) => (i === axis ? way : 0)))) };
  }
  return { point: pose.move_mm, direction: positive(times(pose.rotation, AXES[String(at.axis)] ?? AXES.Z!)) };
}

/** How far a joint goes, or which end does not evaluate or lets the part not stand in its place. */
function rangeOf(input: Input, { parameters }: Around): JointView['range'] | { field: string; message: string } {
  if (input.kind === 'fixed') return null;
  const field = input.kind === 'slider' ? 'range_mm' : 'range_deg';
  const ends = input.kind === 'ball' ? [0, input.tilt_deg!] : (input[field] as InputValue[] | undefined);
  if (!ends) return { lowest: -180, highest: 180, free: true };
  const [lowest, highest] = ends.map((end) => resolve(end, parameters));
  const named = (i: number) => (input.kind === 'ball' ? 'tilt_deg' : `${field}[${i}]`);
  if (lowest == null) return { field: named(0), message: `${named(0)} does not evaluate` };
  if (highest == null) return { field: named(1), message: `${named(1)} does not evaluate` };
  if (lowest > 0 || highest < 0) {
    return { field: named(lowest > 0 ? 0 : 1), message: 'the part stands at 0 in its place, so the range goes from 0 or below to 0 or above' };
  }
  if (highest <= lowest) return { field: named(1), message: 'the two are the same, so nothing moves' };
  return { lowest, highest, free: false };
}

const sorted = (layout: MockLayout) => Object.entries(layout.joints ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));

/** The joints slice, by name. A joint waits for nothing here: the mocked parts are ready at once. */
export function mockJoints(layout: MockLayout, around: Around): JointView[] {
  return sorted(layout).map(([joint, { input, intent }]) => {
    const kind = input.kind as MotionKind;
    const axle = kind === 'fixed' ? null : axleOf(input, layout, around);
    const range = rangeOf(input, around);
    const why = axle && 'code' in axle ? { code: axle.code, detail: axle.message } : range && 'field' in range ? { code: 'INVALID_INPUT', detail: range.message } : null;
    return {
      joint,
      kind,
      moves: String(input.moves),
      on: input.on === undefined ? null : String(input.on),
      carries: carried(layout, String(input.moves)),
      in_loop_with: loopOf(layout, joint).filter((other) => other !== joint),
      input,
      axle: why ? null : (axle as Axle | null),
      range: why ? null : (range as JointView['range']),
      waits: false,
      error: why,
      intent,
    };
  });
}

/** The places that go along when the one at `place` moves. */
function carried(layout: MockLayout, place: string): string[] {
  const own = sorted(layout).filter(([, { input }]) => input.on === place).map(([, { input }]) => String(input.moves));
  return [...new Set(own.flatMap((moves) => [moves, ...carried(layout, moves)]))].sort();
}

/** The joints of the loop that `name` is in: the two that hold one part, and the ones that move what those hang on. */
function loopOf(layout: MockLayout, name: string): string[] {
  const all = sorted(layout).map(([joint, { input }]) => ({ joint, moves: input.moves, on: input.on }));
  const loops = all.map(({ moves }) => all.filter((one) => one.moves === moves)).filter((ends) => ends.length > 1);
  const whole = loops.map((ends) => [...ends, ...all.filter(({ moves }) => ends.some(({ on }) => on === moves))].map(({ joint }) => joint).sort());
  return whole.find((loop) => loop.includes(name)) ?? [];
}

/** `set_moving_joint@1`: a joint comes, changes or goes. */
export function mockSetMovingJoint(args: Input, layout: MockLayout, around: Around, at: string): LaidOut {
  const { name, intent: _, ...input } = args;
  if (typeof name !== 'string' || !/^[a-z][a-z0-9_]*$/.test(name)) {
    return { code: 'INVALID_INPUT', message: 'a name is lower case letters, digits and _', field: 'name' };
  }
  const { [name]: was, ...others } = layout.joints ?? {};
  if (input.kind === undefined) {
    if (!was) return { code: 'INVALID_INPUT', message: `the project has no moving joint ${JSON.stringify(name)} to remove`, field: 'name' };
    return { layout: { ...layout, joints: others }, measure: { name, carries: [] }, affected: [] };
  }
  const { moves, on } = input as { moves: string; on?: string };
  const lost = [moves, on].find((place) => place !== undefined && !layout.places[place]);
  if (lost !== undefined) {
    return { code: 'REF_NOT_FOUND', message: 'no part stands at a place of this name', reference: lost, field: lost === moves ? 'moves' : 'on' };
  }
  const { part } = layout.places[moves]!;
  if (on !== undefined && carried({ ...layout, joints: others }, moves).includes(on)) {
    return { code: 'INVALID_INPUT', message: `${on} hangs on ${moves} itself`, part, field: 'on' };
  }
  const range = rangeOf(input, around);
  if (range && 'field' in range) return { code: 'INVALID_INPUT', message: range.message, part, field: range.field };
  const axle = input.kind === 'fixed' ? null : axleOf(input, layout, around);
  if (axle && 'code' in axle) return axle;
  const next = { ...layout, joints: { ...others, [name]: { input, intent: intentOf(args, was?.intent, at) } } };
  return {
    layout: next,
    measure: {
      name,
      kind: input.kind,
      ...(axle && { point_mm: axle.point, direction_unit: axle.direction }),
      carries: carried(next, moves),
      in_loop_with: loopOf(next, name).filter((other) => other !== name),
    },
    affected: [part],
  };
}

/** Two arms that hold one part between them, each by the joint that swings it and the one at its end. */
interface Loop {
  holds: string;
  arms: { swing: JointView; end: JointView; reach: Vec3 }[];
}

/** The loops the mock can move, or whose arms are not of one length. */
function loopsOf(joints: JointView[]): Loop[] {
  const twice = joints.filter(({ joint, moves }) => joints.some((one) => one.joint < joint && one.moves === moves));
  return twice.flatMap(({ moves: holds }) => {
    const arms = joints.flatMap((end) => {
      const swing = joints.find(({ moves }) => moves === end.on);
      if (end.moves !== holds || !swing?.axle || !swing.range || !end.axle) return [];
      const [from, to] = [swing.axle.point, end.axle.point];
      return [{ swing, end, reach: map((i) => to[i] - from[i]) }];
    });
    return arms.length === 2 ? [{ holds, arms }] : [];
  });
}

/** How much longer one arm is than the other, in mm. */
const gapOf = ({ arms: [a, b] }: Loop) => Math.hypot(...map((i) => a!.reach[i] - b!.reach[i]));

/** Where the end of the arms goes once they swing by `degrees`. */
function swung({ arms: [arm] }: Loop, degrees: number): Vec3 {
  const to = times(about(arm!.swing.axle!, degrees).rotation, arm!.reach);
  return map((i) => to[i] - arm!.reach[i]);
}

/** How far the arms swing, and which joint ends it. */
function swings({ arms }: Loop): { lowest: number; highest: number; ends: [Stopped, Stopped] } {
  const [low, high] = [
    arms.reduce((a, b) => (b.swing.range!.lowest > a.swing.range!.lowest ? b : a)).swing,
    arms.reduce((a, b) => (b.swing.range!.highest < a.swing.range!.highest ? b : a)).swing,
  ];
  return { lowest: low.range!.lowest, highest: high.range!.highest, ends: [{ joint: { joint: low.joint, highest: false } }, { joint: { joint: high.joint, highest: true } }] };
}

/** The swing that lifts by `up`, which grows with it as long as the arms stand less than upright. */
function swingFor(loop: Loop, up: number): number {
  let [low, high] = [swings(loop).lowest, swings(loop).highest];
  for (let i = 0; i < 50; i += 1) {
    const middle = (low + high) / 2;
    if (swung(loop, middle)[2] < up) low = middle;
    else high = middle;
  }
  return (low + high) / 2;
}

/** `place` and all that hangs on it. */
function hangingOn(joints: JointView[], place: string): string[] {
  return [place, ...(joints.find((one) => one.moves === place)?.carries ?? [])].sort();
}

/** How far down and up the part at `place` goes, as the core's `travel` works it out: the other joints never shorten the way here. */
export function mockLiftTravel(places: PlaceView[], joints: JointView[], asked: Asked[], place: string): LiftTravel | null {
  const loop = loopsOf(joints).find((one) => gapOf(one) < 0.01 && hangingOn(joints, one.holds).includes(place));
  if (!loop) return null;
  const { lowest, highest, ends } = swings(loop);
  const travel = { lowest: swung(loop, lowest)[2], highest: swung(loop, highest)[2], ends };
  const at = [travel.lowest, 0, travel.highest].flatMap((up_mm) => {
    const { wheels = {} } = mockJointPositions(places, joints, [...asked, { place, up_mm }]);
    return Object.entries(wheels).filter(([wheel]) => hangingOn(joints, loop.holds).includes(wheel)).map(([wheel, angles]) => ({ wheel, up_mm, ...angles }));
  });
  if (!at[0]) return travel;
  return { ...travel, wheel: { place: at[0].wheel, at: at.map(({ wheel: _, ...one }) => one) } };
}

/** How the wheels stand, after `acw-core/src/motion/wheels.rs`. Every vehicle here drives along +X and has its middle at 0. */
function wheelsOf(places: PlaceView[], joints: JointView[], poses: Record<string, Pose>): Record<string, WheelAngles> {
  const degrees = (radians: number) => Math.round((radians * 180) / Math.PI * 1e9) / 1e9 + 0;
  return Object.fromEntries(joints.flatMap(({ moves, on, axle, range }) => {
    const stood = places.find(({ place }) => place === on)?.pose;
    if (on === null || !axle || !range?.free || !stood || !joints.some((one) => one.moves === on && one.kind !== 'fixed')) return [];
    // No part of a loop leans here, and every other one stands as modeled in its place.
    const way = (direction: Vec3) => times((poses[on] ?? stood).rotation, direction);
    const wheel = places.find(({ place }) => place === moves)?.pose;
    const out = (wheel?.move_mm[1] ?? 0) >= 0 ? 1 : -1;
    const [x, y, z] = way(axle.direction).map((c) => c * out) as [number, number, number];
    const held = joints.filter((one) => one.moves === on);
    const pin = held.find((one) => one.kind === 'revolute')?.axle?.direction;
    const [a, b] = held.filter((one) => one.kind === 'ball').map((one) => one.axle?.point);
    const steers = pin ?? (a && b ? map((i) => b[i] - a[i]) : null);
    const up = steers && map((i) => steers[i] * Math.sign(steers[2]));
    const angles: WheelAngles = { camber_deg: degrees(-Math.asin(z)), toe_deg: degrees(Math.atan2(x, y * out)) };
    return [[moves, { ...angles, ...(up && { caster_deg: degrees(-Math.atan2(up[0], up[2])), kingpin_deg: degrees(-Math.atan2(up[1] * out, up[2])) }) }]];
  }));
}

/** Where the joints and the parts are with the joints moved as `asked`, as the core's `moved` works it out. */
export function mockJointPositions(places: PlaceView[], joints: JointView[], everything: Asked[]): JointsMoved {
  const positions: Record<string, number[]> = {};
  const asked = everything.filter((one) => 'joint' in one);
  const lifts: Record<string, number> = {};
  const follows: string[] = [];
  let stopped: Stopped | undefined;
  /** What the loops do with their parts. */
  const looped: Record<string, Pose> = {};
  const loops = loopsOf(joints);
  for (const loop of loops.filter((one) => gapOf(one) < 0.01)) {
    const { arms, holds } = loop;
    const held = hangingOn(joints, holds);
    const { lowest, highest, ends } = swings(loop);
    let to = 0;
    for (const one of everything) {
      const lifted = 'place' in one ? held.includes(one.place) : false;
      if (!lifted && !('joint' in one && arms.some(({ swing }) => swing.joint === one.joint))) continue;
      const wanted = 'place' in one ? swingFor(loop, one.up_mm) : one.position[0]!;
      to = Math.min(Math.max(wanted, lowest), highest);
      if (one === everything.at(-1) && wanted !== to) stopped = ends[wanted < lowest ? 0 : 1];
    }
    const move_mm = swung(loop, to);
    looped[holds] = { rotation: AS_MODELED, move_mm };
    for (const { swing, end } of arms) {
      positions[swing.joint] = [to];
      positions[end.joint] = [Math.abs(to), 0, 0];
      looped[swing.moves] = about(swing.axle!, to);
      follows.push(end.joint);
    }
    for (const place of held) lifts[place] = move_mm[2];
  }
  for (const { joint, kind, range, axle } of joints) {
    if (kind === 'fixed' || !range || !axle || positions[joint]) continue;
    const wanted = asked.find((one) => one.joint === joint)?.position ?? (kind === 'ball' ? [0, 0, 0] : [0]);
    const held = (value: number) => Math.min(Math.max(value, range.lowest), range.highest);
    positions[joint] = wanted.map((value, i) => (i === 0 ? held(value) : value));
  }
  // The rod of a shock goes as far as it is asked to: here nothing else holds it.
  for (const { place, shock } of places) {
    if (!shock || !joints.some(({ moves, on }) => moves === place || on === place)) continue;
    const wanted = asked.find((one) => one.joint === shock.rod)?.position[0] ?? shock.length_mm;
    positions[shock.rod] = [Math.min(Math.max(wanted, shock.shortest_mm), shock.longest_mm)];
  }
  const step = ({ joint, kind, axle }: JointView): Pose | null => {
    const at = positions[joint];
    if (!at || !axle) return null;
    if (kind === 'slider') return { rotation: AS_MODELED, move_mm: map((i) => axle.direction[i] * at[0]!) };
    if (kind === 'revolute') return about(axle, at[0]!);
    // A ball: it spins about its own axis, then tilts to its side.
    const along = axle.direction.findIndex((c) => Math.abs(c) === Math.max(...axle.direction.map(Math.abs)));
    const next = AXES['YZX'[along]!]!;
    const hinge = times(about(axle, at[1]!).rotation, next);
    return then(about(axle, at[2]!), about({ point: axle.point, direction: hinge }, at[0]!));
  };
  const poses: Record<string, Pose> = {};
  for (const { place, pose } of places) {
    let now = pose;
    // From the part outwards: each joint takes along what the ones before it
    // did. A loop hangs on a part that stands still.
    for (let at: string | null = place; now && at !== null; ) {
      if (looped[at]) {
        now = then(now, looped[at]!);
        break;
      }
      const by = joints.find((j) => j.moves === at);
      const way = !by || by.kind === 'fixed' ? null : step(by);
      if (way) now = then(now, way);
      at = by?.on ?? null;
    }
    const near = (a: Vec3, b: Vec3) => a.every((n, i) => Math.abs(n - b[i]!) < 1e-6);
    if (now && pose && !(near(now.move_mm, pose.move_mm) && now.rotation.every((row, i) => near(row, pose.rotation[i]!)))) poses[place] = now;
  }
  const open = loops.filter((one) => gapOf(one) >= 0.01).map((one) => ({
    joint: one.arms[1]!.end.joint,
    gap_mm: gapOf(one),
    gap_deg: 0,
    places: [one.holds, ...one.arms.map(({ swing }) => swing.moves)].sort(),
  }));
  // The rod is a piece of its own, which stands with the housing.
  for (const { shock, pose } of places) {
    const by = shock && positions[shock.rod] ? positions[shock.rod]![0]! - shock.length_mm : 0;
    if (shock && pose && by !== 0) poses[shock.rod] = then({ rotation: AS_MODELED, move_mm: [by, 0, 0] }, pose);
  }
  const wheels = wheelsOf(places, joints, poses);
  return { positions, poses, ...(Object.keys(wheels).length > 0 && { wheels }), ...(loops.length > open.length && { lifts, follows: follows.sort() }), ...(stopped && { stopped }), ...(open.length > 0 && { open }) };
}

/** The preview's joints: each one that differs (F-205). */
export function mockJointChanges(before: JointView[], after: JointView[]): JointChange[] {
  return pairs(before, after, (j) => j.joint).flatMap(([joint, was, now]): JointChange[] => {
    const fields = was && now ? mockFieldChanges(was.input, now.input) : [];
    if (was && now && fields.length === 0) return [];
    const { kind, moves } = (now ?? was)!;
    return [{ joint, kind, moves, change: !was ? 'added' : !now ? 'removed' : 'changed', fields }];
  });
}
