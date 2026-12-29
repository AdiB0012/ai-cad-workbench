import { afterEach, describe, expect, it } from 'vitest';
import byHand from '../../../tests/imported-by-hand.json';
import type { EditResult, FeatureView, InputValue } from '../core/types';
import { setLocale } from '../i18n/index.svelte';
import { lengthIn, openingsOf, overCall, overLines, startOver, type OverValues } from './body-over';

afterEach(() => setLocale('en'));

const model = (inputs: Record<string, InputValue> = { on: { plane: 'XY' }, origin: 'base' }) => ({ id: 'model', kind: 'import', inputs }) as unknown as FeatureView;
const start = (typed: Partial<OverValues> = {}, of = model()) => startOver(typed, of, [of], 'The outside of the cover');
const inputOf = (typed: Partial<OverValues>, parameters: string[] = []) => overCall(start(typed), 'mount', 'model', parameters)?.input as Record<string, unknown> | undefined;

describe('the form of a body over an imported model (F-704)', () => {
  it('makes the call the core takes', () => {
    // crates/acw-app/tests/imported_files.rs runs the same call on a real file.
    expect([overCall(start({ id: 'skin', along: 'X', flat_at_mm: '1' }), 'mount', 'model', [])]).toEqual(byHand.body);
  });

  it('starts hollow, and flat where the model stands', () => {
    expect(inputOf({})).toEqual({ part: 'mount', id: 'body', intent: 'The outside of the cover', over: 'model', flat_at_mm: 0, wall_mm: 1.6, open: ['under'] });
    expect(start({}, model({ on: { plane: 'XY', offset_mm: 12.5 }, origin: 'base' })).flat_at_mm).toBe('12.5');
    expect(start({}, model({ on: { plane: 'XY', offset_mm: 0.1 }, origin: 'base', offset_mm: 50.2 })).flat_at_mm).toBe('50.3');
    // Where its underside lies is the core's to say for any other place, so the user types it.
    for (const inputs of [{ on: { plane: 'YZ' }, origin: 'base' }, { on: { plane: 'XY' } }, { on: { face: 'plate.end' }, origin: 'base' }, { on: { plane: 'XY', offset_mm: { expr: 'lift' } }, origin: 'base' }, { on: { plane: 'XY' }, origin: 'base', offset_mm: { expr: 'lift' } }, { on: { plane: 'XY' }, origin: 'base', reverse: true }] as Record<string, InputValue>[]) {
      expect(start({}, model(inputs)).flat_at_mm).toBe('');
    }
    // Its sections are called after it, also those of a body whose loft is gone.
    expect(startOver({}, model(), [{ id: 'body_1' }, { id: 'body2' }] as FeatureView[], '').id).toBe('body3');
  });

  it('leaves out what the tool takes by itself, and what does not go together', () => {
    expect(inputOf({ under: 'model' })).toMatchObject({ open: ['end'] });
    expect(inputOf({ under: 'model', undercuts: true })).not.toHaveProperty('undercuts');
    expect(inputOf({ under: 'model' })).not.toHaveProperty('flat_at_mm');
    // A body along Z stands on its end, so nothing of it is underneath.
    expect(inputOf({ along: 'Z', open: ['under', 'end'] })).toMatchObject({ along: 'Z', open: ['end'] });
    expect(inputOf({ along: 'Z' })).not.toHaveProperty('flat_at_mm');
    const solid = inputOf({ wall_mm: ' ' });
    expect(solid).not.toHaveProperty('wall_mm');
    expect(solid).not.toHaveProperty('open');
  });

  it('takes every other field as it is typed', () => {
    const typed = { along: 'Y', from_mm: '-40', to_mm: '80,5 mm', every_mm: '5', detail_mm: '3', mirrored: false, undercuts: true, open: ['end', 'start'], wall_mm: 'wall_t' } as const;
    expect(inputOf(typed, ['wall_t'])).toMatchObject({ along: 'Y', from_mm: -40, to_mm: 80.5, every_mm: 5, detail_mm: 3, mirrored: false, undercuts: true, open: ['start', 'end'], wall_mm: { expr: 'wall_t' } });
    expect([lengthIn(''), lengthIn('12'), lengthIn('wall_t'), lengthIn('2 + 3')]).toEqual([null, 12, undefined, undefined]);
  });

  it('waits for what it needs', () => {
    for (const typed of [{ flat_at_mm: '' }, { flat_at_mm: 'low' }, { every_mm: '2 * step' }, { open: [] }, { id: ' ' }, { intent: '' }]) {
      expect(inputOf(typed), JSON.stringify(typed)).toBeUndefined();
    }
    // The opening underneath goes with the flat underside.
    expect(openingsOf(start({ under: 'model', open: ['under'] })).some(({ ticked }) => ticked)).toBe(false);
  });

  it('says how the body runs and how near it is', () => {
    const measure = { section_count: 21, along: 'X', from_mm: -120, to_mm: 120, off_mm: 0.21, most_off_mm: 1.94, most_off_at_mm: -84 };
    const result = { ok: true, measure } as unknown as EditResult;
    expect(overLines(result)).toEqual(['Runs along X from -120 to 120 mm, through 21 sections.', 'Mostly 0.2 mm from the model, at most 1.9 mm at X -84 mm.']);
    setLocale('de');
    expect(overLines(result)[1]).toBe('Meist 0,2 mm vom Modell entfernt, höchstens 1,9 mm bei X -84 mm.');
    // A pointed nose loses its tip. More than the way between two sections is said.
    const short = (left_out_mm: number) => overLines({ ...result, measure: { ...result.measure, every_mm: 12, left_out_mm } });
    expect(short(12)).toEqual(overLines(result));
    expect(short(52.5)[1]).toBe('Er ist 52,5 mm kürzer als das Modell. Der Rest ist dünner als das kleinste Detail oder ein Teil für sich.');
    // A long way off, which reads like a mistake, comes with what helps.
    const far = { ...result, measure: { ...result.measure, detail_mm: 8.7, most_off_mm: 58.9 } };
    expect(overLines(far)[2]).toMatch(/^Dort hat das Modell eine dünne Platte/);
    const refused = (code: string, feature?: string) => overLines({ ok: false, measure: {}, error: { code, feature } } as unknown as EditResult);
    expect(refused('INVALID_INPUT')).toEqual([]);
    expect(refused('KERNEL_FAILED', 'body')).toEqual([]);
    expect(refused('KERNEL_FAILED', 'body_hollow')).toEqual(['Oft hilft eine dünnere Wand oder ein größeres kleinstes Detail, das den Körper stärker glättet.']);
  });
});
