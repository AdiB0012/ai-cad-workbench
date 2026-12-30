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

const TOKEN = /\s*(?:(\d+(?:\.\d+)?)\s*(mm|deg)?\b|([A-Za-z_]\w*)|([-+*/^(),]))/y;

/** The functions of an expression, as far as the mocked core's parts use them. An angle is in degrees. */
const RAD = Math.PI / 180;
/** Those of an angle, which give a plain number. */
const OF_ANGLES: Record<string, (deg: number) => number> = { sin: (deg) => Math.sin(deg * RAD), cos: (deg) => Math.cos(deg * RAD), tan: (deg) => Math.tan(deg * RAD) };
const FUNCTIONS: Record<string, (...of: number[]) => number> = { max: Math.max, min: Math.min, sqrt: Math.sqrt, abs: Math.abs, ...OF_ANGLES };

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
      tokens.push(m[3] in FUNCTIONS && /^\s*\(/.test(rest.slice(m[0].length)) ? m[3] : lookup(m[3]));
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
    if (token !== undefined && token in FUNCTIONS) {
      const of: Quantity[] = [];
      do {
        at += 1;
        of.push(sum());
      } while (tokens[at] === ',');
      if (tokens[at++] !== ')') {
        throw new Error('a bracket is not closed');
      }
      return { n: FUNCTIONS[token]!(...of.map((q) => q.n)), unit: token in OF_ANGLES ? '' : of[0]!.unit };
    }
    throw new Error('the expression is incomplete');
  }
  function power(): Quantity {
    const base = atom();
    if (tokens[at] !== '^') {
      return base;
    }
    at += 1;
    return { ...base, n: base.n ** power().n };
  }
  function product(): Quantity {
    let left = power();
    while (tokens[at] === '*' || tokens[at] === '/') {
      const op = tokens[at++];
      const right = power();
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

/** A parameter as the mocked core keeps it: with the project's scale, so that whoever works an expression out has it (F-103). */
type Kept = ParameterView & { one_to?: number };

const scaleOf = (parameters: Kept[]): number => parameters.find((p) => p.one_to !== undefined)?.one_to ?? 1;

/** Each parameter's value, or why it has none. `scale` is one that every project has. */
function quantities(parameters: ParameterView[], oneTo = scaleOf(parameters)): Map<string, Quantity | Error> {
  const values = new Map<string, Quantity | Error>([['scale', { n: oneTo, unit: '' }]]);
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

const written = ({ n, unit }: Quantity): string => `${n.toFixed(2)}${unit ? ` ${unit}` : ''}`;

/** The names in `expression`, functions and units left out. */
const uses = (expression: string): string[] => (expression.match(/[A-Za-z_]\w*/g) ?? []).filter((name) => !(name in FUNCTIONS) && name !== 'mm' && name !== 'deg');

/** The parameters that follow the project's scale, through others too (F-103). */
export function followers(parameters: ParameterView[]): Set<string> {
  const found = new Set(['scale']);
  for (let before = 0; before !== found.size; ) {
    before = found.size;
    for (const p of parameters) if (uses(p.expression).some((name) => found.has(name))) found.add(p.name);
  }
  found.delete('scale');
  return found;
}

/** The vehicle's own measures, which the core proposes to tie to the scale. */
const OWN_MEASURES = ['wheelbase', 'track', 'track_width', 'front_track', 'rear_track', 'track_front', 'track_rear', 'car_width', 'ride_height', 'ground_clearance'];

/** What a hole or a wall hangs on by its name. The core looks at what uses the parameter. */
const KEEPS_ITS_SIZE = /wall|hole|bolt|screw|shaft|bore/;

/** The parameters, each evaluated again from the expressions, in a project at 1 to `oneTo`. */
export function evaluated(parameters: ParameterView[], oneTo = scaleOf(parameters)): ParameterView[] {
  const [values, following] = [quantities(parameters, oneTo), followers(parameters)];
  return parameters.map((kept: Kept) => {
    const { full_size: _size, to_scale: _follows, one_to: _was, ...rest } = kept;
    const p: Kept = oneTo === 1 ? rest : { ...rest, one_to: oneTo };
    const q = values.get(p.name);
    if (!q || q instanceof Error) {
      return { ...p, value: null, error: q?.message ?? 'does not evaluate' };
    }
    const long = q.unit === 'mm';
    const free = long && uses(p.expression).length === 0 && !KEEPS_ITS_SIZE.test(p.name);
    const to_scale = following.has(p.name) ? 'follows' : !free ? undefined : OWN_MEASURES.includes(p.name) ? 'proposed' : 'can';
    return {
      ...p,
      value: written(q),
      error: null,
      ...(long && oneTo !== 1 && { full_size: written({ ...q, n: q.n * oneTo }) }),
      ...(to_scale && { to_scale }),
    } as ParameterView;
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

/** `part` with the number in place of each input that is one expression, for who reads a feature's own sizes. */
export function settled(part: PartView, parameters: ParameterView[]): PartView {
  const number = (value: InputValue) => resolve(value, parameters) ?? value;
  const features = part.features.map((feature) => {
    if (namesIn(Object.values(feature.inputs)).length === 0) return feature;
    return { ...feature, inputs: Object.fromEntries(Object.entries(feature.inputs).map(([field, value]) => [field, number(value)])) };
  });
  return { ...part, features };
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

/** The first shape of a sketch: the box around it, its middle and its area, in mm and mm². */
interface Outline {
  size: [number, number];
  centre: [number, number];
  area: number;
}

/** A line or an arc of a sketch, with the points it runs through. */
type Drawn = Record<string, Record<string, InputValue>>;

/** The box around an outline of lines and arcs. */
function around(entities: Drawn[], parameters: ParameterView[]): Outline | null {
  const points = entities.flatMap(({ line, arc }) => Object.values(line ?? arc ?? {}));
  const along = [0, 1].map((axis) => points.map((point) => resolve((point as InputValue[])[axis], parameters) ?? NaN));
  const [low, high] = [Math.min, Math.max].map((end) => along.map((values) => end(...values)) as [number, number]) as [[number, number], [number, number]];
  const [w, h] = [high[0] - low[0], high[1] - low[1]];
  return w > 0 && h > 0 ? { size: [w, h], centre: [(low[0] + high[0]) / 2, (low[1] + high[1]) / 2], area: w * h } : null;
}

/** The first shape in a sketch's `entities`, or `null` when it is none the mocked core draws, or a size of it is missing. */
export function outlineOf(entities: InputValue | undefined, parameters: ParameterView[]): Outline | null {
  const first = (Array.isArray(entities) ? entities[0] : undefined) as Record<string, Record<string, InputValue>> | undefined;
  const { rect, circle, slot, polygon, wing, drawing } = first ?? {};
  const shape = rect ?? circle ?? slot ?? polygon ?? wing ?? drawing;
  if (!shape) {
    return first?.line || first?.arc ? around(entities as Drawn[], parameters) : null;
  }
  const of = (field: string) => resolve(shape[field], parameters);
  const at = (field: string): [number, number] => {
    const [x, y] = Array.isArray(shape[field]) ? shape[field] : [];
    return [resolve(x, parameters) ?? 0, resolve(y, parameters) ?? 0];
  };
  const centre = at('centre_mm');
  const made = (w: number | null, h: number | null, area: (w: number, h: number) => number): Outline | null =>
    w === null || h === null || w <= 0 || h <= 0 ? null : { size: [w, h], centre, area: area(w, h) };
  if (rect) {
    const r = of('corner_radius_mm') ?? 0;
    return made(of('length_mm'), of('width_mm'), (w, h) => w * h - (4 - Math.PI) * r * r);
  }
  if (slot?.from_mm) {
    // From point to point: the box lies square, whichever way the slot runs.
    const [from, to] = [at('from_mm'), at('to_mm')];
    const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
    const across = of('width_mm');
    const run = Math.hypot(dx, dy);
    const around = across === null || run === 0 ? null : made(Math.abs(dx) + across, Math.abs(dy) + across, () => run * across + Math.PI * (across / 2) ** 2);
    return around && { ...around, centre: [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2] };
  }
  if (slot) {
    const between = of('between_centres_mm');
    const across = of('width_mm');
    return made(between === null || across === null ? null : between + across, across, (w, h) => (w - h) * h + Math.PI * (h / 2) ** 2);
  }
  if (polygon) {
    const sides = of('sides') ?? 0;
    const flats = of('across_flats_mm');
    const corners = flats === null ? of('across_corners_mm') : flats / Math.cos(Math.PI / sides);
    return sides < 3 ? null : made(corners, corners, (d) => (sides / 2) * (d / 2) ** 2 * Math.sin((2 * Math.PI) / sides));
  }
  if (wing) {
    // About the box and the area of a profile that is not turned.
    const [chord, thick] = [of('chord_mm'), Number(String(wing.naca).slice(2)) / 100];
    const nose = at('leading_edge_mm');
    const drawn = chord === null ? null : made(chord, chord * thick, (w, h) => 0.7 * w * h);
    return drawn && { ...drawn, centre: [nose[0] + drawn.size[0] / 2, nose[1]] };
  }
  if (drawing) {
    // The box round its outlines, which fill about half of it.
    const [wide, high] = drawing.size as [number, number];
    const width = of('width_mm');
    return made(width, width === null ? null : (width * high) / wide, (w, h) => 0.5 * w * h);
  }
  const d = of('d_mm');
  return made(d, d, () => Math.PI * ((d ?? 0) / 2) ** 2);
}

/** The largest radius the mocked kernel rounds an edge with: half the short side of the motor mount's plate. */
export const MAX_FILLET_MM = 20;

/**
 * An input that cannot build, as `[feature, field, message, code]`. The code
 * tells a value that can be none, such as 0 mm, from one the kernel fails on.
 */
export type BrokenInput = [feature: string, field: string, message: string, code: 'INVALID_INPUT' | 'KERNEL_FAILED'];

/** The first input of `part` that cannot build, or `null` when every one can. */
export function brokenInput(part: PartView, parameters: ParameterView[]): BrokenInput | null {
  for (const feature of part.features) {
    if (feature.suppressed) {
      continue;
    }
    for (const [field, value] of Object.entries(feature.inputs)) {
      if (field.endsWith('_mm') && Array.isArray(value)) {
        // A point's X and Y can be zero or less.
        const bad = value.findIndex((v) => resolve(v, parameters) === null);
        if (bad >= 0) {
          return [feature.id, `${field}[${bad}]`, `${field}[${bad}] does not evaluate`, 'INVALID_INPUT'];
        }
        continue;
      }
      // A word such as `through` is the tool's to check, not a number.
      if (field.endsWith('_mm') && typeof value !== 'string') {
        const n = resolve(value, parameters);
        if (n === null) {
          return [feature.id, field, `${field} does not evaluate`, 'INVALID_INPUT'];
        }
        // A component may stand on either side of its face.
        if (n <= 0 && field !== 'offset_mm') {
          return [feature.id, field, `${field} must be more than 0 mm, not ${n} mm`, 'INVALID_INPUT'];
        }
        if (feature.kind === 'fillet' && field === 'radius_mm' && n > MAX_FILLET_MM) {
          return [feature.id, field, `the kernel could not round the edges with ${n} mm; try a smaller radius`, 'KERNEL_FAILED'];
        }
      }
    }
  }
  return null;
}

/** The mocked volume of `part` in mm³: extrusions add or cut, holes cut through the first one. */
export function volume(part: PartView, parameters: ParameterView[]): number {
  let total = 0;
  let depth = 0;
  for (const feature of part.features) {
    if (feature.suppressed) {
      continue;
    }
    const at = feature.inputs;
    if (feature.kind === 'extrude') {
      const area = outlineOf(part.features.find((f) => f.id === at.profile)?.inputs.entities, parameters)?.area ?? 0;
      if (at.operation === 'cut') {
        total -= area * (at.distance_mm === 'through' ? depth : (resolve(at.distance_mm, parameters) ?? 0));
      } else {
        const own = resolve(at.distance_mm, parameters) ?? 0;
        depth ||= own;
        total += area * own;
      }
    } else if (feature.kind === 'hole') {
      const d = resolve(at.diameter_mm, parameters) ?? 0;
      const count = Array.isArray(at.at) ? at.at.length : 1;
      total -= count * Math.PI * (d / 2) ** 2 * depth;
    }
  }
  return Math.round(total * 10) / 10;
}
