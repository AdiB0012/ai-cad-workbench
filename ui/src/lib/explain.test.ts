import { afterEach, describe, expect, it } from 'vitest';
import type { Explanation, HistoryEntry } from './core';
import { fitFrom, fitLine, hookLine, numberLine, numberName, ruleLine, setByLine, sourcesOf, stepOf, termName, writtenLine } from './explain';
import explained from './explained.json';
import { LOCALES, setLocale } from './i18n/index.svelte';

// What the core answers itself, about every kind of feature the rules
// engine sizes and about the limit of every check: a test of `acw-tools`
// writes the file (F-208).
interface Recorded {
  asked: { part: string; feature?: string; check?: string };
  answer: Explanation;
}
const recorded = explained as Recorded[];
const ofRule = (rule: string) => recorded.find(({ answer }) => answer.rule === rule)!.answer;
const ofCheck = (check: string) => recorded.find(({ asked }) => asked.check === check)!.answer;
const lines = ({ numbers = [] }: Explanation) => numbers.map((number) => Object.values(numberLine(number)).filter(Boolean).join(' '));

afterEach(() => setLocale('en'));

describe("the window's words for the core's answers", () => {
  it('has a word for every name the core uses, in each language', () => {
    expect(recorded.filter(({ asked }) => asked.check)).toHaveLength(11);
    for (const lang of LOCALES) {
      setLocale(lang);
      for (const { answer } of recorded) {
        for (const { name, from = [] } of answer.numbers ?? []) {
          expect(numberName(name), name).not.toMatch(/_|^why\./);
          for (const { what } of from) expect(termName(what), what).not.toMatch(what === 'nozzle' && lang === 'en' ? /_/ : new RegExp(`_|^${what}$`));
        }
        for (const fit of answer.fits ?? []) expect(termName(fit.value)).not.toBe(fit.value);
        expect(ruleLine(answer) ?? '').not.toMatch(/_/);
      }
    }
  });

  it("takes an insert's hole apart, and says that its fit is a default", () => {
    const insert = ofRule('heat_insert');
    expect(lines(insert)).toEqual(['Diameter 4.404 mm = 4.00 mm hole its maker asks for + 2 × 0.202 mm hole shrink', 'Depth 6.70 mm depth its maker asks for']);
    expect(ruleLine(insert)).toBe('Heat-insert hole, M3x5.7');
    expect(fitFrom(insert)).toBe('Default, not calibrated');
    expect(insert.fits!.map(fitLine)).toEqual(['Hole shrink: 0.202 mm per side at 4.00 mm, from 0.186 mm in the table']);
    expect(sourcesOf(insert).length).toBeGreaterThan(1);
    expect(new Set(sourcesOf(insert)).size).toBe(sourcesOf(insert).length);
  });

  it('says it in German', () => {
    setLocale('de');
    expect(lines(ofRule('heat_insert'))[0]).toBe('Durchmesser 4,404 mm = 4,00 mm Loch nach Angabe des Herstellers + 2 × 0,202 mm Lochschwund');
    expect(fitFrom(ofRule('heat_insert'))).toBe('Standardwerte, nicht kalibriert');
  });

  it('takes a part of a sum away where the core does', () => {
    expect(lines(ofRule('tapped'))[0]).toBe('Diameter 2.928 mm = 3.00 mm thread diameter − 0.50 mm thread pitch + 2 × 0.214 mm hole shrink');
    expect(lines(ofRule('tapped'))[1]).toBe('Depth 6.00 mm = 2 × 3.00 mm thread diameter');
  });

  it('tells a correction from a print and a calibration from a default', () => {
    expect(fitFrom({ fit_source: 'corrected:bambu-lab-p1s/pla' })).toBe('Default, corrected from your prints');
    expect(fitFrom({ fit_source: 'calibrated:bambu-lab-p1s/pla', calibrated: true })).toBe('Your calibration');
    expect(fitFrom({ fit_source: 'fit_report:bambu-lab-p1s/pla', calibrated: true, corrected: true })).toBe('Corrected from your print of this feature alone');
    expect(fitFrom({ fit_source: 'estimated:bambu-lab-p1s/pla', calibrated: false })).toBe('Your calibration, which has not measured every value yet');
    expect(fitFrom({})).toBeNull();
  });

  it('says what stands in for a value the coupon has not measured', () => {
    const row = { value: 'hole_shrink', table_mm: 0.05, per_side_mm: 0.054, at_mm: 4 };
    expect(fitLine({ ...row, not_measured: 'peg_room' })).toBe(
      'Hole shrink: 0.054 mm per side at 4.00 mm, from 0.05 mm in the table. ' +
        'Not measured yet: a hole shrinks by no more than the room your printed peg moves in',
    );
    expect(fitLine({ value: 'press', table_mm: 0.025, per_side_mm: 0.025, not_measured: 'between_holes' })).toBe(
      'Press fit: 0.025 mm per side. No hole of your coupon showed this fit, so it lies between the two holes beside it',
    );
  });

  it("takes a gear's bore apart, and the flat in it (F-410)", () => {
    expect(ruleLine(ofRule('gear_bore'))).toBe('Gear bore');
    expect(lines(ofRule('gear_bore'))).toEqual([
      'Ø 5.388 mm = 5.00 mm as designed + 2 × 0.194 mm hole shrink',
      'Across the flat 4.888 mm = 4.50 mm as designed + 2 × 0.194 mm hole shrink',
    ]);
  });

  it("says why a wing's tail is as thick as it is (F-101)", () => {
    expect(ruleLine(ofRule('wing_tail'))).toBe('Tail of a wing');
    expect(lines(ofRule('wing_tail'))).toEqual(['Tail thickness 0.84 mm = 2 × 0.42 mm printed line']);
  });

  it("says how a snap fit's arm gets its thickness", () => {
    expect(hookLine(ofRule('snap_hook'))).toContain('snapping in once: its root bends by 1.36 %');
    expect(lines(ofRule('snap_hook'))).toEqual(['Arm thickness 2.556 mm']);
  });

  it("names a check's limits with their units", () => {
    expect(lines(ofCheck('min_wall'))).toEqual(['Thinnest wall 0.84 mm = 2 × 0.42 mm printed line']);
    expect(lines(ofCheck('overhang'))).toEqual(['Largest overhang 45° as published', 'Widest ledge without support 0.80 mm = 2 × 0.40 mm nozzle']);
    expect(lines(ofCheck('text_size'))).toEqual(['Thinnest stroke of a letter 0.60 mm = 1.5 × 0.40 mm nozzle']);
    expect(lines(ofCheck('tooth_size'))).toEqual(['Smallest module 1.00 mm = 2.5 × 0.40 mm nozzle']);
  });
});

describe('what stands behind a value', () => {
  it('shows an expression with what it comes to, and a plain number once', () => {
    expect(writtenLine({ written: 'plate_t / 2', value_resolved: 2.5, unit: 'mm' })).toBe('plate_t / 2 = 2.50 mm');
    expect(writtenLine({ written: 'turn * 2', value_resolved: 90, unit: 'deg' })).toBe('turn * 2 = 90°');
    expect(writtenLine({ written: 'n + 1', value_resolved: 5, unit: '1' })).toBe('n + 1 = 5');
    expect(writtenLine({ written: '5 mm', value_resolved: 5, unit: 'mm' })).toBe('5 mm');
    expect(writtenLine({ written: 'loose' })).toBe('loose');
    expect(writtenLine({})).toBe('');
  });

  it('says who set it and when', () => {
    const at = '2026-12-26T09:12:00Z';
    expect(setByLine({ by: 'user', at }, 'UTC')).toBe('You set it · Dec 26, 2026, 9:12 AM');
    expect(setByLine({ by: 'ai', at }, 'UTC')).toBe('The assistant set it · Dec 26, 2026, 9:12 AM');
    expect(setByLine({ by: 'user', at, made_parameter: true }, 'UTC')).toBe('You made it a parameter · Dec 26, 2026, 9:12 AM');
  });

  it('finds the step in the timeline, but no undone or lost one', () => {
    const entry = (id: number, at: string, more: object = {}) =>
      ({ id, at, kind: 'change', by: 'hand', label: `Step ${id}`, parts: [], parameters: [], step: null, undone: null, lost: false, chat: null, ...more }) as HistoryEntry;
    const entries = [entry(1, 'a'), entry(2, 'b', { undone: 'c' }), entry(3, 'd', { lost: true }), entry(4, 'a', { kind: 'print' })];
    expect(stepOf(entries, { by: 'user', at: 'a' })?.id).toBe(1);
    expect(stepOf(entries, { by: 'user', at: 'b' })).toBeUndefined();
    expect(stepOf(entries, { by: 'user', at: 'd' })).toBeUndefined();
  });
});
