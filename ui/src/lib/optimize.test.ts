import { afterEach, describe, expect, it } from 'vitest';
import type { LeftAlone, OptimizeChange, OptimizeChoice, OptimizeView, OrientationWay, PartChecks, PartSlicing } from './core';
import type { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { cannotOptimize, changeCount, changeReason, choiceNote, choiceText, facts, findingsThen, isGood, leftText } from './optimize';

afterEach(() => setLocale('en'));

const way = (fields: Partial<OrientationWay> = {}) => ({ face: null, up: '+Z', chosen: true, fits: true, score: 80.4, support_mm3: 0, support_score: 100, overhang_deg: 0, contact_mm2: 100, holds: true, ...fields }) as OrientationWay;
const foot: OptimizeChange = { kind: 'foot', edges: 4, mm: 0.4, label: '', needs: [] };
const choice = (fields: Partial<OptimizeChoice> = {}): OptimizeChoice => ({ way: way(), after: way(), turned: false, needed: true, changes: [foot], left: [], open: [], ...fields });
const view = (fields: Partial<OptimizeView> = {}): OptimizeView => ({
  part: 'mount',
  searching: false,
  tried: 1,
  to_try: 1,
  compared: 5,
  now: way(),
  findings: [],
  choices: [choice()],
  best: 0,
  picked: 0,
  kept: [0],
  previewing: true,
  ...fields,
});
const hole = { check: 'horizontal_hole', status: 'warn', value_mm: 13, limit_mm: 6.35, faces: [] } as PartChecks['results'][number];

describe('what an optimization comes to, in plain words (F-505, F-506)', () => {
  it('counts turning the part as a change', () => {
    expect(changeCount(view())).toBe(1);
    expect(changeCount(view({ choices: [choice({ turned: true })] }))).toBe(2);
    expect(changeCount(view({ choices: [choice({ turned: true })], kept: [] }))).toBe(1);
    expect(changeCount(view({ searching: true }))).toBe(0);
  });

  it('calls a part good only when nothing is needed and nothing is found', () => {
    expect(isGood(view({ choices: [choice({ needed: false })] }))).toBe(true);
    expect(isGood(view())).toBe(false);
    // Nothing helps, but the check still warns.
    expect(isGood(view({ choices: [choice({ needed: false, open: [hole] })] }))).toBe(false);
    expect(isGood(view({ choices: [choice({ needed: false })], searching: true }))).toBe(false);
  });

  it('names a way with its points and what stays', () => {
    expect(choiceText(choice())).toBe('As it lies now, as modeled');
    expect(choiceText(choice({ turned: true, way: way({ face: 'base.end', up: '-Z' }) }))).toBe('Lay it on base.end');
    setLocale('de');
    expect(choiceText(choice({ turned: true, way: way({ face: 'base.end', up: '-Z' }) }))).toBe('Auf base.end legen');
    setLocale('en');
    expect(choiceNote(choice())).toBe('80 of 100 points · No support');
    expect(choiceNote(choice({ open: [hole] }))).toMatch(/ · 1 warning stays$/);
    expect(choiceNote(choice({ open: [hole, hole] }))).toMatch(/ · 2 warnings stay$/);
  });

  it('gives each change its reason', () => {
    expect(changeReason(foot)).toContain('squash of the first layer');
    const round: OptimizeChange = { kind: 'round', corners: 1, mm: 2, bevel: false, label: '', needs: [] };
    expect(changeReason(round)).toBe('Spreads the load, so the part does not crack there.');
    expect(changeReason({ ...round, bevel: true })).toBe('Spreads the load. A rounding would hang over here.');
  });

  it.each<[LeftAlone, string]>([
    [
      { kind: 'shared', feature: 'outline', field: 'width', mm: 0.6, expression: 'sheet', parts: ['holder'], layout: false },
      'the width of Outline stays 0.6 mm: Holder goes by sheet too.',
    ],
    [
      { kind: 'shared', feature: 'outline', field: 'width', mm: 0.6, expression: 'sheet', parts: ['holder', 'lid'], layout: true },
      'the width of Outline stays 0.6 mm: Holder and Lid go by sheet too.',
    ],
    [
      { kind: 'shared', feature: 'outline', field: 'width', mm: 0.6, expression: 'sheet', parts: [], layout: true },
      'the width of Outline stays 0.6 mm: the places of the parts go by sheet too.',
    ],
    [{ kind: 'moves', change: foot, parts: ['lid'] }, 'Give the edges on the plate a chamfer of 0.4 mm: not done, since it would change or move Lid.'],
    [{ kind: 'clashes', change: foot }, 'Give the edges on the plate a chamfer of 0.4 mm: not done, since the part would get in the way of another.'],
    [{ kind: 'fitted', features: ['bore', 'pin'] }, 'The edges of Bore and Pin stay, since others fit to them.'],
    [{ kind: 'corner', faces: ['a.end', 'b.side'], washer: true }, "The corner between a.end and b.side stays sharp: a screw's washer needs the room."],
    [{ kind: 'corner', faces: ['a.end', 'b.side'], washer: false }, 'The corner between a.end and b.side stays sharp: no rounding fits there.'],
    [{ kind: 'foot' }, 'The edges on the plate stay sharp: a chamfer would leave too little of the part to hold on to it.'],
  ])('says what is left alone, and why', (left, text) => {
    expect(leftText('mount', left)).toBe(text);
  });
});

describe('before and after (F-510)', () => {
  const checks = (fields: Partial<PartChecks> = {}) =>
    ({ part: 'mount', state: 'checked', error: null, results: [hole], accepted: [], orientation: { ways: [way({ support_mm3: 1900 })], load: null }, ...fields }) as unknown as PartChecks;
  const sliced = (time_s: number, grams: number, support_grams: number) => ({ part: 'mount', sliced: { time_s, grams, support_grams }, not_sliced: null }) as unknown as PartSlicing;
  const core = (now: { checks: PartChecks[]; slicing: PartSlicing[] }, then: { checks: PartChecks[]; slicing: PartSlicing[] } | null) =>
    ({ checks: now.checks, slicing: { parts: now.slicing }, pendingChange: then }) as unknown as CoreState;
  const good = checks({ results: [], orientation: { ways: [way()], load: null } as unknown as PartChecks['orientation'] });
  const rows = (state: CoreState, shown = view()) => facts(state, shown).map(({ id, before, after, better }) => [id, before, after, better]);

  it('reads the slicer for both', () => {
    const state = core({ checks: [checks()], slicing: [sliced(2063, 9.1, 2.4)] }, { checks: [good], slicing: [sliced(1607, 6.7, 0)] });
    expect(rows(state)).toEqual([
      ['time', '34 min 23 s', '26 min 47 s', true],
      ['filament', '9.1 g', '6.7 g', true],
      ['support', '2.4 g', 'none', true],
      ['findings', '1', '0', true],
    ]);
    expect(findingsThen(state, view())).toEqual([]);
  });

  it('has the app’s own estimate of the support without a slicer', () => {
    const state = core({ checks: [checks()], slicing: [] }, { checks: [good], slicing: [] });
    expect(rows(state)).toEqual([
      ['support', 'about 1.9 cm³', 'none', true],
      ['findings', '1', '0', true],
    ]);
  });

  it('says what it still works out, and shows no after without a preview', () => {
    const waits = { ...sliced(0, 0, 0), sliced: null };
    const state = core({ checks: [checks()], slicing: [sliced(2063, 9.1, 2.4)] }, { checks: [{ ...good, state: 'checking' }], slicing: [waits] });
    expect(rows(state).map(([, , after]) => after)).toEqual(['…', '…', '…', '…']);
    expect(findingsThen(state, view())).toBeNull();
    expect(rows(state, view({ previewing: false })).map(([, , after]) => after)).toEqual([null, null, null, null]);
  });

  it('does not count a finding that was accepted', () => {
    const accepted = checks({ accepted: [{ check: 'horizontal_hole' }] as unknown as PartChecks['accepted'] });
    expect(findingsThen(core({ checks: [accepted], slicing: [] }, null), view({ previewing: false }))).toEqual([]);
  });
});

describe('when it can start', () => {
  const core = (fields: object) => ({ parts: [], checks: [{ part: 'mount', orientation: { ways: [way()] } }], optimize: null, chat: { turn: null, waiting: null }, waits: null, ...fields }) as unknown as CoreState;

  it('needs ways to lie, and nothing else that waits', () => {
    expect(cannotOptimize(core({}), 'mount')).toBeNull();
    expect(cannotOptimize(core({ checks: [] }), 'mount')).toBe('prep.whyNoOrient');
    // What prints in pieces has them on the plate (F-803).
    expect(cannotOptimize(core({ parts: [{ id: 'mount', printed_as: ['mount_1', 'mount_2'] }] }), 'mount')).toBe('split.whyPieces');
    expect(cannotOptimize(core({ waits: 'failure.fix_waiting' }), 'mount')).toBe('failure.fix_waiting');
    // Its own preview is the way back to it, another part's is not.
    const waiting = { waits: 'failure.optimize_waiting' };
    expect(cannotOptimize(core({ ...waiting, optimize: view() }), 'mount')).toBeNull();
    expect(cannotOptimize(core({ ...waiting, optimize: view({ part: 'lid' }) }), 'mount')).toBe('failure.optimize_waiting');
    // A search that ended with nothing to show is over.
    const over = { waits: 'failure.version_waiting', optimize: view({ choices: [], previewing: false }) };
    expect(cannotOptimize(core(over), 'mount')).toBe('failure.version_waiting');
    expect(cannotOptimize(core({ optimize: over.optimize }), 'mount')).toBeNull();
  });
});
