// A feature's inputs as the properties panel edits them (F-107). The panel
// shows each input as its add tool takes it (Appendix A, 2.1) and sends a
// changed field back through `set_feature`.
import type { InputValue } from '../core/types';

/** Whether a field holds a quantity: a length, an angle or a count. */
export function isQuantity(name: string): boolean {
  return name.endsWith('_mm') || name.endsWith('_deg') || name === 'count' || name === 'sides';
}

export function isExpr(value: InputValue): value is { expr: string } {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && typeof (value as { expr?: unknown }).expr === 'string' && Object.keys(value).length === 1;
}

/** Whether the panel edits the field as one line of text: a number, a word or an expression. */
export function isScalar(value: InputValue): boolean {
  return typeof value === 'number' || typeof value === 'string' || isExpr(value);
}

/** The value of a field that is edited as text, as it is typed. What the panel only shows is in words: `describe`. */
export function fieldText(value: InputValue): string {
  return isExpr(value) ? value.expr : String(value);
}

/** A number, with a decimal point or a decimal comma. */
const NUMBER = /^[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)$/;
const WORD = /^[A-Za-z_]\w*$/;

/**
 * A quantity as the tools take it: a number in the field's unit; a word that
 * names no parameter, such as `through`, stays a word; anything else is an
 * expression.
 */
export function quantityValue(text: string, parameters: readonly string[] = []): number | string | { expr: string } {
  const trimmed = text.trim();
  if (NUMBER.test(trimmed)) {
    return Number(trimmed.replace(',', '.'));
  }
  return WORD.test(trimmed) && !parameters.includes(trimmed) ? trimmed : { expr: trimmed };
}

/**
 * The value `set_feature` takes for the text typed into field `name`: a
 * quantity as {@link quantityValue} reads it, and any other field as the
 * word typed. The tool checks the value (Appendix A, 2.1).
 */
export function fieldValue(name: string, text: string, parameters: readonly string[] = []): InputValue {
  const trimmed = text.trim();
  return isQuantity(name) ? quantityValue(trimmed, parameters) : trimmed;
}

/** A field that groups fields of its own, such as a pattern's `linear`. */
function isGroup(value: InputValue): value is { [key: string]: InputValue } {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && !isExpr(value);
}

/** The fields of a group; none for any other value. */
const groupOf = (value: InputValue | undefined): { [key: string]: InputValue } => (value !== undefined && isGroup(value) ? value : {});

export const BASE_PLANES = ['XY', 'XZ', 'YZ'] as const;

/** The axes that lie in each base plane, which a sketch's plane can be tilted about (Appendix B, 4.2). */
export const AXES_IN: Record<(typeof BASE_PLANES)[number], readonly string[]> = { XY: ['X', 'Y'], XZ: ['X', 'Z'], YZ: ['Y', 'Z'] };

/** One row of the properties panel: a field, or one field of a group. */
export interface PropertyRow {
  /** Its path in the inputs: `distance_mm`, or `linear.count` in a group. `fieldLabel` gives it a name. */
  path: string;
  field: string;
  /** The field inside the group, or `null` for a field of its own. */
  key: string | null;
  value: InputValue;
  /** On a field the feature has not got yet: the other fields of its group, as they are or as they start. */
  beside?: Record<string, InputValue>;
}

/** Where a sketch's plane says how it is tilted. */
const TILT = 'on.tilt';

/**
 * A feature's inputs as rows. A group's fields get rows of their own, so a
 * pattern's count is edited like any number. The id is left out: the panel
 * names the feature already. The tilt of a sketch's plane is a group in a
 * group, and has its rows too.
 */
export function propertyRows(inputs: Record<string, InputValue>): PropertyRow[] {
  const rows: PropertyRow[] = [];
  for (const [field, value] of Object.entries(inputs)) {
    if (field === 'id') {
      continue;
    }
    if (isGroup(value)) {
      for (const [key, inner] of Object.entries(value)) {
        const path = `${field}.${key}`;
        const own = path === TILT ? Object.entries(groupOf(inner)) : [];
        if (own.length === 0) rows.push({ path, field, key, value: inner });
        for (const [last, value] of own) rows.push({ path: `${path}.${last}`, field, key: last, value });
      }
    } else {
      rows.push({ path: field, field, key: null, value });
    }
  }
  return rows;
}

/**
 * The rows of a sketch on a base plane, with one more for what its tilt has
 * not got yet, at the 0 that holds without it. On a flat plane that is the
 * angle: the first one tilts it about the plane's first axis, which has a
 * row of its own from then on. On a tilted one it is the hinge.
 */
export function withTilt(rows: PropertyRow[], inputs: Record<string, InputValue>): PropertyRow[] {
  const on = groupOf(inputs.on);
  const plane = BASE_PLANES.find((name) => name === on.plane);
  if (plane === undefined) return rows;
  const missing = (key: string, beside: Record<string, InputValue>): PropertyRow[] => {
    const after = rows.map((row) => row.field).lastIndexOf('on') + 1;
    return [...rows.slice(0, after), { path: `${TILT}.${key}`, field: 'on', key, value: 0, beside }, ...rows.slice(after)];
  };
  if (on.tilt === undefined) return missing('angle_deg', { about: AXES_IN[plane][0]! });
  const tilt = groupOf(on.tilt);
  return tilt.hinge_mm === undefined ? missing('hinge_mm', tilt) : rows;
}

/** The `set` that gives the field of `row` the value `value`, with the group around it when the feature has none yet. */
export function setRow(inputs: Record<string, InputValue>, row: PropertyRow, value: InputValue): Record<string, InputValue> {
  const group = row.path.slice(0, row.path.lastIndexOf('.'));
  return setAt(row.beside ? { ...inputs, ...setAt(inputs, group, row.beside) } : inputs, row.path, value);
}

/** The steps of a path into a feature's inputs: `entities[r].rect.length_mm` is `entities`, `[r]`, `rect` and `length_mm`. */
const stepsTo = (path: string): string[] => path.split(/\.|(?=\[)/);

/** Which entry of the list `items` the step `[…]` of a path names: by its id, or by its place. */
function entryAt(items: InputValue[], step: string): number {
  const name = step.slice(1, -1);
  return /^\d+$/.test(name) ? Number(name) : items.findIndex((item) => groupOf(item).id === name);
}

/** The value at `path` in a feature's inputs, such as `on.offset_mm` or `entities[r].rect.length_mm`. */
export function inputAt(inputs: Record<string, InputValue>, path: string): InputValue | undefined {
  let value: InputValue | undefined = inputs;
  for (const step of stepsTo(path)) {
    if (step.startsWith('[')) value = Array.isArray(value) ? value[entryAt(value, step)] : undefined;
    else value = groupOf(value)[step];
  }
  return value;
}

/**
 * The `set` that gives the input at `path` the value `value`. `set` takes
 * whole fields (Appendix A, 2.1), so a number inside a list sends its list
 * with that one number changed.
 */
export function setAt(inputs: Record<string, InputValue>, path: string, value: InputValue): Record<string, InputValue> {
  const put = (held: InputValue | undefined, [step, ...more]: string[]): InputValue => {
    if (step === undefined) return value;
    if (step.startsWith('[')) {
      const items = Array.isArray(held) ? held : [];
      const at = entryAt(items, step);
      return items.map((item, i) => (i === at ? put(item, more) : item));
    }
    const group = groupOf(held);
    return { ...group, [step]: put(group[step], more) };
  };
  const [field = path, ...more] = stepsTo(path);
  return { [field]: put(inputs[field], more) };
}
