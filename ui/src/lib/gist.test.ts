import { afterEach, describe, expect, it } from 'vitest';
import { GISTS, type Bought, type BoughtItem, type Gist } from './core/types';
import { boughtKey, boughtName, boughtWhere, gistText } from './gist';
import { LOCALES, setLocale } from './i18n/index.svelte';

const gist = (what: Gist['what'], main: Gist['main'] = null, count: number | null = null): Gist => ({ what, main, count });
const item = (kind: BoughtItem['kind'], more: Partial<BoughtItem> = {}): BoughtItem => ({ kind, size: null, style: null, length_mm: null, component: null, ...more });
const motor = (category: 'motor_brushless' | null = 'motor_brushless'): BoughtItem =>
  item('component', { component: { id: 'my-motor', maker: 'Hobbywing', model: 'QuicRun 3652SL', category } });

afterEach(() => setLocale('en'));

describe('gistText', () => {
  it('says the kind, the main size and how many', () => {
    expect(
      [
        gist('sketch'),
        gist('extrude', { length_mm: 4 }),
        gist('cut', 'through'),
        gist('hole', { diameter_mm: 13 }, 1),
        gist('hole', { size: 'M3' }, 4),
        gist('insert_hole', { size: 'M3x5.7' }, 2),
        gist('fillet', { radius_mm: 2.345 }),
        gist('revolve', { angle_deg: 270 }),
        gist('pattern', null, 6),
        gist('boolean'),
      ].map(gistText),
    ).toEqual([
      'Sketch',
      'Extrude 4 mm',
      'Cut through',
      'Hole Ø13',
      'Hole M3 × 4',
      'Insert hole M3 × 5.7 × 2',
      'Fillet R2.35',
      'Revolve 270°',
      'Pattern × 6',
      'Combine',
    ]);
  });

  it('counts slots, whose sizes are in their sketch', () => {
    expect(gistText(gist('slot', { length_mm: 5 }, 2))).toBe('Slot × 2');
    expect(gistText(gist('slot', 'through', 1))).toBe('Slot');
  });

  it('names what a bought part is', () => {
    expect(gistText(gist('standard_part', { bought: item('screw', { size: 'M3', length_mm: 8 }) }, 4))).toBe('M3 × 8 screw × 4');
    expect(gistText(gist('component', { bought: motor() }))).toBe('Brushless motor');
    expect(gistText(gist('component', { bought: motor(null) }))).toBe('Component');
  });

  it('has words for every kind in both languages, with the numbers of that language', () => {
    for (const lang of LOCALES) {
      setLocale(lang);
      for (const what of GISTS) expect(gistText(gist(what)), `${lang} ${what}`).not.toMatch(/gist\.|^$/);
    }
    setLocale('de');
    expect(gistText(gist('hole', { diameter_mm: 3.2 }, 4))).toBe('Bohrung Ø3,2 × 4');
  });
});

describe('bought parts', () => {
  it('go by their size and shape, and a component by its maker and model', () => {
    expect(
      [
        item('heat_insert', { size: 'M3x5.7' }),
        item('screw', { size: 'M3', length_mm: 8 }),
        item('screw', { size: 'M3', length_mm: 8, style: 'countersunk' }),
        item('nut', { size: 'M3', style: 'thin' }),
        item('bearing', { size: '608' }),
        item('shaft', { size: '3', length_mm: 41.5 }),
        motor(),
      ].map(boughtName),
    ).toEqual(['M3 × 5.7 heat insert', 'M3 × 8 screw', 'M3 × 8 countersunk screw', 'M3 thin nut', '608 bearing', 'Ø3 × 41.5 shaft', 'Hobbywing QuicRun 3652SL']);
  });

  it('say which parts hold them, each part once', () => {
    const at = [
      { part: 'hub', feature: 'a', count: 2 },
      { part: 'nose', feature: 'a', count: 1 },
      { part: 'hub', feature: 'b', count: 2 },
    ];
    const bought: Bought = { item: item('bearing', { size: '608' }), count: 5, at };
    expect(boughtWhere(bought)).toBe('Hub × 4, Nose');
  });

  it('are told apart by all that tells them apart', () => {
    const kinds = [item('screw', { size: 'M3', length_mm: 8 }), item('screw', { size: 'M3', length_mm: 10 }), item('screw', { size: 'M3', length_mm: 8, style: 'countersunk' }), motor()];
    expect(new Set(kinds.map(boughtKey)).size).toBe(kinds.length);
  });

  it('can be a part the user drew, which goes by its own name (F-404)', () => {
    const rod = { ...item('shaft', {}), kind: 'part', part: { id: 'push_rod', name: 'Push rod' } } as Bought['item'];
    expect([boughtName(rod), boughtKey(rod)]).toEqual(['Push rod', 'part.push_rod']);
  });
});
