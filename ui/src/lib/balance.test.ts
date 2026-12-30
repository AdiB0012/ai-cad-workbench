import { afterEach, describe, expect, it } from 'vitest';
import {
  accessOf,
  aheadOf,
  balanceRows,
  cableName,
  cableText,
  centreLines,
  endKey,
  endOf,
  exactText,
  missingRows,
  NO_BALANCE,
  pushCalls,
  pushText,
  reachOf,
  splitText,
  wantedText,
  type TwoAxles,
} from './balance';
import { NO_ORDER } from './assembly-order';
import type { BalanceView, BatteryView, BoughtItem, CollisionSide, Vec3 } from './core';
import type { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { balanceMarks } from './viewport/balance-marks';

const AXLES: TwoAxles = {
  state: 'two',
  along: 0,
  rear_mm: -135,
  front_mm: 135,
  rear_at_mm: [-135, 0, 0],
  front_at_mm: [135, 0, 0],
  from_wheels: true,
  split: { front_g: 151.2, rear_g: 198.7, front_pct: 43.24, off_points: 0.8 },
  centre: { ahead_mm: 116.7, left_mm: -2.5, above_mm: 31.2 },
};
const BATTERY: BatteryView = { place: 'battery', part: 'battery', item: null, mass_g: 120, at_mm: [-40.4, 0, 30], points_per_10_mm: 1.27, to_wanted_mm: 12, moves: true };
const LIPO: BoughtItem = { kind: 'component', size: null, style: null, length_mm: null, component: { id: 'lipo', maker: 'Gens', model: 'Ace', category: 'battery' } };

const car = (more: Partial<BalanceView> = {}): BalanceView => ({ ...NO_BALANCE, placed: true, all: { mass_g: 349.9, centre_mm: [-18.3, -2.5, 31.2], off_g: 12.4 }, axles: AXLES, batteries: [BATTERY], ...more });
/** A core whose car has `balance`, and whose battery comes out as `batteries` says. */
const core = (balance: BalanceView, batteries: { way: Vec3 | null; by: CollisionSide[] }[] = [], waits = false): CoreState =>
  ({
    balance,
    pendingChange: null,
    places: [{ place: 'battery', part: 'battery' }, { place: 'esc', part: 'esc' }, { place: 'tray_left', part: 'tray' }],
    assemblyOrder: { ...NO_ORDER, state: 'checked', waits, batteries: batteries.map((one) => ({ what: side('battery', 'battery'), ...one })) },
  }) as unknown as CoreState;
const side = (place: string, item: string | null = null): CollisionSide => ({ place, part: place, item, body: null, faces: [] });

describe('the balance in words (F-406)', () => {
  afterEach(() => setLocale('en'));

  it('gives two shares that add up as they are written', () => {
    expect(splitText(AXLES)).toBe('43.2 : 56.8');
    expect(splitText({ ...AXLES, split: { ...AXLES.split!, front_pct: 33.35 } })).toBe('33.4 : 66.6');
    expect(splitText({ ...AXLES, split: null })).toBeNull();
    expect(splitText({ state: 'more' })).toBeNull();
    setLocale('de');
    expect(splitText(AXLES)).toBe('43,2 : 56,8');
  });

  it('says how far the split is from the wanted one', () => {
    expect(wantedText(car())).toBe('');
    expect(wantedText(car({ wanted_pct: 43 }))).toBe('As wanted');
    expect(wantedText(car({ wanted_pct: 45, off_points: -1.76 }))).toBe('1.8 points too little at the front');
    expect(wantedText(car({ wanted_pct: 40, off_points: 3.24 }))).toBe('3.2 points too much at the front');
  });

  it('says where the centre of mass is, as a driver sees it', () => {
    expect(centreLines(AXLES)).toEqual([['Ahead of the rear axle', '116.7 mm'], ['Right of the middle', '2.5 mm'], ['Above the ground', '31.2 mm']]);
    expect(centreLines({ ...AXLES, centre: { ahead_mm: -4, left_mm: 0.01, above_mm: 31.2 } })).toEqual([['Behind the rear axle', '4 mm'], ['Beside the middle', '0 mm'], ['Above the ground', '31.2 mm']]);
  });

  it('names each thing that is missing, and why', () => {
    const missing = [
      { why: 'unknown', part: 'tray', item: LIPO, count: 2, mass_g: null },
      { why: 'nowhere', part: 'wing', item: null, count: 1, mass_g: 82.4 },
      { why: 'not_drawn', part: null, item: { ...LIPO, kind: 'heat_insert', size: 'M3x5.7', component: null }, count: 4, mass_g: 1.6 },
    ] as BalanceView['missing'];
    expect(missingRows(car({ missing })).map(({ name, why }) => `${name}: ${why}`)).toEqual([
      'Gens Ace × 2 in Tray: its data has no weight',
      'Wing: has no place yet, ≈ 82.4 g',
      'M3 × 5.7 heat insert × 4: a hole needs it, but it is not in the model, ≈ 1.6 g',
    ]);
  });

  it('says how exact the sum is, and the split only where there is one', () => {
    expect(exactText(car())).toMatch(/^An estimate, to about ±12\.4 g and ±0\.8 points in the split\./);
    expect(exactText(car({ axles: { state: 'none' } }))).toMatch(/^An estimate, to about ±12\.4 g\./);
    expect(exactText(NO_BALANCE)).toBe('');
  });

  it('marks the centre down to the ground, each axle and each cable', () => {
    const run = { way_mm: 100, cut_mm: 110, corners: [[0, 0, 0], [100, 0, 0]] as Vec3[], plugs_known: true };
    const ends = { from: { place: 'battery' }, to: { place: 'esc' }, margin_pct: 10 };
    const marks = balanceMarks(car({ cables: [{ name: 'a', ...ends, run }, { name: 'b', ...ends, run: null }] }), 7);
    expect(marks.centre).toEqual({ at: [-18.3, -2.5, 31.2], bottom: 0, label: 'Centre of mass' });
    expect(marks.tags).toEqual([{ at: [135, 0, 0], label: 'Front 151 g, 43.2 %' }, { at: [-135, 0, 0], label: 'Rear 199 g, 56.8 %' }]);
    expect(marks.ways).toEqual([run.corners]);
    // Without axles, down to what reaches lowest.
    expect(balanceMarks(car({ axles: { state: 'none' } }), 7)).toMatchObject({ centre: { bottom: 7 }, tags: [] });
    expect(balanceMarks(NO_BALANCE, null)).toMatchObject({ centre: null, tags: [], ways: [] });
  });
});

describe('a push of the battery (F-406)', () => {
  /** A car that drives towards the lower end of Y. */
  const TURNED: TwoAxles = { ...AXLES, along: 1, rear_mm: 120, front_mm: -120 };

  it('goes along the car, and stays between the axles', () => {
    expect(aheadOf(AXLES)).toEqual([1, 0, 0]);
    expect(reachOf(AXLES, BATTERY)).toEqual([-94, 175]);
    expect(aheadOf(TURNED)).toEqual([0, -1, 0]);
    expect(reachOf(TURNED, { ...BATTERY, at_mm: [0, 20, 30] })).toEqual([-100, 140]);
    // One that hangs over the front axle can only come back.
    expect(reachOf(AXLES, { ...BATTERY, at_mm: [150, 0, 30] })).toEqual([-285, 0]);
  });

  it('is one call, and none where the battery stands or cannot be pushed', () => {
    expect(pushCalls(car(), { place: 'battery', mm: 12.5 })).toEqual([{ tool: 'nudge_part', input: { place: 'battery', by_mm: [12.5, 0, 0] } }]);
    expect(pushCalls(car({ axles: TURNED }), { place: 'battery', mm: 10 })).toEqual([{ tool: 'nudge_part', input: { place: 'battery', by_mm: [0, -10, 0] } }]);
    expect(pushCalls(car(), { place: 'battery', mm: 0 })).toBeNull();
    expect(pushCalls(car(), { place: 'gone', mm: 5 })).toBeNull();
    expect(pushCalls(car({ batteries: [{ ...BATTERY, moves: false }] }), { place: 'battery', mm: 5 })).toBeNull();
    expect(pushCalls(car({ axles: { state: 'none' } }), { place: 'battery', mm: 5 })).toBeNull();
    expect(pushCalls(car(), null)).toBeNull();
  });

  it('is said ahead or back', () => {
    expect([pushText(0), pushText(12), pushText(-3.4)]).toEqual(['where it stands', '12 mm ahead', '3.4 mm back']);
  });
});

describe('a battery that comes out by itself (F-406)', () => {
  const said = (way: Vec3 | null, by: CollisionSide[] = [], axles: BalanceView['axles'] = AXLES) => accessOf(core(car({ axles }), [{ way, by }]), BATTERY);

  it('says the way as a driver sees it', () => {
    expect(said([0, 0, 1])).toEqual({ status: 'pass', text: 'Comes out upwards, with nothing else taken off' });
    expect(said([1, 0, 0]).text).toContain('to the front');
    expect(said([0, 1, 0]).text).toContain('to the left');
    expect(said([0, 1, 0], [], { ...AXLES, along: 1, front_mm: -135, rear_mm: 135 }).text).toContain('to the rear');
    expect(said([0, 1, 0], [], { state: 'none' }).text).toContain('to one side');
    expect(said([0.6, 0, 0.8]).text).toContain('at a slant');
  });

  it('names what is in the way once, and says when nothing is known', () => {
    const lid = side('lid');
    expect(said([0, 0, 1], [lid, { ...lid, body: 'rim' }])).toEqual({ status: 'warn', text: 'Does not come out by itself. In the way: Lid' });
    expect(accessOf(core(car()), BATTERY)).toEqual({ status: 'none', text: 'The app could not look whether it comes out.' });
    expect(accessOf(core(car(), [], true), BATTERY)).toEqual({ status: 'none', text: 'Looking whether it comes out…' });
  });
});

describe('the rows of the Checks tab (F-406)', () => {
  const row = (balance: BalanceView) => balanceRows(core(balance, [{ way: [0, 0, 1], by: [] }]));

  it('judge the split where one is wanted, and call it good only when nothing is missing', () => {
    expect(row(car()).map(({ key }) => key)).toEqual([`battery ${endKey(BATTERY)}`]);
    expect(row(car({ wanted_pct: 43 }))[0]).toMatchObject({ key: 'balance', status: 'pass', detail: '43.2 : 56.8, as wanted (43 % at the front)' });
    const off = car({ wanted_pct: 45, off_points: -1.76 });
    expect(row(off)[0]).toMatchObject({ status: 'warn', detail: '43.2 : 56.8, and 45 % is wanted at the front: 1.8 points too little at the front' });
    const missing = [{ why: 'nowhere', part: 'wing', item: null, count: 1, mass_g: null }] as BalanceView['missing'];
    // It warns without the wing too, and says that the wing is missing.
    expect(row({ ...off, missing })[0]).toMatchObject({
      status: 'warn',
      detail: '43.2 : 56.8 so far, and 45 % is wanted at the front: 1.8 points too little at the front. Not everything has a weight and a place: 1 missing. Balance in Analyze mode names them.',
    });
    expect(row(car({ wanted_pct: 43, missing }))[0]).toMatchObject({ status: 'none' });
    expect(row({ ...off, waits: true })[0]).toMatchObject({ status: 'none', detail: '43.2 : 56.8 so far. Parts are being rebuilt.' });
    expect(row({ ...off, axles: { state: 'none' } })[0]).toMatchObject({ status: 'none', detail: 'Known once the parts weigh something and there are two axles' });
    expect(row(NO_BALANCE)).toEqual([]);
  });
});

describe('a cable (F-406)', () => {
  it('has a name of its own from its two ends', () => {
    const at = core(car());
    const [battery, held] = [{ place: 'battery' }, { place: 'tray_left', item: 'esc_1' }];
    expect(cableName(at, battery, { place: 'esc' }, [])).toBe('battery_to_esc');
    expect(cableName(at, battery, { place: 'esc' }, ['battery_to_esc', 'battery_to_esc_2'])).toBe('battery_to_esc_3');
    expect(cableName(at, held, battery, [])).toBe('esc_1_to_battery');
    // As long as a name may be.
    expect(cableName(at, { place: 'a'.repeat(60) }, battery, []).length).toBeLessThanOrEqual(60);
  });

  it('says how long to cut it, or why there is no length', () => {
    const cable = { name: 'a', from: { place: 'battery' }, to: { place: 'esc' }, margin_pct: 12.5 };
    expect(cableText({ ...cable, run: { way_mm: 99.6, cut_mm: 113, corners: [], plugs_known: true } })).toEqual({ cut: '113 mm', detail: '100 mm of way, and 12.5 % more' });
    expect(cableText({ ...cable, run: null })).toEqual({ cut: 'no length', detail: 'One of its ends has no place now.' });
  });

  it('keeps which end was picked', () => {
    for (const end of [{ place: 'battery' }, { place: 'tray_left', item: 'esc' }]) expect(endOf(endKey(end))).toEqual(end);
  });
});
