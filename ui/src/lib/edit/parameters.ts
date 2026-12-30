// Named sizes (F-102, F-107): what uses a parameter, whether a name can be
// given to one, and the name the window proposes for a size of a feature.
// The core checks every name again.
import type { FeatureView, Size, Users } from '../core/types';
import type { MessageKey } from '../i18n/index.svelte';
import { pathName, readable } from '../names.svelte';
import { fieldLabel } from './describe';

const NAME = /^[a-z][a-z0-9_]*$/;
/** The longest name the core takes. */
const LONGEST = 64;

/** Why `name` is no name for a new parameter beside `taken`, or `null` when it is one. */
export function nameProblem(name: string, taken: readonly string[]): MessageKey | null {
  if (!NAME.test(name) || name.length > LONGEST) return 'parameter.badName';
  return taken.includes(name) ? 'parameter.nameTaken' : null;
}

/** A number as people type it, with a decimal point or a decimal comma, and its unit if it has one. */
const NUMBER = /^([+-]?)(\d+(?:[.,]\d*)?|[.,]\d+)\s*([A-Za-z]+)?$/;

/**
 * The expression `text` stands for when it is typed for a parameter whose
 * value shows as `value`, such as `2.00 mm`. A number without a unit is in
 * the parameter's own, for a length or an angle (F-107, NF-21); the core
 * reads it the same way. Any other parameter, or a new one, keeps the number
 * as it is.
 */
export function typedValue(text: string, value: string | null): string {
  const typed = text.trim();
  const [, sign, digits, own] = NUMBER.exec(typed) ?? [];
  if (digits === undefined) return typed;
  const number = digits.replace(',', '.').replace(/^\./, '0.').replace(/\.$/, '');
  const its = value?.split(' ')[1];
  const unit = own ?? (its === 'mm' || its === 'deg' ? its : undefined);
  return `${sign === '-' ? '-' : ''}${number}${unit ? ` ${unit}` : ''}`;
}

/** Everything that uses a parameter, the features first. */
export function usersOf({ features, parameters, elements, interfaces, places, joints, rules, slots }: Users): string[] {
  return [...features.map(pathName), ...parameters, ...elements, ...interfaces, ...places, ...joints, ...rules, ...slots];
}

/** The word a name takes for a field, where the field's own would say too little. */
const WORDS: Record<string, string> = { d: 'diameter', distance: 'height', distance2: 'distance_2' };

/** A place in a sketch that is no corner of its outline: how far two slots, circles or round ends of slots lie apart is no length of the part. */
const BETWEEN = /\.(centre|at|leading_edge)_mm\[|\.slot\.(from|to)_mm\[/;

/** The last field of a path such as `entities[r].circle.d_mm`, without its unit. */
function word(field: string): string {
  if (field === 'on.tilt.angle_deg') return 'tilt';
  const last = field.split('.').at(-1) ?? field;
  const plain = last.replace(/\[.*$/, '').replace(/_(mm|deg)$/, '');
  return WORDS[plain] ?? plain;
}

/**
 * A name for `size` of `feature` that is not `taken`: the whole span of an
 * outline gives its part a length and a width, points and centres give their
 * feature a spacing, a place along an axis is called after the axis, and any other
 * number after its field.
 */
export function suggestName(part: string, feature: Pick<FeatureView, 'id' | 'kind'>, size: Size, taken: readonly string[]): string {
  let name: string;
  if (size.axis === null) {
    name = `${feature.id}_${word(size.field)}`;
  } else if (feature.kind === 'sketch' && size.centred && !BETWEEN.test(size.field)) {
    name = `${part}_${size.axis === 'x' ? 'length' : 'width'}`;
  } else {
    name = `${feature.id}_${size.centred ? 'spacing_' : ''}${size.axis}`;
  }
  // Room for a number behind it.
  name = name.slice(0, LONGEST - 4);
  let free = name;
  for (let n = 2; taken.includes(free); n += 1) free = `${name}_${n}`;
  return free;
}

/** What a size is, in words: an outline's extent along an axis, a place along it, or the field that holds it. */
export function sizeLabel(size: Pick<Size, 'field' | 'axis' | 'centred'>, t: (key: MessageKey, params?: Record<string, string>) => string): string {
  if (size.axis !== null) {
    return t(size.centred ? 'size.along' : 'size.place', { axis: size.axis.toUpperCase() });
  }
  // `entities[r].circle.d_mm` is the diameter of `r`.
  const entry = /\[([^\]]+)\][^\[]*$/.exec(size.field)?.[1];
  const label = fieldLabel(size.field);
  return entry === undefined ? label : `${readable(entry)}: ${label}`;
}
