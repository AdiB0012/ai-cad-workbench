// The moving joints as Assemble mode's panel shows, moves and edits them
// (F-111; docs/architecture.md, "Moving joints"): what a row says of one, the
// positions its sliders stop at, and what its form sends to
// `set_moving_joint`. The core works out where a joint is and where the parts
// stand once it is moved (AD-04).
import { INTERFACE, onName, quantity, shown, standsOn } from './assembly';
import type { ElementView, InputValue, InterfaceView, MotionKind, JointView, PlaceView } from './core';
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

/** The places that go along when the one at `place` moves, by name. */
export function carriedBy(place: string, joints: JointView[]): string[] {
  const found = new Set([place]);
  // Each round finds at least one more, or is the last.
  for (let known = 0; known !== found.size; ) {
    known = found.size;
    for (const { on, moves } of joints) if (on !== null && found.has(on)) found.add(moves);
  }
  found.delete(place);
  return [...found].sort();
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

/** The sliders of `joint`: none while the core cannot say how far it goes, and none for one that does not move. */
export function knobsOf({ kind, range, axle }: JointView): Knob[] {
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
export function positionOf(core: CoreState, { joint, kind }: JointView): number[] {
  return core.jointsMoved.positions[joint] ?? (kind === 'ball' ? [0, 0, 0] : [0]);
}

/** A position as the panel writes it, such as "-12.5°". */
export function positionText(position: number, unit: Knob['unit']): string {
  // Not "-0": a look at 0 from below leaves one.
  const n = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2, useGrouping: false }).format(Math.round(position * 100) / 100 + 0);
  return unit === 'mm' ? `${n} mm` : `${n}°`;
}

/** How far a joint goes, such as "-30° to 30°"; `null` for one that is fixed or that the core cannot work out. */
export function rangeWords({ kind, range }: JointView): string | null {
  if (!range || kind === 'fixed') return null;
  if (range.free) return t('moving.free');
  const unit = kind === 'slider' ? 'mm' : '°';
  if (kind === 'ball') return t('moving.tilts', { tilt: positionText(range.highest, unit) });
  return t('moving.range', { lowest: positionText(range.lowest, unit), highest: positionText(range.highest, unit) });
}

/** Whether the view shows a part elsewhere than in its place, since a joint is moved. */
export const isMoved = (core: CoreState): boolean => Object.keys(core.jointsMoved.poses).length > 0;

/**
 * The joint whose axis the view marks: the one a form is open for, else the
 * one moved last. While what it hangs on is moved itself, the axis is
 * elsewhere than the core says, and nothing marks it.
 */
export function markedJoint(core: CoreState, view: View): JointView | null {
  const form = view.layoutForm;
  const name = form?.kind === 'joint' ? form.name : (view.moved.at(-1)?.joint ?? null);
  const joint = core.joints.find((one) => one.joint === name);
  if (!joint || (joint.on !== null && core.jointsMoved.poses[joint.on] !== undefined)) return null;
  return joint;
}

// ---- The form ----

/** What `atOf` puts before a name of each kind. */
const AXIS = 'axis.';
const SKELETON = 'skeleton.';
/** A face, which the form asks for by itself. */
export const FACE = 'face';

/** Where a joint is, as one text: `axis.Z`, `face`, `skeleton.<name>` or `interface.<name>`. */
function atOf(input: Input): string | null {
  const at = input.at as { axis?: string; face?: string; skeleton?: string; interface?: string } | undefined;
  if (at?.axis !== undefined) return AXIS + at.axis;
  if (at?.face !== undefined) return FACE;
  if (at?.skeleton !== undefined) return SKELETON + at.skeleton;
  return at?.interface === undefined ? null : INTERFACE + at.interface;
}

/** What a joint of `kind` can be at, beside the axes and the faces of the part it moves. */
export function anchorsFor(kind: MotionKind, skeleton: ElementView[], interfaces: InterfaceView[]): { skeleton: string[]; interfaces: string[] } {
  const kinds: Record<MotionKind, ElementView['kind'][]> = { revolute: ['axis'], slider: ['axis', 'plane'], ball: ['point'], fixed: [] };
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
    at: atOf(input) ?? at,
    face: String((input.at as { face?: string } | undefined)?.face ?? ''),
    // A new one turns like a wheel until the user says how far.
    free: input.range_deg === undefined,
    turn: ends(input.range_deg, ['-30', '30']),
    slide: ends(input.range_mm, ['0', '10']),
    tilt: input.tilt_deg === undefined ? '20' : shown(input.tilt_deg),
    intent: '',
  };
}

/** The `set_moving_joint` input for the form, or `null` while a field it needs is empty. */
export function jointCall({ name, moves, on, kind, at, face, free, turn, slide, tilt, intent }: JointFields): Input | null {
  const some = (values: string[]) => values.every((v) => v.trim() !== '');
  if (!some([name, moves])) return null;
  const fixed = kind === 'fixed';
  if (!fixed && at === FACE && face === '') return null;
  const range: Input | null =
    fixed || (kind === 'revolute' && free)
      ? {}
      : kind === 'revolute'
        ? some(turn) ? { range_deg: turn.map(quantity) } : null
        : kind === 'slider'
          ? some(slide) ? { range_mm: slide.map(quantity) } : null
          : some([tilt]) ? { tilt_deg: quantity(tilt) } : null;
  if (!range) return null;
  const where = at === FACE ? { face } : { [at.slice(0, at.indexOf('.'))]: anchorName(at) };
  return {
    name: name.trim(),
    kind,
    moves,
    ...(on === '' ? {} : { on }),
    ...(fixed ? {} : { at: where }),
    ...range,
    ...(intent.trim() === '' ? {} : { intent: intent.trim() }),
  };
}
