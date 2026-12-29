// The ready-made parts to start from (ACW-150; docs/architecture.md,
// "Ready-made parts"): the gallery's cards, and the short form of the one
// the user picked. The core holds each part's form and answers what every
// field may be for the values typed so far (`find_ready_parts`), so the
// window works no size out. It words the fields and the choices.
import type { EditCall, InputValue } from './core/types';
import { quantityValue } from './edit/fields';
import type { MessageKey } from './i18n/index.svelte';

/** The ready-made parts, in the order of the core's list. */
export const READY_PARTS = [
  'motor_mount',
  'servo_mount',
  'bearing_block',
  'wheel',
  'tyre',
  'wishbone',
  'front_upright',
  'rear_upright',
  'rocker',
  'differential_housing',
  'battery_tray',
  'electronics_box',
  'body_post',
] as const;
export type ReadyPart = (typeof READY_PARTS)[number];

/**
 * The longest id a ready-made part gets, before a number behind it. Its
 * parameters are the id with a field's name behind it, and those have 64
 * characters at most (crates/acw-tools/tests/ready_parts.rs tries it).
 */
export const READY_ID = 40;

/**
 * A picture of each, drawn from the part the form starts with, by a test
 * that also says when one is out of date (crates/acw-app/tests/ready_parts.rs).
 */
const PICTURES = import.meta.glob<string>('./ready/*.png', { eager: true, query: '?url', import: 'default' });

export function readyPicture(id: ReadyPart): string | undefined {
  return PICTURES[`./ready/${id}.png`];
}

/** One field of the form, as `find_ready_parts` measures it (Appendix A, 2.37). */
export interface ReadyField {
  id: string;
  about: string;
  /** What it holds: a word, or a length or an angle with its unit or as an expression. */
  value: string;
  value_mm?: number;
  value_deg?: number;
  /** The words it takes. A length and an angle have none. */
  options?: string[];
  range_mm?: [number, number];
  range_deg?: [number, number];
  step_mm?: number;
  step_deg?: number;
  /** The component library, another part or the steering gives it. */
  known?: boolean;
  /** The user has to measure it: the library should know it and does not, or it is a size of something the app does not have. */
  measure_first?: boolean;
}

/** The form of one ready-made part. */
export interface ReadyForm {
  id: string;
  about: string;
  fields: ReadyField[];
  /** The parts it makes, under the ready-made part's own id. */
  makes: { part: string; features: string[] }[];
}

/** The form in the measurement of `find_ready_parts`, or `null` when it holds none. */
export function readyForm(measure: Record<string, unknown>): ReadyForm | null {
  const [form] = (measure.ready_parts ?? []) as ReadyForm[];
  return form ?? null;
}

/** What the user typed, by field: a word picked from a list, or a length or an angle as text. */
export type Typed = Readonly<Record<string, string>>;

/** What `field` holds as a word that names something else in the app. */
export type Names = 'component' | 'part' | 'steering' | null;

/** The fields that name a component of the library, or a part or a steering of the project. Every other word has a text of its own, or is a size such as M3. */
const NAMES: Record<string, Names> = {
  'motor_mount.motor': 'component',
  'servo_mount.servo': 'component',
  'wishbone.joint': 'component',
  'front_upright.joint': 'component',
  'rear_upright.joint': 'component',
  'rocker.joint': 'component',
  'rocker.shock': 'component',
  'differential_housing.differential': 'component',
  'battery_tray.battery': 'component',
  'electronics_box.holds': 'component',
  'tyre.wheel': 'part',
  'front_upright.steering': 'steering',
};

/** Whether the words of the field `field` are components, parts or steerings. */
export function namesOf(part: string, field: string): Names {
  return NAMES[`${part}.${field}`] ?? null;
}

/** What the user measures on something no field names, such as the cup of an axle: another component leaves it as it is. */
const APART: ReadonlySet<string> = new Set(['rear_upright.cup_d', 'rear_upright.cup_y']);

/** A component that gives no other field its value: the steering gives them. */
const GIVES_NONE: ReadonlySet<string> = new Set(['front_upright.joint']);

/** What the window calls the field `field` of the ready-made part `part`. */
export function fieldKey(part: string, field: string): MessageKey {
  return `ready.${part}.${field}` as MessageKey;
}

/** The words of the forms that have a text. Any other is a size such as `M3`, and shows as it is. */
const WORDS: Record<string, MessageKey> = {
  none: 'ready.word.none',
  ears: 'ready.word.ears',
  slick: 'ready.word.slick',
  grooved: 'ready.word.grooved',
  ball: 'ready.word.ball',
  pin: 'ready.word.pin',
  front: 'ready.word.front',
  rear: 'ready.word.rear',
  same: 'ready.word.same',
  both: 'ready.word.both',
};

/** The text of the word `word` of a form, or `null` when it shows as it is. */
export function wordKey(word: string): MessageKey | null {
  return WORDS[word] ?? null;
}

/** The answers as the tools take them. An empty field is left out, so the core fills it in. */
export function valuesOf(typed: Typed, form: ReadyForm | null, parameters: readonly string[]): Record<string, InputValue> {
  const words = new Set(form?.fields.filter((field) => field.options).map((field) => field.id));
  const given = Object.entries(typed).filter(([, text]) => text.trim() !== '');
  return Object.fromEntries(given.map(([id, text]) => [id, words.has(id) ? text : quantityValue(text, parameters)]));
}

/** Whether `field` holds an angle, in degrees. Any other number of a form is a length, in mm. */
export function isAngle(field: ReadyField): boolean {
  return field.step_deg !== undefined;
}

/** What a length or an angle comes to, in mm or degrees. */
export function numberOf({ value_mm, value_deg }: ReadyField): number {
  return value_mm ?? value_deg ?? 0;
}

/** The least and the most of a length or an angle. */
export function rangeOf({ range_mm, range_deg }: ReadyField): [number, number] | undefined {
  return range_mm ?? range_deg;
}

/**
 * The slider of a length or an angle, on whole steps: a bound the core works
 * out, such as 49.6 mm, is none. `null` for a word, and where no two steps fit.
 */
export function sliderOf(field: ReadyField): { min: number; max: number; step: number } | null {
  const [range, step] = [rangeOf(field), field.step_mm ?? field.step_deg];
  if (!range || !step) return null;
  const tidy = (steps: number) => Math.round(steps * step * 1000) / 1000;
  // A bound on a step may miss it by rounding alone.
  const [min, max] = [tidy(Math.ceil(range[0] / step - 1e-6)), tidy(Math.floor(range[1] / step + 1e-6))];
  return min < max ? { min, max, step } : null;
}

/** A length or an angle of the form as its field shows it, in mm or degrees. */
export function numberText(field: ReadyField): string {
  return String(Math.round(numberOf(field) * 1000) / 1000);
}

/**
 * What the user typed once `field` holds `text`. Another component, wheel or
 * steering has other sizes, so what was typed of the one before goes: the
 * fields in `theirs`, which it gives or should give.
 */
export function withAnswer(typed: Typed, part: string, field: string, text: string, theirs: ReadonlySet<string>): Typed {
  const gives = namesOf(part, field) !== null && !GIVES_NONE.has(`${part}.${field}`);
  const kept = !gives ? typed : Object.fromEntries(Object.entries(typed).filter(([id]) => !theirs.has(id) || APART.has(`${part}.${id}`)));
  return { ...kept, [field]: text };
}

/** The call that makes the part (Appendix A, 2.37). */
export function readyCall(
  ready: ReadyPart,
  { part, name }: { part: string; name?: string },
  values: Record<string, InputValue>,
  language: 'en' | 'de',
): EditCall {
  return { tool: 'add_ready_part', input: { ready_part: ready, part, ...(name === undefined ? {} : { name }), values, language } };
}

/** The first name of the form's part that no other part has: `Wheel`, then `Wheel 2`. */
export function freeName(wanted: string, taken: (name: string) => boolean): string {
  let name = wanted;
  for (let n = 2; taken(name); n += 1) name = `${wanted} ${n}`;
  return name;
}
