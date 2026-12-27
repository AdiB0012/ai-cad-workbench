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

/** One row of the properties panel: a field, or one field of a group. */
export interface PropertyRow {
  /** Its path in the inputs: `distance_mm`, or `linear.count` in a group. `fieldLabel` gives it a name. */
  path: string;
  field: string;
  /** The field inside the group, or `null` for a field of its own. */
  key: string | null;
  value: InputValue;
}

/**
 * A feature's inputs as rows. A group's fields get rows of their own, so a
 * pattern's count is edited like any number. The id is left out: the panel
 * names the feature already.
 */
export function propertyRows(inputs: Record<string, InputValue>): PropertyRow[] {
  const rows: PropertyRow[] = [];
  for (const [field, value] of Object.entries(inputs)) {
    if (field === 'id') {
      continue;
    }
    if (isGroup(value)) {
      for (const [key, inner] of Object.entries(value)) {
        rows.push({ path: `${field}.${key}`, field, key, value: inner });
      }
    } else {
      rows.push({ path: field, field, key: null, value });
    }
  }
  return rows;
}

/** The steps of a path into a feature's inputs: `entities[r].rect.length_mm` is `entities`, `[r]`, `rect` and `length_mm`. */
const stepsTo = (path: string): string[] => path.split(/\.|(?=\[)/);

/** The fields of a group; none for any other value. */
const groupOf = (value: InputValue | undefined): { [key: string]: InputValue } => (value !== undefined && isGroup(value) ? value : {});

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
