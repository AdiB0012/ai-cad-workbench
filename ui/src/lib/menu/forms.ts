// The right-click menu's tools for a selection, and the short form each asks
// for its values with (F-120; docs/architecture.md, "Right-click menu"). Both
// come from the tool's input schema: the selection fills the field that takes
// references, and the form asks for the rest. The form invents no numbers.
// The Design tool bar's forms are the same ones, but they open without a
// selection and ask for the picks too (F-902; "Design tool bar" there).
import type { ComponentView, FeatureView, InputValue, MenuTool, PartMesh, PartView, PlaceView, Selected } from '../core/types';
import { quantityValue } from '../edit/fields';
import { deciding, fieldKind, fieldsWithin, holds, namesField, pickKind, rulesOf, wayWith, type FieldKind, type Schema } from './schema';

/** A face or an edge by name, as tools take it (Appendix B, 5). */
export type Reference = Exclude<NonNullable<Selected['reference']>, { feature: string }>;

/** What a menu's tools work on: the selected faces and edges, all of one part. */
export interface Target {
  part: string;
  /** The body the references lie on, or `null` when they lie on several or on a standard part. */
  body: string | null;
  references: Reference[];
}

/** The body a part's features build when they name none (Appendix B, 4). */
const MAIN_BODY = 'main';

function namesOf(reference: Reference): string[] {
  return 'face' in reference ? [reference.face] : [...reference.edge];
}

/**
 * The selected faces and edges, when they are all the selection holds and
 * lie on one part. No tool takes a whole part or all that a feature made
 * for one of them, so a selection that holds such a thing gives none.
 */
export function targetOf(selection: Selected[], meshes: PartMesh[]): Target | null {
  const part = selection[0]?.part;
  const references = selection.flatMap((s) => (s.part === part && s.reference && !('feature' in s.reference) ? [s.reference] : []));
  if (part === undefined || references.length !== selection.length) {
    return null;
  }
  const bodies = meshes.find((m) => m.part === part)?.bodies ?? [];
  const carrying = bodies.filter((body) => {
    // A standard part is no body, so no tool changes it (Appendix B, 4.3).
    if (body.standard_part) return false;
    const names = new Set(body.faces.flat());
    return references.every((reference) => namesOf(reference).every((name) => names.has(name)));
  });
  // A part that waits for its rebuild may show no bodies: its main one then.
  const found = bodies.length === 0 ? [MAIN_BODY] : carrying.map((body) => body.body);
  return { part, body: found.includes(MAIN_BODY) ? MAIN_BODY : (found[0] ?? null), references };
}

/** The value a field takes for the whole selection, or `undefined` when it does not take it. */
function valueFor(name: string, schema: Schema, references: Reference[]): InputValue | undefined {
  const [only, ...others] = references;
  if (!only) {
    return undefined;
  }
  // Some tools take a face's bare name, as naming a face does.
  if (name === 'face' && others.length === 0 && 'face' in only && only.expect === undefined && holds(schema, only.face)) {
    return only.face;
  }
  if (!namesField(schema, ['face', 'edge'])) {
    return undefined;
  }
  const ways: InputValue[] = [references, references.map((r, i) => ('edge' in r ? { id: `e${i + 1}`, ...r } : r))];
  return [...ways, ...(others.length === 0 ? [only] : [])].find((way) => holds(schema, way));
}

/** Whether `tool` takes every reference of `target` in its field `refs`, as `measure` does. */
export function takesReferences(tool: MenuTool | undefined, target: Target | null): boolean {
  const field = tool ? fieldsOf(tool.input).refs : undefined;
  return target !== null && field !== undefined && valueFor('refs', field, target.references) !== undefined;
}

/** A field the form asks for. One inside a group or beside a pick has its path, such as `linear.count`. */
export interface AskedField {
  name: string;
  kind: FieldKind;
}

/** A tool with the selection filled in, and what its form asks for. */
export interface ToolForm {
  tool: MenuTool;
  target: Target;
  /** The field the selection filled in, or `null` in the tool bar's forms, which ask for their picks. */
  field: string | null;
  value: InputValue | null;
  asks: AskedField[];
  /** What the form needs beside the schema's own `required`: the fields of the group it asks for. */
  needs: string[];
}

/** Fields the form fills in itself: where the feature goes, its id and its reason. */
const OWN_FIELDS = ['part', 'body', 'id', 'intent'];

function fieldsOf(schema: Schema): Record<string, Schema> {
  return (schema.properties ?? {}) as Record<string, Schema>;
}

/** Every field some input needs: the schema's own `required`, and what each branch of its rules adds. */
function everNeeded(schema: Schema): string[] {
  const branches = ((schema.allOf ?? []) as Schema[]).flatMap((rule) => [rule.then, rule.else]);
  return [schema, ...branches].flatMap((s) => ((s as Schema | undefined)?.required ?? []) as string[]);
}

/** Whether the choice `name` is one of `deciding`, so it goes before the fields that follow from it. A number, such as a cut's distance, stays where it is. */
function decides(deciding: string[], name: string, kind: FieldKind): boolean {
  return kind.kind === 'choice' && deciding.includes(name);
}

/** Whether a field says where on the face the feature goes. */
function isPlace(kind: FieldKind): boolean {
  return kind.kind === 'position' || kind.kind === 'point';
}

/**
 * A tool whose schema alone makes no right form: `place_part` without `on`
 * takes the part out of its place, and no short form asks for a place on
 * the skeleton.
 */
const NOT_BY_SCHEMA = ['place_part'];

/**
 * The fields of the tool bar's form in the order people think of them, where
 * the schema's own order would mix them up. What the list lacks is left out:
 * a gear starts the body or joins it, which the tool sees by itself, and a
 * pair gets its play from the distance and not from thinner teeth (F-410).
 */
const IN_ORDER: Record<string, string[]> = {
  add_gear: ['on', 'diametral_pitch', 'module_mm', 'teeth', 'width_mm', 'bought', 'bore', 'offset_mm', 'turn_deg', 'reverse', 'pressure_angle_deg', 'at_mm'],
};

/** Fields made of several that the tool bar's form asks for one by one, all of them or none: a gear may have no bore. */
const IN_PARTS: Record<string, string[]> = { add_gear: ['bore'] };

/**
 * The form for `tool` on the selection, or `null` when the menu does not
 * offer it: it takes no such selection, or it needs a value that a short
 * form cannot ask for, such as a sketch's entities.
 */
export function formFor(tool: MenuTool, target: Target): ToolForm | null {
  const schema = tool.input;
  const fields = fieldsOf(schema);
  if (NOT_BY_SCHEMA.includes(tool.name) || tool.effect !== 'propose' || !('part' in fields) || ('body' in fields && target.body === null)) {
    return null;
  }
  // A standard part is not printed, so the part cannot lie on it (F-401, F-506).
  if (tool.name === 'set_orientation' && target.body === null) {
    return null;
  }
  // Alternatives between whole sets of fields are more than a short form.
  if ('oneOf' in schema || 'anyOf' in schema) {
    return null;
  }
  const needed = everNeeded(schema);
  const rank = (name: string) => (needed.includes(name) ? needed.indexOf(name) : needed.length);
  const others = Object.keys(fields)
    .filter((name) => !OWN_FIELDS.includes(name))
    .sort((a, b) => rank(a) - rank(b));
  const field = others.find((name) => valueFor(name, fields[name]!, target.references) !== undefined);
  if (field === undefined) {
    return null;
  }
  const asks: AskedField[] = [];
  for (const name of others.filter((name) => name !== field)) {
    const kind = fieldKind(name, fields[name]!);
    if (kind?.kind === 'choice' && name === 'operation' && 'body' in fields) {
      // The selection lies on a body, so the feature makes no new one (Appendix B, 6, rule 4).
      kind.options = kind.options.filter((word) => word !== 'new');
    }
    if (kind) {
      asks.push({ name, kind });
    } else if (needed.includes(name)) {
      return null;
    }
  }
  // What decides the other fields comes first, and a position last.
  const first = deciding(schema);
  const place = ({ name, kind }: AskedField) => (decides(first, name, kind) ? 0 : isPlace(kind) ? 2 : 1);
  asks.sort((a, b) => place(a) - place(b));
  return { tool, target, field, value: valueFor(field, fields[field]!, target.references)!, asks, needs: [] };
}

/** The word of a base axis or plane that stands for the edge or face picked in the view. */
export const PICKED = 'picked';

/** The body a feature added after `features` works on: the main one, or the one that is left. `null` while there is none. */
export function bodyAfter(features: FeatureView[]): string | null {
  const bodies = new Set<string>();
  for (const { kind, suppressed, inputs } of features) {
    if (suppressed) continue;
    if (kind === 'boolean') bodies.delete(String(inputs.tool));
    else if (inputs.operation === 'new') bodies.add(String(inputs.body ?? MAIN_BODY));
  }
  return bodies.has(MAIN_BODY) ? MAIN_BODY : ([...bodies][0] ?? null);
}

/** What the tool bar's form works on: `part`, with the selection when it is faces and edges of one of its bodies. */
export function targetIn(part: PartView, selection: Selected[], meshes: PartMesh[]): Target {
  const picked = targetOf(selection, meshes);
  return picked?.part === part.id && picked.body !== null
    ? picked
    : { part: part.id, body: bodyAfter(part.features), references: [] };
}

/** The schema of the field at `path`, such as `linear.count`. */
function schemaAt(schema: Schema, path: string): Schema {
  return path.split('.').reduce((at, name) => fieldsWithin(at)[name] ?? {}, schema);
}

/** The value the picked faces or edges give the field at `path`, or `undefined` when it does not take them. */
function pickedFor(form: ToolForm, path: string): InputValue | undefined {
  return valueFor(path.split('.').at(-1)!, schemaAt(form.tool.input, path), form.target.references);
}

/** Whether what is picked in the view fills the field `name` of `form`. */
export function takesPick(form: ToolForm, name: string): boolean {
  return pickedFor(form, name) !== undefined;
}

/**
 * The form of the tool bar for `tool`, whatever is picked: a field that
 * takes faces or edges asks for them, and a pick made while the form is open
 * fills it. `group` is the group to ask for where the tool takes one of
 * several, such as a pattern's `linear`. `null` when the tool needs a value
 * that a form cannot ask for.
 */
export function barForm(tool: MenuTool, target: Target, group: string | null = null): ToolForm | null {
  const asks: AskedField[] = [];
  const needs: string[] = [];
  const ask = (schema: Schema, within: string): boolean => {
    const fields = fieldsOf(schema);
    const required = everNeeded(schema);
    // The groups the tool chooses from: the form asks for one of them. It may be a value alone, such as a gear's module.
    const groups = ((schema.oneOf ?? []) as Schema[]).flatMap((way) => (way.required ?? []) as string[]);
    const listed = (within === '' && IN_ORDER[tool.name]) || [...new Set([...required, ...Object.keys(fields)])];
    const names = listed.filter((name) => name in fields && !(within === '' && OWN_FIELDS.includes(name)));
    return names.every((name) => {
      const path = `${within}${name}`;
      const own = fields[name]!;
      if (groups.includes(name) && name !== group) return true;
      const kind = pickKind(own) ?? fieldKind(name, own);
      if (!kind && (groups.includes(name) || IN_PARTS[tool.name]?.includes(path))) {
        return ask(own, `${path}.`);
      }
      if (!kind) {
        return !required.includes(name);
      }
      if (groups.includes(name) || (within !== '' && required.includes(name) && !IN_PARTS[tool.name]?.includes(within.slice(0, -1)))) needs.push(path);
      if (kind.kind === 'choice' && name === 'operation') {
        // The first body is new, and every feature after it works on that one (Appendix B, 6, rule 4).
        kind.options = kind.options.filter((word) => (word === 'new') === (target.body === null));
      }
      asks.push({ name: path, kind });
      if (kind.kind === 'base') {
        // What the base axis or plane takes beside its word: which way round, or an offset.
        for (const [beside, schemaBeside] of Object.entries(fieldsOf(wayWith(own, kind.key)!))) {
          // A tool with an offset of its own, such as a component's, needs no second one.
          const kindBeside = beside === kind.key || beside in fields ? null : fieldKind(beside, schemaBeside);
          if (kindBeside) asks.push({ name: `${path}.${beside}`, kind: kindBeside });
        }
      }
      return true;
    });
  };
  if (!ask(tool.input, '')) {
    return null;
  }
  // Picks come first, then what decides the other fields, and a position last.
  const first = deciding(tool.input);
  const place = ({ name, kind }: AskedField) =>
    kind.kind === 'pick' ? 0 : decides(first, name, kind) ? 1 : isPlace(kind) ? 3 : 2;
  asks.sort((a, b) => place(a) - place(b));
  return { tool, target, field: null, value: null, asks, needs };
}

/** The order the menu lists its tools in; the others follow by name. */
const ORDER = [
  'add_fillet',
  'add_chamfer',
  'add_hole',
  'add_pin',
  'add_alignment_pin',
  'add_snap_fit',
  'add_joint',
  'apply_interface',
  'add_standard_part',
  'add_component',
  'add_text',
  'add_shell',
  'add_mirror',
  'add_revolve',
  'set_alias',
  'set_orientation',
];

/** Where the menu lists `tool`: the lower, the earlier. */
export function rankOf(tool: string): number {
  return ORDER.includes(tool) ? ORDER.indexOf(tool) : ORDER.length;
}

/** The forms the menu offers for `target`, in the menu's order. */
export function formsFor(tools: MenuTool[], target: Target | null): ToolForm[] {
  const rank = (form: ToolForm) => rankOf(form.tool.name);
  return tools
    .flatMap((tool) => (target && formFor(tool, target)) || [])
    .sort((a, b) => rank(a) - rank(b) || a.tool.name.localeCompare(b.tool.name));
}

/** What the user has typed, by field. Positions are the X and Y of each, one after the other, or the word of a component's points, and a point its own two; `features` and `profiles` the ticked ids. */
export type Values = Record<string, string | boolean | string[]>;

/** The feature types a pattern or a mirror copies from its body (Appendix B, 4.3). It also copies a standard part, which has no body. */
const COPIED = ['extrude', 'revolve', 'loft', 'sweep', 'hole', 'pin', 'alignment_pin', 'dovetail', 'snap_fit', 'split_joint', 'pattern', 'mirror'];

/**
 * The features of `part` that a field naming one offers, by id: the
 * sketches, or what a pattern or a mirror on the form's body copies. Only a
 * pattern copies a text, since nobody reads a mirrored one. A suppressed one
 * makes nothing to use or copy (F-107).
 */
export function choicesOf(kind: 'sketch' | 'sketches' | 'features', form: ToolForm, part: PartView | undefined): string[] {
  const kinds = form.tool.name === 'add_mirror' ? COPIED : [...COPIED, 'text'];
  const copied = (f: FeatureView) =>
    f.kind === 'standard_part' ||
    (kinds.includes(f.kind) && f.inputs.operation !== 'intersect' && (f.inputs.body ?? MAIN_BODY) === form.target.body);
  return (part?.features ?? [])
    .filter((f) => !f.suppressed && (kind === 'features' ? copied(f) : f.kind === 'sketch'))
    .map((f) => f.id);
}

/** The points of a component that a hole can go to (Appendix B, 5.3). */
export interface ComponentPoints {
  /** The word a field of positions holds for them. */
  word: string;
  /** The component's feature in the part, or its place where it stands by itself. */
  feature: string;
  /** The part that stands there by itself, or `null` for a feature of the part. */
  alone: string | null;
  /** Its id in the library. */
  component: InputValue | undefined;
  item: 'mount.holes' | 'shaft' | 'm1' | 'm2';
}

/**
 * The points that a field of positions offers: those of the components in
 * `part`, then those of the ones in `around` that stand by themselves, as the
 * motor does over the plate that is made for it (F-404). A part without a
 * place has nothing around it. The two eyes of a shock hang on two parts, so
 * each is offered by itself. What the library knows a component to lack is
 * left out; the core has the last word, since it goes by the sizes the
 * project keeps (F-402).
 */
export function componentPoints(
  part: PartView | undefined,
  library: ComponentView[],
  around: { parts: PartView[]; places: PlaceView[] } = { parts: [], places: [] },
): ComponentPoints[] {
  if (!part) return [];
  const own = part.features
    .filter((f) => f.kind === 'component' && !f.suppressed)
    .map(({ id, inputs }) => ({ feature: id, alone: null as string | null, component: inputs.component }));
  const stands = around.places.some((p) => p.part === part.id);
  const others = (stands ? around.places : []).flatMap(({ place, part: id }) => {
    const other = around.parts.find((p) => p.id === id);
    // Any feature of the part goes before a place of the same name.
    if (!other?.bought || id === part.id || part.features.some((f) => f.id === place)) return [];
    return [{ feature: place, alone: id, component: other.features[0]?.inputs.component }];
  });
  return [...own, ...others].flatMap((at) => {
    const spec = library.find((component) => component.id === at.component)?.spec;
    const ends = !!spec?.eyes && spec.category !== 'ball_joint';
    const turns = !!spec && !!(spec.shaft ?? spec.boss ?? spec.bore ?? spec.hex ?? spec.bearings ?? (spec.category === 'drive_shaft' && spec.span));
    const has = { 'mount.holes': !spec || !!spec.mount || (!!spec.eyes && !ends), m1: ends, m2: ends, shaft: !spec || turns };
    return (['mount.holes', 'm1', 'm2', 'shaft'] as const).filter((item) => has[item]).map((item) => ({ word: `${at.feature}/${item}`, ...at, item }));
  });
}

/** The kinds of `add_hole` whose size is the screw's. */
const SCREWED = ['clearance', 'heat_insert', 'tapped', 'captive_nut'];

/**
 * The size a hole starts with at the points of a component that are picked:
 * that of the screws which go there, such as `M3`, or '' where they take
 * more than one or none.
 */
export function screwAt({ at, kind }: Values, points: readonly ComponentPoints[], library: readonly ComponentView[]): string {
  const there = SCREWED.includes(String(kind)) ? points.find(({ word, item }) => word === at && item !== 'shaft') : undefined;
  const spec = library.find(({ id }) => id === there?.component)?.spec;
  const threads = new Set(spec?.eyes ? [spec.eyes.thread] : spec?.mount?.holes.map(({ thread }) => thread));
  return threads.size === 1 ? ([...threads][0] ?? '') : '';
}

/** The component's points a field of positions holds, or `null` when it holds typed ones. */
function pointsAt(typed: Values[string] | undefined): { component: string; item: string } | null {
  if (typeof typed !== 'string' || typed === '') return null;
  const cut = typed.indexOf('/');
  return { component: typed.slice(0, cut), item: typed.slice(cut + 1) };
}

/**
 * The face the typed alias stands for now, when that is not the selected
 * one: `set_alias` then moves the name, and with it every feature that uses
 * it. `null` when the name is free.
 */
export function movedFrom(form: ToolForm, values: Values, part: PartView | undefined): string | null {
  const alias = String(values.alias ?? '').trim();
  const face = Object.entries(part?.aliases ?? {}).find(([name]) => name === alias)?.[1];
  return face !== undefined && face !== form.value ? face : null;
}

/** What the feature `tool` adds is called by, such as `fillet`. */
function typeOf(tool: MenuTool): string {
  return tool.name.replace(/^(?:add|apply)_/, '');
}

/** The feature's type with the lowest number no feature of the part uses, such as `fillet_1`. */
export function freeId(tool: MenuTool, features: FeatureView[]): string {
  const used = new Set(features.map((f) => f.id));
  let n = 1;
  while (used.has(`${typeOf(tool)}_${n}`)) n += 1;
  return `${typeOf(tool)}_${n}`;
}

/** The fields `form` always needs: the schema's own, and those of its group. */
function alwaysNeeded(form: ToolForm): string[] {
  return [...((form.tool.input.required ?? []) as string[]), ...form.needs];
}

/**
 * What the form starts with: the feature's id, `reason` as why it exists,
 * the first word of a choice that decides which fields follow, what is
 * picked in the view, and the one thing a field it needs can be, such as
 * the part's only sketch. A point starts at the origin of the face's frame,
 * as a shape does. Every other field starts empty.
 */
export function startValues(form: ToolForm, part: PartView | undefined, reason: string): Values {
  const values: Values = { id: freeId(form.tool, part?.features ?? []), intent: reason };
  const first = deciding(form.tool.input);
  const needed = alwaysNeeded(form);
  const start = (name: string, options: string[]) => (first.includes(name) || (needed.includes(name) && options.length === 1) ? (options[0] ?? '') : '');
  for (const { name, kind } of form.asks) {
    if (kind.kind === 'switch') values[name] = false;
    else if (kind.kind === 'features' || kind.kind === 'sketches') values[name] = [];
    else if (kind.kind === 'position') values[name] = ['', ''];
    else if (kind.kind === 'point') values[name] = ['0', '0'];
    else if (kind.kind === 'choice') values[name] = start(name, kind.options);
    else if (kind.kind === 'sketch') values[name] = start(name, choicesOf('sketch', form, part));
    else if (kind.kind === 'base') values[name] = takesPick(form, name) ? PICKED : '';
    else if (kind.kind !== 'pick') values[name] = '';
  }
  return values;
}

/**
 * `typed` without the sketches, components and features the form no longer offers. The
 * tool bar's form stays open while the model changes, so an undo can take
 * away what was picked. The form then asks again, and never puts another
 * sketch in its place. A redo brings back what was picked.
 */
export function stillOffered(form: ToolForm, part: PartView | undefined, typed: Values, points = componentPoints(part, [])): Values {
  const values = { ...typed };
  for (const { name, kind } of form.asks) {
    if (kind.kind === 'position') {
      const at = pointsAt(values[name]);
      if (at && !points.some(({ feature }) => feature === at.component)) values[name] = ['', ''];
    }
    if (kind.kind !== 'sketch' && kind.kind !== 'sketches' && kind.kind !== 'features') continue;
    const value = values[name];
    const offered = choicesOf(kind.kind, form, part);
    if (Array.isArray(value)) values[name] = value.filter((id) => offered.includes(id));
    else if (typeof value === 'string' && !offered.includes(value)) values[name] = '';
  }
  return values;
}

/** The positions a field holds, each its X and Y. */
export function pairsOf(typed: string[]): [string, string][] {
  return typed.flatMap((x, i): [string, string][] => (i % 2 === 0 ? [[x, typed[i + 1] ?? '']] : []));
}

/** A field's value as the tool takes it, or `undefined` while it is empty. */
function given(form: ToolForm, { name, kind }: AskedField, values: Values, parameters: string[]): InputValue | undefined {
  const typed = values[name];
  if (kind.kind === 'pick' || (kind.kind === 'base' && typed === PICKED)) {
    return pickedFor(form, name);
  }
  if (kind.kind === 'base') {
    return typeof typed === 'string' && kind.words.includes(typed) ? { [kind.key]: typed } : undefined;
  }
  // A switch that is off says what leaving it out means.
  if (typed === undefined || typed === false) return undefined;
  if (typed === true) return typed;
  if (Array.isArray(typed)) {
    if (kind.kind === 'sketches') return typed.length > 1 ? typed : undefined;
    if (!isPlace(kind)) return typed.length > 0 ? typed : undefined;
    if (typed.some((text) => text.trim() === '')) return undefined;
    const points = pairsOf(typed).map((at) => at.map((text) => quantityValue(text, parameters)));
    return kind.kind === 'point' ? points[0] : points.map((at_mm, i) => ({ id: `p${i + 1}`, at_mm }));
  }
  if (kind.kind === 'position') {
    return pointsAt(typed) as InputValue | null ?? undefined;
  }
  const text = typed.trim();
  // A word picked while the field still offered it is not sent.
  if (text === '' || (kind.kind === 'choice' && !kind.options.includes(text))) return undefined;
  return kind.kind === 'quantity' ? quantityValue(text, parameters) : text;
}

/** A field of the form as it shows now. */
export interface ShownField extends AskedField {
  required: boolean;
}

/** Whether the field at `name` stands beside a base axis or plane, and what that one is set to takes no such field. */
function besideNothing(form: ToolForm, name: string, values: Values): boolean {
  const cut = name.lastIndexOf('.');
  const kind = form.asks.find((ask) => ask.name === name.slice(0, cut))?.kind;
  if (cut < 0 || kind?.kind !== 'base') {
    return false;
  }
  const base = name.slice(0, cut);
  const way = values[base] === PICKED ? kind.takes : values[base] ? kind.key : null;
  const taken = way === null ? undefined : wayWith(schemaAt(form.tool.input, base), way);
  return taken === undefined || !(name.slice(cut + 1) in fieldsOf(taken));
}

/** The fields the form shows for `values`: the ones the schema's rules take, with the words they take, and which it needs. */
export function shownFields(form: ToolForm, values: Values): ShownField[] {
  const typed = Object.fromEntries(form.asks.map((ask) => [ask.name, given(form, ask, values, [])]));
  const input = Object.fromEntries(Object.entries(typed).filter(([, value]) => value !== undefined));
  // The selection fills its own field, which can refuse another one too.
  if (form.field !== null && form.value !== null) input[form.field] = form.value;
  const { required, refused, words } = rulesOf(form.tool.input, input);
  // One value of a bore asks for those it needs, such as the shaft's diameter.
  for (const path of IN_PARTS[form.tool.name] ?? []) {
    if (!Object.keys(input).some((name) => name.startsWith(`${path}.`))) continue;
    required.push(...((schemaAt(form.tool.input, path).required ?? []) as string[]).map((name) => `${path}.${name}`));
  }
  // A bought gear fits its shaft as it was made (F-410).
  if (form.tool.name === 'add_gear' && input.bought === true) refused.push('bore.fit');
  const taken = ({ name, kind }: AskedField): FieldKind =>
    kind.kind === 'choice' && words[name] ? { ...kind, options: kind.options.filter((word) => words[name]!.includes(word)) } : kind;
  return form.asks
    .filter(({ name }) => !refused.includes(name) && !besideNothing(form, name, values))
    .map((ask) => ({ ...ask, kind: taken(ask), required: required.includes(ask.name) || form.needs.includes(ask.name) }));
}

/**
 * Whether the extrusion the form asks for would cut away from the part: a
 * sketch on a face looks out of it, so a cut has to run the other way.
 */
export function cutsAway(values: Values, part: PartView | undefined): boolean {
  const on = part?.features.find((f) => f.id === values.profile)?.inputs.on;
  const onFace = typeof on === 'object' && on !== null && 'face' in on;
  return onFace && values.operation === 'cut' && (values.direction === '' || values.direction === 'normal');
}

/** `input` with `value` at `path`, such as `linear.count`. A group or a pick on the way is copied, never changed. */
function withValue(input: Record<string, InputValue>, path: string, value: InputValue): Record<string, InputValue> {
  const [name, ...rest] = path.split('.') as [string, ...string[]];
  const inner = (input[name] ?? {}) as Record<string, InputValue>;
  return { ...input, [name]: rest.length === 0 ? value : withValue(inner, rest.join('.'), value) };
}

/**
 * The call the form makes: the tool's input, with `parameters` the names an
 * expression may use. It is the input the AI would send for the same
 * feature (F-902, AC-23). `null` while a field it needs is empty.
 */
export function inputOf(form: ToolForm, values: Values, parameters: string[]): Record<string, InputValue> | null {
  const { tool, target } = form;
  const fields = fieldsOf(tool.input);
  let input: Record<string, InputValue> = { part: target.part, ...(form.field === null ? {} : { [form.field]: form.value }) };
  for (const name of ['id', 'intent']) {
    if (!(name in fields)) continue;
    const text = String(values[name] ?? '').trim();
    if (text === '') return null;
    input[name] = text;
  }
  if ('body' in fields && target.body !== null && target.body !== MAIN_BODY) {
    input.body = target.body;
  }
  for (const field of shownFields(form, values)) {
    const value = given(form, field, values, parameters);
    if (value !== undefined) input = withValue(input, field.name, value);
    else if (field.required) return null;
  }
  // A bought gear is a reference, so it joins no body (Appendix B, 4.3).
  if (input.bought === true) delete input.body;
  return input;
}
