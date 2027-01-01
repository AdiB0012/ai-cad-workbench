// How the issues panel words the way a part lies on the plate (F-506).
import { afterEach, describe, expect, it } from 'vitest';
import type { OrientationView, OrientationWay, PartChecks } from './core';
import { setLocale } from './i18n/index.svelte';
import { betterWay, liesText, loadText, orientationDetail, showsOrientation, wayInput, wayKey, wayNote, wayText } from './orientation';

function way(changes: Partial<OrientationWay>): OrientationWay {
  return {
    score: 80,
    support_score: 100,
    strength_score: 90,
    surface_score: 100,
    bed_score: 20,
    overhang_deg: 0,
    support_mm3: 0,
    contact_mm2: 290,
    holds: true,
    size_mm: [60, 10, 180],
    fits: true,
    chosen: false,
    ...changes,
  };
}

const END = way({ face: 'wing.end', up: '+Y', score: 81.1 });
const MODELED = way({ up: '+Z', score: 47.4, support_mm3: 14_000, contact_mm2: 0, holds: false, size_mm: [60, 180, 10], chosen: true });

function lying(changes: Partial<OrientationView>): OrientationView {
  return { face: null, up: '+Z', load: null, lost: null, ways: [END, MODELED], better: true, scoring: false, ...changes };
}

afterEach(() => setLocale('en'));

describe('the way a part lies', () => {
  it('is a face, a direction, or as modeled', () => {
    expect(wayText(END)).toBe('on wing.end');
    expect(wayText({ face: 'cut_piece[cut_1].face' })).toBe('on its cut face');
    expect(wayText({ up: '-X' })).toBe('with -X up');
    expect(wayText({ up: '+Z', face: 'base.start' })).toBe('as modeled');
    expect(wayText({ face: null, up: null })).toBe('as modeled');
    expect(liesText('+Z')).toBe('as modeled');
    expect(liesText('+X')).toBe('with +X up');
    expect(liesText('wing.end')).toBe('on wing.end');
    expect([loadText(null), loadText('auto'), loadText('Y')]).toEqual(['Along its long side', 'Along its long side', 'Along Y']);
  });

  it('is laid down with its face, or its direction when it has none or stays as modeled', () => {
    expect(wayInput('wing', END)).toEqual({ part: 'wing', face: 'wing.end' });
    expect(wayInput('wing', way({ up: '-X' }))).toEqual({ part: 'wing', up: '-X' });
    expect(wayInput('plate', way({ up: '+Z', face: 'base.start' }))).toEqual({ part: 'plate', up: '+Z' });
    expect([wayKey(END), wayKey(way({ up: '-X' }))]).toEqual(['wing.end', '-X']);
  });
});

describe('the row on how a part lies', () => {
  it('says what would print better, with the points of both', () => {
    const flat = { ...MODELED, contact_mm2: 400, holds: true };
    expect(orientationDetail(lying({ ways: [END, flat] }))).toBe('It lies as modeled: 47 of 100 points. It prints better on wing.end: 81 points.');
    expect(betterWay(lying({}))).toBe(END);
    // One that prints nowhere that way says why instead of its points.
    expect(orientationDetail(lying({}))).toBe(
      'It lies as modeled, with nothing flat on the plate. It prints better on wing.end: 81 of 100 points.',
    );
    expect(orientationDetail(lying({ ways: [END, { ...MODELED, contact_mm2: 6 }] }))).toBe(
      'It lies as modeled, too tall for the small foot it stands on. It prints better on wing.end: 81 of 100 points.',
    );
    expect(orientationDetail(lying({ ways: [END, { ...flat, fits: false }] }))).toBe(
      'It lies as modeled, too big for the printer that way. It fits on wing.end: 81 of 100 points.',
    );
    // Every way is too big: none fits, so none is said to.
    const none = [{ ...END, fits: false }, { ...flat, fits: false }];
    expect(orientationDetail(lying({ ways: none }))).toBe('It lies as modeled: 47 of 100 points. It prints better on wing.end: 81 points.');
  });

  it('says so when no way is better, none is known yet, or its face is gone', () => {
    const laid = lying({ face: 'wing.end', up: null, ways: [{ ...END, chosen: true }, { ...MODELED, chosen: false }], better: false });
    expect(orientationDetail(laid)).toBe('It lies on wing.end: 81 of 100 points. No way prints clearly better.');
    expect(betterWay(laid)).toBeNull();
    expect(orientationDetail(lying({ ways: [], better: false, scoring: true }))).toBe('It lies as modeled. Comparing the ways to lay it down…');
    expect(orientationDetail(lying({ ways: [], better: false }))).toBe('It lies as modeled. The ways to lay it down could not be compared.');
    expect(orientationDetail(lying({ face: 'wing.end', up: null, lost: 'it is not flat' }))).toBe(
      'It can no longer lie on wing.end: it is not flat. Pick another way to lay it down.',
    );
  });

  it('shows once there is something to say', () => {
    const checks = (changes: Partial<PartChecks>) => ({ state: 'checked', error: null, orientation: lying({ ways: [], better: false }), ...changes }) as PartChecks;
    const error = { code: 'not_built', detail: '' };
    expect(showsOrientation(checks({}))).toBe(true);
    expect(showsOrientation(checks({ state: 'checking' }))).toBe(false);
    expect(showsOrientation(checks({ state: 'unchecked', error }))).toBe(false);
    expect(showsOrientation(checks({ error, orientation: lying({ lost: 'it is gone' }) }))).toBe(true);
    expect(showsOrientation(checks({ state: 'checking', orientation: lying({}) }))).toBe(true);
  });

  it('notes what stands in the way of each, or its support', () => {
    expect(wayNote(way({ fits: false, support_mm3: 900 }))).toBe('Too big for the printer');
    expect(wayNote(MODELED)).toBe('Nothing flat on the plate');
    expect(wayNote(way({ contact_mm2: 6, holds: false }))).toBe('Too tall for its small foot');
    expect(wayNote(way({}))).toBe('No support');
    expect(wayNote(way({ support_mm3: 14_040 }))).toBe('14 cm³ of support');
    expect(wayNote(way({ support_mm3: 20 }))).toBe('Less than 0.1 cm³ of support');
    setLocale('de');
    expect(wayNote(way({ support_mm3: 1_260 }))).toBe('1,3 cm³ Stützmaterial');
    expect(orientationDetail(lying({ ways: [END, { ...MODELED, contact_mm2: 400, holds: true }] }))).toBe(
      'Es liegt wie modelliert: 47 von 100 Punkten. Besser druckt es auf wing.end: 81 Punkte.',
    );
  });
});
