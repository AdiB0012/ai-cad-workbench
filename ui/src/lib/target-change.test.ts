import { afterEach, describe, expect, it } from 'vitest';
import type { CheckResult, MadeFor, OrientationWay, RetargetedPart, Standing, TargetChangeView, TargetGroup } from './core';
import { setLocale } from './i18n/index.svelte';
import { checkLine, groupLine, isChanged, partLines, standingLine, summaryLine, unchangedLine } from './target-change';

const PLA: MadeFor = {
  name: 'p1s_pla',
  own: false,
  target: {
    printer: { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
    nozzle_mm: 0.4,
    nozzle_material: 'stainless_steel',
    plate: { id: 'textured_pei', name: 'Bambu Textured PEI Plate' },
    material: { id: 'pla', name: 'PLA' },
    calibrated: false,
  },
  error: null,
  kept: null,
};
const LINE = 'Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate';

function made(target: Partial<NonNullable<MadeFor['target']>>): MadeFor {
  return { ...PLA, target: { ...PLA.target!, ...target } };
}

const CHECKED: Standing = { status: 'checked', failures: 0, warnings: 0, accepted: 0, failed: false, outdated: false };
const WARNED: Standing = { ...CHECKED, status: 'modeled', warnings: 1 };
const WALL: CheckResult = { check: 'min_wall', status: 'warn', value_mm: 1, limit_mm: 1.24, faces: ['plate.side[a]'] };

function part(id: string, change: Partial<RetargetedPart> = {}): RetargetedPart {
  return { part: id, before: CHECKED, after: CHECKED, status_changed: false, checks: [], error: null, edited: false, sizes: [], best: null, ...change };
}

function change(...parts: RetargetedPart[]): TargetChangeView {
  return { revision: 3, groups: [{ kind: 'target', was: PLA, now: made({ nozzle_mm: 0.6 }), fits: null, parts }] };
}

function group(kind: TargetGroup['kind'], was: MadeFor | null, now: MadeFor | null): TargetGroup {
  return { kind, was, now, fits: null, parts: [] };
}

function fitTable(was: string, now: string): TargetGroup {
  return { ...group('fit_table', PLA, PLA), fits: { was: `${was}:bambu-lab-p1s/pla`, now: `${now}:bambu-lab-p1s/pla` } };
}

const SIZE = { part: 'lid', feature: 'clip', size: 'thickness_mm', was_mm: 1.704, now_mm: 1.724 };

describe('what a new target changed (F-805)', () => {
  afterEach(() => setLocale('en'));

  it('names the choices that differ, and only those', () => {
    const petg = made({ nozzle_mm: 0.6, material: { id: 'petg', name: 'PETG' } });
    expect(groupLine(group('target', PLA, petg))).toBe('0.4 mm nozzle → 0.6 mm nozzle · PLA → PETG');
    expect(groupLine(group('target', null, PLA))).toBe(`Now made for ${LINE}`);
    expect(groupLine(group('target', PLA, null))).toBe('Made for no printer any more');
    // Two materials of one name: the lines in full.
    const twin = made({ material: { id: 'user-pla', name: 'PLA' } });
    expect(groupLine(group('target', PLA, twin))).toBe(`${LINE} → ${LINE}`);
    // A target that could not be read is mended.
    const broken: MadeFor = { ...PLA, target: null, error: 'the plate is unknown' };
    expect(groupLine(group('target', broken, PLA))).toBe(`target p1s_pla, which cannot be read → ${LINE}`);
  });

  it('says when only the fit table or the values changed', () => {
    expect(groupLine(fitTable('default', 'calibrated'))).toBe(`${LINE}: default fits → your calibration`);
    expect(groupLine(fitTable('calibrated', 'default'))).toBe(`${LINE}: your calibration → default fits`);
    expect(groupLine(fitTable('calibrated', 'calibrated'))).toBe(`${LINE}: another calibration`);
    expect(groupLine(fitTable('default', 'default'))).toBe(`${LINE}: other default fits`);
    // A default table corrected from prints is no calibration (F-904).
    expect(groupLine(fitTable('default', 'corrected'))).toBe(`${LINE}: default fits → corrected fits`);
    expect(groupLine(fitTable('corrected', 'corrected'))).toBe(`${LINE}: other corrected fits`);
    expect(groupLine(group('values', PLA, PLA))).toBe(`${LINE}: the printer’s or the material’s values changed`);
  });

  it('sums up what changed, once the checks have ended', () => {
    const warned = part('lid', { after: WARNED, status_changed: true, checks: [{ check: 'min_wall', was: 'pass', now: WALL }], sizes: [SIZE] });
    const waits = part('base', { after: null });
    expect(summaryLine(change(warned, part('cover'), waits))).toBe('Checking the parts again: 2 of 3 done.');
    expect(summaryLine(change(warned, part('cover')))).toBe('2 parts checked again: 1 status changed, 1 size moved.');
    expect(summaryLine(change(warned, { ...warned, part: 'cap' }))).toBe('2 parts checked again: 2 statuses changed, 2 sizes moved.');
    expect(summaryLine(change(part('lid', { sizes: [SIZE] })))).toBe('1 part checked again: no status changed, 1 size moved.');
    expect(summaryLine(change(part('lid')))).toBe('1 part checked again: nothing changed.');
    // A part whose checks run is not called unchanged yet.
    expect(unchangedLine(change(warned, part('cover'), part('cap'), waits))).toBe('Unchanged: Cover and Cap');
    expect(unchangedLine(change(warned, waits))).toBeNull();
  });

  it('words each part: its status, its checks and its sizes', () => {
    const lid = part('lid', { after: WARNED, status_changed: true, checks: [{ check: 'min_wall', was: 'pass', now: WALL }], sizes: [SIZE] });
    expect(standingLine(lid)).toBe('Checked → Modeled · 1 warning');
    expect(partLines(lid)).toEqual([
      { text: 'Wall 1.00 mm: Pass → Warning', badge: 'warn' },
      { text: 'Clip: arm thickness 1.704 → 1.724 mm' },
    ]);
    // Its sizes are known before its checks end.
    const waits = { ...lid, after: null, status_changed: false, checks: [] };
    expect([isChanged(waits), standingLine(waits)]).toEqual([true, 'Checking…']);
    // Nobody saw a status before: only the new one shows.
    expect(standingLine({ ...lid, before: null, status_changed: false })).toBe('Modeled · 1 warning');
    expect(standingLine(part('cover'))).toBe('Checked');
    const stopped = part('cap', { error: { code: 'worker_failed', detail: 'it crashed' } });
    expect(isChanged(stopped)).toBe(true);
    expect(partLines(stopped)).toEqual([{ text: 'The geometry worker stopped before the checks ended: it crashed.' }]);
  });

  it('says which way prints best now, when that is another one (F-506)', () => {
    const way = (face: string): OrientationWay => ({
      face,
      score: 80,
      support_score: 80,
      strength_score: 80,
      surface_score: 80,
      bed_score: 80,
      overhang_deg: 0,
      support_mm3: 0,
      contact_mm2: 100,
      holds: true,
      size_mm: [10, 10, 10],
      fits: true,
      chosen: false,
    });
    const wing = part('wing', { best: { was: way('wing.end'), now: way('wing.start') } });
    expect(isChanged(wing)).toBe(true);
    expect(partLines(wing)).toEqual([{ text: 'Prints best on wing.start now, on wing.end before.' }]);
  });

  it('says when the part was edited too', () => {
    const edited = part('lid', { edited: true, sizes: [SIZE] });
    expect(isChanged(part('lid', { edited: true }))).toBe(true);
    expect(partLines(edited)).toEqual([
      { text: 'Clip: arm thickness 1.704 → 1.724 mm' },
      { text: 'Its geometry changed too: the status and the checks count both.' },
    ]);
  });

  it('words a check without a result on either side', () => {
    expect(checkLine({ check: 'min_wall', was: null, now: WALL })).toBe('Wall 1.00 mm: Warning');
    expect(checkLine({ check: 'min_wall', was: 'pass', now: null })).toBe('Minimum wall: Pass → Not checked');
    expect(partLines(part('lid', { checks: [{ check: 'min_wall', was: 'pass', now: null }] }))[0]?.badge).toBe('none');
  });

  it('speaks German too (NF-19)', () => {
    setLocale('de');
    const lid = part('lid', { after: WARNED, status_changed: true, sizes: [SIZE] });
    expect(summaryLine(change(lid, part('cover')))).toBe('2 Teile erneut geprüft: 1 Status geändert, 1 Maß verschoben.');
    expect(partLines(lid)).toEqual([{ text: 'Clip: Armdicke 1,704 → 1,724 mm' }]);
  });
});
