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

/** How many steps a slider has, about: enough for one millimetre in a 60 mm size. */
const STEPS = 120;

/** Steps of 1, 2 or 5 times a power of ten, the coarsest first: from the one that cuts `span` into about {@link STEPS} to a tenth of it. */
function niceSteps(span: number): number[] {
  const rough = span / STEPS;
  const power = Math.floor(Math.log10(rough));
  // Dividing by a whole power of ten gives the decimal itself, such as 0.2.
  const nice = [power + 1, power, power - 1].flatMap((p) => [5, 2, 1].map((f) => (p < 0 ? f / 10 ** -p : f * 10 ** p)));
  const first = nice.filter((step) => step >= rough * (1 - 1e-9)).length - 1;
  return nice.slice(first, first + 4);
}

/**
 * The slider's range around `value`: zero to twice the value, on a round
 * step that has the value itself on it, so the slider stands where the
 * parameter does. A value with more decimals than that takes the coarsest
 * step. A whole number without a unit, such as a count, moves in whole
 * steps.
 */
export function sliderRange(value: number, unit: string): Range {
  const whole = unit === '' && Number.isInteger(value);
  if (value === 0) {
    return { min: -10, max: 10, step: whole ? 1 : 0.5 };
  }
  const size = Math.abs(value);
  const on = (step: number) => Math.abs(size / step - Math.round(size / step)) < 1e-6;
  const steps = niceSteps(2 * size).map((step) => (whole ? Math.max(1, step) : step));
  const step = steps.find(on) ?? steps[0]!;
  // Without the last digits of a product such as 82 * 0.1.
  const far = Number((Math.ceil((2 * size) / step - 1e-6) * step).toPrecision(12));
  return value > 0 ? { min: 0, max: far, step } : { min: -far, max: 0, step };
}

/** The expression a slider position stands for, as many decimals as its step has. */
export function expressionAt(value: number, unit: string, step: number): string {
  const decimals = Math.max(0, -Math.floor(Math.log10(step)));
  const text = String(Number(value.toFixed(decimals)));
  return unit ? `${text} ${unit}` : text;
}
