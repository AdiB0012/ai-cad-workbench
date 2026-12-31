import { describe, expect, it } from 'vitest';
import LIBRARY from '../core/mock-components.json';
import MENU_TOOLS from '../core/mock-tools.json';
import type { ComponentView, FeatureView, MenuTool, PartMesh, PartView, PlaceView, Selected } from '../core/types';
import { MOCK_MODELED as MODELED } from '../core/mock-lifecycle';
import { optionName } from './actions';
import { DESIGN_BUTTONS, DESIGN_TOOLS, type Way } from './design-bar';
import {
  barForm,
  bodyAfter,
  choicesOf,
  componentPoints,
  screwAt,
  cutsAway,
  formFor,
  formsFor,
  freeId,
  inputOf,
  movedFrom,
  PICKED,
  shownFields,
  startValues,
  stillOffered,
  takesPick,
  takesReferences,
  targetIn,
  targetOf,
  type Target,
  type Values,
} from './forms';
import { readable } from '../names.svelte';
import { fieldKind, holds, KEYWORDS, pickKind, rulesOf, type Schema } from './schema';

// The tools as the core lists them: `mock-tools.json` is written from the
// registry by a test in crates/acw-tools/tests/catalogue.rs.
const TOOLS = MENU_TOOLS as unknown as MenuTool[];
const tool = (name: string): MenuTool => {
  const found = TOOLS.find((t) => t.name === name);
  if (!found) throw new Error(`no tool ${name}`);
  return found;
};

const library = LIBRARY.components as unknown as ComponentView[];
const MOTOR = 'hobbywing-quicrun-3652sl-g2';
const SERVO = 'hitec-hs-422';

const face = (name: string, part = 'plate'): Selected => ({ part, kind: 'face', reference: { face: name } });
const edge = (a: string, b: string, part = 'plate'): Selected => ({ part, kind: 'edge', reference: { edge: [a, b] } });
const whole: Selected = { part: 'plate', kind: 'part', reference: null };

function mesh(bodies: Record<string, string[]>, standard: Record<string, string[]> = {}): PartMesh {
  const drawn = (shapes: Record<string, string[]>, standard_part: boolean) =>
    Object.entries(shapes).map(([body, names]) => ({
      body,
      handle: body,
      triangles: 12,
      faces: names.map((name) => [name]),
      edges: [],
      standard_part,
    }));
  return { part: 'plate', state: 'ready', error: null, bodies: [...drawn(bodies, false), ...drawn(standard, true)] };
}
const MESHES = [
  mesh(
    { main: ['base.end', 'base.side[a]', 'base.side[b]'], cutter: ['pin.end', 'pin.side[c]'] },
    { axle_bearing: ['axle_bearing[c].outer', 'axle_bearing[c].end'] },
  ),
];
const target = (...selection: Selected[]): Target => {
  const found = targetOf(selection, MESHES);
  if (!found) throw new Error('no target');
  return found;
};
const names = (...selection: Selected[]) => formsFor(TOOLS, targetOf(selection, MESHES)).map((f) => f.tool.name);

function features(...ids: [string, string][]): FeatureView[] {
  return ids.map(([id, kind]) => ({ id, name: readable(id), kind, suppressed: false, inputs: {}, settable: true, sizes: [], gist: null, worked: [], intent: null }));
}
const PART: PartView = {
  id: 'plate',
  name: 'Plate',
  made_for: null,
  lifecycle: MODELED,
  bought: false,
  aliases: { top: 'base.end' },
  features: features(['outline', 'sketch'], ['base', 'extrude'], ['fillet_1', 'fillet']),
  prints: [],
  fits_off: [],
  weight: null,
};

describe('schema', () => {
  it('knows every keyword the tools use', () => {
    const known = new Set<string>([...KEYWORDS.checked, ...KEYWORDS.silent]);
    const walk = (schema: unknown, at: string): void => {
      if (typeof schema !== 'object' || schema === null) return;
      for (const [keyword, value] of Object.entries(schema)) {
        expect(known.has(keyword), `${at}.${keyword}`).toBe(true);
        if (keyword === 'properties') {
          Object.entries(value as object).forEach(([name, own]) => walk(own, `${at}.${name}`));
        } else if (['items', 'not', 'if', 'then', 'else'].includes(keyword)) {
          walk(value, `${at}.${keyword}`);
        } else if (['oneOf', 'anyOf', 'allOf'].includes(keyword)) {
          (value as unknown[]).forEach((one, i) => walk(one, `${at}.${keyword}[${i}]`));
        }
      }
    };
    TOOLS.forEach((t) => walk(t.input, t.name));
  });

  it('says whether a value holds', () => {
    const hole = tool('add_hole').input;
    const input = {
      part: 'plate',
      id: 'hole_1',
      intent: 'Insert for the motor screw',
      on: { face: 'base.end' },
      at: [{ id: 'p1', at_mm: [10, { expr: 'w / 2' }] }],
      kind: 'heat_insert',
      size: 'M3',
    };
    expect(holds(hole, input)).toBe(true);
    // The kind decides: an insert takes its size, a plain hole a diameter.
    expect(holds(hole, { ...input, diameter_mm: 4 })).toBe(false);
    expect(holds(hole, { ...input, depth_mm: 4 })).toBe(false);
    expect(holds(hole, { ...input, kind: 'plain' })).toBe(false);
    const { size: _size, ...plain } = { ...input, kind: 'plain', diameter_mm: 4, depth_mm: 'through' };
    expect(holds(hole, plain)).toBe(true);
    expect(holds(hole, { ...plain, diameter_mm: 0 })).toBe(false);
    expect(holds(hole, { ...plain, extra: 1 })).toBe(false);
    expect(holds(hole, { ...plain, id: 'Hole 1' })).toBe(false);
    expect(holds(hole, { ...plain, intent: 'no' })).toBe(false);
    expect(holds(hole, { ...plain, at: [] })).toBe(false);
    expect(holds(hole, { ...plain, at: { sketch: 'points' } })).toBe(true);
    expect(holds({ minimum: 1, type: 'integer' }, 1.5)).toBe(false);
    expect(holds({ minProperties: 1 }, {})).toBe(false);
    expect(holds({ type: ['string', 'null'] }, null)).toBe(true);
  });

  it('says which fields the rules ask for now', () => {
    const hole = tool('add_hole').input;
    const plain = rulesOf(hole, { kind: 'plain' });
    expect(plain.required).toContain('diameter_mm');
    expect(plain.refused).toEqual(['size']);
    const insert = rulesOf(hole, { kind: 'heat_insert' });
    expect(insert.required).toContain('size');
    expect(insert.refused).toEqual(['diameter_mm', 'depth_mm', 'roof', 'bridge']);
    expect(rulesOf(hole, { kind: 'clearance' }).refused).toEqual(['diameter_mm']);
    expect(rulesOf(hole, { kind: 'clearance' }).words).toEqual({});
    // A length that is not there yet is not a cut through the body.
    const extrude = tool('add_extrude').input;
    expect(rulesOf(extrude, {}).words).toEqual({});
    expect(rulesOf(extrude, { distance_mm: 'through' }).words).toEqual({ operation: ['cut'] });
    const standard = tool('add_standard_part').input;
    expect(rulesOf(standard, { kind: 'nut' })).toMatchObject({ refused: ['length_mm'], words: { style: ['hex', 'thin'] } });
  });

  it('tells how a form asks for a field', () => {
    const kinds = (name: string) =>
      Object.fromEntries(
        Object.entries(tool(name).input.properties as Record<string, Schema>).map(([field, own]) => [field, fieldKind(field, own)]),
      );
    expect(kinds('add_hole')).toMatchObject({
      kind: { kind: 'choice' },
      size: { kind: 'text' },
      diameter_mm: { kind: 'quantity', words: [] },
      depth_mm: { kind: 'quantity', words: ['through'] },
      at: { kind: 'position', component: true },
    });
    // An optional choice lists null; the form leaves the field out instead.
    expect(kinds('add_shell').direction).toEqual({ kind: 'choice', options: ['inward', 'outward'] });
    expect(kinds('add_mirror').features).toEqual({ kind: 'features' });
    expect(kinds('add_revolve').profile).toEqual({ kind: 'sketch' });
    expect(kinds('add_loft').ruled).toEqual({ kind: 'switch' });
    expect(kinds('add_sketch').entities).toBeNull();
    expect(kinds('add_loft').profiles).toEqual({ kind: 'sketches' });
    // A text stands at one point; a dovetail runs from one to another.
    expect(kinds('add_text')).toMatchObject({ text: { kind: 'text' }, at_mm: { kind: 'point' }, angle_deg: { kind: 'quantity' } });
    expect(kinds('add_dovetail').from_mm).toBeNull();
  });

  it('tells what a form beside the view takes from a pick', () => {
    const pick = (name: string, field: string) => pickKind((tool(name).input.properties as Record<string, Schema>)[field]!);
    expect(pick('add_fillet', 'edges')).toEqual({ kind: 'pick', takes: 'edge', many: true });
    expect(pick('add_hole', 'on')).toEqual({ kind: 'pick', takes: 'face', many: false });
    expect(pick('add_revolve', 'axis')).toEqual({ kind: 'base', key: 'axis', words: ['X', 'Y', 'Z'], takes: 'edge' });
    expect(pick('add_mirror', 'plane')).toEqual({ kind: 'base', key: 'plane', words: ['XY', 'XZ', 'YZ'], takes: 'face' });
    expect(pick('add_revolve', 'profile')).toBeNull();
  });
});

describe('the menu for a selection', () => {
  it('offers the tools that take every selected thing', () => {
    expect(names(edge('base.end', 'base.side[a]'))).toEqual(['add_fillet', 'add_chamfer', 'add_revolve']);
    expect(names(edge('base.end', 'base.side[a]'), edge('base.end', 'base.side[b]'))).toEqual(['add_fillet', 'add_chamfer']);
    expect(names(face('base.end'))).toEqual(['add_hole', 'add_pin', 'add_alignment_pin', 'add_snap_fit', 'apply_interface', 'add_standard_part', 'add_component', 'add_text', 'add_shell', 'add_mirror', 'set_alias', 'set_orientation']);
    expect(names(face('base.end'), face('base.side[a]'))).toEqual(['add_shell']);
    // A sketch needs entities, and a dovetail two points, which a short form cannot ask for.
    expect(names(face('base.end'))).not.toContain('add_sketch');
    expect(names(face('base.end'))).not.toContain('add_dovetail');
    expect(names(face('base.end'), edge('base.end', 'base.side[a]'))).toEqual([]);
    expect(names(whole)).toEqual([]);
    expect(names(face('base.end'), face('hub.end', 'gear'))).toEqual([]);
    expect(names()).toEqual([]);
  });

  it('measures one or two faces or edges of one part', () => {
    const measures = (...selection: Selected[]) => takesReferences(tool('measure'), targetOf(selection, MESHES));
    expect(measures(face('base.end'))).toBe(true);
    expect(measures(face('base.end'), edge('base.end', 'base.side[a]'))).toBe(true);
    expect(measures(face('base.end'), face('base.side[a]'), face('base.side[b]'))).toBe(false);
    expect(measures(whole)).toBe(false);
    expect(measures(face('base.end'), face('hub.end', 'gear'))).toBe(false);
    expect(takesReferences(undefined, target(face('base.end')))).toBe(false);
  });

  it('names the body when it is not the main one, and none across bodies', () => {
    expect(target(edge('pin.end', 'pin.side[c]')).body).toBe('cutter');
    expect(target(face('base.end')).body).toBe('main');
    expect(target(face('base.end'), face('pin.end')).body).toBeNull();
    // Across bodies only a tool without a body is left.
    expect(names(face('base.end'), face('pin.end'))).toEqual([]);
    // A part that waits for its first rebuild shows no bodies yet.
    expect(targetOf([face('base.end')], [{ part: 'plate', state: 'building', bodies: [], error: null }])?.body).toBe('main');
    // A standard part is no body, so nothing changes it, but the next part may stand on it.
    expect(target(face('axle_bearing[c].end')).body).toBeNull();
    // It is not printed either, so the part cannot lie on it.
    expect(names(face('axle_bearing[c].end'))).toEqual(['add_standard_part', 'add_component', 'set_alias']);
    expect(targetOf([face('axle_bearing[c].end')], [mesh({}, { axle_bearing: ['axle_bearing[c].end'] })])?.body).toBeNull();
    const form = formFor(tool('add_fillet'), target(edge('pin.end', 'pin.side[c]')))!;
    expect(inputOf(form, { ...startValues(form, PART, 'Fillet'), radius_mm: '1' }, [])).toMatchObject({ body: 'cutter' });
  });

  it('takes a name several faces carry where the tool takes a reference, not a bare name', () => {
    const all: Selected = { part: 'plate', kind: 'face', reference: { face: 'base.end', expect: 'all' } };
    expect(names(all)).toContain('add_shell');
    expect(names(all)).not.toContain('set_alias');
  });
});

describe('a tool form', () => {
  it('sends the call an AI would send', () => {
    const form = formFor(tool('add_fillet'), target(edge('base.end', 'base.side[a]'), edge('base.end', 'base.side[b]')))!;
    const start = startValues(form, PART, 'Fillet');
    // The lowest number no feature of the part uses, and no invented radius.
    expect(start).toEqual({ id: 'fillet_2', intent: 'Fillet', radius_mm: '' });
    expect(inputOf(form, start, [])).toBeNull();
    const input = inputOf(form, { ...start, radius_mm: '1,5' }, []);
    expect(input).toEqual({
      part: 'plate',
      id: 'fillet_2',
      intent: 'Fillet',
      edges: [
        { id: 'e1', edge: ['base.end', 'base.side[a]'] },
        { id: 'e2', edge: ['base.end', 'base.side[b]'] },
      ],
      radius_mm: 1.5,
    });
    expect(holds(tool('add_fillet').input, input)).toBe(true);
    expect(inputOf(form, { ...start, radius_mm: 'wall_t', id: ' ' }, ['wall_t'])).toBeNull();
    expect(inputOf(form, { ...start, radius_mm: 'wall_t' }, ['wall_t'])).toMatchObject({ radius_mm: { expr: 'wall_t' } });
  });

  it('lays the part on the selected face, and asks only for the main load (F-506)', () => {
    const form = formFor(tool('set_orientation'), target(face('base.end')))!;
    const start = startValues(form, PART, 'Lay on the plate');
    // The face says how the part lies, so the form asks for no direction.
    const fields = shownFields(form, start);
    expect(fields.map((f) => `${f.name}${f.required ? '*' : ''}`)).toEqual(['load']);
    expect(fields[0]!.kind).toEqual({ kind: 'choice', options: ['X', 'Y', 'Z', 'auto'] });
    expect(inputOf(form, start, [])).toEqual({ part: 'plate', face: 'base.end' });
    const loaded = inputOf(form, { ...start, load: 'Y' }, []);
    expect(loaded).toEqual({ part: 'plate', face: 'base.end', load: 'Y' });
    expect(holds(tool('set_orientation').input, loaded)).toBe(true);
  });

  it('follows the kind of a hole', () => {
    const form = formFor(tool('add_hole'), target(face('base.end')))!;
    const start = startValues(form, PART, 'Hole');
    const shown = (values: object) => shownFields(form, { ...start, ...values }).map((f) => `${f.name}${f.required ? '*' : ''}`);
    expect(start.kind).toBe('plain');
    expect(shown({})).toEqual(['kind*', 'diameter_mm*', 'bridge', 'depth_mm', 'at*']);
    expect(shown({ kind: 'clearance' })).toEqual(['kind*', 'size*', 'bridge', 'depth_mm', 'at*']);
    expect(shown({ kind: 'heat_insert' })).toEqual(['kind*', 'size*', 'at*']);
    // What was typed for another kind is not sent.
    const values = { ...start, kind: 'heat_insert', size: 'M3', diameter_mm: '4', depth_mm: 'through', at: ['10', '-5.5'] };
    const input = inputOf(form, values, []);
    expect(input).toEqual({
      part: 'plate',
      id: 'hole_1',
      intent: 'Hole',
      on: { face: 'base.end' },
      kind: 'heat_insert',
      size: 'M3',
      at: [{ id: 'p1', at_mm: [10, -5.5] }],
    });
    expect(holds(tool('add_hole').input, input)).toBe(true);
    expect(inputOf(form, { ...values, at: ['10', ''] }, [])).toBeNull();
    // One hole at each of several positions is one feature.
    expect(inputOf(form, { ...values, at: ['10', '-5.5', '20', 'w / 2'] }, ['w'])?.at).toEqual([
      { id: 'p1', at_mm: [10, -5.5] },
      { id: 'p2', at_mm: [20, { expr: 'w / 2' }] },
    ]);
    expect(inputOf(form, { ...values, at: ['10', '-5.5', '', ''] }, [])).toBeNull();
  });

  it('asks for a text, its size and one point, which starts at the origin (ACW-99)', () => {
    const form = formFor(tool('add_text'), target(face('base.end')))!;
    const start = startValues(form, PART, 'Text');
    expect(shownFields(form, start).map((f) => `${f.name}${f.required ? '*' : ''}`)).toEqual([
      'text*', 'style*', 'height_mm*', 'depth_mm*', 'align', 'angle_deg', 'at_mm*',
    ]);
    expect(start.at_mm).toEqual(['0', '0']);
    expect(inputOf(form, start, [])).toBeNull();
    // The words are data: a parameter's name in them is no expression.
    const values = { ...start, text: ' width ← 2,5 ', style: 'raised', height_mm: 'width / 8', depth_mm: '0,6', at_mm: ['-10', 'width / 4'] };
    const input = inputOf(form, values, ['width']);
    expect(input).toEqual({
      part: 'plate',
      id: 'text_1',
      intent: 'Text',
      on: { face: 'base.end' },
      text: 'width ← 2,5',
      style: 'raised',
      height_mm: { expr: 'width / 8' },
      depth_mm: 0.6,
      at_mm: [-10, { expr: 'width / 4' }],
    });
    expect(holds(tool('add_text').input, input)).toBe(true);
    expect(inputOf(form, { ...values, text: '  ' }, [])).toBeNull();
    expect(inputOf(form, { ...values, at_mm: ['', '0'] }, [])).toBeNull();
    expect(inputOf(form, { ...values, align: 'left', angle_deg: '90' }, [])).toMatchObject({ align: 'left', angle_deg: 90 });
  });

  it('follows the kind of a standard part', () => {
    const form = formFor(tool('add_standard_part'), target(face('base.end')))!;
    const start = startValues(form, PART, 'Standard part');
    const shown = (kind: string) => shownFields(form, { ...start, kind }).map((f) => `${f.name}${f.required ? '*' : ''}`);
    const styles = (kind: string) => shownFields(form, { ...start, kind }).find((f) => f.name === 'style')?.kind;
    expect(start.kind).toBe('screw');
    expect(shown('screw')).toEqual(['kind*', 'size*', 'length_mm*', 'offset_mm', 'reverse', 'style', 'at*']);
    expect(shown('nut')).toEqual(['kind*', 'size*', 'offset_mm', 'reverse', 'style', 'at*']);
    expect(shown('bearing')).toEqual(['kind*', 'size*', 'offset_mm', 'reverse', 'at*']);
    expect(styles('screw')).toEqual({ kind: 'choice', options: ['socket_head', 'button_head', 'countersunk'] });
    expect(styles('nut')).toEqual({ kind: 'choice', options: ['hex', 'thin'] });
    // A head picked for a screw is not sent for a nut, and neither is its length.
    const values = { ...start, size: 'M3', length_mm: '10', style: 'countersunk', at: ['10', '-5.5'] };
    expect(inputOf(form, values, [])).toMatchObject({ kind: 'screw', length_mm: 10, style: 'countersunk' });
    const nut = inputOf(form, { ...values, kind: 'nut' }, []);
    expect(nut).toEqual({
      part: 'plate',
      id: 'standard_part_1',
      intent: 'Standard part',
      on: { face: 'base.end' },
      kind: 'nut',
      size: 'M3',
      at: [{ id: 'p1', at_mm: [10, -5.5] }],
    });
    expect(holds(tool('add_standard_part').input, nut)).toBe(true);
  });

  it('fills every tool it offers with a call the schema takes', () => {
    const typed = {
      length_mm: '10',
      radius_mm: '1',
      distance_mm: '1',
      thickness_mm: '2',
      size: 'M3',
      diameter_mm: '3',
      depth_mm: 'through',
      end: 'hole',
      fit: 'sliding',
      width_mm: '6',
      undercut_mm: '1',
      toward_deg: '90',
      use: 'once',
      at: ['1', '2'],
      features: ['base'],
      profile: 'outline',
      operation: 'cut',
      alias: 'top',
      text: 'L',
      height_mm: '5',
      component: SERVO,
      interface: 'motor_mount',
      side: 'base',
    };
    for (const selection of [[edge('base.end', 'base.side[a]')], [face('base.end')]]) {
      for (const form of formsFor(TOOLS, target(...selection))) {
        const start = startValues(form, PART, 'By hand');
        // A snap fit's ends are a hook and a catch, a pin's a pin and a hole.
        const end = form.tool.name === 'add_snap_fit' ? 'catch' : typed.end;
        // A text is cut in or raised, and never goes through.
        const own = form.tool.name === 'add_text' ? { style: 'engraved', depth_mm: '0.6' } : {};
        const values = Object.fromEntries(Object.entries({ ...start, ...typed, end, ...own }).filter(([name]) => name in start));
        const input = inputOf(form, values, []);
        expect(holds(form.tool.input, input), `${form.tool.name}: ${JSON.stringify(input)}`).toBe(true);
      }
    }
  });

  it('offers no new body, as the selection lies on one', () => {
    const form = formFor(tool('add_revolve'), target(edge('base.end', 'base.side[a]')))!;
    const operation = form.asks.find((ask) => ask.name === 'operation')!;
    expect(operation.kind).toEqual({ kind: 'choice', options: ['add', 'cut', 'intersect'] });
  });

  it('offers the features a mirror copies, and the sketches in use', () => {
    const feature = (id: string, kind: string, more: Partial<FeatureView> = {}): FeatureView => ({
      ...features([id, kind])[0]!,
      ...more,
    });
    const part: PartView = {
      id: 'plate',
      name: 'Plate',
      made_for: null,
      weight: null,
      lifecycle: MODELED,
      bought: false,
      aliases: {},
      prints: [],
      fits_off: [],
      features: [
        feature('outline', 'sketch'),
        feature('old_outline', 'sketch', { suppressed: true }),
        feature('base', 'extrude', { inputs: { operation: 'new' } }),
        feature('trim', 'extrude', { inputs: { operation: 'intersect' } }),
        feature('pin', 'extrude', { inputs: { operation: 'new', body: 'cutter' } }),
        feature('slot', 'extrude', { suppressed: true }),
        feature('screws', 'hole'),
        feature('row', 'pattern'),
        feature('corners', 'fillet'),
        feature('hollow', 'shell'),
        feature('bolts', 'standard_part'),
        feature('label', 'text'),
      ],
    };
    const mirror = formFor(tool('add_mirror'), target(face('base.end')))!;
    // Nobody reads a mirrored text, so only a pattern copies one.
    expect(choicesOf('features', mirror, part)).toEqual(['base', 'screws', 'row', 'bolts']);
    const pattern = barForm(tool('add_pattern'), target(face('base.end')), 'linear')!;
    expect(choicesOf('features', pattern, part)).toEqual(['base', 'screws', 'row', 'bolts', 'label']);
    const onCutter = formFor(tool('add_mirror'), target(face('pin.end')))!;
    // A standard part has no body, so a mirror on any body copies it.
    expect(choicesOf('features', onCutter, part)).toEqual(['pin', 'bolts']);
    expect(choicesOf('sketch', mirror, part)).toEqual(['outline']);
    expect(choicesOf('sketch', mirror, undefined)).toEqual([]);
  });

  it('says when a name in use would move to the selected face', () => {
    const name = (selected: Selected, alias: string) =>
      movedFrom(formFor(tool('set_alias'), target(selected))!, { alias }, PART);
    expect(name(face('base.side[a]'), ' top ')).toBe('base.end');
    expect(name(face('base.side[a]'), 'left')).toBeNull();
    expect(name(face('base.side[a]'), 'constructor')).toBeNull();
    // The face has the name already.
    expect(name(face('base.end'), 'top')).toBeNull();
  });

  it('numbers a feature by its type', () => {
    expect(freeId(tool('add_fillet'), [])).toBe('fillet_1');
    expect(freeId(tool('add_fillet'), features(['fillet_1', 'fillet'], ['fillet_3', 'fillet']))).toBe('fillet_2');
  });
});

describe("the tool bar's forms", () => {
  const feature = (id: string, kind: string, inputs: FeatureView['inputs'] = {}): FeatureView => ({ ...features([id, kind])[0]!, inputs });
  const plate = (...more: FeatureView[]): PartView => ({
    ...PART,
    features: [feature('outline', 'sketch', { on: { plane: 'XY' } }), feature('base', 'extrude', { operation: 'new' }), ...more],
  });
  /** The form of `name` on `part` with `selection` picked in the view. */
  const formOn = (name: string, part: PartView, selection: Selected[] = [], group: string | null = null) => {
    const form = barForm(tool(name), targetIn(part, selection, MESHES), group);
    if (!form) throw new Error(`no form for ${name}`);
    return form;
  };
  const shown = (form: ReturnType<typeof formOn>, values: Values) => shownFields(form, values).map((field) => field.name);
  /** What the form sends once `typed` is in it. */
  const send = (form: ReturnType<typeof formOn>, part: PartView, typed: Values) =>
    inputOf(form, { ...startValues(form, part, 'By hand'), ...typed }, ['wall']);

  it('ask for the edge or the face, and take what is picked', () => {
    const part = plate();
    const open = formOn('add_fillet', part);
    expect(open.asks.map((ask) => ask.name)).toEqual(['edges', 'radius_mm']);
    expect(send(open, part, { radius_mm: '1' })).toBeNull();
    // A face is no edge, and the edges of two bodies are no one feature's.
    expect(takesPick(formOn('add_fillet', part, [face('base.end')]), 'edges')).toBe(false);
    const across = [edge('base.end', 'base.side[a]'), edge('pin.end', 'pin.side[c]')];
    expect(takesPick(formOn('add_fillet', part, across), 'edges')).toBe(false);
    // Another part's edge says nothing about this one.
    expect(targetIn(part, [edge('base.end', 'base.side[a]', 'other')], MESHES)).toEqual({ part: 'plate', body: 'main', references: [] });
    const picked = formOn('add_fillet', part, [edge('base.end', 'base.side[a]')]);
    expect(send(picked, part, { radius_mm: '1' })).toMatchObject({ edges: [{ id: 'e1', edge: ['base.end', 'base.side[a]'] }], radius_mm: 1 });
  });

  it('send what the right-click menu sends for the same pick (AC-23)', () => {
    const part = plate();
    const cases: [string, Selected[], Values][] = [
      ['add_fillet', [edge('base.end', 'base.side[a]'), edge('base.end', 'base.side[b]')], { radius_mm: 'wall / 2' }],
      ['add_chamfer', [edge('pin.end', 'pin.side[c]')], { distance_mm: '0,5' }],
      ['add_hole', [face('base.end')], { kind: 'heat_insert', size: 'M3', at: ['4', 'wall'] }],
      ['add_mirror', [face('base.side[a]')], { features: ['base'] }],
      ['add_revolve', [edge('base.side[a]', 'base.side[b]')], { profile: 'outline', operation: 'add', angle_deg: '90' }],
    ];
    for (const [name, selection, typed] of cases) {
      const menu = formFor(tool(name), target(...selection))!;
      const input = send(formOn(name, part, selection), part, typed);
      expect(input, name).toEqual(send(menu, part, typed));
      expect(holds(tool(name).input, input), name).toBe(true);
    }
  });

  it('take a base axis or plane where nothing is picked, and what stands beside it', () => {
    const part = plate(feature('screws', 'hole'));
    const revolve = formOn('add_revolve', part);
    const values = { ...startValues(revolve, part, 'By hand'), operation: 'cut' };
    // The way round follows once there is an axis to turn.
    expect(shown(revolve, values)).toEqual(['profile', 'axis', 'operation', 'angle_deg']);
    expect(shown(revolve, { ...values, axis: 'Z' })).toContain('axis.reverse');
    expect(send(revolve, part, { operation: 'cut', axis: 'Z' })).toMatchObject({ profile: 'outline', axis: { axis: 'Z' } });
    expect(send(revolve, part, { operation: 'cut', axis: 'Z', 'axis.reverse': true })).toMatchObject({ axis: { axis: 'Z', reverse: true } });
    // The word for a pick alone is no axis.
    expect(send(revolve, part, { operation: 'cut', axis: PICKED })).toBeNull();
    const onEdge = formOn('add_revolve', part, [edge('base.side[a]', 'base.side[b]')]);
    expect(startValues(onEdge, part, 'By hand').axis).toBe(PICKED);
    expect(send(onEdge, part, { operation: 'cut', 'axis.reverse': true })).toMatchObject({
      axis: { edge: ['base.side[a]', 'base.side[b]'], reverse: true },
    });
    // The user can still say X with an edge picked.
    expect(send(onEdge, part, { operation: 'cut', axis: 'X' })).toMatchObject({ axis: { axis: 'X' } });

    // A base plane takes an offset, a face takes none.
    const mirror = formOn('add_mirror', part, [face('base.end')]);
    expect(send(mirror, part, { features: ['screws'], 'plane.offset_mm': '5' })).toMatchObject({ plane: { face: 'base.end' } });
    expect(send(mirror, part, { features: ['screws'], plane: 'YZ', 'plane.offset_mm': '-wall' })).toMatchObject({
      plane: { plane: 'YZ', offset_mm: { expr: '-wall' } },
    });
  });

  it('send no sketch or feature that is gone while the form was open (F-107)', () => {
    const [pocket, screws] = [feature('pocket', 'sketch'), feature('screws', 'hole')];
    const now = plate({ ...pocket, suppressed: true }, screws);
    const typed: Values = { profile: 'pocket', profiles: ['outline', 'pocket'], features: ['base', 'gone'], operation: 'add', distance_mm: '2' };
    const left = (name: string) => stillOffered(formOn(name, now), now, typed);
    // The form asks again, also with one sketch left: that is not the one the user picked.
    expect(left('add_extrude').profile).toBe('');
    expect(send(formOn('add_extrude', now), now, left('add_extrude'))).toBeNull();
    // One outline makes no loft.
    expect(left('add_loft').profiles).toEqual(['outline']);
    expect(send(formOn('add_loft', now), now, left('add_loft'))).toBeNull();
    expect(send(formOn('add_mirror', now), now, { ...left('add_mirror'), plane: 'YZ' })).toMatchObject({ features: ['base'] });
    // What is still there stays, in the order it was picked.
    const back = plate(pocket, screws);
    expect(stillOffered(formOn('add_loft', back), back, { profiles: ['pocket', 'outline'] })).toEqual({ profiles: ['pocket', 'outline'] });
  });

  it('make the first body from the first sketch, and work on it from then on', () => {
    const sketch = feature('outline', 'sketch', { on: { plane: 'XY' } });
    const empty: PartView = { ...PART, features: [sketch] };
    const operations = (part: PartView) => formOn('add_extrude', part).asks.find((ask) => ask.name === 'operation')?.kind;
    expect(operations(empty)).toEqual({ kind: 'choice', options: ['new'] });
    // What can only be one thing is filled in.
    expect(send(formOn('add_extrude', empty), empty, { distance_mm: '4' })).toEqual({
      part: 'plate',
      id: 'extrude_1',
      intent: 'By hand',
      profile: 'outline',
      distance_mm: 4,
      operation: 'new',
    });
    expect(operations(plate())).toEqual({ kind: 'choice', options: ['add', 'cut', 'intersect'] });
    expect(send(formOn('add_extrude', plate()), plate(), { distance_mm: '4' })).toBeNull();

    expect(bodyAfter(empty.features)).toBeNull();
    expect(bodyAfter(plate().features)).toBe('main');
    const rib = feature('rib', 'extrude', { operation: 'new', body: 'rib' });
    expect(bodyAfter([sketch, rib])).toBe('rib');
    expect(bodyAfter([...plate().features, rib, feature('join', 'boolean', { target: 'main', tool: 'rib' })])).toBe('main');
    expect(bodyAfter([{ ...rib, suppressed: true }])).toBeNull();
  });

  it('name another body than the main one', () => {
    const part: PartView = { ...PART, features: [feature('outline', 'sketch'), feature('rib', 'extrude', { operation: 'new', body: 'rib' })] };
    expect(send(formOn('add_extrude', part), part, { distance_mm: '4', operation: 'add' })).toMatchObject({ body: 'rib' });
  });

  it('run a loft through its sketches as they were ticked', () => {
    const part = plate(feature('top', 'sketch', { on: { plane: 'XY' } }));
    const loft = formOn('add_loft', part);
    expect(choicesOf('sketches', loft, part)).toEqual(['outline', 'top']);
    expect(send(loft, part, { operation: 'add', profiles: ['top'] })).toBeNull();
    expect(send(loft, part, { operation: 'add', profiles: ['top', 'outline'] })).toMatchObject({ profiles: ['top', 'outline'] });
  });

  it('ask for the one kind of pattern in use', () => {
    const part = plate(feature('screws', 'hole'));
    const linear = formOn('add_pattern', part, [], 'linear');
    expect(linear.asks.map((ask) => ask.name)).toEqual([
      'features',
      'linear.direction',
      'linear.direction.reverse',
      'linear.count',
      'linear.spacing_mm',
    ]);
    expect(send(linear, part, { features: ['screws'], 'linear.count': '3', 'linear.spacing_mm': '8' })).toBeNull();
    const row = send(linear, part, { features: ['screws'], 'linear.direction': 'X', 'linear.count': '3', 'linear.spacing_mm': 'wall' });
    expect(row).toEqual({
      part: 'plate',
      id: 'pattern_1',
      intent: 'By hand',
      features: ['screws'],
      linear: { direction: { axis: 'X' }, count: 3, spacing_mm: { expr: 'wall' } },
    });
    const polar = formOn('add_pattern', part, [edge('base.side[a]', 'base.side[b]')], 'polar');
    expect(send(polar, part, { features: ['screws'], 'polar.count': '6' })).toMatchObject({
      polar: { axis: { edge: ['base.side[a]', 'base.side[b]'] }, count: 6 },
    });
  });

  it('put a component on a base plane or a face, with one offset (F-404)', () => {
    const empty: PartView = { ...PART, features: [] };
    const form = formOn('add_component', empty, []);
    expect(form.asks.map((ask) => ask.name)).toEqual(['component', 'on', 'length_mm', 'offset_mm', 'reverse', 'turn_deg', 'at_mm']);
    expect(send(form, empty, { on: 'XY' })).toBeNull();
    const alone = send(form, empty, { component: SERVO, on: 'XY' });
    expect(alone).toEqual({ part: 'plate', id: 'component_1', intent: 'By hand', component: SERVO, on: { plane: 'XY' }, at_mm: [0, 0] });
    expect(holds(tool('add_component').input, alone)).toBe(true);
    const onTop = formOn('add_component', PART, [face('base.end')]);
    expect(send(onTop, PART, { component: SERVO, turn_deg: '90', reverse: true })).toMatchObject({ on: { face: 'base.end' }, turn_deg: 90, reverse: true });
  });

  it('drill at the mounting holes or the shaft of a component in the part (F-404)', () => {
    const at = (part: PartView) => componentPoints(part, library).map((points) => points.word);
    const placed = (id: string, component: string, suppressed = false) => ({ ...feature(id, 'component', { component }), suppressed });
    const part = plate(placed('motor', MOTOR), placed('spare', MOTOR, true), placed('steering', SERVO));
    // Nobody knows where the servo's holes and shaft are, so it offers none.
    expect(at(part)).toEqual(['motor/mount.holes', 'motor/shaft']);
    // One the library does not hold came with the project: the core says what it has.
    expect(at(plate(placed('pack', 'my-battery')))).toEqual(['pack/mount.holes', 'pack/shaft']);
    expect(at(PART)).toEqual([]);

    const form = formOn('add_hole', part, [face('base.end')]);
    const screws = send(form, part, { kind: 'clearance', size: 'M3', at: 'motor/mount.holes' });
    expect(screws).toMatchObject({ on: { face: 'base.end' }, at: { component: 'motor', item: 'mount.holes' } });
    expect(holds(tool('add_hole').input, screws)).toBe(true);
    // Its screws say the size, for a hole that takes one.
    const size = (at: string, kind: string) => screwAt({ at, kind }, componentPoints(part, library), library);
    expect(['clearance', 'heat_insert', 'bearing_seat', 'plain'].map((kind) => size('motor/mount.holes', kind))).toEqual(['M3', 'M3', '', '']);
    expect([size('motor/shaft', 'clearance'), size('', 'clearance'), size('steering/mount.holes', 'clearance')]).toEqual(['', '', '']);
    // An undo that takes the motor away leaves the form asking for positions.
    expect(stillOffered(form, PART, { at: 'motor/shaft' }).at).toEqual(['', '']);
    expect(stillOffered(form, part, { at: 'motor/shaft' }).at).toBe('motor/shaft');
    // A pin takes no component: it has no holes to be at.
    expect(formOn('add_pin', part, [face('base.end')]).asks.find((ask) => ask.name === 'at')?.kind).toEqual({ kind: 'position', component: false });
  });

  it('drill for one eye of a shock, and for the axis of what turns (ACW-244)', () => {
    const at = (component: string) => componentPoints(plate(feature('it', 'component', { component })), library).map((points) => points.item);
    expect(at('rc4wd-king-dual-spring-110')).toEqual(['m1', 'm2']);
    // Nobody knows the eyes of this one yet.
    expect(at('rc4wd-bilstein-sz-100')).toEqual([]);
    expect(at('bambu-lab-m3-rod-end')).toEqual(['mount.holes']);
    expect(at('arrma-dboots-hoons-42-100')).toEqual(['shaft']);
    expect(at('rc4me-dogbone-8x150')).toEqual(['shaft']);
    const part = plate(feature('shock', 'component', { component: 'rc4wd-king-dual-spring-110' }));
    const bolt = send(formOn('add_hole', part, [face('base.end')]), part, { kind: 'clearance', size: 'M3', at: 'shock/m2' });
    expect(bolt).toMatchObject({ at: { component: 'shock', item: 'm2' } });
    expect(holds(tool('add_hole').input, bolt)).toBe(true);
  });

  it('drill for a component that stands by itself over the part (F-404)', () => {
    const alone = (id: string, component: string): PartView => ({ ...PART, id, bought: true, features: [feature(id, 'component', { component })] });
    const stands = (place: string, part: string) => ({ place, part }) as PlaceView;
    const parts = [PART, alone('motor', MOTOR), alone('steering', SERVO)];
    const places = [stands('plate', 'plate'), stands('motor', 'motor'), stands('motor_2', 'motor'), stands('steering', 'steering')];
    const at = (part: PartView, there = places) => componentPoints(part, library, { parts, places: there }).map((points) => points.word);
    expect(at(PART)).toEqual(['motor/mount.holes', 'motor/shaft', 'motor_2/mount.holes', 'motor_2/shaft']);
    // A part that stands nowhere has nothing over it, and a motor is no plate for itself.
    expect(at(PART, places.slice(1))).toEqual([]);
    expect(at(parts[1]!, [stands('motor', 'motor')])).toEqual(['motor/mount.holes', 'motor/shaft']);
    // The part's own feature goes before a place of the same name.
    const own = plate(feature('motor', 'component', { component: MOTOR }));
    expect(componentPoints(own, library, { parts, places }).filter((p) => p.feature === 'motor').map((p) => p.alone)).toEqual([null, null]);
    expect(at(plate(feature('motor', 'extrude', {})), places.slice(0, 2))).toEqual([]);

    const form = formOn('add_hole', PART, [face('base.end')]);
    expect(send(form, PART, { kind: 'clearance', size: 'M3', at: 'motor_2/mount.holes' })).toMatchObject({ at: { component: 'motor_2', item: 'mount.holes' } });
    const points = componentPoints(PART, library, { parts, places });
    expect(stillOffered(form, PART, { at: 'motor/shaft' }, points).at).toBe('motor/shaft');
    expect(stillOffered(form, PART, { at: 'motor/shaft' }).at).toEqual(['', '']);
  });

  it('say when a cut from a sketch on a face would miss the part', () => {
    const part = plate(feature('pocket', 'sketch', { on: { face: 'base.end' } }));
    const cut = { profile: 'pocket', operation: 'cut', direction: '' };
    expect(cutsAway(cut, part)).toBe(true);
    expect(cutsAway({ ...cut, direction: 'normal' }, part)).toBe(true);
    expect(cutsAway({ ...cut, direction: 'reverse' }, part)).toBe(false);
    expect(cutsAway({ ...cut, operation: 'add' }, part)).toBe(false);
    expect(cutsAway({ ...cut, profile: 'outline' }, part)).toBe(false);
  });

  it('ask for a gear by its pitch or its module, with a bore or without (F-410)', () => {
    const part = plate();
    const pitch = formOn('add_gear', part, [], 'diametral_pitch');
    const shown = (form: typeof pitch, values: Values) =>
      shownFields(form, { ...startValues(form, part, 'By hand'), ...values }).map(({ name, required }) => (required ? name : `${name}?`));
    const bore = ['bore.diameter_mm?', 'bore.across_flat_mm?', 'bore.fit?'];
    const rest = ['offset_mm?', 'turn_deg?', 'reverse?', 'pressure_angle_deg?', 'at_mm?'];
    expect(shown(pitch, {})).toEqual(['on', 'diametral_pitch', 'teeth', 'width_mm', 'bought?', ...bore, ...rest]);
    expect(shown(formOn('add_gear', part, [], 'module_mm'), {})).toEqual(['on', 'module_mm', 'teeth', 'width_mm', 'bought?', ...bore, ...rest]);
    // A gear starts the body or joins it by itself, and a pair makes its own play.
    const asked = pitch.asks.map(({ name }) => name.split('.')[0]!);
    const left = Object.keys(tool('add_gear').input.properties as object).filter((name) => !asked.includes(name));
    expect(left.sort()).toEqual(['backlash_mm', 'body', 'id', 'intent', 'module_mm', 'operation', 'part']);

    const schema = tool('add_gear').input;
    const typed = { on: 'XY', diametral_pitch: '48', teeth: '80', width_mm: '6' };
    const plain = send(pitch, part, typed);
    expect(plain).toMatchObject({ on: { plane: 'XY' }, diametral_pitch: 48, teeth: 80, width_mm: 6 });
    expect(plain).not.toHaveProperty('bore');
    const bored = send(pitch, part, { ...typed, 'bore.diameter_mm': '5', 'bore.fit': 'press' });
    expect(bored).toMatchObject({ bore: { diameter_mm: 5, fit: 'press' } });
    for (const input of [plain, bored]) expect(holds(schema, input)).toBe(true);

    // A flat alone says nothing: it needs the shaft it is on.
    expect(shown(pitch, { 'bore.across_flat_mm': '4.5' })).toContain('bore.diameter_mm');
    expect(send(pitch, part, { ...typed, 'bore.across_flat_mm': '4.5' })).toBeNull();
    // A bought gear fits its shaft as it was made, and joins no body.
    expect(shown(pitch, { bought: true })).not.toContain('bore.fit?');
    const bought = send(pitch, part, { ...typed, bought: true, 'bore.diameter_mm': '3.17', 'bore.fit': 'press' })!;
    expect(bought).toMatchObject({ bought: true, bore: { diameter_mm: 3.17 } });
    expect(bought.bore).not.toHaveProperty('fit');
    expect(bought).not.toHaveProperty('body');
    expect(holds(schema, bought)).toBe(true);
  });

  it('are there for every button, and send a call the schema takes', () => {
    const part = plate(feature('top', 'sketch'));
    const typed: Values = {
      distance_mm: '4',
      radius_mm: '1',
      diameter_mm: '3',
      depth_mm: 'through',
      at: ['1', '2'],
      profile: 'top',
      profiles: ['outline', 'top'],
      operation: 'add',
      axis: 'X',
      features: ['base'],
      plane: 'YZ',
      'linear.direction': 'X',
      'linear.count': '2',
      'linear.spacing_mm': '5',
      'polar.axis': 'Z',
      'polar.count': '3',
      component: SERVO,
      on: 'XY',
      teeth: '20',
      width_mm: '6',
      diametral_pitch: '48',
      module_mm: '1',
    };
    for (const button of DESIGN_BUTTONS) {
      // Import has a form of its own too: its tools are the user's alone (imports.ts).
      const ways: readonly Way[] = button === 'import' ? [] : DESIGN_TOOLS[button];
      // Sketch has a form of its own (shapes.ts).
      for (const way of button === 'sketch' ? [] : ways) {
        // A pair of gears has one too (gears.ts).
        if (way.tool === 'gear_mesh') continue;
        const selection = way.tool === 'add_hole' ? [face('base.end')] : [edge('base.end', 'base.side[a]')];
        const input = send(formOn(way.tool, part, selection, way.group), part, typed);
        expect(holds(tool(way.tool).input, input), `${button}: ${JSON.stringify(input)}`).toBe(true);
      }
    }
    // A sketch's shapes are more than a form made from the schema can ask for.
    expect(barForm(tool('add_sketch'), targetIn(part, [], MESHES))).toBeNull();
  });
});

describe('the words of a choice', () => {
  it('names a word for the field it stands in, else for every field', () => {
    expect(optionName('X', 'axis')).toBe('X: left to right');
    expect(optionName('X', 'load')).toBe('Along X');
    expect(optionName('auto', 'load')).toBe('Along its long side');
    expect(optionName('heat_insert', 'kind')).toBe(optionName('heat_insert'));
    expect(optionName('no_such_word', 'axis')).toBe('no_such_word');
  });
});
