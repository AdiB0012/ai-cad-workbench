import { describe, expect, it } from 'vitest';
import { Actions } from './actions';
import type { ComponentView, ParameterView, PartView } from './core';
import LIBRARY from './core/mock-components.json';
import en from './i18n/en.json';
import type { MessageKey } from './i18n/index.svelte';
import { readable } from './names.svelte';
import { MOST_FOUND, searchEntries } from './search';

const t = (key: MessageKey, params: Record<string, string> = {}) =>
  en[key].replace(/\{(\w+)\}/g, (whole, name: string) => params[name] ?? whole);

const part = (id: string, features: [string, string][] = [], name = readable(id)) =>
  ({ id, name, features: features.map(([feature, kind]) => ({ id: feature, name: readable(feature), kind })) }) as unknown as PartView;
const parameter = (name: string, value: string | null, expression = value ?? '') =>
  ({ name, value, expression }) as unknown as ParameterView;

const library = (components: ComponentView[]) => ({ components, editable: true, error: null });

const MODEL = {
  parts: [
    part('front_wing', [
      ['body_1', 'extrude'],
      ['fold_edge', 'fillet'],
    ]),
    part('wheel', [['body_1', 'extrude']]),
  ],
  parameters: [parameter('wheel_width', '32 mm'), parameter('gap', null, 'missing * 2')],
  components: library([]),
};

function actions(): Actions {
  const all = new Actions();
  const add = (id: string, title: MessageKey, enabled = true) =>
    all.register({ id, label: () => title, run: () => {}, enabled: () => enabled });
  add('edit.undo', 'action.undo');
  add('edit.redo', 'action.redo', false);
  add('settings.open', 'settings.open');
  return all;
}

const find = (query: string, model: Partial<typeof MODEL> = {}) => searchEntries(actions(), { ...MODEL, ...model }, query, t, 'en');
const ids = (query: string) => find(query).entries.map((e) => e.id);

describe('search', () => {
  it('lists only the actions until something is typed (NF-20)', () => {
    expect(ids('').sort()).toEqual(['edit.redo', 'edit.undo', 'settings.open']);
    expect(ids('  ')).toHaveLength(3);
  });

  it('finds parts, features and parameters, and says what each is', () => {
    expect(find('wheel').entries.map((e) => [e.id, 'note' in e ? e.note : null])).toEqual([
      ['find.part.wheel', 'Part'],
      ['find.parameter.wheel_width', 'Parameter, 32 mm'],
      ['find.feature.wheel.body_1', 'extrude in Wheel'],
    ]);
    expect(find('fillet').entries).toMatchObject([
      { id: 'find.feature.front_wing.fold_edge', note: 'fillet in Front wing', place: { part: 'front_wing', feature: 'fold_edge' } },
    ]);
    // A parameter without a value shows what was written.
    expect(find('gap').entries).toMatchObject([{ note: 'Parameter, missing * 2', place: { parameter: 'gap' } }]);
  });

  it('takes a name as written or as spoken', () => {
    for (const query of ['front_wing', 'front wing', 'Front  Wing', 'FRONT_WING']) {
      expect(ids(query)[0], query).toBe('find.part.front_wing');
    }
  });

  it('finds a part and a feature by the name and by the id, and says the id where the name does not (D-03)', () => {
    const seat = { id: 'holes', name: 'Bearing seat', kind: 'hole' };
    const holder = { ...part('motor_mount', [], 'Motorhalter vorn'), features: [seat] } as unknown as PartView;
    const model = { parts: [holder, part('lid')], parameters: [] };
    for (const query of ['Motorhalter vorn', 'motorhalter', 'motor_mount', 'motor mount', 'vorn']) {
      expect(find(query, model).entries[0], query).toMatchObject({
        id: 'find.part.motor_mount',
        title: 'Motorhalter vorn',
        note: 'Part · motor_mount',
      });
    }
    for (const query of ['bearing', 'holes']) {
      expect(find(query, model).entries, query).toMatchObject([{ title: 'Bearing seat', note: 'hole in Motorhalter vorn · holes' }]);
    }
    // A name the id reads as is not said twice.
    expect(find('lid', model).entries).toMatchObject([{ title: 'Lid', note: 'Part' }]);
  });

  it('finds the features of a mirrored part where they are changed, in its original (F-101)', () => {
    const right = { ...part('wheel_right', [['body_1', 'extrude']]), follows: 'wheel' };
    const found = find('body', { parts: [...MODEL.parts, right] }).entries.map(({ id }) => id);
    expect(found.filter((id) => id.includes('body_1'))).toHaveLength(2);
    expect(found.some((id) => id.includes('wheel_right'))).toBe(false);
    expect(find('wheel right', { parts: [...MODEL.parts, right] }).entries.some(({ id }) => id.includes('wheel_right'))).toBe(true);
  });

  it('puts an exact name first, then a command that starts so, then the other names', () => {
    const all = actions();
    for (const [id, title] of [
      ['a.wheelie', 'action.undo'],
      ['b.wheel', 'action.redo'],
    ] as const) {
      all.register({ id, label: () => title, run: () => {} });
    }
    const words = (key: MessageKey, params?: Record<string, string>) =>
      key === 'action.undo' ? 'Wheel alignment' : key === 'action.redo' ? 'Turn the wheel' : t(key, params);
    const listed = (query: string) =>
      searchEntries(all, MODEL, query, words, 'en')
        .entries.map((e) => e.id)
        .filter((id) => !id.startsWith('edit.'));
    expect(listed('wheel')).toEqual([
      'find.part.wheel',
      'a.wheelie',
      'find.parameter.wheel_width',
      'b.wheel',
      'find.feature.wheel.body_1',
    ]);
    expect(listed('whee')[0]).toBe('a.wheelie');
  });

  it('finds a part by either spelling of a German word', () => {
    const model = { ...MODEL, parts: [part('housing', [], 'Differenzialgehäuse')] };
    for (const typed of ['different', 'differential', 'differenz']) {
      expect(searchEntries(actions(), model, typed, t, 'de').entries.map((e) => e.id), typed).toEqual(['find.part.housing']);
    }
  });

  it('puts a part before the commands that start with its name, as German ones do', () => {
    const all = actions();
    all.register({ id: 'export.step.wheel', label: () => 'action.redo', params: () => ({ part: 'wheel' }), run: () => {} });
    const words = (key: MessageKey, params?: Record<string, string>) =>
      key === 'action.redo' ? `${params?.part ?? '{part}'} als STEP exportieren` : t(key, params);
    const listed = searchEntries(all, MODEL, 'whe', words, 'de').entries.map((e) => e.id);
    expect(listed.indexOf('find.part.wheel')).toBe(0);
    expect(listed).toContain('export.step.wheel');
  });

  it('lists a part once: as itself, or as the command that selects it', () => {
    const all = actions();
    all.register({ id: 'selection.part.wheel', label: () => 'selection.selectPart', params: () => ({ part: 'wheel' }), run: () => {} });
    const listed = (query: string) => searchEntries(all, MODEL, query, t, 'en').entries.map((e) => e.id);
    expect(listed('wheel')).not.toContain('selection.part.wheel');
    expect(listed('select wheel')).toEqual(['selection.part.wheel']);
    expect(listed('')).toContain('selection.part.wheel');
  });

  it('finds a component of the library by its name and its category (F-400)', () => {
    const model = { components: library(LIBRARY.components as unknown as ComponentView[]) };
    expect(find('3652sl', model).entries).toMatchObject([
      {
        title: 'Hobbywing QuicRun 3652SL G2 4000KV',
        note: 'Component library, Brushless motors',
        place: { component: 'hobbywing-quicrun-3652sl-g2' },
      },
    ]);
    expect(find('servos', model).entries.map((e) => e.title)).toEqual(['Hitec HS-422']);
    // The model's own part comes first.
    expect(find('servo', { ...model, parts: [part('servo_mount')] }).entries.map((e) => e.id)).toEqual([
      'find.part.servo_mount',
      'find.component.hitec-hs-422',
    ]);
  });

  it('puts what cannot run now last', () => {
    const model = { parts: [part('redo_plate')], parameters: [] };
    expect(find('redo', model).entries.map((e) => [e.id, e.enabled])).toEqual([
      ['find.part.redo_plate', true],
      ['edit.redo', false],
    ]);
  });

  it('shows the best of many and says how many more there are', () => {
    const parts = Array.from({ length: MOST_FOUND + 7 }, (_, n) => part(`rib_${n}`));
    const { entries, more } = find('rib', { parts: [...parts, part('rib')], parameters: [] });
    expect(entries).toHaveLength(MOST_FOUND);
    expect(entries[0]?.id).toBe('find.part.rib');
    expect(more).toBe(8);
  });
});
