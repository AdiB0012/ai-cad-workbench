import { afterEach, describe, expect, it } from 'vitest';
import type { FailedPrintView, Fix, ModelsView, PartView, PrintView } from './core';
import { fixText, stepText } from './fixes';
import { setLocale, t } from './i18n/index.svelte';
import { answersText, isLastGo, loadText, photoGoes, question, reasons, sourceLine, WENT_WRONG, wrongLabel } from './print-failure';

const WIKI = { title: 'Stringing and oozing', url: 'https://example.com/a', checked: '2026-12-29' };
const RULES = { title: 'Strong prints', url: 'https://example.com/b', checked: '2026-12-29' };

const PETG: Fix = {
  kind: 'material',
  id: 'petg',
  was: 'PLA',
  name: 'PETG',
  was_heat_c: 57,
  heat_c: 68,
  was_z_mpa: 31,
  z_mpa: 35.5,
  care: ['dry'],
  remedy: 'stronger',
  sources: [WIKI, RULES],
};

const print = (what: Partial<PrintView>): PrintView => ({ id: 1, at: '2026-12-29T10:00:00Z', result: 'failed', test_piece: null, failure: null, ...what }) as PrintView;
const part = (...prints: PrintView[]) => ({ id: 'arm', prints }) as PartView;

afterEach(() => setLocale('en'));

describe('a print that went wrong, in words', () => {
  it('says what a stronger material brings, what it asks and what it stands', () => {
    expect(fixText('arm', PETG, t)).toBe('Print it in PETG instead of PLA');
    expect(reasons(PETG)).toEqual([
      'The layers of this material hold together better.',
      'Its layers hold 35.5\u00a0MPa, those of PLA 31\u00a0MPa.',
      'PETG softens at 68\u00a0°C, PLA at 57\u00a0°C.',
      expect.stringMatching(/dry/i),
    ]);
    // Where it is for the corners, its strength is beside the point.
    expect(reasons({ ...PETG, remedy: 'less_warp' })).not.toContain('Its layers hold 35.5\u00a0MPa, those of PLA 31\u00a0MPa.');
    // A material the user added may say nothing of the heat.
    expect(reasons({ ...PETG, heat_c: null, care: [] })).toHaveLength(2);
    setLocale('de');
    expect(reasons(PETG)[1]).toBe('Seine Schichten halten 35,5\u00a0MPa, die von PLA 31\u00a0MPa.');
  });

  it('names several changes of one kind as one, and the supports it brings', () => {
    const both: Fix = {
      kind: 'together',
      actions: [
        { kind: 'round', corners: 2, mm: 1, bevel: false },
        { kind: 'round', corners: 1, mm: 0.5, bevel: true },
      ],
      remedy: 'round_corners',
      brings: { check: 'overhang', status: 'warn' },
    };
    const view = { change: null, error: null, finding: null, print: { part: 'arm' } as FailedPrintView };
    expect(stepText(view, both, t)).toBe('Round 2 inside corners with a radius of 1 mm. Give one inside corner a chamfer of 0.5 mm');
    expect(reasons(both)).toEqual(['A crack starts at a sharp inside corner.', 'It then needs supports.']);
  });

  it('says nothing more of a fix that is for no print', () => {
    expect(reasons({ kind: 'foot', edges: 4, mm: 0.4 })).toEqual([]);
  });

  it('names each source once', () => {
    expect(sourceLine([WIKI])).toBe('Source: Stringing and oozing');
    expect(sourceLine([WIKI, RULES, WIKI])).toBe('Sources: Stringing and oozing and Strong prints');
  });

  it('says which way the part is loaded, and who said so', () => {
    const of = (load: FailedPrintView['load']) => loadText({ load } as FailedPrintView);
    expect(of(null)).toBeNull();
    expect(of({ axis: 'X', named: false })).toContain('most of the load along X, its longest side');
    expect(of({ axis: 'Z', named: true })).toBe('The changes go by the main load you set, along Z.');
  });

  it('asks about the failure in the language of the window', () => {
    for (const cause of WENT_WRONG.filter((one) => one !== 'does_not_fit')) expect(question({ part: 'arm', cause })).toMatch(/arm.*\?$/i);
    setLocale('de');
    expect(question({ part: 'arm', cause: 'strings' })).toMatch(/Fäden/);
  });

  it('says where the photo goes, and that it stays with a model on this computer', () => {
    const served = (base_url: string, local: boolean) => ({ provider: 'openai_compatible', openai_compatible: { base_url, local } }) as ModelsView;
    expect(photoGoes({ provider: 'anthropic' } as ModelsView)).toContain('goes to Anthropic');
    expect(photoGoes(served('https://models.example.com/v1', false))).toContain('goes to models.example.com');
    expect(photoGoes(served('http://localhost:11434/v1', true))).toBe('The model runs on this computer, so the photo stays here.');
  });
});

describe('the newest print', () => {
  const failed = print({ failure: { cause: 'sagged', photo: null } });

  it('is the one the user can still say something of', () => {
    const later = print({ id: 2, at: '2026-12-29T12:00:00Z', result: 'ok' });
    expect(isLastGo(part(later, failed), failed)).toBe(false);
    expect(isLastGo(part(later, failed), later)).toBe(true);
    // Two records of one plate have the same time, and a test piece is no print of the part.
    const beside = print({ id: 3, at: failed.at });
    const piece = print({ id: 4, at: '2026-12-29T13:00:00Z', test_piece: ['hole'] });
    expect(isLastGo(part(piece, beside, failed), failed)).toBe(true);
    expect(isLastGo(part(piece, beside, failed), piece)).toBe(false);
  });

  it('asks what went wrong, lets the user change it, and takes a part that came out too', () => {
    expect(t(wrongLabel(print({})))).toBe('What went wrong?');
    expect(t(wrongLabel(failed))).toBe('Change what went wrong…');
    expect(t(wrongLabel(print({ result: 'ok' })))).toBe('Something is wrong with it…');
  });

  it('names the failed one it is the next try after', () => {
    expect(answersText({ id: 1, at: failed.at, cause: 'sagged' })).toMatch(/^Next try after the failed print of .*2026.* \(Something sagged\)$/);
    expect(answersText({ id: 1, at: failed.at, cause: null })).not.toContain('(');
  });
});
