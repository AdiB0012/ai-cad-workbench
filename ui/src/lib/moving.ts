// The moving joints as Assemble mode's panel shows, moves and edits them
// (F-111; docs/architecture.md, "Moving joints"): what a row says of one, the
// positions its sliders stop at, and what its form sends to
// `set_moving_joint`. The core works out where a joint is and where the parts
// stand once it is moved (AD-04).
import { INTERFACE, onName, quantity, shown, standsOn } from './assembly';
import type { ElementView, InputValue, InterfaceView, LiftTravel, MotionKind, OpenLoop, JointView, PlaceView, Stopped, Vec3, WheelAngles } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';
import { placeName } from './names.svelte';
import type { View } from './view.svelte';

type Input = Record<string, InputValue>;

export const MOTION_KINDS: readonly MotionKind[] = ['revolute', 'slider', 'ball', 'fixed'];

/** What a joint does, such as "turns on Upright". */
export function jointWords({ kind, on }: Pick<JointView, 'kind' | 'on'>, places: PlaceView[]): string {
  const does = t(`moving.does.${kind}`);
  return on === null ? does : t('moving.doesOn', { does, place: calledAt(on, places) });
}

/** What the part at `place` is called. */
export function calledAt(place: string, places: PlaceView[]): string {
  return placeName(place, places.find((p) => p.place === place)?.part ?? place);
}

// ---- The sliders ----

/** One slider of a joint. */
export interface Knob {
  /** Which of the three angles of a ball it is; `null` for the one way of any other joint. */
  name: 'tilt' | 'side' | 'spin' | null;
  /** The positions it stops at, the lowest first. 0, where the part stands in its place, is one of them. */
  stops: number[];
  unit: 'mm' | '°';
}

/** A slider has about so many stops. */
const STOPS = 200;
/** An angle never moves in steps larger than this. */
const LARGEST_TURN = 1;

/** Steps of 1, 2 or 5 times a power of ten that cut `span` into {@link STOPS} or fewer. */
function stepOf(span: number, unit: Knob['unit']): number {
  const rough = span / STOPS;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((n) => n * power).find((s) => s >= rough * (1 - 1e-9)) ?? rough;
  return unit === '°' ? Math.min(step, LARGEST_TURN) : step;
}

/** Every round position from `lowest` to `highest`, with the two ends whatever they are. */
export function stopsOf(lowest: number, highest: number, unit: Knob['unit']): number[] {
  const step = stepOf(highest - lowest, unit);
  const near = step * 1e-6;
  const stops = [lowest];
  for (let n = Math.ceil(lowest / step); n * step < highest - near; n += 1) {
    // Without the last digits of a product such as 3 * 0.1.
    if (n * step > lowest + near) stops.push(Number((n * step).toPrecision(12)));
  }
  return [...stops, highest];
}

/** What a slider moves: a joint, or the rod of a shock. */
export type Movable = Pick<JointView, 'joint' | 'kind' | 'range' | 'axle'> & {
  /** Its position while every part stands in its place, where that is not 0. */
  rest?: number;
};

/** The shocks that a joint holds, each with its place, as what slides in them: the position is the length from eye to eye. */
export function shocksOf(places: PlaceView[], joints: JointView[]): { place: string; slides: Movable }[] {
  const held = places.filter(({ place }) => joints.some(({ moves, on }) => moves === place || on === place));
  return held.flatMap(({ place, shock, pose }) => {
    if (!shock) return [];
    const range = { lowest: shock.shortest_mm, highest: shock.longest_mm, free: false };
    const axle = pose && { point: pose.move_mm, direction: [pose.rotation[0][0], pose.rotation[1][0], pose.rotation[2][0]] as Vec3 };
    return [{ place, slides: { joint: shock.rod, kind: 'slider' as const, range, axle, rest: shock.length_mm } }];
  });
}

/** What the window calls the joint `name`: a shock's own has its place's name. */
export function jointName(name: string, places: PlaceView[]): string {
  const shock = places.find((one) => one.shock?.rod === name);
  return shock ? calledAt(shock.place, places) : name;
}

/** The sliders of `joint`: none while the core cannot say how far it goes, and none for one that does not move. */
export function knobsOf({ kind, range, axle }: Movable): Knob[] {
  if (!range || !axle || kind === 'fixed') return [];
  const unit = kind === 'slider' ? 'mm' : '°';
  const own = stopsOf(range.lowest, range.highest, unit);
  if (kind !== 'ball') return [{ name: null, stops: own, unit }];
  const round = stopsOf(-180, 180, unit);
  return [
    { name: 'tilt', stops: own, unit },
    { name: 'side', stops: round, unit },
    { name: 'spin', stops: round, unit },
  ];
}

/** The stop nearest to `position`, by its index. */
export function stopAt({ stops }: Knob, position: number): number {
  return stops.reduce((best, stop, i) => (Math.abs(stop - position) < Math.abs(stops[best]! - position) ? i : best), 0);
}

/** Where `joint` is in the view: the core's answer, else in its place. */
export function positionOf(core: CoreState, { joint, kind, rest }: Movable): number[] {
  return core.jointsMoved.positions[joint] ?? (kind === 'ball' ? [0, 0, 0] : [rest ?? 0]);
}

/** A position as the panel writes it, such as "-12.5°". */
export function positionText(position: number, unit: Knob['unit']): string {
  // Not "-0": a look at 0 from below leaves one.
  const n = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2, useGrouping: false }).format(Math.round(position * 100) / 100 + 0);
  return unit === 'mm' ? `${n} mm` : `${n}°`;
}

/** How far a joint goes, such as "-30° to 30°"; `null` for one that is fixed or that the core cannot work out. */
export function rangeWords({ kind, range }: Movable): string | null {
  if (!range || kind === 'fixed') return null;
  if (range.free) return t('moving.free');
  const unit = kind === 'slider' ? 'mm' : '°';
  if (kind === 'ball') return t('moving.tilts', { tilt: positionText(range.highest, unit) });
  return t('moving.range', { lowest: positionText(range.lowest, unit), highest: positionText(range.highest, unit) });
}

// ---- Joints that close a loop ----

/** What the words about a loop speak of. */
type Joined = Pick<CoreState, 'joints' | 'places'>;

/** What ends the travel, such as "upper_in is at its end, 50°". */
export function stopWords(stopped: Stopped, { joints, places }: Joined): string {
  if (stopped === 'reach') return t('moving.stop.reach');
  const { joint: name, highest } = stopped.joint;
  const shock = places.find((one) => one.shock?.rod === name)?.shock;
  if (shock) {
    const at = positionText(highest ? shock.longest_mm : shock.shortest_mm, 'mm');
    return t(highest ? 'moving.stop.longest' : 'moving.stop.shortest', { shock: jointName(name, places), at });
  }
  const joint = joints.find((one) => one.joint === name);
  if (!joint?.range) return t('moving.stop.joint', { joint: name });
  const at = positionText(highest ? joint.range.highest : joint.range.lowest, joint.kind === 'slider' ? 'mm' : '°');
  return t('moving.stop.jointAt', { joint: name, at });
}

/** How far a lifted part goes to one end, and what ends it there, such as "Up to 24.5 mm, where upper_in is at 50°". */
export function travelWords({ lowest, highest, ends }: LiftTravel, joined: Joined): string[] {
  const words = (key: 'moving.liftUp' | 'moving.liftDown', far: number, end: Stopped | null) => {
    const to = positionText(far, 'mm');
    return end ? t(`${key}Where`, { to, why: stopWords(end, joined) }) : t(key, { to });
  };
  return [words('moving.liftUp', highest, ends[1]), words('moving.liftDown', lowest, ends[0])];
}

/** The core counts two parts as meeting that are no further apart than this, in mm or degrees. */
const MEETS = 0.01;

/** What is wrong with a loop whose parts do not meet. */
export function openWords({ joint, gap_mm, gap_deg, places: names }: OpenLoop, places: PlaceView[]): string {
  const said = { parts: names.map((place) => calledAt(place, places)).join(', '), joint: jointName(joint, places) };
  return gap_mm > MEETS ? t('moving.openBy', { ...said, gap: positionText(gap_mm, 'mm') }) : t('moving.openLeans', { ...said, gap: positionText(gap_deg, '°') });
}

/** The place the user most likely wants to lift: a wheel, which turns all the way round, else one that nothing hangs on. */
export function firstLifted(lifted: string[], joints: JointView[]): string | null {
  const wheel = lifted.find((place) => joints.some(({ moves, range, in_loop_with: loop }) => moves === place && range?.free === true && loop.length === 0));
  return wheel ?? lifted.find((place) => !joints.some(({ on }) => on === place)) ?? lifted[0] ?? null;
}

// ---- How a wheel stands ----

/** The angles of a wheel, in the order the panel lists them. */
const ANGLES = ['camber', 'toe', 'caster', 'kingpin'] as const;

/** One angle of a wheel: what it is now, and what it is on the way of the suspension. */
export interface AngleRow {
  angle: (typeof ANGLES)[number];
  now: number;
  /** From the lowest to the highest point: how far up, and the angle there. Empty for a wheel nothing lifts. */
  way: { up: number; is: number }[];
}

/** What the panel says of a wheel that stands as `now` on the way `at`. A wheel that is not steered has no caster and no king pin. */
export function angleRows(now: WheelAngles, at: ({ up_mm: number } & WheelAngles)[]): AngleRow[] {
  return ANGLES.flatMap((angle) => {
    const is = now[`${angle}_deg`];
    if (is === undefined) return [];
    return [{ angle, now: is, way: at.flatMap((one) => (one[`${angle}_deg`] === undefined ? [] : [{ up: one.up_mm, is: one[`${angle}_deg`]! }])) }];
  });
}

/** An angle never fills the height of its line with less than this, in degrees: a tenth of a degree is no cliff. */
const LEAST_SPREAD = 1;

/** The line of an angle over the travel in a box of `width` by `height`, and where on it the wheel is at `up`. */
export function angleLine({ way, now }: AngleRow, up: number, width: number, height: number): { points: string; dot: { x: number; y: number } } | null {
  const [first, last] = [way[0], way.at(-1)];
  if (!first || !last || last.up <= first.up) return null;
  const all = [...way.map(({ is }) => is), now];
  const [least, most] = [Math.min(...all), Math.max(...all)];
  const spread = Math.max(most - least, LEAST_SPREAD);
  const middle = (least + most) / 2;
  const x = (at: number) => ((Math.min(Math.max(at, first.up), last.up) - first.up) / (last.up - first.up)) * width;
  const y = (is: number) => height / 2 - ((is - middle) / spread) * height;
  const near = (n: number) => Math.round(n * 100) / 100;
  return { points: way.map(({ up: at, is }) => `${near(x(at))},${near(y(is))}`).join(' '), dot: { x: near(x(up)), y: near(y(now)) } };
}

/** An angle as the panel writes it, to a tenth of a degree and with its sign, such as "+1.5°". */
export function angleText(degrees: number): string {
  // Not "-0.0": a hair below 0 is 0.
  const round = Math.round(degrees * 10) / 10 + 0;
  return `${new Intl.NumberFormat(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1, signDisplay: 'exceptZero' }).format(round)}°`;
}

/** Why the view shows a part elsewhere than in its place, if it does: the user `moved` a joint, or the joints of a loop bring parts together that do not `meet` in their places. */
export function elsewhere({ jointsMoved }: Pick<CoreState, 'jointsMoved'>, { moved }: Pick<View, 'moved'>): 'moved' | 'meet' | null {
  if (Object.keys(jointsMoved.poses).length === 0) return null;
  return moved.length > 0 ? 'moved' : 'meet';
}

/**
 * The joint whose axis the view marks: the one a form is open for, else the
 * one moved last. While what it hangs on is moved itself, the axis is
 * elsewhere than the core says, and nothing marks it.
 */
export function markedJoint(core: CoreState, view: View): JointView | null {
  const form = view.layoutForm;
  const last = view.moved.at(-1);
  const name = form?.kind === 'joint' ? form.name : last && 'joint' in last ? last.joint : null;
  const joint = core.joints.find((one) => one.joint === name);
  if (!joint || (joint.on !== null && core.jointsMoved.poses[joint.on] !== undefined)) return null;
  return joint;
}

// ---- The form ----

/** Where one side of a joint is, as the tool takes it. */
type Spot = { axis?: string; face?: string; skeleton?: string; interface?: string };

/** What `atOf` puts before a name of each kind. */
const AXIS = 'axis.';
const SKELETON = 'skeleton.';
/** A face, which the form asks for by itself. */
export const FACE = 'face';

/** Where a joint is, as one text: `axis.Z`, `face`, `skeleton.<name>` or `interface.<name>`. */
function atOf(at: Spot | undefined): string | null {
  if (at?.axis !== undefined) return AXIS + at.axis;
  if (at?.face !== undefined) return FACE;
  if (at?.skeleton !== undefined) return SKELETON + at.skeleton;
  return at?.interface === undefined ? null : INTERFACE + at.interface;
}

/** What a joint of `kind` can be at, beside the axes and the faces of its part. On the `other` part a line is enough for a ball, as the bolt it sits on. */
export function anchorsFor(kind: MotionKind, skeleton: ElementView[], interfaces: InterfaceView[], other = false): { skeleton: string[]; interfaces: string[] } {
  const kinds: Record<MotionKind, ElementView['kind'][]> = { revolute: ['axis'], slider: ['axis', 'plane'], ball: other ? ['point', 'axis'] : ['point'], fixed: [] };
  return {
    skeleton: skeleton.filter((element) => kinds[kind].includes(element.kind)).map(({ name }) => SKELETON + name),
    interfaces: kind === 'fixed' ? [] : interfaces.map(({ name }) => INTERFACE + name),
  };
}

/** The name in what the form calls the place of a joint, without what says its kind. */
export const anchorName = (at: string): string => at.slice(at.indexOf('.') + 1);

/** Where a new joint of `kind` is best: at what its part stands on, else at the part's own axis Z. */
export function anchorOf(kind: MotionKind, place: PlaceView | undefined, skeleton: ElementView[], interfaces: InterfaceView[]): string {
  const on = place ? standsOn(place.input) : '';
  const at = on.startsWith(INTERFACE) ? on : SKELETON + onName(on);
  const fits = anchorsFor(kind, skeleton, interfaces);
  return [...fits.skeleton, ...fits.interfaces].includes(at) ? at : `${AXIS}Z`;
}

/** What the joint form asks: the fields of every kind, so switching the kind keeps what was typed. */
export interface JointFields {
  name: string;
  moves: string;
  /** Empty for the project itself. */
  on: string;
  kind: MotionKind;
  /** As `anchorOf` says it. */
  at: string;
  face: string;
  /** The same spot on the part it hangs on, or empty when only `at` says it. */
  onAt: string;
  onFace: string;
  /** It turns all the way round. */
  free: boolean;
  /** The two ends of a turn, those of a slide, and how far a ball tilts. */
  turn: string[];
  slide: string[];
  tilt: string;
  intent: string;
}

/** A free name for a joint that moves what stands at `place`. */
export function freeJoint(place: string, joints: JointView[]): string {
  if (place === '') return '';
  const base = `${place}_joint`;
  const taken = (name: string) => joints.some(({ joint }) => joint === name);
  if (!taken(base)) return base;
  let n = 2;
  while (taken(`${base}_${n}`)) n += 1;
  return `${base}_${n}`;
}

/** The first place that hangs on no joint yet, or the first of all. */
export function looseEnd(places: PlaceView[], joints: JointView[]): string {
  return (places.find(({ place }) => !joints.some(({ moves }) => moves === place)) ?? places[0])?.place ?? '';
}

export function jointFields(joint: JointView | null, moves: string, at: string, name: string): JointFields {
  const input = joint?.input ?? {};
  const ends = (value: InputValue | undefined, otherwise: string[]) => (Array.isArray(value) ? value.map(shown) : otherwise);
  return {
    name: joint?.joint ?? name,
    moves: joint?.moves ?? moves,
    on: joint?.on ?? '',
    kind: joint?.kind ?? 'revolute',
    at: atOf(input.at as Spot | undefined) ?? at,
    face: (input.at as Spot | undefined)?.face ?? '',
    onAt: atOf(input.on_at as Spot | undefined) ?? '',
    onFace: (input.on_at as Spot | undefined)?.face ?? '',
    // A new one turns like a wheel until the user says how far.
    free: input.range_deg === undefined,
    turn: ends(input.range_deg, ['-30', '30']),
    slide: ends(input.range_mm, ['0', '10']),
    tilt: input.tilt_deg === undefined ? '20' : shown(input.tilt_deg),
    intent: '',
  };
}

/** The `set_moving_joint` input for the form, or `null` while a field it needs is empty. */
export function jointCall({ name, moves, on, kind, at, face, onAt, onFace, free, turn, slide, tilt, intent }: JointFields): Input | null {
  const some = (values: string[]) => values.every((v) => v.trim() !== '');
  if (!some([name, moves])) return null;
  const fixed = kind === 'fixed';
  if (!fixed && ((at === FACE && face === '') || (onAt === FACE && onFace === ''))) return null;
  const range: Input | null =
    fixed || (kind === 'revolute' && free)
      ? {}
      : kind === 'revolute'
        ? some(turn) ? { range_deg: turn.map(quantity) } : null
        : kind === 'slider'
          ? some(slide) ? { range_mm: slide.map(quantity) } : null
          : some([tilt]) ? { tilt_deg: quantity(tilt) } : null;
  if (!range) return null;
  const spot = (where: string, named: string) => (where === FACE ? { face: named } : { [where.slice(0, where.indexOf('.'))]: anchorName(where) });
  return {
    name: name.trim(),
    kind,
    moves,
    ...(on === '' ? {} : { on }),
    ...(fixed ? {} : { at: spot(at, face) }),
    ...(fixed || onAt === '' ? {} : { on_at: spot(onAt, onFace) }),
    ...range,
    ...(intent.trim() === '' ? {} : { intent: intent.trim() }),
  };
}
