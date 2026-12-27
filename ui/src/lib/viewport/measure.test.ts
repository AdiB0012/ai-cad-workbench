import { describe, expect, it } from 'vitest';
import type { EditResult } from '../core/types';
import { measure, refFor, refForEdge, type Line, type Picked } from './measure';

const ok = (measure: Record<string, unknown>): EditResult => ({ ok: true, measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null });
const refused = (code: string, message: string): EditResult => ({
  ok: false,
  measure: {},
  warnings: [],
  affected: [],
  rebuilt: [],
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

describe('refForEdge', () => {
  it('names an edge by its two faces, each by a name only it carries', () => {
    const names = [['plate.end', 'top'], ['bore.wall'], ['slot.end'], ['slot.end'], []];
    expect(refForEdge(names, [0, 1])).toEqual({ edge: ['plate.end', 'bore.wall'] });
    // The seam of one face, a face that shares its name, and one without any.
    expect(refForEdge(names, [1, 1])).toBeNull();
    expect(refForEdge(names, [0, 2])).toBeNull();
    expect(refForEdge(names, [0, 4])).toBeNull();
  });
});

describe('measure', () => {
  const top: Picked = { part: 'plate', ref: { face: 'plate.end' } };
  const bottom: Picked = { part: 'plate', ref: { face: 'plate.start' } };
  const rim: Picked = { part: 'plate', ref: { edge: ['plate.end', 'bore.wall'] } };

  /** A core that answers each quantity as `answers` says, and refuses the others as nothing the picks have. */
  function core(answers: Record<string, Record<string, unknown> | EditResult>) {
    const asked: Record<string, unknown>[] = [];
    const read = (input: unknown) => {
      const { what, refs } = input as { what: string; refs?: unknown };
      asked.push(input as Record<string, unknown>);
      const answer = answers[refs === undefined ? 'gap' : what];
      if (!answer) return Promise.resolve(refused('INVALID_INPUT', `no ${what}`));
      return Promise.resolve('ok' in answer ? (answer as EditResult) : ok(answer));
    };
    return { asked, read, whats: () => asked.map((a) => a.what) };
  }
  const texts = (lines: Line[]) => lines.map(({ key, copy, tone }) => [key.replace('viewport.measure', ''), copy ?? tone]);

  it('gives a flat face its area, and never asks for what it has not', async () => {
    const { asked, read } = core({ area: { area_mm2: 800 } });
    expect(await measure([top], read)).toEqual([
      { key: 'viewport.measureArea', params: { value: '800.00' }, copy: '800.00 mm²' },
    ]);
    expect(asked).toEqual([
      { part: 'plate', what: 'radius', refs: [{ face: 'plate.end' }] },
      { part: 'plate', what: 'area', refs: [{ face: 'plate.end' }] },
    ]);
  });

  it('gives a hole its diameter and depth, a pin its length, and a fillet its radius', async () => {
    const hole = core({ radius: { radius_mm: 1.7 }, diameter: { diameter_mm: 3.4, depth_mm: 4 }, area: { area_mm2: 42.7 } });
    expect(texts(await measure([top], hole.read))).toEqual([['Diameter', '3.40 mm'], ['Depth', '4.00 mm'], ['Area', '42.70 mm²']]);
    const pin = core({ radius: { radius_mm: 2 }, diameter: { diameter_mm: 4, length_mm: 9 }, area: { area_mm2: 1 } });
    expect(texts(await measure([top], pin.read))).toEqual([['Diameter', '4.00 mm'], ['Length', '9.00 mm'], ['Area', '1.00 mm²']]);
    const fillet = core({ radius: { radius_mm: 2 }, area: { area_mm2: 1 } });
    expect(texts(await measure([top], fillet.read))).toEqual([['Radius', '2.00 mm'], ['Area', '1.00 mm²']]);
  });

  it('gives an edge its length, how wide a round one is, and where a slanted one goes', async () => {
    const straight = core({ length: { length_mm: 50 }, bbox: { bbox_mm: { size: [50, 0, 1e-7] } } });
    expect(texts(await measure([rim], straight.read))).toEqual([['Length', '50.00 mm']]);
    const slanted = core({ length: { length_mm: 5 }, bbox: { bbox_mm: { size: [3, 0, 4] } } });
    const lines = await measure([rim], slanted.read);
    expect(texts(lines)).toEqual([['Length', '5.00 mm'], ['Along', '3.00 mm'], ['Along', '0.00 mm'], ['Along', '4.00 mm']]);
    expect(lines.slice(1).map((l) => l.params.axis)).toEqual(['X', 'Y', 'Z']);
    // On its plate the part is turned: X, Y and Z would be the part's own.
    expect(texts(await measure([{ ...rim, turned: true }], slanted.read))).toEqual([['Length', '5.00 mm']]);
    const round = core({ length: { length_mm: 10.68 }, radius: { radius_mm: 1.7 }, diameter: { diameter_mm: 3.4, depth_mm: 4 } });
    expect(texts(await measure([rim], round.read))).toEqual([['Length', '10.68 mm'], ['Diameter', '3.40 mm'], ['Depth', '4.00 mm']]);
  });

  it('gives two holes the distance of their axes first, along X, Y and Z too', async () => {
    const holes = core({ axis_distance: { distance_mm: 12.42, along_mm: [8, 9.5, 0] }, distance: { distance_mm: 9.02 } });
    const { read, whats } = holes;
    expect(texts(await measure([top, bottom], read))).toEqual([
      ['Centres', '12.42 mm'],
      ['Along', '8.00 mm'],
      ['Along', '9.50 mm'],
      ['Along', '0.00 mm'],
      ['Distance', '9.02 mm'],
    ]);
    // Of one part, there is no gap to ask for.
    expect(whats()).toEqual(['axis_distance', 'distance', 'angle']);
    expect(texts(await measure([{ ...top, turned: true }, bottom], read))).toEqual([['Centres', '12.42 mm'], ['Distance', '9.02 mm']]);
  });

  it('gives two faces their distance and angle, and says why one fails', async () => {
    const { read, whats } = core({ distance: { distance_mm: 6 }, angle: { angle_deg: 180 } });
    expect(texts(await measure([top, bottom], read))).toEqual([['Distance', '6.00 mm'], ['Angle', '180.00 deg']]);
    expect(whats()).toEqual(['axis_distance', 'distance', 'angle']);
    const dies = core({ distance: { distance_mm: 6 }, angle: refused('WORKER_CRASHED', 'the worker died') });
    expect((await measure([top, bottom], dies.read))[1]).toEqual({
      key: 'viewport.measureFailed',
      params: { reason: 'The worker died.' },
      tone: 'failed',
    });
    // A refusal of what every pair has is no missing quantity.
    expect((await measure([top, bottom], core({}).read))[0]?.params).toEqual({ reason: 'No distance.' });
  });

  it('measures between two parts where the view shows them, and says how', async () => {
    const gear: Picked = { part: 'gear', ref: { face: 'blank.end' } };
    const answers = { distance: { distance_mm: 10 }, gap: { distance_mm: 0 } };
    const modeled = core(answers);
    expect(texts(await measure([top, gear], modeled.read))).toEqual([['AsModeled', 'note'], ['Distance', '10.00 mm'], ['Touch', '0.00 mm']]);
    expect(modeled.asked[1]).toEqual({ part: 'plate', to_part: 'gear', what: 'distance', refs: [top.ref, gear.ref] });
    expect(modeled.asked.at(-1)).toEqual({ part: 'plate', to_part: 'gear', what: 'distance' });

    const stood = core({ ...answers, gap: { distance_mm: 0.3 } });
    const at = (pick: Picked, place: string): Picked => ({ ...pick, place });
    expect(texts(await measure([at(top, 'base'), at(gear, 'drive')], stood.read))).toEqual([['Distance', '10.00 mm'], ['Gap', '0.30 mm']]);
    expect(stood.asked.at(-1)).toEqual({ part: 'plate', place: 'base', to_part: 'gear', to_place: 'drive', what: 'distance' });

    // One of them has no place yet.
    const lines = await measure([at(top, 'base'), { ...gear, place: null, unplaced: true }], stood.read);
    expect(lines[0]).toEqual({ key: 'viewport.measureNoPlace', params: { part: 'Gear' }, tone: 'note' });
    expect(stood.asked.at(-1)).toEqual({ part: 'plate', place: 'base', to_part: 'gear', what: 'distance' });
    // Or neither has, also where the view shows places.
    const none = await measure([{ ...top, place: null, unplaced: true }, { ...gear, place: null, unplaced: true }], stood.read);
    expect(none.slice(0, 2).map((l) => [l.key, l.params.part])).toEqual([['viewport.measureNoPlace', 'Plate'], ['viewport.measureNoPlace', 'Gear']]);
  });

  it('tells two places of one part apart, and measures at one place by itself', async () => {
    const wheel = (place: string): Picked => ({ part: 'wheel', place, ref: { face: 'hub[c].wall' } });
    const { asked, read } = core({ axis_distance: { distance_mm: 430, along_mm: [430, 0, 0] }, distance: { distance_mm: 408 }, gap: { distance_mm: 340 } });
    const lines = await measure([wheel('wheel_fl'), wheel('wheel_rl')], read);
    expect(texts(lines).map(([key]) => key)).toEqual(['Centres', 'Along', 'Along', 'Along', 'Distance', 'Gap']);
    expect(asked[0]).toMatchObject({ part: 'wheel', place: 'wheel_fl', to_place: 'wheel_rl' });
    expect(asked[0]).not.toHaveProperty('to_part');
    asked.length = 0;
    await measure([wheel('wheel_fl'), wheel('wheel_fl')], read);
    expect(asked.map((a) => [a.place, a.to_place])).toEqual([['wheel_fl', undefined], ['wheel_fl', undefined], ['wheel_fl', undefined]]);
  });

  it('shows the values as they come in, and asks no more once nobody waits', async () => {
    const { asked, read } = core({ axis_distance: { distance_mm: 5, along_mm: [5, 0, 0] }, distance: { distance_mm: 1 } });
    const seen: number[] = [];
    await measure([top, bottom], read, (lines) => seen.push(lines.length) < 1);
    expect(seen).toEqual([4]);
    expect(asked.length).toBe(1);
  });

  it('asks nothing for a pick without a name, or without a pick', async () => {
    const never = () => Promise.reject(new Error('asked'));
    const unnamed: Line[] = [{ key: 'viewport.measureNoName', params: {}, tone: 'failed' }];
    expect(await measure([{ part: 'plate', ref: null }], never)).toEqual(unnamed);
    expect(await measure([top, { part: 'gear', ref: null }], never)).toEqual(unnamed);
    expect(await measure([], never)).toEqual([]);
  });

  it('says once when the core did not answer', async () => {
    expect(await measure([top], () => Promise.resolve(null))).toEqual([{ key: 'viewport.measureNoAnswer', params: {}, tone: 'failed' }]);
  });

  describe('on a cut', () => {
    const cut = { at_mm: [0, 0, 5] as [number, number, number], normal_unit: [0, 1, 0] as [number, number, number] };
    const floor: Picked = { part: 'plate', ref: { face: 'plate.start', cut } };
    const wall: Picked = { part: 'plate', ref: { face: 'bore.wall', cut } };

    /** The core above, with the tools it was asked with. */
    function tools(answers: Parameters<typeof core>[0]) {
      const { asked, read, whats } = core(answers);
      const used = new Set<string>();
      return { asked, whats, used, read: (input: unknown, tool: string) => (used.add(tool), read(input)) };
    }

    it('gives one line its length, or its diameter where the plane goes across a hole', async () => {
      const straight = tools({ length: { length_mm: 12 }, bbox: { bbox_mm: { size: [12, 0, 0] } } });
      expect(texts(await measure([floor], straight.read))).toEqual([['Length', '12.00 mm']]);
      expect([...straight.used]).toEqual(['measure_cut']);
      expect(straight.asked[0]).toEqual({ part: 'plate', what: 'length', refs: [{ face: 'plate.start', cut }] });
      const round = tools({ length: { length_mm: 13.7 }, radius: { radius_mm: 2.2 }, diameter: { diameter_mm: 4.4, depth_mm: 8 } });
      expect(texts(await measure([wall], round.read))).toEqual([['Length', '13.70 mm'], ['Diameter', '4.40 mm'], ['Depth', '8.00 mm']]);
    });

    it('gives a wall between two lines, and leaves out the gap between the whole parts', async () => {
      const { read, used, whats } = tools({ distance: { distance_mm: 2 }, angle: { angle_deg: 90 }, gap: { distance_mm: 0.1 } });
      const other: Picked = { part: 'lid', place: 'lid', ref: { face: 'lid.start', cut } };
      expect(texts(await measure([{ ...floor, place: 'plate' }, other], read))).toEqual([['Distance', '2.00 mm'], ['Angle', '90.00 deg']]);
      expect(whats()).toEqual(['axis_distance', 'distance', 'angle']);
      expect([...used]).toEqual(['measure_cut']);
    });

    it('takes a line of the cut together with a face', async () => {
      const { read, used } = tools({ distance: { distance_mm: 3 } });
      expect(texts(await measure([wall, bottom], read))).toEqual([['Distance', '3.00 mm']]);
      expect([...used]).toEqual(['measure_cut']);
      const faces = tools({ distance: { distance_mm: 3 } });
      await measure([top, bottom], faces.read);
      expect([...faces.used]).toEqual(['measure']);
    });
  });
});
