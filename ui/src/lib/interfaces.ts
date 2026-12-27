// The interfaces between parts as Assemble mode's panel shows and edits them
// (F-118; docs/architecture.md, "Interfaces between parts"): what a row and
// the inspector say of one, and what its form sends to `set_interface`. The
// core works out where the holes lie and what each side gets (AD-04).
import { quantity, shown } from './assembly';
import type { InputValue, InterfaceSide, InterfaceView } from './core';
import { t } from './i18n/index.svelte';

type Input = Record<string, InputValue>;

const some = (values: string[]) => values.some((v) => quantity(v) !== 0);

/** One hole of the pattern, as the form asks it: from the interface's middle. */
export interface HoleFields {
  id: string;
  x: string;
  y: string;
}

/** What the interface form asks. */
export interface InterfaceFields {
  name: string;
  on: string;
  at: string[];
  turn: string;
  holes: HoleFields[];
  joint: 'screws' | 'pins';
  size: string;
  into: string;
  diameter: string;
  length: string;
  fit: string;
  outline: 'none' | 'rect' | 'circle';
  /** The outline's length, width and corner radius, and a circle's diameter. */
  long: string;
  wide: string;
  corner: string;
  round: string;
  intent: string;
}

/** What holds the screws in the attached part, and how a pin sits, as `set_interface@1` names them. */
export const INTO = ['heat_insert', 'tapped', 'captive_nut', 'clearance'] as const;
export const FITS = ['press', 'sliding', 'loose'] as const;

/** The fields an interface starts its form with; a new one lies in the middle of the plane `on` with one hole. */
export function interfaceFields(view: InterfaceView | null, on: string): InterfaceFields {
  const input = view?.input ?? {};
  const joint = (input.joint ?? {}) as Input;
  const outline = input.outline as Input | undefined;
  const at = (input.at_mm ?? [0, 0]) as InputValue[];
  const holes = (input.holes ?? []) as unknown as { id: string; at_mm: InputValue[] }[];
  const text = (value: InputValue | undefined) => (value === undefined ? '' : shown(value));
  return {
    name: view?.name ?? '',
    on: String((input.on as Input | undefined)?.skeleton ?? on),
    at: [text(at[0]), text(at[1])],
    turn: text(input.turn_deg ?? 0),
    holes: view ? holes.map(({ id, at_mm }) => ({ id, x: text(at_mm[0]), y: text(at_mm[1]) })) : [{ id: 'a', x: '0', y: '0' }],
    joint: joint.kind === 'pins' ? 'pins' : 'screws',
    size: String(joint.size ?? ''),
    into: String(joint.into ?? INTO[0]),
    diameter: text(joint.diameter_mm),
    length: text(joint.length_mm),
    fit: String(joint.fit ?? FITS[0]),
    outline: outline === undefined ? 'none' : outline.d_mm === undefined ? 'rect' : 'circle',
    long: text(outline?.length_mm),
    wide: text(outline?.width_mm),
    corner: text(outline?.corner_radius_mm),
    round: text(outline?.d_mm),
    intent: '',
  };
}

/** The id the next hole gets: the first letter no hole has, then `h` with a number. */
export function freeHole(holes: HoleFields[]): string {
  const taken = new Set(holes.map(({ id }) => id));
  const letters = [...'abcdefghijklmnopqrstuvwxyz'];
  const numbered = holes.map((_, i) => `h${i + 1}`);
  return [...letters, ...numbered].find((id) => !taken.has(id)) ?? `h${holes.length + 1}`;
}

/**
 * The `set_interface` input for the form, or `null` while a field it needs is
 * empty. The whole interface is in it, so what the user took away goes.
 */
export function interfaceCall(fields: InterfaceFields): Input | null {
  const { name, on, at, turn, holes, joint, outline, intent } = fields;
  const empty = (...values: string[]) => values.some((v) => v.trim() === '');
  if (empty(name, on, turn, ...at) || holes.some(({ id, x, y }) => empty(id, x, y))) return null;
  if (holes.length === 0 && outline === 'none') return null;
  const call: Input = { name: name.trim(), on: { skeleton: on } };
  if (some(at)) call.at_mm = at.map(quantity);
  if (some([turn])) call.turn_deg = quantity(turn);
  if (holes.length > 0) {
    if (joint === 'screws' ? empty(fields.size) : empty(fields.diameter, fields.length)) return null;
    call.holes = holes.map(({ id, x, y }) => ({ id: id.trim(), at_mm: [quantity(x), quantity(y)] }));
    call.joint =
      joint === 'screws'
        ? { kind: 'screws', size: fields.size.trim(), into: fields.into }
        : { kind: 'pins', diameter_mm: quantity(fields.diameter), length_mm: quantity(fields.length), fit: fields.fit };
  }
  if (outline === 'rect') {
    if (empty(fields.long, fields.wide)) return null;
    call.outline = {
      length_mm: quantity(fields.long),
      width_mm: quantity(fields.wide),
      ...(empty(fields.corner) ? {} : { corner_radius_mm: quantity(fields.corner) }),
    };
  } else if (outline === 'circle') {
    if (empty(fields.round)) return null;
    call.outline = { d_mm: quantity(fields.round) };
  }
  return { ...call, ...(empty(intent) ? {} : { intent: intent.trim() }) };
}

/**
 * `call` as a change of the interface that has `was`: `set_interface` keeps
 * what a call leaves out, so what goes is said.
 */
export function interfaceEdit(call: Input | null, was: InterfaceView | null): Input | null {
  if (!call || !was) return call;
  const gone: Input = {};
  if (was.input.at_mm !== undefined && call.at_mm === undefined) gone.at_mm = [0, 0];
  if (was.input.turn_deg !== undefined && call.turn_deg === undefined) gone.turn_deg = 0;
  if (was.input.holes !== undefined && call.holes === undefined) gone.holes = [];
  if (was.input.outline !== undefined && call.outline === undefined) gone.outline = {};
  return { ...call, ...gone };
}

/** What an interface is, in a word or two beside its name, such as `4 × M3`. */
export function interfaceWord({ input }: InterfaceView): string {
  const joint = input.joint as Input | undefined;
  const count = Array.isArray(input.holes) ? input.holes.length : 0;
  if (joint?.kind === 'screws') return t('interface.screws', { count, size: String(joint.size) });
  if (joint?.kind === 'pins') return t(count === 1 ? 'interface.onePin' : 'interface.pins', { count, size: withUnit(joint.diameter_mm) });
  return t('interface.outline');
}

/** What holds the screws, or how the pins sit, such as `Heat-set insert`. */
export function jointWord({ input }: InterfaceView): string | null {
  const joint = input.joint as Input | undefined;
  if (joint?.kind === 'screws') return t(`option.${joint.into as (typeof INTO)[number]}`);
  if (joint?.kind === 'pins') return t(`option.${joint.fit as (typeof FITS)[number]}`);
  return null;
}

/** What a feature that takes `side` of an interface does there, or that it draws the outline. */
export function sideWord({ input }: InterfaceView, side: InterfaceSide | null): string {
  if (side === null) return t('interface.outline');
  return t(`interface.side.${(input.joint as Input | undefined)?.kind === 'pins' ? 'pins' : 'screws'}.${side}`);
}

/** The sizes of an interface's outline, such as `40 mm × 30 mm`, or `null` without one. */
export function outlineWord({ input }: InterfaceView): string | null {
  const outline = input.outline as Input | undefined;
  if (!outline) return null;
  if (outline.d_mm !== undefined) return t('interface.round', { size: withUnit(outline.d_mm) });
  return `${withUnit(outline.length_mm)} × ${withUnit(outline.width_mm)}`;
}

/** A quantity as text, a plain number with its unit. */
export function withUnit(value: InputValue | undefined): string {
  if (value === undefined) return '';
  return typeof value === 'number' ? `${value} mm` : shown(value);
}
