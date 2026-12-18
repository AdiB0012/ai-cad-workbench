// A feature's inputs as the properties panel edits them (F-107). The panel
// shows each input as its add tool takes it (Appendix A, 2.1) and sends a
// changed field back through `set_feature`.
import type { InputValue } from '../core/types';

/** Whether a field holds a quantity: a length, an angle or a count. */
export function isQuantity(name: string): boolean {
  return name.endsWith('_mm') || name.endsWith('_deg') || name === 'count';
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

const NUMBER = /^\s*-?\d+(?:\.\d+)?\s*$/;
const WORD = /^[A-Za-z_]\w*$/;

/**
 * The value `set_feature` takes for the text typed into field `name`. A
 * quantity is a number in the field's unit; a word that names no parameter,
 * such as `through`, stays a word; anything else is an expression. Any other
 * field is the word as typed. The tool checks the value (Appendix A, 2.1).
 */
export function fieldValue(name: string, text: string, parameters: readonly string[] = []): InputValue {
  const trimmed = text.trim();
  if (!isQuantity(name)) {
    return trimmed;
  }
  if (NUMBER.test(trimmed)) {
    return Number(trimmed);
  }
  return WORD.test(trimmed) && !parameters.includes(trimmed) ? trimmed : { expr: trimmed };
}
