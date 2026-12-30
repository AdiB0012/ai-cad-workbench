// The mocked core's ready-made parts (ACW-150): what `find_ready_parts` and
// `add_ready_part` answer, as far as the window can tell. The forms, and the
// calls that make each part, are the core's own, as
// `crates/acw-tools/tests/ready_parts.rs` keeps them; the mocked core puts
// the user's answers and the part's name in. It works no bound out again: a
// field's range and its choices are those the form starts with.
import type { ReadyField, ReadyForm } from '../ready';
import { resolve } from './mock-model';
import recorded from './mock-ready.json';
import type { EditCall, InputValue, ParameterView, PartView, Why } from './types';

/** A form as it starts, with `{name}` for the name of its part, and the calls that make the part. */
interface Recorded {
  form: ReadyForm;
  calls: [tool: string, input: Record<string, unknown>][];
}
const RECORDED = recorded as unknown as Recorded[];

/** What the core's refusal says: the field, the sentence and its reason. */
export interface ReadyRefusal {
  field: string;
  message: string;
  why?: Why;
}

interface Made {
  parts: PartView[];
  parameters: ParameterView[];
}

/** The parts of the project a tyre can go on: those with a wheel's parameters, as large as a tyre can be. */
function wheels({ parts, parameters }: Made): string[] {
  const fits = (id: string, [size, least, most]: readonly [string, number, number]) =>
    parameters.some((p) => {
      const value = p.name === `${id}_${size}` ? Number.parseFloat(p.value ?? '') : Number.NaN;
      return value >= least && value <= most;
    });
  const sizes = [['rim_d', 40, 110], ['width', 16, 60], ['windows', 3, 8]] as const;
  return parts.map((part) => part.id).filter((id) => sizes.every((size) => fits(id, size)));
}

/** The steerings of the project (F-412): each has the arm that its name begins. */
function steerings({ parameters }: Made): string[] {
  return parameters.flatMap(({ name }) => (name.endsWith('_arm') && parameters.some((p) => p.name === `${name.slice(0, -4)}_lock`) ? [name.slice(0, -4)] : []));
}

/** The fields that take their choices from the project, and the name each stands for in the record. */
const FROM_PROJECT: Record<string, { field: string; there: (model: Made) => string[] }> = {
  tyre: { field: 'wheel', there: (model) => wheels(model).reverse() },
  front_upright: { field: 'steering', there: steerings },
};

const round = (mm: number) => String(Math.round(mm * 1000) / 1000);

/** What holds the id of a part or the name of a parameter. A feature keeps its id in every part. */
const NAMING = ['part', 'name', 'value', 'expr'];

/** `value` with the id `from` of a part, and the names of its parameters, as those of `to`. */
function renamed<T>(value: T, from: string, to: string, name: string): T {
  const id = new RegExp(`(?<![a-z0-9_])${from}(?=_|$)`, 'g');
  const swap = (item: unknown, key = ''): unknown => {
    if (typeof item === 'string') return NAMING.includes(key) ? item.replace(id, to).replace('{name}', name) : item;
    if (Array.isArray(item)) return item.map((one) => swap(one));
    if (typeof item !== 'object' || item === null) return item;
    return Object.fromEntries(Object.entries(item).map(([k, one]) => [k, swap(one, k)]));
  };
  return swap(value) as T;
}

/** The form of `ready` with `values` in it, and the calls that make its part, or why the core refuses it. */
function filled(ready: string, values: Record<string, InputValue>, model: Made): Recorded | ReadyRefusal {
  const found = RECORDED.filter((it) => it.form.id === ready);
  if (found.length === 0) return { field: 'ready_part', message: `there is no ready-made "${ready}"` };
  // The last one is for a project that has what the form asks for.
  const of = FROM_PROJECT[ready];
  const there = of?.there(model) ?? [];
  const picked = of && (values[of.field] === undefined ? (there[0] ?? 'none') : String(values[of.field]));
  const { form, calls } = structuredClone(of && picked && there.includes(picked) ? renamed(found.at(-1)!, of.field, picked, '{name}') : found[0]!);
  for (const field of form.fields) {
    if (field.id === of?.field) field.options = [...there, 'none'];
    const value = values[field.id];
    if (value === undefined) {
      if (field.known && !field.options) given(field, model.parameters);
      written(calls, ready, field);
      continue;
    }
    const at = `values.${field.id}`;
    if (field.options) {
      if (!field.options.includes(String(value))) {
        return { field: at, message: `"${String(value)}" is none of them; it takes ${field.options.join(', ')}`, why: { kind: 'not_a_choice', choices: field.options } };
      }
      field.value = String(value);
    } else {
      const [unit, key] = quantity(field);
      const number = resolve(value, model.parameters);
      if (number === null) return { field: at, message: `it takes a number of ${unit}, or an expression as {"expr": "..."}`, why: { kind: 'not_readable' } };
      const [least, most] = (field.range_deg ?? field.range_mm)!;
      if (number < least || number > most) {
        const kind = field.range_deg ? 'angle_out_of_range' : 'out_of_range';
        return { field: at, message: `it takes ${round(least)} ${unit} to ${round(most)} ${unit}, not ${round(number)} ${unit}`, why: { kind, least: round(least), most: round(most) } };
      }
      field.value = typeof value === 'number' ? `${round(value)} ${unit}` : (value as { expr: string }).expr;
      field[key] = number;
    }
    delete field.known;
    delete field.measure_first;
    written(calls, ready, field);
  }
  return { form, calls };
}

/** The unit of a length or an angle, and where its number is. */
function quantity(field: ReadyField) {
  return field.range_deg ? (['deg', 'value_deg'] as const) : (['mm', 'value_mm'] as const);
}

/** What the project gives `field`, in this project. A number stands for what only the recorded one had, such as the height of its rack. */
function given(field: ReadyField, parameters: ParameterView[]): void {
  const [unit, key] = quantity(field);
  const now = resolve({ expr: field.value }, parameters);
  if (now === null) field.value = `${round(field[key]!)} ${unit}`;
  else field[key] = now;
}

/** Puts what `field` holds now into the call that makes its parameter. */
function written(calls: Recorded['calls'], ready: string, field: ReadyField): void {
  const set = calls.find(([tool, input]) => tool === 'set_parameter' && input.name === `${ready}_${field.id}`);
  if (set) set[1].value = field.value;
}

/** The measurement of `find_ready_parts`: every ready-made part, or the form of one. */
export function mockReadyParts({ ready_part, values }: { ready_part?: string; values?: Record<string, InputValue> }, model: Made): Record<string, unknown> | ReadyRefusal {
  if (ready_part === undefined) {
    const ids = [...new Set(RECORDED.map((it) => it.form.id))];
    return { ready_parts: ids.map((id) => ({ id, about: RECORDED.find((it) => it.form.id === id)!.form.about })) };
  }
  const made = filled(ready_part, values ?? {}, model);
  return 'message' in made ? made : { ready_parts: [made.form] };
}

/** The calls `add_ready_part` makes, and what it measures. */
export function mockReadyCalls(
  { ready_part, part, name, values }: { ready_part: string; part: string; name?: string; values?: Record<string, InputValue> },
  called: string,
  model: Made,
): { calls: EditCall[]; measure: Record<string, unknown> } | ReadyRefusal {
  const made = filled(ready_part, values ?? {}, model);
  if ('message' in made) return made;
  const { form, calls } = renamed(made, ready_part, part, called);
  const [create, ...others] = calls;
  // The core names the part only where its id does not say so.
  const first = { tool: create![0], input: { part, ...(name === undefined ? {} : { name }) } };
  return {
    calls: [first, ...others.map(([tool, input]) => ({ tool, input }))],
    measure: {
      parts: form.makes,
      values: Object.fromEntries(form.fields.map((field) => [field.id, field.value])),
      measure_first: form.fields.filter((field) => field.measure_first).map((field) => field.id),
    },
  };
}
