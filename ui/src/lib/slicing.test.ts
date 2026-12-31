import { afterEach, describe, expect, it } from 'vitest';
import type { NotSlicedCode, SlicedPart, SlicerInUse } from './core';
import { setLocale } from './i18n/index.svelte';
import { difference, exactTime, filament, isBare, mayWork, money, plateFacts, printTime, slicedBy, sliceLine, sliceState, sliceTitle, supportSettings, supportText, supportTitle, whyNotSliced } from './slicing';

const SLICED: SlicedPart = {
  time_s: 1188,
  grams: 6.92,
  support_grams: 0,
  support_cm3: 0,
  profile: {
    slicer: 'bambustudio',
    printer: 'Bambu Lab P1S 0.4 nozzle',
    process: '0.20mm Standard @BBL X1C',
    filament: 'Bambu PLA Basic @BBL X1C',
    layer_height_mm: 0.2,
    adjusted: false,
    support_angle_deg: null,
  },
  cost: null,
};

afterEach(() => setLocale('en'));

describe('what a part takes to print (F-510)', () => {
  it('shows the time to the second below an hour, and to the minute from there on', () => {
    expect(printTime(0)).toBe('0 s');
    expect(printTime(42.6)).toBe('43 s');
    expect(printTime(1188)).toBe('19 min 48 s');
    expect(printTime(1200)).toBe('20 min');
    expect(printTime(3599.4)).toBe('59 min 59 s');
    expect(printTime(3600)).toBe('1 h');
    expect(printTime(11_549)).toBe('3 h 12 min');
    expect(printTime(100_000)).toBe('27 h 47 min');
    // The slicer's window says the seconds too: they are in the tooltip.
    expect(exactTime(11_549)).toBe('3 h 12 min 29 s');
  });

  it('gives time, filament with the support in it, and cost in one line', () => {
    expect(sliceLine(SLICED)).toBe('19 min 48 s · 6.9 g');
    expect(sliceLine({ ...SLICED, grams: 9.32, support_grams: 2.41, support_cm3: 1.91, cost: { amount: 0.186, currency: 'EUR' } })).toBe(
      '19 min 48 s · 9.3 g with 2.4 g support · €0.19',
    );
    // A trace of support would read as 0.0 g of it.
    expect(sliceLine({ ...SLICED, support_grams: 0.04 })).toBe('19 min 48 s · 6.9 g');
  });

  it('says of a build plate what it is made of too (F-511)', () => {
    expect(plateFacts({ ...SLICED, time_s: 11_549, grams: 46 }, 'PETG')).toBe('3 h 12 min · 46.0 g PETG');
    const held = { ...SLICED, grams: 9.32, support_grams: 2.41, cost: { amount: 0.186, currency: 'EUR' } };
    expect(plateFacts(held, 'PLA')).toBe('19 min 48 s · 9.3 g PLA with 2.4 g support · €0.19');
    const why = (code: NotSlicedCode, of?: 'plate') => whyNotSliced({ code, slicer: 'Bambu Studio', detail: null }, of);
    expect(why('failed', 'plate')).toBe('No print time: Bambu Studio could not slice the plate.');
    expect(why('too_big', 'plate')).toBe('No print time: something is in the way on this plate.');
    // What has nothing to do with the plate reads as it does for a part.
    expect(why('no_printer', 'plate')).toBe(why('no_printer'));
  });

  it('names the slicer, its layers and the presets the user may pick otherwise', () => {
    expect(slicedBy(SLICED)).toBe('Bambu Studio · 0.20 mm layers');
    const title = sliceTitle(SLICED).split('\n');
    expect(title).toHaveLength(3);
    expect(title[1]).toBe('Printer “Bambu Lab P1S 0.4 nozzle”, print settings “0.20mm Standard @BBL X1C”, filament “Bambu PLA Basic @BBL X1C”.');
    expect(sliceTitle({ ...SLICED, profile: { ...SLICED.profile, adjusted: true } })).toContain('not the preset');
    expect(sliceTitle({ ...SLICED, profile: { ...SLICED.profile, support_angle_deg: 44 } })).toContain('“Threshold angle” is 44°');
  });

  it('says that a print takes no support, or how much', () => {
    expect(supportText(SLICED)).toBe('none');
    expect(supportText({ ...SLICED, support_grams: 2.41, support_cm3: 1.913 })).toBe('2.4 g, 1.91 cm³');
    expect(filament(0.04)).toBe('0.0 g');
  });

  it('tells a print that needs supports and got none', () => {
    expect(isBare(true, SLICED)).toBe(true);
    // A trace of support is support: the slicer found the place.
    expect(isBare(true, { ...SLICED, support_grams: 0.02 })).toBe(false);
    expect(isBare(false, SLICED)).toBe(false);
    // Not sliced yet, so nothing is known of it.
    expect(isBare(true, null)).toBe(false);
  });

  it('names what to set for the supports in the slicer’s own words', () => {
    const slicer = (in_use: string | null, support_angle_deg: number | null = 44): SlicerInUse => ({
      looked: true,
      found: [],
      chosen: null,
      in_use,
      connect: false,
      support_angle_deg,
    });
    expect(supportSettings(slicer('Bambu Studio'))).toBe('Set “Threshold angle” to 44 there and switch “Remove small overhangs” off (shown with “Advanced” on).');
    expect(supportSettings(slicer('OrcaSlicer'))).toContain('“Ignore small overhangs”');
    expect(supportSettings(slicer('PrusaSlicer', 39))).toMatch(/“Overhang threshold” to 39 .*“Don't support bridges”/);
    // Another program, or none: the built-in printers are Bambu Lab's.
    for (const other of ['My Slicer', null]) expect(supportSettings(slicer(other))).toBe(supportSettings(slicer('Bambu Studio')));
    expect(supportSettings(slicer('Bambu Studio', null))).toBe('');
    expect(supportTitle('Pick them.').split('\n')).toEqual(['Pick them.', supportTitle()]);
    setLocale('de');
    expect(supportSettings(slicer('Bambu Studio'))).toContain('„Schwellenwinkel“ auf 44');
  });

  it('gives a cost in the user’s currency and language, never as nothing', () => {
    expect(money({ amount: 0.186, currency: 'EUR' })).toBe('€0.19');
    expect(money({ amount: 0.001, currency: 'EUR' })).toBe('under €0.01');
    expect(money({ amount: 0, currency: 'EUR' })).toBe('€0.00');
    // Yen has no smaller coin.
    expect(money({ amount: 24.4, currency: 'JPY' })).toBe('¥24');
    expect(money({ amount: 0.2, currency: 'JPY' })).toBe('under ¥1');
    setLocale('de');
    expect(money({ amount: 0.186, currency: 'EUR' }).replace(/\s/g, ' ')).toBe('0,19 €');
  });

  it('says why there is no print time, by the slicer that was asked', () => {
    const why = (code: NotSlicedCode, slicer: string | null) => whyNotSliced({ code, slicer, detail: null });
    expect(why('failed', 'OrcaSlicer')).toBe('No print time: OrcaSlicer could not slice the part.');
    expect(why('unknown_slicer', 'My Slicer')).toBe('No print time: the app cannot run My Slicer in the background.');
    expect(why('no_file', null)).toBe('No print time: the part\'s file for the slicer could not be written.');
    expect(mayWork({ code: 'too_slow', slicer: 'OrcaSlicer', detail: null })).toBe(true);
    expect(mayWork({ code: 'too_big', slicer: null, detail: null })).toBe(false);
  });

  it('tells a part that waits from one that failed', () => {
    const row = { part: 'mount', supports: false, sliced: null, not_sliced: null };
    expect(sliceState(row)).toBe('waiting');
    expect(sliceState({ ...row, not_sliced: { code: 'failed', slicer: null, detail: null } })).toBe('failed');
    expect(sliceState({ ...row, sliced: SLICED })).toBe('sliced');
  });

  it('gives a difference with its sign', () => {
    expect(difference(43, printTime)).toBe('+43 s');
    expect(difference(-1.2, filament)).toBe('−1.2 g');
  });
});
