import { afterEach, describe, expect, it } from 'vitest';
import type { Lifecycle, LifecycleStatus } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { lifecycleLabel, lifecycleLines, lifecycleTitle } from './lifecycle';

const life = (status: LifecycleStatus, more: Partial<Lifecycle> = {}): Lifecycle => ({
  status,
  failures: 0,
  warnings: 0,
  accepted: 0,
  failed: false,
  outdated: false,
  next: { step: null, blockers: [] },
  ...more,
});

describe('the lifecycle status beside a part (F-900)', () => {
  afterEach(() => setLocale('en'));

  it('names each step as spec section 4.9 does', () => {
    const steps: LifecycleStatus[] = ['planned', 'modeled', 'checked', 'print_ready', 'printed', 'fit_confirmed'];
    expect(steps.map((s) => lifecycleLabel(life(s), t))).toEqual([
      'Planned',
      'Modeled',
      'Checked',
      'Print-ready',
      'Printed',
      'Fit confirmed',
    ]);
  });

  it('counts the findings that hold a part, as the mockup words them (AD-17)', () => {
    expect(lifecycleLabel(life('modeled', { warnings: 1 }), t)).toBe('Modeled · 1 warning');
    expect(lifecycleLabel(life('modeled', { warnings: 3 }), t)).toBe('Modeled · 3 warnings');
    expect(lifecycleTitle(life('modeled', { warnings: 3 }), t)).toContain('hold the part at Modeled');
    // A recorded print stands over findings: they show, but hold nothing.
    expect(lifecycleLabel(life('printed', { warnings: 1 }), t)).toBe('Printed · 1 warning');
    expect(lifecycleTitle(life('printed', { warnings: 1 }), t)).toBe(
      'A print of this version is recorded. Check findings are open. The print stands, but fix them before you print again.',
    );
    expect(lifecycleTitle(life('fit_confirmed', { warnings: 2 }), t)).not.toContain('Modeled');
  });

  it('breaks into lines by its words, not by the font (ACW-216)', () => {
    expect(lifecycleLines(life('fit_confirmed'), t)).toBe('Fit confirmed');
    expect(lifecycleLines(life('modeled', { warnings: 12 }), t)).toBe('Modeled · 12\u00a0warnings');
    expect(lifecycleLines(life('modeled', { failures: 1, warnings: 1 }), t)).toBe('Modeled ·\n1\u00a0failure, 1\u00a0warning');
    expect(lifecycleLines(life('printed', { warnings: 1, accepted: 2, outdated: true }), t)).toBe('Printed · 1\u00a0warning ·\n2\u00a0accepted ·\nprint outdated');
    setLocale('de');
    expect(lifecycleLines(life('modeled', { warnings: 1 }), t)).toBe('Modelliert · 1\u00a0Warnung');
  });

  it('counts failures and warnings apart (ACW-216)', () => {
    expect(lifecycleLabel(life('modeled', { failures: 1, warnings: 1 }), t)).toBe('Modeled · 1 failure, 1 warning');
    expect(lifecycleLabel(life('modeled', { failures: 2, warnings: 3, accepted: 1 }), t)).toBe('Modeled · 2 failures, 3 warnings · 1 accepted');
    expect(lifecycleLabel(life('modeled', { failures: 1 }), t)).toBe('Modeled · 1 failure');
    expect(lifecycleTitle(life('modeled', { failures: 1 }), t)).toContain('hold the part at Modeled');
    setLocale('de');
    expect(lifecycleLabel(life('modeled', { failures: 1, warnings: 1 }), t)).toBe('Modelliert · 1 Fehler, 1 Warnung');
  });

  it('counts the warnings the user accepted, which hold nothing (F-900)', () => {
    expect(lifecycleLabel(life('checked', { accepted: 1 }), t)).toBe('Checked · 1 accepted');
    expect(lifecycleLabel(life('modeled', { warnings: 1, accepted: 2 }), t)).toBe('Modeled · 1 warning · 2 accepted');
    expect(lifecycleTitle(life('print_ready', { accepted: 1 }), t)).toBe(
      'Checked, and placed in a 3MF for the slicer. You accepted what a check found, or print the part with supports that hold it, so it no longer holds the part back.',
    );
    setLocale('de');
    expect(lifecycleLabel(life('checked', { accepted: 1 }), t)).toBe('Geprüft · 1 akzeptiert');
  });

  it('says when a part does not rebuild, and when its print is outdated', () => {
    const failed = life('planned', { failed: true });
    expect(lifecycleLabel(failed, t)).toBe('Planned · does not rebuild');
    expect(lifecycleTitle(failed, t)).toBe('The part does not rebuild, so it has no geometry to build on.');
    const edited = life('modeled', { outdated: true, warnings: 2 });
    expect(lifecycleLabel(edited, t)).toBe('Modeled · 2 warnings · print outdated');
    expect(lifecycleTitle(edited, t)).toContain('An earlier version was printed.');
  });

  it("words it in the window's language (NF-19)", () => {
    setLocale('de');
    expect(lifecycleLabel(life('modeled', { warnings: 2, outdated: true }), t)).toBe(
      'Modelliert · 2 Warnungen · Druck veraltet',
    );
    expect(lifecycleLabel(life('fit_confirmed'), t)).toBe('Passung bestätigt');
  });
});
