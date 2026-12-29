// A car's steering as Assemble mode's panel shows and edits it (F-412;
// docs/architecture.md, "Steering and wheel angles"): what its form starts
// with, the call it sends to `set_steering`, and the shapes of its picture
// from above. The rules engine gives every length and every angle (AD-04);
// this file only words them and turns them into a drawing.
import { quantity, shown } from './assembly';
import type { Bought, ElementView, InputValue, ParameterView, SteeringMeasure, SteeringView, TopView } from './core';
import { t } from './i18n/index.svelte';
import { positionText } from './moving';

type Input = Record<string, InputValue>;

/** The servo turns so far each way unless somebody says otherwise, as `set_steering@1` has it. */
export const USUAL_TURN_DEG = 45;

/** What the form of a steering asks. */
export interface SteeringFields {
  name: string;
  left: string;
  right: string;
  rear: string;
  /** The axis a rack slides along, or the upright one a rocker turns about. */
  at: string;
  lock: string;
  /** The servo's part, or empty for one the project does not hold. */
  servo: string;
  turn: string;
  rod: string;
  horn: string;
  apart: string;
  ackermann: string;
  camber: string;
  toe: string;
  caster: string;
  kingpin: string;
  lower: string;
  upper: string;
  intent: string;
}

/** The fields of a call that hold one quantity each. */
const QUANTITIES = [
  ['lock', 'lock_deg'],
  ['rod', 'rod_mm'],
  ['horn', 'horn_mm'],
  ['apart', 'apart_mm'],
  ['camber', 'camber_deg'],
  ['toe', 'toe_deg'],
  ['caster', 'caster_deg'],
  ['kingpin', 'kingpin_deg'],
] as const;

// ---- What the skeleton offers ----

/** The axis an element runs along, or `null` for one that is no axis. */
function axisOf({ kind, input }: ElementView): string | null {
  return kind === 'axis' ? String((input.axis as Input | undefined)?.axis ?? '') : null;
}

/** The numbers of an element's point, as they were typed. */
function pointOf({ kind, input }: ElementView): InputValue[] {
  const point = kind === 'axis' ? (input.axis as Input | undefined)?.through_mm : input.point_mm;
  return Array.isArray(point) ? point : [];
}

/** What each choice of the form can name: `set_steering@1` refuses everything else. */
export interface Offers {
  pins: string[];
  rear: string[];
  racks: string[];
  rockers: string[];
  /** What lies at one height, for the ball joints. */
  level: string[];
}

/** The elements for each choice. What a steering made itself is for none of them. */
export function offersOf(skeleton: ElementView[], steerings: SteeringView[]): Offers {
  const own = new Set(steerings.flatMap(({ measure }) => measure?.points ?? []));
  const free = skeleton.filter(({ name, kind }) => (kind === 'axis' || kind === 'point') && !own.has(name));
  const named = (is: (axis: string | null) => boolean) => free.filter((one) => is(axisOf(one))).map(({ name }) => name);
  return {
    pins: named((axis) => axis === null || axis === 'Z'),
    rear: named((axis) => axis !== 'Z'),
    racks: named((axis) => axis === 'X' || axis === 'Y'),
    rockers: named((axis) => axis === 'Z'),
    level: named((axis) => axis !== 'Z'),
  };
}

/** The name of the first element that has most of `words` in it, and at least the first; empty when none has. */
function best(names: string[], ...words: RegExp[]): string {
  const fits = names.filter((name) => words[0]!.test(name));
  const score = (name: string) => words.filter((word) => word.test(name)).length;
  return fits.reduce((top, name) => (top === '' || score(name) > score(top) ? name : top), '');
}

/** The other side's element of the one named `left`, or empty. */
function mirrored(left: string, names: string[]): string {
  const right = left.replace('left', 'right');
  return right !== left && names.includes(right) ? right : '';
}

/** A number, a parameter or a sum in brackets, as a term of a difference. */
const term = (text: string) => (/^[\w.]+$/.test(text) ? text : `(${text})`);

/**
 * How long a rod is that is as long as the wishbone: from the hinge at
 * `inner` to the king pin at `pin`, across the car. It is written with their
 * own parameters, so it follows them.
 */
function wishbone(pin: ElementView | undefined, inner: ElementView | undefined): string {
  if (!pin || !inner) return '';
  // A wishbone's hinge runs along the car.
  const across = axisOf(inner) === 'Y' ? 0 : 1;
  const ends = [pin, inner].map((element) => ({ typed: pointOf(element)[across], at: element.frame?.point[across] ?? 0 }));
  // The side the king pin is on, left or right, says which is taken from which.
  const [more, less] = ends[0]!.at < ends[1]!.at ? [ends[1]!.typed, ends[0]!.typed] : [ends[0]!.typed, ends[1]!.typed];
  if (more === undefined || less === undefined) return '';
  if (typeof more === 'number' && typeof less === 'number') return String(Math.abs(more - less));
  const one = (value: InputValue) => (typeof value === 'number' ? `${value} mm` : term(shown(value)));
  return `${one(more)} - ${one(less)}`;
}

/** The first of `base`, `base_2` and so on that no parameter's name starts with. */
function freeStart(base: string, parameters: readonly Pick<ParameterView, 'name'>[]): string {
  const taken = (name: string) => parameters.some((p) => p.name === name || p.name.startsWith(`${name}_`));
  let n = 1;
  while (taken(n === 1 ? base : `${base}_${n}`)) n += 1;
  return n === 1 ? base : `${base}_${n}`;
}

// ---- The servos ----

/** The project's servos, by the part each is in. */
export function servosOf(bought: Bought[]): string[] {
  const parts = bought.filter(({ item }) => item.component?.category === 'servo').flatMap(({ at }) => at.map(({ part }) => part));
  return [...new Set(parts)];
}

// ---- The form ----

/** What a form starts from: the project's skeleton, parameters and servos. */
export interface Around {
  skeleton: ElementView[];
  steering: SteeringView[];
  parameters: ParameterView[];
  bought: Bought[];
}

/** What the form of a new steering starts with: it finds the elements by their names. */
function guessed({ skeleton, steering, parameters, bought }: Around): SteeringFields {
  const offers = offersOf(skeleton, steering);
  const lefts = offers.pins.filter((name) => mirrored(name, offers.pins) !== '');
  const levels = offers.level.filter((name) => !/right|rear/.test(name));
  const [left, lower] = [best(lefts, /king|steer|pin/, /king/, /front/), best(levels, /lower|bottom/, /hinge|ball|wishbone/, /left/)];
  const at = best(offers.racks, /rack|steer/) || best(offers.rockers, /steer|rocker/, /steer/);
  const element = (name: string) => skeleton.find((one) => one.name === name);
  const servo = servosOf(bought)[0] ?? '';
  return {
    name: freeStart('steering', parameters),
    left,
    right: mirrored(left, offers.pins),
    rear: best(offers.rear, /rear/, /axle/),
    // A pair of rockers moves the shocks: the one of a steering stands alone.
    at: mirrored(at, offers.rockers) === '' && !/right$/.test(at) ? at : '',
    lock: '30',
    servo,
    // What a servo of the project can, its own data says.
    turn: servo === '' ? String(USUAL_TURN_DEG) : '',
    rod: wishbone(element(left), element(lower)),
    horn: '',
    apart: '20',
    ackermann: '100',
    camber: '',
    toe: '',
    caster: '',
    kingpin: '',
    lower,
    upper: best(levels, /upper|top/, /hinge|ball|wishbone/, /left/),
    intent: '',
  };
}

/**
 * What the form of `steering` starts with: its own values, and what a new one
 * would have where it has none, such as the rods of one with a rocker, or
 * where a change by hand hides them.
 */
export function steeringFields(steering: SteeringView | null, around: Around): SteeringFields {
  const guess = guessed(around);
  if (!steering) return guess;
  const { name, input: was } = steering;
  const text = (field: string) => (was[field] === undefined ? '' : shown(was[field]));
  const [left, right] = (was.kingpins as [string, string] | undefined) ?? [guess.left, guess.right];
  const [lower, upper] = (was.balls as [string, string] | undefined) ?? [guess.lower, guess.upper];
  const typed = Object.fromEntries(QUANTITIES.map(([field, called]) => [field, text(called)])) as Record<(typeof QUANTITIES)[number][0], string>;
  return {
    ...guess,
    ...typed,
    lock: typed.lock || guess.lock,
    rod: typed.rod || guess.rod,
    apart: typed.apart || guess.apart,
    name,
    left,
    right,
    // The core leaves out what it cannot tell.
    rear: String(was.rear ?? guess.rear),
    at: String(was.at ?? guess.at),
    servo: '',
    turn: text('turn_deg') || String(USUAL_TURN_DEG),
    ackermann: text('ackermann_pct') || guess.ackermann,
    lower,
    upper,
  };
}

/** Whether what the steering is at turns, and does not slide. */
export function isRocker(at: string, skeleton: ElementView[]): boolean {
  const element = skeleton.find(({ name }) => name === at);
  return element !== undefined && axisOf(element) === 'Z';
}

/** Whether the king pins lean, so that the call says where their ball joints are. */
export const leans = ({ caster, kingpin }: SteeringFields) => caster.trim() !== '' || kingpin.trim() !== '';

/** A plain number, or `null` when the text is none. */
function number(text: string): number | null {
  const value = quantity(text);
  return typeof value === 'number' ? value : null;
}

/** The `set_steering` input for the form, or `null` while a field it needs is empty or is no number. */
export function steeringCall(fields: SteeringFields, skeleton: ElementView[]): Input | null {
  const { name, left, right, rear, at, servo, lower, upper, intent } = fields;
  const rocker = isRocker(at, skeleton);
  const needed = [name, left, right, rear, at, fields.lock, rocker ? fields.apart : fields.rod, servo || fields.turn, fields.ackermann];
  if (needed.some((text) => text.trim() === '')) return null;
  const [turn, ackermann] = [fields.turn.trim() === '' ? undefined : number(fields.turn), number(fields.ackermann)];
  if (turn === null || ackermann === null) return null;
  if (leans(fields) && (lower === '' || upper === '')) return null;
  // The fields of the other way to steer keep what was typed, for when it is picked again.
  const unused: string[] = rocker ? ['rod', 'horn'] : ['apart'];
  const quantities = QUANTITIES.filter(([field]) => !unused.includes(field) && fields[field].trim() !== '');
  return {
    name: name.trim(),
    kingpins: [left, right],
    rear,
    at,
    ackermann_pct: ackermann,
    ...(servo !== '' && { servo }),
    ...(turn !== undefined && { turn_deg: turn }),
    ...Object.fromEntries(quantities.map(([field, called]) => [called, quantity(fields[field])])),
    ...(leans(fields) && { balls: [lower, upper] }),
    ...(intent.trim() !== '' && { intent: intent.trim() }),
  };
}

// ---- What it says ----

/** The tool's answer as a steering, or `null` when it is none, as after one was removed. */
export function steeringMeasure(measure: Record<string, unknown>): SteeringMeasure | null {
  return typeof measure.drive === 'string' && typeof measure.top_view === 'object' ? (measure as unknown as SteeringMeasure) : null;
}

/** The lengths and the turns of a steering, each with its name. */
export function steeringFacts(measure: SteeringMeasure): { id: string; name: string; is: string }[] {
  const [mm, deg] = [(value: number) => positionText(value, 'mm'), (value: number) => positionText(value, '°')];
  const turn = deg(measure.turn_deg);
  const servo =
    measure.drive === 'rack' && measure.horn_mm !== undefined
      ? t('steering.servoHorn', { turn, horn: mm(measure.horn_mm) })
      : t('steering.servoTurns', { turn });
  const moved =
    measure.drive === 'rack'
      ? t('steering.rackIs', { wide: mm(measure.rack_mm ?? 0), travel: mm(measure.travel_mm ?? 0) })
      : t('steering.rockerIs', { reach: mm(measure.horn_mm ?? 0) });
  return [
    { id: 'lock', name: t('steering.fact.lock'), is: t('steering.wheels', { inner: deg(measure.lock_deg), outer: deg(measure.outer_deg) }) },
    { id: 'arms', name: t('steering.fact.arms'), is: t('steering.armsAre', { length: mm(measure.arm_mm), angle: deg(measure.arm_deg) }) },
    { id: 'rods', name: t('steering.fact.rods'), is: mm(measure.rod_mm) },
    { id: 'drive', name: t(`steering.fact.${measure.drive}`), is: moved },
    { id: 'servo', name: t('steering.fact.servo'), is: servo },
    { id: 'radius', name: t('steering.fact.radius'), is: t('steering.radiusIs', { radius: mm(Math.round(measure.top_view.radius_mm)) }) },
    { id: 'off', name: t('steering.fact.off'), is: t('steering.offIs', { off: deg(measure.off_deg) }) },
  ];
}

// ---- The picture ----

/** A point of the picture: to the right and down, in its own units. */
export type Spot = [number, number];

/** The steering from above, forward at the top. */
export interface Drawing {
  /** The size of the picture. */
  width: number;
  height: number;
  /** Each front wheel: the corners of its tyre and its middle, and where the text of its angle stands. The arm goes from the king pin to the rod. */
  wheels: { corners: Spot[]; hub: Spot; kingpin: Spot; text: Spot; arm: Spot; rod: Spot }[];
  /** The tyres of the rear axle, which stay straight. */
  rears: Spot[][];
  /** The pin of a rocker. */
  pin: Spot | null;
  /** The middle of each axle. */
  front: Spot;
  rear: Spot;
  /** The points the front wheels roll about: one, when they meet. */
  about: Spot[];
  /** The nearest of them is too far away for the picture. */
  outside: boolean;
}

/** A tyre beside the wheelbase and the king pins: the picture has no sizes of the wheels, only where they point. */
const TYRE = { long: 0.26, wide: 0.1, out: 0.1 };
/** The two front wheels roll about one point when theirs are no further apart than this share of the wheelbase. */
const ONE_POINT = 0.02;
/** The whole turn is drawn as far out as so many wheelbases, as at a lock of 15°: a turning point beyond would leave a speck of the car. */
const FAR = 4.2;

const span = (points: Spot[], i: 0 | 1) => [Math.min(...points.map((p) => p[i])), Math.max(...points.map((p) => p[i]))] as const;

/** The view of `steering` in `width` units: the front axle alone, or the whole turn. */
export function drawingOf(view: TopView, whole: boolean, width: number): Drawing {
  const wheelbase = Math.abs(view.rear[0]);
  // The core's points are forward and to the left of the middle of the front axle; a picture counts to the right and down.
  const seen = ([forward, left]: readonly [number, number]): Spot => [-left, -forward];
  const tyre = (at: Spot, turned: number): Spot[] => {
    const [sin, cos] = [Math.sin((turned * Math.PI) / 180), Math.cos((turned * Math.PI) / 180)];
    const [long, wide] = [(TYRE.long * wheelbase) / 2, (TYRE.wide * wheelbase) / 2];
    return ([[-1, -1], [1, -1], [1, 1], [-1, 1]] as const).map(([x, y]) => {
      const [right, down] = [x * wide, y * long];
      // To the left, seen from above.
      return [at[0] + right * cos + down * sin, at[1] - right * sin + down * cos];
    });
  };
  const turns = view.wheels.map((wheel) => {
    const pin = seen(wheel.kingpin);
    const out = Math.sign(pin[0]) * TYRE.out * wheelbase;
    const angle = (wheel.turned_deg * Math.PI) / 180;
    const hub: Spot = [pin[0] + out * Math.cos(angle), pin[1] - out * Math.sin(angle)];
    return { pin, hub, corners: tyre(hub, wheel.turned_deg), arm: seen(wheel.arm), rod: seen(wheel.drive), about: seen(wheel.about) };
  });
  const [first, second] = [turns[0]!.about, turns[1]!.about];
  const together = Math.hypot(first[0] - second[0], first[1] - second[1]) <= ONE_POINT * wheelbase;
  const about = together ? [seen(view.centre)] : [first, second];
  const rears = turns.map(({ pin }) => tyre([pin[0] + Math.sign(pin[0]) * TYRE.out * wheelbase, wheelbase], 0));
  const shownAbout = about.map(([x, y]): Spot => [Math.max(-FAR * wheelbase, Math.min(FAR * wheelbase, x)), y]);
  const inside: Spot[] = [
    ...turns.flatMap(({ corners, arm, rod }) => [...corners, arm, rod]),
    ...(whole ? [...rears.flat(), ...shownAbout] : []),
    ...(view.pin ? [seen(view.pin)] : []),
  ];
  const [[left, right], [top, bottom]] = [span(inside, 0), span(inside, 1)];
  const margin = whole ? 8 : 6;
  // Beside the front axle there is room for its two angles.
  const above = whole ? 0 : 14;
  const scale = (width - 2 * margin) / (right - left);
  const put = ([x, y]: Spot): Spot => [margin + (x - left) * scale, margin + above + (y - top) * scale];
  return {
    width,
    height: (bottom - top) * scale + 2 * margin + above,
    wheels: turns.map(({ pin, hub, corners, arm, rod }) => ({
      corners: corners.map(put),
      hub: put(hub),
      kingpin: put(pin),
      text: [put([(span(corners, 0)[0] + span(corners, 0)[1]) / 2, 0])[0], margin + above + (span(corners, 1)[0] - top) * scale - 5],
      arm: put(arm),
      rod: put(rod),
    })),
    rears: rears.map((corners) => corners.map(put)),
    pin: view.pin && put(seen(view.pin)),
    front: put([0, 0]),
    rear: put(seen(view.rear)),
    about: about.map(put),
    outside: about.every(([x]) => Math.abs(x) > FAR * wheelbase),
  };
}

/** The spots of a line or an outline, as SVG takes them. */
export const spots = (points: Spot[]) => points.map((point) => point.map((n) => n.toFixed(1)).join(',')).join(' ');

/** What the picture says to somebody who does not see it. */
export function pictureText(measure: SteeringMeasure): string {
  const { top_view: view } = measure;
  return t('steering.picture', {
    inner: positionText(measure.lock_deg, '°'),
    outer: positionText(measure.outer_deg, '°'),
    left: positionText(Math.round(view.centre[1]), 'mm'),
  });
}
