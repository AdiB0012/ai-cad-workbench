import { afterEach, describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import type { EditResult, FeatureView, FitRow, TestPieceChoice } from './core';
import de from './i18n/de.json';
import en from './i18n/en.json';
import { setLocale } from './i18n/index.svelte';
import { standingText, triedOn } from './print-prep';
import { canTry, howToTry, tryable } from './test-piece';

afterEach(() => setLocale('en'));

const feature = (kind: string, inputs: Record<string, unknown> = {}, suppressed = false) => ({ id: 'one', name: 'One', kind, inputs, suppressed }) as unknown as FeatureView;

/** The mocked core with the hinges open: a mount with inserts, a bearing's seat and a vent, printed once, and its lid. */
async function hinges() {
  const core = createMockCore();
  await core.invoke('project_open', { folder: '/projects/hinges' });
  const slices = async () => (await core.invoke('project_snapshot')).slices;
  const based_on = async () => (await slices()).project?.revision ?? 0;
  return {
    core,
    slices,
    part: async (id: string) => (await slices()).parts.find((p) => p.id === id)!,
    edit: async (tool: string, input: unknown): Promise<EditResult> => (await core.invoke('edit_call', { tool, input, label: tool, based_on: await based_on() })).result,
    piece: async (choice: TestPieceChoice) => (await core.invoke('test_piece', { choice })).piece!,
  };
}

describe('what the window offers a test piece of (F-513)', () => {
  it('is a hole, either side of a joint, or a gear with a bore', () => {
    for (const kind of ['hole', 'pin', 'alignment_pin', 'dovetail', 'snap_fit', 'split_joint']) expect(canTry(feature(kind)), kind).toBe(true);
    expect(canTry(feature('gear', { bore: { diameter_mm: 5 } }))).toBe(true);
    for (const kind of ['gear', 'extrude', 'fillet', 'component', 'import']) expect(canTry(feature(kind)), kind).toBe(false);
    expect(canTry(feature('hole', {}, true))).toBe(false);
  });

  it('comes in the order the part is built, and is nothing without a part', async () => {
    const { part } = await hinges();
    expect(tryable(await part('mount')).map((f) => f.id)).toEqual(['inserts', 'seat', 'vent']);
    expect(tryable(null)).toEqual([]);
  });

  it('says how to try each kind the core names, in both languages (NF-19)', () => {
    const kinds = ['plain', 'clearance', 'tapped', 'heat_insert', 'captive_nut', 'bearing_seat', 'gear', 'pin', 'alignment_pin', 'dovetail', 'snap_fit', 'split_joint'];
    for (const kind of kinds) {
      const key = howToTry(kind);
      expect(en[key as keyof typeof en], kind).toBeTruthy();
      expect(de[key as keyof typeof de], kind).toBeTruthy();
    }
    // Only an alignment pin is tried as a pin is: every other kind has words of its own.
    expect(new Set(kinds.map(howToTry)).size).toBe(kinds.length - 1);
  });
});

describe('a printed test piece (F-513, F-904)', () => {
  it('shows its hole alone, beside the print of the part, until the hole is drawn otherwise', async () => {
    const { edit, part } = await hinges();
    expect((await edit('record_test_piece', { part: 'mount', feature: 'seat' })).measure.records).toEqual([
      expect.objectContaining({ record: 3, part: 'mount', features: ['seat'] }),
    ]);
    const print = async () => (await part('mount')).prints[0]!;
    expect(await print()).toMatchObject({ test_piece: ['seat'], asks: true, outdated: false, whole: false, confirmed: false });
    expect((await print()).fits.map((row: FitRow) => row.feature)).toEqual(['seat']);
    // The part still asks for the report on its own print, and its status is what it was.
    expect((await part('mount')).prints.filter((p) => p.asks).map((p) => p.id)).toEqual([3, 1]);
    expect((await part('mount')).lifecycle.status).toBe('printed');
    expect(standingText('mount', await print())).toBe('Report pending');
    expect(triedOn('mount', ['seat', 'inserts'])).toBe('Seat and Inserts');

    // An edit elsewhere on the part changes nothing of it.
    await edit('set_feature', { part: 'mount', id: 'vent', set: { diameter_mm: 6 } });
    expect(await print()).toMatchObject({ outdated: false, asks: true });
    await edit('report_fit', { record: 3, fits: [{ feature: 'seat', fit: 'fits' }] });
    expect(standingText('mount', await print())).toBe('Fits');
    expect(await print()).toMatchObject({ confirmed: false });

    // What it says corrects the part, and then it shows nothing any more.
    await edit('report_fit', { record: 3, fits: [{ feature: 'seat', fit: 'too_tight' }] });
    expect(standingText('mount', await print())).toBe('Does not fit · Seat');
    expect((await part('mount')).fits_off).toEqual(['seat']);
    await edit('propose_fit_correction', { part: 'mount' });
    expect(await print()).toMatchObject({ outdated: true, asks: false, fits: [] });
    expect((await part('mount')).fits_off).toEqual([]);
  });

  it('asks about the newest one of each hole', async () => {
    const { edit, part } = await hinges();
    for (const id of ['seat', 'vent', 'seat']) await edit('record_test_piece', { part: 'mount', feature: id });
    expect((await part('mount')).prints.filter((p) => p.asks).map((p) => p.id)).toEqual([5, 4, 1]);
  });
});

describe('the test piece of a joint on the mocked core (F-513)', () => {
  it('has both sides, and the user can pick another other side', async () => {
    const { edit, piece } = await hinges();
    const pin = (part: string, id: string, end: string) => edit('add_pin', { part, id, face: 'plate.end', end, diameter_mm: 4, at: [{ id: 'p', at_mm: [10, 0] }], intent: 'Holds the lid' });
    for (const [part, id, end] of [['mount', 'sockets', 'hole'], ['lid', 'pegs', 'pin'], ['lid', 'posts', 'pin']] as const) expect((await pin(part, id, end)).ok, id).toBe(true);
    const first = await piece({ part: 'mount', feature: 'sockets' });
    expect(first.blocks.map(({ part, feature: id }) => [part, id])).toEqual([['mount', 'sockets'], ['lid', 'pegs']]);
    expect(first.others).toEqual([{ part: 'lid', feature: 'pegs' }, { part: 'lid', feature: 'posts' }]);
    expect(first.tries.map((one) => one.feature)).toEqual(['sockets']);
    const second = await piece({ part: 'mount', feature: 'sockets', with: { part: 'lid', feature: 'posts' } });
    expect(second.blocks[1]).toMatchObject({ part: 'lid', feature: 'posts' });
    expect((await piece({ part: 'mount', feature: 'plate' })).error?.message).toContain('nothing of plate shows a fit');
  });

  it('has a print time only while its form is open', async () => {
    const { core, slices, piece } = await hinges();
    expect((await slices()).slicing.test_piece).toBeNull();
    await piece({ part: 'mount', feature: 'seat' });
    expect((await slices()).slicing.test_piece?.sliced?.time_s).toBeGreaterThan(0);
    await core.invoke('test_piece', { choice: null });
    expect((await slices()).slicing.test_piece).toBeNull();
  });
});
