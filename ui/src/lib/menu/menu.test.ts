import { describe, expect, it } from 'vitest';
import MENU_TOOLS from '../core/mock-tools.json';
import type { FeatureView, MenuTool, PartMesh, PartView, Selected } from '../core/types';
import { MOCK_MODELED as MODELED } from '../core/mock-lifecycle';
import { choicesOf, formFor, formsFor, freeId, inputOf, movedFrom, shownFields, startValues, takesReferences, targetOf, type Target } from './forms';
import { fieldKind, holds, KEYWORDS, rulesOf, type Schema } from './schema';

// The tools as the core lists them: `mock-tools.json` is written from the
// registry by a test in crates/acw-tools/tests/catalogue.rs.
const TOOLS = MENU_TOOLS as unknown as MenuTool[];
const tool = (name: string): MenuTool => {
  const found = TOOLS.find((t) => t.name === name);
  if (!found) throw new Error(`no tool ${name}`);
  return found;
};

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
  return ids.map(([id, kind]) => ({ id, kind, suppressed: false, inputs: {}, settable: true, intent: null }));
}
const PART: PartView = {
  id: 'plate',
  made_for: null,
  lifecycle: MODELED,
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
    expect(insert.refused).toEqual(['diameter_mm', 'depth_mm']);
    expect(rulesOf(hole, { kind: 'clearance' }).refused).toEqual(['diameter_mm']);
    expect(rulesOf(hole, { kind: 'clearance' }).words).toEqual({});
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
      at: { kind: 'position' },
    });
    // An optional choice lists null; the form leaves the field out instead.
    expect(kinds('add_shell').direction).toEqual({ kind: 'choice', options: ['inward', 'outward'] });
    expect(kinds('add_mirror').features).toEqual({ kind: 'features' });
    expect(kinds('add_revolve').profile).toEqual({ kind: 'sketch' });
    expect(kinds('add_loft').ruled).toEqual({ kind: 'switch' });
    expect(kinds('add_sketch').entities).toBeNull();
  });
});

describe('the menu for a selection', () => {
  it('offers the tools that take every selected thing', () => {
    expect(names(edge('base.end', 'base.side[a]'))).toEqual(['add_fillet', 'add_chamfer', 'add_revolve']);
    expect(names(edge('base.end', 'base.side[a]'), edge('base.end', 'base.side[b]'))).toEqual(['add_fillet', 'add_chamfer']);
    expect(names(face('base.end'))).toEqual(['add_hole', 'add_pin', 'add_alignment_pin', 'add_snap_fit', 'add_standard_part', 'add_shell', 'add_mirror', 'set_alias', 'set_orientation']);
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
    expect(names(face('axle_bearing[c].end'))).toEqual(['add_standard_part', 'set_alias']);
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
    expect(shown({})).toEqual(['kind*', 'diameter_mm*', 'depth_mm', 'at*']);
    expect(shown({ kind: 'clearance' })).toEqual(['kind*', 'size*', 'depth_mm', 'at*']);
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
      reverse: false,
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
    };
    for (const selection of [[edge('base.end', 'base.side[a]')], [face('base.end')]]) {
      for (const form of formsFor(TOOLS, target(...selection))) {
        const start = startValues(form, PART, 'By hand');
        // A snap fit's ends are a hook and a catch, a pin's a pin and a hole.
        const end = form.tool.name === 'add_snap_fit' ? 'catch' : typed.end;
        const values = Object.fromEntries(Object.entries({ ...start, ...typed, end }).filter(([name]) => name in start));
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
      made_for: null,
      weight: null,
      lifecycle: MODELED,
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
      ],
    };
    const mirror = formFor(tool('add_mirror'), target(face('base.end')))!;
    expect(choicesOf('features', mirror, part)).toEqual(['base', 'screws', 'row', 'bolts']);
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
