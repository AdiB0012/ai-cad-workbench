// A feature's inputs as the properties panel edits them (F-107). The panel
// shows each input as its add tool takes it (Appendix A, 2.1) and sends a
// changed field back through `set_feature`.
import type { InputValue } from '../core/types';

/** Whether a field holds a quantity: a length, an angle or a count. */
export function isQuantity(name: string): boolean {
  return name.endsWith('_mm') || name.endsWith('_deg') || name === 'count' || name === 'sides';
}

function isExpr(value: InputValue): value is { expr: string } {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && typeof (value as { expr?: unknown }).expr === 'string' && Object.keys(value).length === 1;
}

/** Whether the panel edits the field as one line of text: a number, a word or an expression. */
export function isScalar(value: InputValue): boolean {
  return typeof value === 'number' || typeof value === 'string' || isExpr(value);
}

/** The field's value as the panel shows it. */
export function fieldText(value: InputValue): string {
  if (typeof value === 'number' || typeof value === 'string') {
    return String(value);
  }
  if (isExpr(value)) {
    return value.expr;
  }
  return JSON.stringify(value);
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
  /** What the panel names it: `distance_mm`, or `linear.count` in a group. */
  label: string;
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
        rows.push({ label: `${field}.${key}`, field, key, value: inner });
      }
    } else {
      rows.push({ label: field, field, key: null, value });
    }
  }
  return rows;
}

/**
 * The `set` that gives `row` the value `value`. `set` takes whole fields
 * (Appendix A, 2.1), so a field of a group sends its group with that one
 * field changed.
 */
export function setFor(
  row: PropertyRow,
  inputs: Record<string, InputValue>,
  value: InputValue,
): Record<string, InputValue> {
  const group = inputs[row.field];
  if (row.key === null || group === undefined || !isGroup(group)) {
    return { [row.field]: value };
  }
  return { [row.field]: { ...group, [row.key]: value } };
}
