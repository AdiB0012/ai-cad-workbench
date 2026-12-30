import { afterEach, describe, expect, it } from 'vitest';
import type { Fix, ToolError } from './core';
import { failureText, fateText, fixText, fixable, stepText, touchingFaces } from './fixes';
import { setLocale, t } from './i18n/index.svelte';

afterEach(() => setLocale('en'));

const error = (fields: Partial<ToolError>): ToolError => ({ code: 'KERNEL_FAILED', message: '', fixes: [], ...fields });
const at = { part: 'box', feature: 'rounds' };
const radius = { ...at, field: 'radius', was_mm: 30, value_mm: 11.5 };

describe('what failed, in plain words (F-214)', () => {
  it.each([
    [{ ...at }, 'The geometry kernel could not build Rounds in Box.'],
    // Two sides that meet only along an edge (F-101), also when one face is on both.
    [
      { ...at, reference: 'edge(rounds.side[r.south], base.side[r.east])' },
      'With Rounds, two sides of Box meet only along an edge, at rounds.side[r.south] and base.side[r.east]. A joint without a width can be neither printed nor exported.',
    ],
    [
      { ...at, reference: 'edge(rounds.side, rounds.side)' },
      'With Rounds, two sides of Box meet only along an edge, at rounds.side. A joint without a width can be neither printed nor exported.',
    ],
    [
      // Two shapes of its own sketch.
      { ...at, reference: 'edge(rounds.side[b.south], rounds.side[a.north])' },
      'In Box, two shapes in the sketch of Rounds touch, at rounds.side[b.south] and rounds.side[a.north]. Shapes of one sketch must lie apart.',
    ],
    [
      { ...at, reference: 'edge(rounds.side[b.south], pad.side[a.north])' },
      'With Rounds, two sides of Box meet only along an edge, at rounds.side[b.south] and pad.side[a.north]. A joint without a width can be neither printed nor exported.',
    ],
    [{ ...at, code: 'REF_AMBIGUOUS', reference: 'edge(a.end, b.end)' }, 'Rounds in Box refers to one face or edge, but there are several.'],
    [{ ...at, code: 'REF_NOT_FOUND', reference: 'pad.end' }, 'Rounds in Box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'REF_AMBIGUOUS' }, 'Rounds in Box refers to one face or edge, but there are several.'],
    // The core's own check of a reference names the field that holds it.
    [{ ...at, code: 'INVALID_INPUT', field: 'on.face' }, 'Rounds in Box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'edges[0].edge[1]' }, 'Rounds in Box refers to a face or an edge that is not there.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'radius_mm' }, 'Rounds in Box cannot be built with these values.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'surface_mm' }, 'Rounds in Box cannot be built with these values.'],
    [{ ...at, code: 'INVALID_INPUT', field: 'intent' }, 'The record of why Rounds in Box exists is missing.'],
    // Without a feature, only the part is known.
    [{ part: 'box', code: 'WORKER_CRASHED' }, 'The geometry worker stopped while it rebuilt Box.'],
    [{ part: 'box', code: 'LIMIT_EXCEEDED' }, 'Rebuilding Box took too long.'],
    [{ part: 'box', code: 'KERNEL_FAILED' }, 'Box could not be rebuilt.'],
  ])('%j', (fields, text) => {
    expect(failureText(error(fields), t)).toBe(text);
  });
});

describe('two sides that meet only along an edge (F-101)', () => {
  it('are told from the other failures by the edge the kernel names', () => {
    const edge = 'edge(row[1]/a.side[r.south], b.side[r.east])';
    expect(touchingFaces({ code: 'KERNEL_FAILED', reference: edge })).toEqual(['row[1]/a.side[r.south]', 'b.side[r.east]']);
    expect(touchingFaces({ code: 'KERNEL_FAILED' })).toEqual([]);
    expect(touchingFaces({ code: 'REF_AMBIGUOUS', reference: edge })).toEqual([]);
  });
});

describe('what a fix does (F-214)', () => {
  const fixes: [Fix, string, string][] = [
    [
      { kind: 'smaller', sizes: [radius] },
      'Set the radius of Rounds to 11.5 mm instead of 30 mm',
      'Radius von Rounds auf 11,5 mm statt 30 mm setzen',
    ],
    [
      // A size that is a parameter carries the parameter's name.
      { kind: 'smaller', sizes: [{ parameter: 'wall', field: 'value', was_mm: 9, value_mm: 4.5 }, { ...at, field: 'thickness', was_mm: 4, value_mm: 2 }] },
      'Set wall to 4.5 mm instead of 9 mm and the wall of Rounds to 2 mm instead of 4 mm',
      'wall auf 4,5 mm statt 9 mm und Wand von Rounds auf 2 mm statt 4 mm setzen',
    ],
    [
      // Two walls of one sketch: what changes twice alike is said once.
      { kind: 'together', actions: [{ kind: 'smaller', sizes: [radius] }, { kind: 'smaller', sizes: [radius] }] },
      'Set the radius of Rounds to 11.5 mm instead of 30 mm',
      'Radius von Rounds auf 11,5 mm statt 30 mm setzen',
    ],
    [
      // The size followed a parameter, and no longer does.
      { kind: 'smaller', sizes: [{ ...radius, expression: 'wall / 2' }] },
      'Set the radius of Rounds to 11.5 mm instead of wall / 2 (30 mm)',
      'Radius von Rounds auf 11,5 mm statt wall / 2 (30 mm) setzen',
    ],
    [
      { kind: 'nearer', parameter: 'reach', was: 0, value: 2.5, unit: 'mm' },
      'Set reach to 2.5 mm instead of 0 mm',
      'reach auf 2,5 mm statt 0 mm setzen',
    ],
    [{ kind: 'nearer', parameter: 'turn', was: 400, value: 245, unit: 'deg' }, 'Set turn to 245° instead of 400°', 'turn auf 245° statt 400° setzen'],
    // A count has no unit.
    [{ kind: 'nearer', parameter: 'n', was: 2, value: 4 }, 'Set n to 4 instead of 2', 'n auf 4 statt 2 setzen'],
    [
      { kind: 'repick', features: ['boss', 'rib'], reference: 'pad.end', face: 'base.end' },
      'Put Boss and Rib on base.end instead of pad.end',
      'Boss und Rib auf base.end statt pad.end setzen',
    ],
    [
      { kind: 'all_pieces', feature: 'rounds', reference: 'pad.side' },
      'Let Rounds take every piece of pad.side',
      'Rounds auf alle Stücke von pad.side anwenden',
    ],
    [{ kind: 'order', feature: 'rounds', place: 'before', other: 'cut' }, 'Build Rounds before Cut', 'Rounds vor Cut erzeugen'],
    [{ kind: 'order', feature: 'rounds', place: 'after', other: 'cut' }, 'Build Rounds after Cut', 'Rounds nach Cut erzeugen'],
    [
      { kind: 'remove', features: [at, { part: 'box', feature: 'boss' }, { part: 'box', feature: 'rib' }] },
      'Remove Rounds, Boss, and Rib',
      'Rounds, Boss und Rib entfernen',
    ],
    // For a smooth loft that runs through itself (F-101).
    [
      { kind: 'straighten', feature: 'rounds' },
      'Give Rounds straight sides from each sketch to the next',
      'Rounds gerade Seiten von Skizze zu Skizze geben',
    ],
    // For two sides that meet only along an edge (F-101).
    [
      { kind: 'join', sizes: [{ parameter: 'base_l', field: 'value', was_mm: 20, value_mm: 20.84 }] },
      'Set base_l to 20.84 mm instead of 20 mm, so that the two sides hold together',
      'base_l auf 20,84 mm statt 20 mm setzen, damit die beiden Seiten zusammenhalten',
    ],
    [
      { kind: 'grow', face: 'rounds.side[r.south]', by_mm: 0.84 },
      'Add 0.84 mm of material at rounds.side[r.south], so that the two sides hold together',
      'Bei rounds.side[r.south] 0,84 mm Material ergänzen, damit die beiden Seiten zusammenhalten',
    ],
    // For what a print check finds (F-505).
    [{ kind: 'roof', holes: ['bore'], shape: 'teardrop' }, 'Give Bore a teardrop top', 'Bore oben zur Tropfenform zuspitzen'],
    [
      { kind: 'roof', holes: ['bore', 'pin'], shape: 'flat' },
      'Give Bore and Pin a flat top',
      'Bore und Pin oben schräg zulaufen lassen und flach schließen',
    ],
    [{ kind: 'chamfer', fillets: ['rounds'] }, 'Make a chamfer of the same size out of Rounds', 'Aus Rounds eine gleich große Fase machen'],
    [
      { kind: 'bridge', holes: ['head'] },
      'Close Head with one layer, to drill out after the print',
      'Head mit einer Schicht schließen, die nach dem Druck aufgebohrt wird',
    ],
    [
      { kind: 'bridge', seats: ['outer', 'inner'] },
      'Build the shoulder of Outer and Inner in steps that print without support',
      'Die Schulter von Outer und Inner in Stufen bauen, die ohne Stützen drucken',
    ],
    [
      { kind: 'bridge', holes: ['nut'], seats: ['seat'] },
      'Close Nut with one layer, to drill out after the print, and build the shoulder of Seat in steps',
      'Nut mit einer Schicht schließen, die nach dem Druck aufgebohrt wird, und die Schulter von Seat in Stufen bauen',
    ],
    [
      { kind: 'thicker', sizes: [{ part: 'box', feature: 'rib_sketch', field: 'width', was_mm: 0.6, value_mm: 0.84 }] },
      'Set the width of Rib sketch to 0.84 mm instead of 0.6 mm',
      'Breite von Rib sketch auf 0,84 mm statt 0,6 mm setzen',
    ],
    [
      { kind: 'thicker', sizes: [{ part: 'box', feature: 's', field: 'across_flats', was_mm: 0.6, value_mm: 0.84 }] },
      'Set the width across flats of S to 0.84 mm instead of 0.6 mm',
      'Schlüsselweite von S auf 0,84 mm statt 0,6 mm setzen',
    ],
    [
      { kind: 'smaller', sizes: [{ part: 'box', feature: 's', field: 'corner_radius', was_mm: 15, value_mm: 12 }] },
      'Set the corner radius of S to 12 mm instead of 15 mm',
      'Eckenradius von S auf 12 mm statt 15 mm setzen',
    ],
    [{ kind: 'turn', face: 'plate.end' }, 'Turn the part: lay it on plate.end', 'Das Teil drehen: auf plate.end legen'],
    [{ kind: 'turn', up: '-Z' }, 'Turn the part: -Z points up', 'Das Teil drehen: -Z zeigt nach oben'],
  ];
  it.each(fixes)('%j', (fix, en, de) => {
    expect(fixText('box', fix, t)).toBe(en);
    setLocale('de');
    expect(fixText('box', fix, t)).toBe(de);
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
    const view = { change: 'Set base_t = 9 mm', error: error(at), finding: null, print: null };
    const remove: Fix = { kind: 'remove', features: [at] };
    expect(stepText(view, { ...remove, change: 'kept' }, t)).toBe('Set base_t = 9 mm. Remove Rounds');
    expect(stepText(view, { ...remove, change: 'dropped' }, t)).toBe('Remove Rounds');
    expect(stepText({ ...view, change: null }, { ...remove, change: null }, t)).toBe('Remove Rounds');
  });
});
