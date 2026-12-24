import { afterEach, describe, expect, it } from 'vitest';
import type { Fix, ToolError } from './core';
import { failureText, fateText, fixText, fixable, stepText } from './fixes';
import { setLocale, t } from './i18n/index.svelte';

afterEach(() => setLocale('en'));

const error = (fields: Partial<ToolError>): ToolError => ({ code: 'KERNEL_FAILED', message: '', fixes: [], ...fields });
const at = { part: 'box', feature: 'rounds' };
const radius = { ...at, field: 'radius', was_mm: 30, value_mm: 11.5 };

describe('what failed, in plain words (F-214)', () => {
  it.each([
    [{ ...at }, 'The geometry kernel could not build rounds in box.'],
    [{ ...at, code: 'REF_NOT_FOUND', reference: 'pad.end' }, 'rounds in box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'REF_AMBIGUOUS' }, 'rounds in box refers to one face or edge, but there are several.'],
    // The core's own check of a reference names the field that holds it.
    [{ ...at, code: 'INVALID_INPUT', field: 'on.face' }, 'rounds in box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'edges[0].edge[1]' }, 'rounds in box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'radius_mm' }, 'rounds in box cannot be built with these values.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'surface_mm' }, 'rounds in box cannot be built with these values.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'intent' }, 'The record of why rounds in box exists is missing.'],
    // Without a feature, only the part is known.
    [{ part: 'box', code: 'WORKER_CRASHED' }, 'The geometry worker stopped while it rebuilt box.'],
    [{ part: 'box', code: 'LIMIT_EXCEEDED' }, 'Rebuilding box took too long.'],
    [{ part: 'box', code: 'KERNEL_FAILED' }, 'box could not be rebuilt.'],
  ])('%j', (fields, text) => {
    expect(failureText(error(fields), t)).toBe(text);
  });
});

describe('what a fix does (F-214)', () => {
  const fixes: [Fix, string, string][] = [
    [
      { kind: 'smaller', sizes: [radius] },
      'Set the radius of rounds to 11.5 mm instead of 30 mm',
      'Radius von rounds auf 11,5 mm statt 30 mm setzen',
    ],
    [
      // A size that is a parameter carries the parameter's name.
      { kind: 'smaller', sizes: [{ parameter: 'wall', field: 'value', was_mm: 9, value_mm: 4.5 }, { ...at, field: 'thickness', was_mm: 4, value_mm: 2 }] },
      'Set wall to 4.5 mm instead of 9 mm and the wall of rounds to 2 mm instead of 4 mm',
      'wall auf 4,5 mm statt 9 mm und Wand von rounds auf 2 mm statt 4 mm setzen',
    ],
    [
      // The size followed a parameter, and no longer does.
      { kind: 'smaller', sizes: [{ ...radius, expression: 'wall / 2' }] },
      'Set the radius of rounds to 11.5 mm instead of wall / 2 (30 mm)',
      'Radius von rounds auf 11,5 mm statt wall / 2 (30 mm) setzen',
    ],
    [
      { kind: 'repick', features: ['boss', 'rib'], reference: 'pad.end', face: 'base.end' },
      'Put boss and rib on base.end instead of pad.end',
      'boss und rib auf base.end statt pad.end setzen',
    ],
    [
      { kind: 'all_pieces', feature: 'rounds', reference: 'pad.side' },
      'Let rounds take every piece of pad.side',
      'rounds auf alle Stücke von pad.side anwenden',
    ],
    [{ kind: 'order', feature: 'rounds', place: 'before', other: 'cut' }, 'Build rounds before cut', 'rounds vor cut erzeugen'],
    [{ kind: 'order', feature: 'rounds', place: 'after', other: 'cut' }, 'Build rounds after cut', 'rounds nach cut erzeugen'],
    [
      { kind: 'remove', features: [at, { part: 'box', feature: 'boss' }, { part: 'box', feature: 'rib' }] },
      'Remove rounds, boss, and rib',
      'rounds, boss und rib entfernen',
    ],
    // For what a print check finds (F-505).
    [{ kind: 'roof', holes: ['bore'], shape: 'teardrop' }, 'Give bore a teardrop top', 'bore oben zur Tropfenform zuspitzen'],
    [
      { kind: 'roof', holes: ['bore', 'pin'], shape: 'flat' },
      'Give bore and pin a flat top',
      'bore und pin oben schräg zulaufen lassen und flach schließen',
    ],
    [{ kind: 'chamfer', fillets: ['rounds'] }, 'Make a chamfer of the same size out of rounds', 'Aus rounds eine gleich große Fase machen'],
    [
      { kind: 'bridge', holes: ['head'] },
      'Close head with one layer, to drill out after the print',
      'head mit einer Schicht schließen, die nach dem Druck aufgebohrt wird',
    ],
    [
      { kind: 'thicker', sizes: [{ part: 'box', feature: 'rib_sketch', field: 'width', was_mm: 0.6, value_mm: 0.84 }] },
      'Set the width of rib_sketch to 0.84 mm instead of 0.6 mm',
      'Breite von rib_sketch auf 0,84 mm statt 0,6 mm setzen',
    ],
    [
      { kind: 'thicker', sizes: [{ part: 'box', feature: 's', field: 'across_flats', was_mm: 0.6, value_mm: 0.84 }] },
      'Set the width across flats of s to 0.84 mm instead of 0.6 mm',
      'Schlüsselweite von s auf 0,84 mm statt 0,6 mm setzen',
    ],
    [{ kind: 'turn', face: 'plate.end' }, 'Turn the part: lay it on plate.end', 'Das Teil drehen: auf plate.end legen'],
    [{ kind: 'turn', up: '-Z' }, 'Turn the part: -Z points up', 'Das Teil drehen: -Z zeigt nach oben'],
  ];
  it.each(fixes)('%j', (fix, en, de) => {
    expect(fixText(fix, t)).toBe(en);
    setLocale('de');
    expect(fixText(fix, t)).toBe(de);
  });

  it('says what becomes of the change', () => {
    const fix = fixes[0]![0];
    expect(fateText({ ...fix, change: 'corrected' }, t)).toBe('Your change, corrected');
    expect(fateText({ ...fix, change: 'kept' }, t)).toBe('Your change is made too');
    expect(fateText({ ...fix, change: 'dropped' }, t)).toBe('Your change is left out');
    expect(fateText({ ...fix, change: null }, t)).toBeNull();
  });

  it('says what the print check finds after the fix (F-505)', () => {
    const fix: Fix = { kind: 'roof', holes: ['bore'], shape: 'flat', change: null };
    const passed = { check: 'horizontal_hole', status: 'pass', limit_mm: 6.35, faces: [] } as const;
    expect(fateText({ ...fix, result: { ...passed, faces: [] } }, t)).toBe('The check passes then');
    const left = { ...passed, status: 'warn', value_mm: 8, faces: ['pin[a].wall'] } as const;
    expect(fateText({ ...fix, result: { ...left, faces: ['pin[a].wall'] } }, t)).toBe('Still there then: Horizontal hole 8.00 mm');
    expect(fixable({ ...left, faces: [] }) && !fixable({ ...passed, faces: [] })).toBe(true);
    expect(fixable({ check: 'sharp_corner', status: 'note', count: 2, faces: [] })).toBe(false);
  });

  it('names the history step: a change made with a fix names both', () => {
    const view = { change: 'Set base_t = 9 mm' };
    const remove: Fix = { kind: 'remove', features: [at] };
    expect(stepText(view, { ...remove, change: 'kept' }, t)).toBe('Set base_t = 9 mm. Remove rounds');
    expect(stepText(view, { ...remove, change: 'dropped' }, t)).toBe('Remove rounds');
    expect(stepText({ change: null }, { ...remove, change: null }, t)).toBe('Remove rounds');
  });
});
