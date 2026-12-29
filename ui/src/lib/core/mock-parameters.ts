// Named sizes for the mocked core (F-102, F-107): which numbers of a feature
// can become a parameter, what uses each parameter, and the three tools that
// make, rename and delete one. The rules are the core's
// (crates/acw-tools/src/parameter.rs), cut to what the mocked projects hold.
import { type MockLayout, NO_LAYOUT } from './mock-assembly';
import { type MockStart, renamedRules, rulesUsing } from './mock-layouts';
import { evaluated, namesIn, valueOf } from './mock-model';
import type { EditResult, FeatureView, InputValue, ParameterView, PartView, Size, Users } from './types';

/** The part of the mocked model these tools read and change. */
interface Sized {
  parts: PartView[];
  parameters: ParameterView[];
  /** The skeleton and the places of the parts, whose positions use parameters too (F-117). */
  layout?: MockLayout;
  /** The layout it started from, whose rules measure parameters (F-413). */
  start?: MockStart | null;
}

type Made<M> = { model: M; result: EditResult } | { model: null; result: EditResult };
type Refuse = (tool: string, code: string, message: string, where: { part?: string; feature?: string; field?: string }) => { model: null; result: EditResult };

/** The number at a place of a feature's inputs. */
interface Found {
  path: string;
  field: string;
  axis: Size['axis'];
  n: number;
  unit: '' | ' mm' | ' deg';
  set: (value: InputValue) => void;
}

function collect(value: InputValue, path: string, out: Found[]): void {
  if (Array.isArray(value)) {
    for (const item of value) {
      const id = typeof item === 'object' && item !== null && !Array.isArray(item) ? (item as { id?: InputValue }).id : undefined;
      if (typeof id === 'string') collect(item, `${path}[${id}]`, out);
    }
    return;
  }
  if (typeof value !== 'object' || value === null) return;
  const group = value as { [key: string]: InputValue };
  for (const [key, item] of Object.entries(group)) {
    const at = path === '' ? key : `${path}.${key}`;
    const unit = key.endsWith('_mm') ? ' mm' : key.endsWith('_deg') ? ' deg' : key === 'count' || key === 'sides' ? '' : null;
    if (unit === null) {
      if (item !== undefined) collect(item, at, out);
    } else if (typeof item === 'number' && item !== 0) {
      out.push({ path: at, field: key, axis: null, n: item, unit, set: (v) => (group[key] = v) });
    } else if (Array.isArray(item) && item.length === 2) {
      for (const [i, n] of item.entries()) {
        if (typeof n !== 'number' || n === 0) continue;
        out.push({ path: `${at}[${i}]`, field: key, axis: i === 0 ? 'x' : 'y', n, unit, set: (v) => (item[i] = v) });
      }
    }
  }
}

/** The numbers of a feature, those in line with one another together. */
function lines(inputs: Record<string, InputValue>): Found[][] {
  const found: Found[] = [];
  collect(inputs, '', found);
  const out: Found[][] = [];
  for (const number of found) {
    const line = out.find(
      ([first]) =>
        first!.unit === number.unit &&
        first!.axis === number.axis &&
        (number.axis === null ? first!.field === number.field && first!.n === number.n : Math.abs(first!.n) === Math.abs(number.n)),
    );
    if (line) line.push(number);
    else out.push([number]);
  }
  return out;
}

function sizeOf(line: Found[]): Size {
  const first = line[0]!;
  const centred = line.some((f) => f.n === -first.n);
  return {
    field: first.path,
    value: `${centred ? 2 * Math.abs(first.n) : first.n}${first.unit}`,
    axis: first.axis,
    centred,
    places: line.length,
  };
}

/** The sizes of a feature that can become a parameter. */
export function mockSizes(feature: Pick<FeatureView, 'inputs' | 'settable'>): Size[] {
  return feature.settable ? lines(structuredClone(feature.inputs)).map(sizeOf) : [];
}

export const NO_USERS: Users = { features: [], parameters: [], elements: [], interfaces: [], places: [], joints: [], rules: [], slots: [] };

/** The names in a parameter's expression. */
const namesOf = (p: ParameterView) => namesIn({ expr: p.expression });

/** The features that use a parameter, each with the names it uses. */
const usingFeatures = (parts: PartView[]) =>
  parts.flatMap((p) => p.features.map((f) => ({ at: `${p.id}/${f.id}`, names: namesIn(f.inputs) }))).filter(({ names }) => names.length > 0);

/** What uses parameter `name` itself. */
function usersOf(name: string, { parts, parameters, layout = NO_LAYOUT, start }: Sized, features = usingFeatures(parts)): Users {
  const using = (all: Record<string, { input: InputValue }>) =>
    Object.keys(all).filter((id) => namesIn(all[id]!.input).includes(name)).sort();
  return {
    features: features.filter(({ names }) => names.includes(name)).map(({ at }) => at),
    parameters: parameters.filter((p) => namesOf(p).includes(name)).map((p) => p.name),
    elements: using(layout.skeleton),
    interfaces: using(layout.interfaces ?? {}),
    places: using(layout.places),
    joints: using(layout.joints ?? {}),
    rules: rulesUsing(start, name),
    slots: (start?.slots ?? []).filter((slot) => namesIn(slot.input).includes(name)).map((slot) => slot.id),
  };
}

/** The model with each feature's sizes and each parameter's users, as the core's slices carry them. */
export function withSizes(model: Sized): Pick<Sized, 'parts' | 'parameters'> {
  const features = usingFeatures(model.parts);
  return {
    parts: model.parts.map((p) => ({ ...p, features: p.features.map((f) => ({ ...f, sizes: mockSizes(f) })) })),
    parameters: model.parameters.map((p) => ({ ...p, used_by: usersOf(p.name, model, features) })),
  };
}

function done(measure: Record<string, unknown>, affected: string[] = []): EditResult {
  return { ok: true, measure, warnings: [], affected, rebuilt: [], moves: [], error: null };
}

/** Why `name` is not free for a parameter, or `null`. */
function notFree(name: string, parameters: ParameterView[]): string | null {
  if (!/^[a-z][a-z0-9_]*$/.test(name)) return `"${name}" is no name: lower case letters, digits and _`;
  const taken = parameters.find((p) => p.name === name);
  return taken ? `there is a parameter "${name}" already: ${taken.expression}` : null;
}

export function makeParameter<M extends Sized & { brought?: { one_to: number } }>(args: Record<string, unknown>, model: M, refuse: Refuse): Made<M> {
  const tool = 'make_parameter';
  const [part, id, field, name] = [args.part, args.id, args.field, args.name].map(String) as [string, string, string, string];
  const feature = model.parts.find((p) => p.id === part)?.features.find((f) => f.id === id);
  if (!feature) return refuse(tool, 'INVALID_INPUT', `part "${part}" has no feature "${id}"`, { part, field: 'id' });
  const why = notFree(name, model.parameters);
  if (why) return refuse(tool, 'INVALID_INPUT', why, { field: 'name' });
  const inputs = structuredClone(feature.inputs);
  const line = lines(inputs).find((l) => l.some((f) => f.path === field));
  if (!line) return refuse(tool, 'INVALID_INPUT', `${id} has no number of its own at ${field}`, { part, feature: id, field: 'field' });
  const { value, centred } = sizeOf(line);
  for (const number of line) number.set({ expr: centred ? `${number.n < 0 ? '-' : ''}${name} / 2` : name });
  const parameters = evaluated([...model.parameters, { name, expression: value, value: null, error: null, used_by: NO_USERS }], model.brought?.one_to);
  const parts = model.parts.map((p) =>
    p.id === part ? { ...p, features: p.features.map((f) => (f.id === id ? { ...f, inputs } : f)) } : p,
  );
  const { n, unit } = valueOf(name, parameters) ?? { n: 0, unit: '1' };
  const measure = { value_resolved: n, unit, used_by: [`${part}/${id}`], fields: line.map((f) => f.path) };
  return { model: { ...model, parts, parameters }, result: done(measure, [part]) };
}

/** Every expression in `value` with `from` as `to`. */
function renamed(value: InputValue, from: string, to: string): InputValue {
  if (Array.isArray(value)) return value.map((v) => renamed(v, from, to));
  if (typeof value !== 'object' || value === null) return value;
  if (typeof value.expr === 'string') return { expr: value.expr.replace(new RegExp(`\\b${from}\\b`, 'g'), to) };
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, renamed(v as InputValue, from, to)]));
}

function renamedInputs<T extends { input: Record<string, InputValue> }>(all: Record<string, T>, from: string, to: string): Record<string, T> {
  return Object.fromEntries(Object.entries(all).map(([id, item]) => [id, { ...item, input: renamed(item.input, from, to) }])) as Record<string, T>;
}

export function renameParameter<M extends Sized>(args: Record<string, unknown>, model: M, refuse: Refuse): Made<M> {
  const tool = 'rename_parameter';
  const [name, to] = [String(args.name), String(args.to)];
  if (!model.parameters.some((p) => p.name === name)) {
    return refuse(tool, 'INVALID_INPUT', `there is no parameter "${name}"`, { field: 'name' });
  }
  const why = notFree(to, model.parameters);
  if (why) return refuse(tool, 'INVALID_INPUT', why, { field: 'to' });
  const used = usersOf(name, model);
  const parameters = model.parameters.map((p) => ({
    ...p,
    name: p.name === name ? to : p.name,
    expression: (renamed({ expr: p.expression }, name, to) as { expr: string }).expr,
  }));
  const parts = model.parts.map((p) => ({
    ...p,
    features: p.features.map((f) => ({ ...f, inputs: renamed(f.inputs, name, to) as Record<string, InputValue> })),
  }));
  const layout = model.layout && {
    ...model.layout,
    skeleton: renamedInputs(model.layout.skeleton, name, to),
    interfaces: renamedInputs(model.layout.interfaces ?? {}, name, to),
    places: renamedInputs(model.layout.places, name, to),
    ...(model.layout.joints && { joints: renamedInputs(model.layout.joints, name, to) }),
  };
  const start = model.start && {
    ...renamedRules(model.start, name, to),
    slots: model.start.slots.map((slot) => ({ ...slot, input: renamed(slot.input, name, to) as Record<string, InputValue> })),
  };
  const affected = [...new Set(used.features.map((f) => f.split('/')[0]!))];
  return { model: { ...model, parts, parameters, ...(layout && { layout }), ...(start && { start }) }, result: done({ name: to, was: name, used_by: used.features }, affected) };
}

export function deleteParameter<M extends Sized>(args: Record<string, unknown>, model: M, refuse: Refuse): Made<M> {
  const tool = 'delete_parameter';
  const name = String(args.name);
  const gone = model.parameters.find((p) => p.name === name);
  if (!gone) return refuse(tool, 'INVALID_INPUT', `there is no parameter "${name}"`, { field: 'name' });
  const { features, parameters, elements, interfaces, places, joints, rules, slots } = usersOf(name, model);
  const users = [
    ...features,
    ...parameters.map((p) => `the parameter ${p}`),
    ...elements.map((e) => `the skeleton's ${e}`),
    ...interfaces.map((i) => `the interface ${i}`),
    ...places.map((p) => `the place ${p}`),
    ...joints.map((j) => `the moving joint ${j}`),
    ...rules.map((r) => `the layout's rule ${r}`),
    ...slots.map((s) => `the layout's slot ${s}`),
  ];
  if (users.length > 0) {
    const then = slots.length > 0 ? 'a slot always follows its layout, so the parameter stays' : 'give them a value of their own first';
    return refuse(tool, 'INVALID_INPUT', `${name} is in use by ${users.join(', ')}; ${then}`, { field: 'name' });
  }
  return { model: { ...model, parameters: model.parameters.filter((p) => p !== gone) }, result: done({ name, value: gone.expression }) };
}
