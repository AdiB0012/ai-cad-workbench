import { describe, expect, it } from 'vitest';
import type { EditResult } from '../core/types';
import { measure, refFor, type Picked } from './measure';

const ok = (measure: Record<string, unknown>): EditResult => ({ ok: true, measure, warnings: [], affected: [], moves: [], error: null });
const refused = (code: string, message: string): EditResult => ({
  ok: false,
  measure: {},
  warnings: [],
  affected: [],
  moves: [],
  error: { code, message, fixes: [] },
});

describe('refFor', () => {
  it('names a face by a name only it carries', () => {
    const names = [['plate.end', 'top'], ['plate.side[e1]', 'plate.side'], ['plate.side[e2]', 'plate.side'], []];
    expect(refFor(names, 0)).toEqual({ face: 'plate.end' });
    expect(refFor(names, 1)).toEqual({ face: 'plate.side[e1]' });
    expect(refFor(names, 3)).toBeNull();
  });

  it('measures every face of a shared name when the face has none of its own', () => {
    // A slot split the top in two pieces that keep its name.
    expect(refFor([['plate.end'], ['plate.end'], ['slot.end']], 1)).toEqual({ face: 'plate.end', expect: 'all' });
  });
});

describe('measure', () => {
  const top: Picked = { part: 'plate', ref: { face: 'plate.end' } };
  const bottom: Picked = { part: 'plate', ref: { face: 'plate.start' } };

  it('gives one face its area, and its radius only when it is round', async () => {
    const asked: unknown[] = [];
    const lines = await measure([top], (input) => {
      asked.push(input);
      const what = (input as { what: string }).what;
      return Promise.resolve(
        what === 'area' ? ok({ area_mm2: 800 }) : refused('INVALID_INPUT', 'a radius needs a cylindrical face'),
      );
    });
    expect(asked).toEqual([
      { part: 'plate', what: 'area', refs: [{ face: 'plate.end' }] },
      { part: 'plate', what: 'radius', refs: [{ face: 'plate.end' }] },
    ]);
    expect(lines).toEqual([{ key: 'viewport.measureArea', params: { value: '800.00' } }]);
  });

  it('gives two faces their distance and angle, and says why one fails', async () => {
    const lines = await measure([top, bottom], (input) => {
      const what = (input as { what: string }).what;
      return Promise.resolve(what === 'distance' ? ok({ distance_mm: 6 }) : refused('WORKER_CRASHED', 'the worker died'));
    });
    expect(lines).toEqual([
      { key: 'viewport.measureDistance', params: { value: '6.00' } },
      { key: 'viewport.measureFailed', params: { reason: 'the worker died' } },
    ]);
  });

  it('asks nothing for faces of two parts, or a face with no name', async () => {
    const never = () => Promise.reject(new Error('asked'));
    expect(await measure([top, { part: 'gear', ref: { face: 'blank.end' } }], never)).toEqual([
      { key: 'viewport.measureOnePart', params: {} },
    ]);
    // Two places of one part are not measured against each other either (F-111).
    const wheel = (place: string) => ({ part: 'wheel', place, ref: { face: 'body.end' } });
    expect(await measure([wheel('wheel_fl'), wheel('wheel_fr')], never)).toEqual([{ key: 'viewport.measureOnePlace', params: {} }]);
    expect(await measure([{ part: 'plate', ref: null }], never)).toEqual([{ key: 'viewport.measureNoName', params: {} }]);
    expect(await measure([], never)).toEqual([]);
  });

  it('says when the core did not answer', async () => {
    expect(await measure([top], () => Promise.resolve(null))).toEqual([
      { key: 'viewport.measureNoAnswer', params: {} },
      { key: 'viewport.measureNoAnswer', params: {} },
    ]);
  });
});
