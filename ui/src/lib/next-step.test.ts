import { afterEach, describe, expect, it } from 'vitest';
import type { Blocker, CheckResult, NextStep } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { blockerEntries, entryText, stepText } from './next-step';

const overhang: CheckResult = { check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: ['bore.top'] };

describe('the next step of the part in view (F-906)', () => {
  afterEach(() => setLocale('en'));

  it('names what each step asks of the user, and the end of the lifecycle', () => {
    const steps: NextStep['step'][] = ['modeled', 'checked', 'print_ready', 'printed', 'fit_confirmed', null];
    expect(steps.map((step) => stepText({ step, blockers: [] }, t))).toEqual([
      'model the part',
      'pass the print checks',
      'export it for the slicer',
      'print it and mark it as printed',
      'confirm the fit',
      'none, the fit is confirmed',
    ]);
  });

  it('lists each finding on its own and the checks without a result as one entry, in the core order', () => {
    const blockers: Blocker[] = [
      { kind: 'building' },
      { kind: 'finding', check: 'overhang', outcome: 'warn' },
      { kind: 'finding', check: 'smallest_feature', outcome: 'fail' },
      { kind: 'unchecked', check: 'min_wall' },
      { kind: 'unchecked', check: 'build_volume' },
    ];
    expect(blockerEntries(blockers)).toEqual([
      { kind: 'building' },
      { kind: 'finding', check: 'overhang' },
      { kind: 'finding', check: 'smallest_feature' },
      { kind: 'checks', count: 2, first: 'min_wall' },
    ]);
    // A check has one row in the issues panel, so one entry.
    expect(
      blockerEntries([
        { kind: 'finding', check: 'overhang', outcome: 'warn' },
        { kind: 'finding', check: 'overhang', outcome: 'fail' },
      ]),
    ).toEqual([{ kind: 'finding', check: 'overhang' }]);
    expect(blockerEntries([{ kind: 'does_not_rebuild' }, { kind: 'no_target' }])).toEqual([{ kind: 'fixes' }, { kind: 'target' }]);
    expect(blockerEntries([{ kind: 'rebuild_stopped' }])).toEqual([{ kind: 'stopped' }]);
    expect(
      blockerEntries([
        { kind: 'print_failed', print: 3 },
        { kind: 'fit_unconfirmed', print: 9 },
      ]),
    ).toEqual([
      { kind: 'print', print: 3, failed: true },
      { kind: 'print', print: 9, failed: false },
    ]);
  });

  it('names the pieces that a split part waits for (F-803)', () => {
    const entries = blockerEntries([{ kind: 'piece', part: 'floor_1' }, { kind: 'piece', part: 'floor_2' }]);
    expect(entries).toEqual([{ kind: 'piece', part: 'floor_1' }, { kind: 'piece', part: 'floor_2' }]);
    expect(entries.map((entry) => entryText(entry, [], t))).toEqual(['Floor 1', 'Floor 2']);
  });

  it('words a finding as its row in the issues panel does, and each other cause', () => {
    expect(entryText({ kind: 'finding', check: 'overhang' }, [overhang], t)).toBe('Overhang 62°');
    // Without the part's result, by the check's name.
    expect(entryText({ kind: 'finding', check: 'min_wall' }, [overhang], t)).toBe('Minimum wall');
    expect(entryText({ kind: 'checks', count: 1, first: 'min_wall' }, [], t)).toBe('Minimum wall without a result');
    expect(entryText({ kind: 'checks', count: 3, first: 'overhang' }, [], t)).toBe('3 checks without a result');
    expect(entryText({ kind: 'fixes' }, [], t)).toBe('the failed rebuild');
    expect(entryText({ kind: 'building' }, [], t)).toBe('the rebuild, still running');
    expect(entryText({ kind: 'stopped' }, [], t)).toBe('the stopped rebuild');
    expect(entryText({ kind: 'target' }, [], t)).toBe('no usable target');
    expect(entryText({ kind: 'print', print: 1, failed: true }, [], t)).toBe('the failed print');
    expect(entryText({ kind: 'print', print: 1, failed: false }, [], t)).toBe('the fit, not confirmed yet');
  });

  it("words it in the window's language (NF-19)", () => {
    setLocale('de');
    expect(stepText({ step: 'checked', blockers: [] }, t)).toBe('die Druckprüfungen bestehen');
    expect(entryText({ kind: 'checks', count: 2, first: 'overhang' }, [], t)).toBe('2 Prüfungen ohne Ergebnis');
    expect(entryText({ kind: 'print', print: 1, failed: false }, [], t)).toBe('die noch nicht bestätigte Passung');
  });
});
