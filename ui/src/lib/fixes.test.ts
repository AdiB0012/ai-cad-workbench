import { afterEach, describe, expect, it } from 'vitest';
import type { Fix, ToolError } from './core';
import { failureText, fateText, fixText, stepText } from './fixes';
import { setLocale, t } from './i18n/index.svelte';

afterEach(() => setLocale('en'));

const error = (fields: Partial<ToolError>): ToolError => ({ code: 'KERNEL_FAILED', message: '', fixes: [], ...fields });
const at = { part: 'box', feature: 'rounds' };
const radius = { ...at, field: 'radius', was_mm: 30, value_mm: 11.5 };

describe('what failed, in plain words (F-214)', () => {
  it.each([
    [{ ...at }, 'The geometry kernel could not build Rounds in Box.'],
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
      // The size followed a parameter, and no longer does.
      { kind: 'smaller', sizes: [{ ...radius, expression: 'wall / 2' }] },
      'Set the radius of Rounds to 11.5 mm instead of wall / 2 (30 mm)',
      'Radius von Rounds auf 11,5 mm statt wall / 2 (30 mm) setzen',
    ],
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

  it('names the history step: a change made with a fix names both', () => {
    const view = { change: 'Set base_t = 9 mm', error: error(at) };
    const remove: Fix = { kind: 'remove', features: [at] };
    expect(stepText(view, { ...remove, change: 'kept' }, t)).toBe('Set base_t = 9 mm. Remove Rounds');
    expect(stepText(view, { ...remove, change: 'dropped' }, t)).toBe('Remove Rounds');
    expect(stepText({ ...view, change: null }, { ...remove, change: null }, t)).toBe('Remove Rounds');
  });
});
