// A small stand-in for the core's model, for the mocked core: it evaluates
// parameters, resolves feature inputs and gives each part a volume. It is
// test data, not CAD: the real numbers come from the core and the worker
// (AD-04, F-109). It is just enough for the UI's hand edits to answer with
// values that move when the inputs move.
import type { InputValue, ParameterView, PartView } from './types';

/** A number with its unit: `mm`, `deg`, or none. */
interface Quantity {
  n: number;
  unit: '' | 'mm' | 'deg';
}

const TOKEN = /\s*(?:(\d+(?:\.\d+)?)\s*(mm|deg)?\b|([A-Za-z_]\w*)|([-+*/()]))/y;

/** Evaluates `expression` with `lookup` for the names in it. Throws a message when it cannot. */
function evaluate(expression: string, lookup: (name: string) => Quantity): Quantity {
  const tokens: (Quantity | string)[] = [];
  TOKEN.lastIndex = 0;
  let rest = expression.trim();
  while (rest.length > 0) {
    TOKEN.lastIndex = 0;
    const m = TOKEN.exec(rest);
    if (!m || m[0].length === 0) {
      throw new Error(`cannot read "${rest}"`);
    }
    if (m[1] !== undefined) {
      tokens.push({ n: Number(m[1]), unit: (m[2] ?? '') as Quantity['unit'] });
    } else if (m[3] !== undefined) {
      tokens.push(lookup(m[3]));
    } else {
      tokens.push(m[4] as string);
    }
    rest = rest.slice(m[0].length).trim();
  }
  let at = 0;
  const unit = (a: Quantity, b: Quantity): Quantity['unit'] => a.unit || b.unit;
  function atom(): Quantity {
    const token = tokens[at++];
    if (token === '(') {
      const inner = sum();
      if (tokens[at++] !== ')') {
        throw new Error('a bracket is not closed');
      }
      return inner;
    }
    if (token === '-') {
      const inner = atom();
      return { ...inner, n: -inner.n };
    }
    if (typeof token === 'object') {
      return token;
    }
    throw new Error('the expression is incomplete');
  }
  function product(): Quantity {
    let left = atom();
    while (tokens[at] === '*' || tokens[at] === '/') {
      const op = tokens[at++];
      const right = atom();
      left = { n: op === '*' ? left.n * right.n : left.n / right.n, unit: unit(left, right) };
    }
    return left;
  }
  function sum(): Quantity {
    let left = product();
    while (tokens[at] === '+' || tokens[at] === '-') {
      const op = tokens[at++];
      const right = product();
      left = { n: op === '+' ? left.n + right.n : left.n - right.n, unit: unit(left, right) };
    }
    return left;
  }
  const value = sum();
  if (at !== tokens.length || !Number.isFinite(value.n)) {
    throw new Error(`cannot read "${expression}"`);
  }
  return value;
}

/** Each parameter's value, or why it has none. */
function quantities(parameters: ParameterView[]): Map<string, Quantity | Error> {
  const values = new Map<string, Quantity | Error>();
  const byName = new Map(parameters.map((p) => [p.name, p]));
  function lookup(name: string, seen: string[]): Quantity {
    const known = values.get(name);
    if (known instanceof Error) {
      throw known;
    }
    if (known) {
      return known;
    }
    const parameter = byName.get(name);
    if (!parameter) {
      throw new Error(`unknown parameter ${name}`);
    }
    if (seen.includes(name)) {
      throw new Error(`${name} depends on itself`);
    }
    try {
      const value = evaluate(parameter.expression, (other) => lookup(other, [...seen, name]));
      values.set(name, value);
      return value;
    } catch (err) {
      const error = err instanceof Error ? err : new Error(String(err));
      values.set(name, error);
      throw error;
    }
  }
  for (const p of parameters) {
    try {
      lookup(p.name, []);
    } catch {
      // Kept in `values` as the parameter's error.
    }
  }
  return values;
}

/** The parameters, each evaluated again from the expressions. */
export function evaluated(parameters: ParameterView[]): ParameterView[] {
  const values = quantities(parameters);
  return parameters.map((p) => {
    const q = values.get(p.name);
    if (!q || q instanceof Error) {
      return { ...p, value: null, error: q?.message ?? 'does not evaluate' };
    }
    return { ...p, value: `${q.n.toFixed(2)}${q.unit ? ` ${q.unit}` : ''}`, error: null };
  });
}

/** The value of parameter `name` and its unit as set_parameter names it, or `null`. */
export function valueOf(name: string, parameters: ParameterView[]): { n: number; unit: string } | null {
  const q = quantities(parameters).get(name);
  return !q || q instanceof Error ? null : { n: q.n, unit: q.unit || '1' };
}

/** The number a feature input stands for, with the parameters as they are. */
export function resolve(value: InputValue | undefined, parameters: ParameterView[]): number | null {
  if (typeof value === 'number') {
    return value;
  }
  if (typeof value === 'object' && value !== null && !Array.isArray(value) && typeof value.expr === 'string') {
    const values = quantities(parameters);
    try {
      return evaluate(value.expr, (name) => {
        const q = values.get(name);
        if (!q) {
          throw new Error(`unknown parameter ${name}`);
        }
        if (q instanceof Error) {
          throw q;
        }
        return q;
      }).n;
    } catch {
      return null;
    }
  }
  return null;
}

/** The parameter names an input's expressions use, also inside lists and groups. */
export function namesIn(value: InputValue | undefined): string[] {
  if (Array.isArray(value)) {
    return value.flatMap(namesIn);
  }
  if (typeof value === 'object' && value !== null) {
    if (typeof value.expr === 'string') {
      return [...value.expr.matchAll(/[A-Za-z_]\w*/g)].map((m) => m[0]).filter((n) => n !== 'mm' && n !== 'deg');
    }
    return Object.values(value).flatMap(namesIn);
  }
  return [];
}

/** The area of the first shape of `part`'s sketch `profile`, in mm²: a rectangle or a circle. */
function profileArea(part: PartView, profile: InputValue | undefined, parameters: ParameterView[]): number {
  const entities = part.features.find((f) => f.id === profile)?.inputs.entities;
  const first = (Array.isArray(entities) ? entities[0] : undefined) as Record<string, Record<string, InputValue>> | undefined;
  const of = (value: InputValue | undefined) => resolve(value, parameters) ?? 0;
  return first?.circle ? Math.PI * (of(first.circle.d_mm) / 2) ** 2 : of(first?.rect?.length_mm) * of(first?.rect?.width_mm);
}

/** The largest radius the mocked kernel rounds an edge with: half the short side of the motor mount's plate. */
export const MAX_FILLET_MM = 20;

/**
 * The first input of `part` that cannot build, as `[feature, field, message]`,
 * or `null` when every one can.
 */
export function brokenInput(part: PartView, parameters: ParameterView[]): [string, string, string] | null {
  for (const feature of part.features) {
    if (feature.suppressed) {
      continue;
    }
    for (const [field, value] of Object.entries(feature.inputs)) {
      // A word such as `through` is the tool's to check, not a number.
      if (field.endsWith('_mm') && typeof value !== 'string') {
        const n = resolve(value, parameters);
        if (n === null) {
          return [feature.id, field, `${field} does not evaluate`];
        }
        if (n <= 0) {
          return [feature.id, field, `${field} must be more than 0 mm, not ${n} mm`];
        }
        if (feature.kind === 'fillet' && field === 'radius_mm' && n > MAX_FILLET_MM) {
          return [feature.id, field, `the kernel could not round the edges with ${n} mm; try a smaller radius`];
        }
      }
    }
  }
  return null;
}

/** The mocked volume of `part` in mm³: extrusions add, holes cut through them. */
export function volume(part: PartView, parameters: ParameterView[]): number {
  let total = 0;
  let depth = 0;
  for (const feature of part.features) {
    if (feature.suppressed) {
      continue;
    }
    const at = feature.inputs;
    if (feature.kind === 'extrude') {
      depth = resolve(at.distance_mm, parameters) ?? 0;
      total += profileArea(part, at.profile, parameters) * depth;
    } else if (feature.kind === 'hole') {
      const d = resolve(at.diameter_mm, parameters) ?? 0;
      const count = Array.isArray(at.at) ? at.at.length : 1;
      total -= count * Math.PI * (d / 2) ** 2 * depth;
    }
  }
  return Math.round(total * 10) / 10;
}
