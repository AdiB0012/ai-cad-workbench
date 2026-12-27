import { afterEach, describe, expect, it } from 'vitest';
import { mockGearMesh } from './core/mock-gears';
import { mockBought, mockGist } from './core/mock-gist';
import { MOCK_MODELED } from './core/mock-lifecycle';
import { noShopping } from './core/mock-shopping';
import MENU_TOOLS from './core/mock-tools.json';
import type { FeatureView, MenuTool, PartView, ShoppingRow } from './core/types';
import { firstPair, freePairName, gearsOf, pairCall, pairSizes, type PairTyped } from './gears';
import { gistText } from './gist';
import { setLocale } from './i18n/index.svelte';
import { holds } from './menu/schema';
import { groupsOf, rowName } from './shopping';

afterEach(() => setLocale('en'));

function gear(id: string, inputs: FeatureView['inputs'], suppressed = false): FeatureView {
  return { id, name: id, kind: 'gear', suppressed, inputs: { id, ...inputs }, settable: true, sizes: [], gist: null, worked: [], intent: null };
}
/** A part with the lines the core writes beside its features. */
function part(id: string, ...features: FeatureView[]): PartView {
  const bare: PartView = { id, name: id, bought: false, made_for: null, lifecycle: MOCK_MODELED, aliases: {}, features, prints: [], fits_off: [], weight: null };
  return { ...bare, features: features.map((f) => ({ ...f, gist: mockGist(f, bare, []) })) };
}

const PINION = gear('pinion', { diametral_pitch: 48, teeth: 20, bought: true, bore: { diameter_mm: 3.17 } });
const MOUNT = part('motor_mount', PINION);
const SPUR = part('spur', gear('gear', { diametral_pitch: 48, teeth: 80 }));
const WINCH = part('winch', gear('drum', { module_mm: 1, teeth: 40 }));
const EMPTY: PairTyped = { pinion: '', gear: '', name: 'drive', from: '', to: '', play: '' };
const MESH = (MENU_TOOLS as unknown as MenuTool[]).find(({ name }) => name === 'gear_mesh')!;

describe('the gears of a project (F-410)', () => {
  it('are named as they are sold, a bought one with its shaft', () => {
    expect(gearsOf([MOUNT, SPUR, WINCH]).map(({ key, size, teeth }) => [key, size, teeth])).toEqual([
      ['motor_mount/pinion', '48P 20T 3.17 mm', 20],
      ['spur/gear', '48P 80T', 80],
      ['winch/drum', 'mod 1 40T', 40],
    ]);
    expect(gistText(MOUNT.features[0]!.gist!)).toBe('Gear 48P 20T 3.17 mm');
    expect(gistText(SPUR.features[0]!.gist!)).toBe('Gear 48P 80T');
    setLocale('de');
    expect(gistText(SPUR.features[0]!.gist!)).toBe('Zahnrad 48P 80T');
  });

  it('leave out one that is suppressed, and every other feature', () => {
    const off = part('spur', gear('gear', { module_mm: 1, teeth: 40 }, true), { ...gear('body', {}), kind: 'extrude' });
    expect(gearsOf([off])).toEqual([]);
  });

  it('start a pair with the newest two of one pitch, the smaller as the pinion', () => {
    const pair = { pinion: 'motor_mount/pinion', gear: 'spur/gear' };
    expect(firstPair(gearsOf([MOUNT, SPUR, WINCH]))).toEqual(pair);
    expect(firstPair(gearsOf([SPUR, WINCH, MOUNT]))).toEqual(pair);
    expect(firstPair(gearsOf([SPUR, WINCH]))).toBeNull();
    expect(firstPair([])).toBeNull();
  });

  it('get a name no other pair has', () => {
    expect(freePairName([])).toBe('drive');
    expect(freePairName([{ name: 'drive_shaft' }])).toBe('drive_2');
    expect(freePairName([{ name: 'drive_centre' }, { name: 'drive_2_centre' }])).toBe('drive_3');
  });
});

describe('a bought gear on the shopping list', () => {
  it('stands with the motor it goes on, not with the screws', () => {
    const [bought] = mockBought([MOUNT, SPUR], [], [], {});
    const row = { ...bought!, price: null } as unknown as ShoppingRow;
    const groups = groupsOf({ ...noShopping(), bought: [row] });
    expect(groups.map(({ title, rows }) => [title, rows.map(rowName)])).toEqual([['shopping.group.components', ['Gear 48P 20T 3.17 mm']]]);
    expect(mockBought([SPUR], [], [], {})).toEqual([]);
  });
});

describe('the call of a pair', () => {
  const gears = gearsOf([MOUNT, SPUR]);
  const picked: PairTyped = { ...EMPTY, ...firstPair(gears)! };

  it('holds what the user picked, in the shape the tool takes', () => {
    const plain = pairCall(gears, picked)!;
    expect(plain).toEqual({
      tool: 'gear_mesh',
      input: { name: 'drive', pinion: { part: 'motor_mount', id: 'pinion' }, gear: { part: 'spur', id: 'gear' } },
    });
    const full = pairCall(gears, { ...picked, from: '18', to: ' 22 ', play: '0,15' })!;
    expect(full.input).toMatchObject({ pinion_teeth: { from: 18, to: 22 }, backlash_mm: 0.15 });
    for (const { input } of [plain, full]) expect(holds(MESH.input, input)).toBe(true);
  });

  it('waits for both ends of the range, for numbers and for both gears', () => {
    const waits: Partial<PairTyped>[] = [{ from: '18' }, { to: '22' }, { from: '18.5', to: '22' }, { play: 'some' }, { name: ' ' }, { gear: '' }, { pinion: 'gone/gear' }];
    for (const typed of waits) expect(pairCall(gears, { ...picked, ...typed }), JSON.stringify(typed)).toBeNull();
  });

  it('is answered with the distance of the axes', () => {
    const made = mockGearMesh(pairCall(gears, { ...picked, from: '18', to: '22' })!.input, [MOUNT, SPUR], []);
    if ('message' in made) throw new Error(made.message);
    const sizes = pairSizes(made.measure)!;
    expect(made.measure.nominal_mm).toBeCloseTo(26.4583, 4);
    expect(sizes.centre_mm).toBeGreaterThan(26.4583);
    expect(sizes).toMatchObject({ ratio: 4, slot_length_mm: expect.any(Number) });
    expect(sizes.parameters).toEqual(Object.keys(made.writes));
    // An answer that is none shows no numbers.
    expect(pairSizes({ centre_mm: 26.6 })).toBeNull();
    expect(pairSizes({})).toBeNull();
  });
});
