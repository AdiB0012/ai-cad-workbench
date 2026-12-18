// A parameter slider (spec section 7, key interaction 4). Only a parameter
// written as a plain number with a unit, such as `4 mm`, gets one. Its
// range is a view choice, not model data: it spans from zero to twice the
// value, so it moves back to the middle after each edit. The value the
// slider sends is the user's own, through `set_parameter` (F-107).

/** A parameter's expression when it is a plain number, with its unit or none. */
export interface Literal {
  value: number;
  unit: string;
}

const LITERAL = /^\s*(-?\d+(?:\.\d+)?)\s*([A-Za-z]+)?\s*$/;

/** The number and unit of `expression`, or `null` when it is no plain number. */
export function literal(expression: string): Literal | null {
  const match = LITERAL.exec(expression);
  if (!match) {
    return null;
  }
  const value = Number(match[1]);
  return Number.isFinite(value) ? { value, unit: match[2] ?? '' } : null;
}

export interface Range {
  min: number;
  max: number;
  step: number;
}

/** The step from 1, 2 or 5 times a power of ten that cuts `span` into about 40 steps. */
function niceStep(span: number): number {
  const rough = span / 40;
  const power = 10 ** Math.floor(Math.log10(rough));
  const factor = [1, 2, 5, 10].find((f) => f * power >= rough) ?? 10;
  return factor * power;
}

/**
 * The slider's range around `value`: zero to twice the value, on a round
 * step. A whole number without a unit, such as a count, moves in whole
 * steps.
 */
export function sliderRange(value: number, unit: string): Range {
  const whole = unit === '' && Number.isInteger(value);
  if (value === 0) {
    return { min: -10, max: 10, step: whole ? 1 : 0.5 };
  }
  const step = whole ? Math.max(1, niceStep(Math.abs(2 * value))) : niceStep(Math.abs(2 * value));
  const far = Math.ceil(Math.abs(2 * value) / step) * step;
  return value > 0 ? { min: 0, max: far, step } : { min: -far, max: 0, step };
}

/** The expression a slider position stands for, as many decimals as its step has. */
export function expressionAt(value: number, unit: string, step: number): string {
  const decimals = Math.max(0, -Math.floor(Math.log10(step)));
  const text = String(Number(value.toFixed(decimals)));
  return unit ? `${text} ${unit}` : text;
}
