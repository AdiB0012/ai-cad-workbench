import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { ComponentSpec, ComponentSwaps, FeatureView, PartView, PreviewView, Selected } from './core/types';
import type { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { learnNames } from './names.svelte';
import { differences, followsRows, inShort, leftBySwap, misfitsIn, selectedComponent, swapCall } from './swap';

const feature = (id: string, kind: string, inputs: object): FeatureView => ({ id, name: id, kind, inputs: { id, ...inputs } }) as unknown as FeatureView;
const mount = {
  id: 'mount',
  name: 'Mount',
  features: [
    feature('plate', 'extrude', {}),
    feature('motor', 'component', { component: 'old' }),
    feature('screws', 'hole', { at: { component: 'motor' }, size: 'M3' }),
    feature('bore', 'hole', { at: { component: 'motor', item: 'shaft' }, diameter_mm: 14 }),
  ],
} as unknown as PartView;
const alone = { id: 'battery', name: 'Battery', bought: true, features: [feature('battery', 'component', { component: 'pack' })] } as unknown as PartView;
const tray = { id: 'tray', name: 'Tray', features: [feature('straps', 'hole', { at: { component: 'battery_left' }, size: 'M3' })] } as unknown as PartView;
const image = { ...mount, id: 'mount_mirrored', follows: 'mount' };
const core = { parts: [mount, alone, tray, image], places: [{ place: 'battery_left', part: 'battery' }] } as unknown as CoreState;
const at = { part: 'mount', feature: 'motor' };

const spec = (more: object) => ({ id: 'x', maker: 'Maker', model: 'One', category: 'motor_brushless', envelope: { shape: 'cylinder', diameter_mm: 36, length_mm: 52 }, ...more }) as unknown as ComponentSpec;
const holes = (pitch_circle_mm: number) => ({ mount: { holes: [{ thread: 'M3', pitch_circle_mm, count: 2, depth_mm: 5 }] } });

beforeEach(() => learnNames(core.parts, null));
afterEach(() => {
  setLocale('en');
  learnNames([], null);
});

describe('one component in place of another (F-405)', () => {
  it('is offered for a component in a part and for one by itself, and not for a mirrored part', () => {
    const picked = (part: string, reference: Selected['reference']) => selectedComponent(core, { part, kind: 'face', reference } as Selected);
    expect(picked('mount', { face: 'motor.body.side' })).toEqual(at);
    expect(picked('mount', { feature: 'motor' })).toEqual(at);
    expect(picked('mount', { face: 'plate.end' })).toBeNull();
    expect(picked('mount', null)).toBeNull();
    expect(picked('battery', null)).toEqual({ part: 'battery', feature: 'battery' });
    expect(picked('mount_mirrored', { face: 'motor.body.side' })).toBeNull();
  });

  it('is the call the assistant makes too (AC-23)', () => {
    expect(swapCall(at, 'new')).toEqual({ tool: 'set_feature', input: { part: 'mount', id: 'motor', set: { component: 'new' } } });
  });

  it('says what the other one has otherwise, with what tells two alike sizes apart', () => {
    const was = { id: 'old', spec: spec({ ...holes(25), mass: { g: 224 } }), price: null };
    const other = { id: 'new', spec: spec({ ...holes(19), unknown: ['shaft'] }), price: { amount: 12.5, currency: 'EUR' }, differs: ['mount', 'shaft', 'mass', 'price'] };
    expect(differences({ was, others: [] } as unknown as ComponentSwaps, other as unknown as ComponentSwaps['others'][number])).toEqual([
      { name: 'Mounting holes', was: '2 × M3, up to 5 mm deep, on a circle of 25 mm', is: '2 × M3, up to 5 mm deep, on a circle of 19 mm' },
      { name: 'Shaft', was: 'none', is: 'not known yet' },
      { name: 'Weight', was: '224 g', is: 'not known yet' },
      { name: 'Price', was: 'no price', is: '€12.50' },
    ]);
  });

  it('lists what goes to the new holes and what changes its size, and not the component itself', () => {
    const field = (name: string, before: unknown, after: unknown) => ({ field: name, before, after });
    const changed = (id: string, fields: object[], change = 'changed') => ({ id, name: id, kind: 'hole', change, moved: false, fields });
    const preview = {
      parameters: [{ name: 'mount_round', before: { expression: '36 mm', value: '36 mm' }, after: { expression: '42 mm', value: '42 mm' } }],
      parts: [
        {
          part: 'mount',
          features: [
            changed('motor', [field('component', 'old', 'new')]),
            changed('screws', [field('size', 'M3', 'M4')]),
            changed('bore', [field('at.item', 'shaft', 'middle'), field('diameter_mm', 14, 16)]),
            changed('washer', [], 'removed'),
          ],
        },
      ],
    } as unknown as PreviewView;
    const rows = followsRows(preview, at, core, true).map(({ label, before, after, note }) => [label, before, after, note]);
    expect(rows).toEqual([
      ['Mount · screws', null, null, 'moves to the new holes'],
      ['Mount · screws: Size', 'M3', 'M4', null],
      ['Mount · bore: Place on it', 'Its shaft', 'Its middle', null],
      ['Mount · bore: Diameter', '14 mm', '16 mm', null],
      ['Mount · Washer', null, null, 'removed'],
      ['mount_round', '36 mm', '42 mm', null],
    ]);
    // With the same holes nothing goes anywhere, and a component by itself has its holes in the parts beside its places.
    expect(followsRows({ parts: [], parameters: [] }, at, core, false)).toEqual([]);
    expect(followsRows({ parts: [], parameters: [] }, { part: 'battery', feature: 'battery' }, core, true).map(({ label }) => label)).toEqual(['Tray · straps']);
  });

  it('tells the others apart at a glance', () => {
    const other = (differs: string[]) => inShort({ id: 'new', spec: spec({ ...holes(19), mass: { g: 330 } }), price: { amount: 39.9, currency: 'EUR' }, differs } as unknown as ComponentSwaps['others'][number]);
    expect(other(['envelope', 'mount', 'shaft', 'mass', 'price'])).toBe('Ø36 × 52 mm · 2 × M3, up to 5 mm deep · 330 g · €39.90');
    expect(other(['shaft', 'boss'])).toBe('Different: Shaft, Boss round the shaft');
    expect(other([])).toBe('Same sizes');
  });

  it('leaves to the assistant only what does not fit since the last edit', () => {
    const warnings = [{ code: 'SWAP_KEPT' }, { code: 'FIT_UNCALIBRATED' }, { code: 'SWAP_EDGE' }];
    expect(misfitsIn(warnings)).toEqual([{ code: 'SWAP_EDGE' }]);
    const after = (tool: string, input: object, codes: string[], ok = true) =>
      leftBySwap({ answer: { tool, input, result: { ok, warnings: codes.map((code) => ({ code })) } } } as unknown as CoreState);
    const input = { part: 'mount', id: 'motor', set: { component: 'new' } };
    expect(after('set_feature', input, ['SWAP_EDGE'])).toEqual({ part: 'mount', component: 'new' });
    expect(after('set_feature', input, ['SWAP_KEPT'])).toBeNull();
    // Nobody but the user can measure the real one.
    expect(after('set_feature', input, ['SWAP_MEASURE'])).toBeNull();
    expect(after('set_feature', input, ['SWAP_EDGE'], false)).toBeNull();
    expect(after('set_feature', { ...input, set: { offset_mm: 2 } }, ['SWAP_EDGE'])).toBeNull();
    expect(leftBySwap({ answer: null } as unknown as CoreState)).toBeNull();
  });
});
