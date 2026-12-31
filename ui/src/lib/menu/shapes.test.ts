import { describe, expect, it } from 'vitest';
import plateByHand from '../../../tests/plate-by-hand.json';
import tools from '../core/mock-tools.json';
import type { EditCall, FeatureView, MenuTool, PartView } from '../core/types';
import { holds } from './schema';
import { freeName, newPart, nextSteps, partCalled, partId, shapeCalls, SHAPES, startShape, type ShapeTarget, type ShapeValues } from './shapes';

const PART: ShapeTarget = { part: 'plate', body: null, face: null };
const ON_FACE: ShapeTarget = { part: 'plate', body: 'main', face: { face: 'body_1.end' } };

const made = (...ids: string[]) => ids.map((id) => ({ id }) as FeatureView);

function calls(typed: Partial<ShapeValues>, target: ShapeTarget = PART, features: FeatureView[] = [], parameters: string[] = []): EditCall[] | null {
  return shapeCalls(startShape(typed, target, features, (shape) => shape), target, parameters);
}

/** The one entity of the calls' sketch, without its id. */
function shape(typed: Partial<ShapeValues>, parameters: string[] = []): unknown {
  const sketch = calls({ then: 'sketch', ...typed }, PART, [], parameters)?.[0]?.input as { entities: Record<string, unknown>[] } | undefined;
  const { id, ...entity } = sketch?.entities[0] ?? {};
  return id === 'outline' ? entity : undefined;
}

describe('the shape form', () => {
  it('makes the calls of the plate made by hand, which the assistant makes too (F-902, AC-23)', () => {
    const [, body, , pocket] = plateByHand.steps;
    expect(
      calls({ shape: 'rounded', length_mm: '60', width_mm: '40', corner_radius_mm: '4', distance_mm: '5', intent: 'The plate' }),
    ).toEqual(body);
    expect(
      calls(
        { shape: 'rounded', length_mm: '24', width_mm: '16', corner_radius_mm: '2', then: 'cut', distance_mm: '2', intent: 'Room for the label' },
        ON_FACE,
        made('body_1_sketch', 'body_1', 'hole_1'),
      ),
    ).toEqual(pocket);
  });

  it('describes each shape as add_sketch takes it, by the sizes the user typed (ACW-93)', () => {
    const centre_mm = [0, 0];
    expect(shape({ length_mm: '60', width_mm: 'w / 2' }, ['w'])).toEqual({ rect: { centre_mm, length_mm: 60, width_mm: { expr: 'w / 2' } } });
    expect(shape({ shape: 'rounded', length_mm: '60', width_mm: '40', corner_radius_mm: '4', angle_deg: '30' })).toEqual({
      rect: { centre_mm, length_mm: 60, width_mm: 40, corner_radius_mm: 4, angle_deg: 30 },
    });
    // A circle has no turn, also when one was typed for the shape before.
    expect(shape({ shape: 'circle', d_mm: '8,5', centre_mm: ['10', '-5'], angle_deg: '30' })).toEqual({ circle: { centre_mm: [10, -5], d_mm: 8.5 } });
    expect(shape({ shape: 'slot', between_centres_mm: '10', width_mm: '4.5' })).toEqual({ slot: { centre_mm, between_centres_mm: 10, width_mm: 4.5 } });
    // From point to point, a slot has no centre, length or turn, also when they were typed before.
    const arm: Partial<ShapeValues> = { shape: 'slot', run: 'between', from_mm: ['0', '25'], to_mm: ['reach', '0'], width_mm: '6' };
    expect(shape({ ...arm, between_centres_mm: '10', centre_mm: ['5', '5'], angle_deg: '30' }, ['reach'])).toEqual({
      slot: { from_mm: [0, 25], to_mm: [{ expr: 'reach' }, 0], width_mm: 6 },
    });
    expect(shape({ ...arm, run: 'around', between_centres_mm: '10' })).toEqual({ slot: { centre_mm, between_centres_mm: 10, width_mm: 6 } });
    expect(shape({ shape: 'polygon', sides: '6', polygon_mm: '5.5' })).toEqual({ polygon: { centre_mm, sides: 6, across_flats_mm: 5.5 } });
    expect(shape({ shape: 'polygon', sides: '6', polygon_mm: '5.5', across: 'across_corners_mm' })).toEqual({
      polygon: { centre_mm, sides: 6, across_corners_mm: 5.5 },
    });
    // A wing goes by the number of its profile, which stays as it is typed, and stands at its nose (F-101).
    const wing: Partial<ShapeValues> = { shape: 'wing', naca: ' 0012 ', chord_mm: '45', centre_mm: ['5', '5'] };
    expect(shape(wing)).toEqual({ wing: { naca: '0012', leading_edge_mm: centre_mm, chord_mm: 45 } });
    expect(shape({ ...wing, angle_deg: '-8', flipped: true, trailing_edge_mm: 'w', leading_edge_mm: ['1', '2'] }, ['w'])).toEqual({
      wing: { naca: '0012', leading_edge_mm: [1, 2], chord_mm: 45, angle_deg: -8, flipped: true, trailing_edge_mm: { expr: 'w' } },
    });
  });

  it('tilts a base plane about one of its own axes (F-101)', () => {
    const on = (typed: Partial<ShapeValues>, target = PART) => (calls({ shape: 'circle', d_mm: '8', then: 'sketch', ...typed }, target, [], ['bend'])?.[0]?.input as { on: unknown }).on;
    expect(on({ on: 'XY', tilt_deg: '30' })).toEqual({ plane: 'XY', tilt: { about: 'X', angle_deg: 30 } });
    expect(on({ on: 'XY', about: 'Y', offset_mm: '20', tilt_deg: 'bend / 2', hinge_mm: '40' })).toEqual({
      plane: 'XY',
      offset_mm: 20,
      tilt: { about: 'Y', angle_deg: { expr: 'bend / 2' }, hinge_mm: 40 },
    });
    // An axis of the plane chosen before that does not lie in this one gives way to one that does.
    expect(on({ on: 'YZ', about: 'X', tilt_deg: '5' })).toEqual({ plane: 'YZ', tilt: { about: 'Y', angle_deg: 5 } });
    expect(on({ on: 'XZ', about: 'X', tilt_deg: '5' })).toEqual({ plane: 'XZ', tilt: { about: 'X', angle_deg: 5 } });
    // Without an angle nothing is tilted, and a face never is.
    expect(on({ on: 'XY', about: 'Y', hinge_mm: '40' })).toEqual({ plane: 'XY' });
    expect(on({ tilt_deg: '30' }, ON_FACE)).toEqual({ face: 'body_1.end' });
  });

  it('sends nothing while a size, the centre, the distance, the name or the reason is missing', () => {
    const whole: Partial<ShapeValues> = { length_mm: '60', width_mm: '40', distance_mm: '5' };
    expect(calls(whole)).toHaveLength(2);
    for (const missing of [{ width_mm: '' }, { centre_mm: ['0', ' '] }, { distance_mm: '' }, { id: ' ' }, { intent: '' }] as Partial<ShapeValues>[]) {
      expect(calls({ ...whole, ...missing }), JSON.stringify(missing)).toBeNull();
    }
    for (const one of SHAPES) expect(calls({ shape: one, distance_mm: '5' }), one).toBeNull();
    const arm: Partial<ShapeValues> = { shape: 'slot', run: 'between', width_mm: '6', distance_mm: '5' };
    expect(calls({ ...arm, from_mm: ['0', '0'], to_mm: ['9', '0'] })).toHaveLength(2);
    expect(calls({ ...arm, from_mm: ['0', '0'] })).toBeNull();
    expect(calls({ ...arm, from_mm: ['0', '0'], to_mm: ['9', ''] })).toBeNull();
    // On a face, one has to be picked.
    expect(calls(whole, { ...ON_FACE, face: null })).toBeNull();
    expect(calls({ ...whole, on: 'XY' }, { ...ON_FACE, face: null })).toHaveLength(2);
  });

  it('extrudes out of a face, cuts into it, and runs either way from a base plane', () => {
    const size: Partial<ShapeValues> = { shape: 'circle', d_mm: '8', distance_mm: '5' };
    const extrude = (typed: Partial<ShapeValues>, target: ShapeTarget) => calls({ ...size, ...typed }, target)?.[1]?.input;
    expect(extrude({}, ON_FACE)).toMatchObject({ operation: 'add', distance_mm: 5, id: 'boss_1', profile: 'boss_1_sketch' });
    expect(extrude({}, ON_FACE)).not.toHaveProperty('direction');
    expect(extrude({ then: 'cut' }, ON_FACE)).toMatchObject({ operation: 'cut', direction: 'reverse', id: 'pocket_1' });
    // The distance typed before is not sent for a cut through the body.
    expect(extrude({ then: 'cut', through: true }, ON_FACE)).toMatchObject({ operation: 'cut', distance_mm: 'through' });
    // Through is a cut's: an extrusion has its height.
    expect(extrude({ then: 'extrude', through: true }, ON_FACE)).toMatchObject({ distance_mm: 5 });
    expect(extrude({ on: 'XZ', direction: 'symmetric' }, ON_FACE)).toMatchObject({ direction: 'symmetric' });
    // A direction chosen for a base plane is not the face's.
    expect(extrude({ then: 'cut', direction: 'symmetric' }, ON_FACE)).toMatchObject({ direction: 'reverse' });
    expect(calls({ ...size, on: 'YZ', offset_mm: '-3' }, ON_FACE)?.[0]?.input).toMatchObject({ on: { plane: 'YZ', offset_mm: -3 } });
  });

  it('names another body than the main one in both calls', () => {
    const typed: Partial<ShapeValues> = { shape: 'circle', d_mm: '8', distance_mm: '5' };
    const bodies = (target: ShapeTarget) => calls(typed, target)?.map(({ input }) => (input as { body?: string }).body);
    expect(bodies({ ...ON_FACE, body: 'lid' })).toEqual(['lid', 'lid']);
    expect(bodies(ON_FACE)).toEqual([undefined, undefined]);
    expect(bodies(PART)).toEqual([undefined, undefined]);
  });

  it('has nothing to cut in a part without a body, whatever was chosen for another part', () => {
    expect(nextSteps(null)).toEqual(['extrude', 'sketch']);
    expect(calls({ then: 'cut', shape: 'circle', d_mm: '8', distance_mm: '5' })?.[1]?.input).toMatchObject({ operation: 'new', id: 'body_1' });
  });

  it('gives what it makes a name that is free with its sketch', () => {
    expect(freeName('extrude', null, [])).toBe('body_1');
    expect(freeName('extrude', 'main', made('boss_1', 'boss_2_sketch'))).toBe('boss_3');
    expect(freeName('cut', 'main', made('boss_1'))).toBe('pocket_1');
    expect(freeName('sketch', 'main', made('sketch_1'))).toBe('sketch_2');
  });

  it('sends calls the schemas take, for every shape', () => {
    const sizes: Partial<ShapeValues> = { length_mm: '60', width_mm: '4', corner_radius_mm: '1', d_mm: '8', between_centres_mm: '10', sides: '6', polygon_mm: 'w', from_mm: ['0', '25'], to_mm: ['w', '0'], naca: '6412', chord_mm: '45', flipped: true, trailing_edge_mm: '1', tilt_deg: '10', hinge_mm: 'w' };
    for (const target of [PART, ON_FACE]) {
      for (const then of nextSteps(target.body)) {
        for (const [one, run] of [...SHAPES.map((one) => [one, 'around'] as const), ['slot', 'between'] as const]) {
          const sent = calls({ ...sizes, shape: one, run, then, distance_mm: '5', through: true, angle_deg: '15', intent: 'A test' }, target, [], ['w']);
          for (const { tool, input } of sent ?? []) {
            const { input: schema } = (tools as unknown as MenuTool[]).find(({ name }) => name === tool)!;
            expect(holds(schema, input), `${one}, ${run}, ${then}: ${JSON.stringify(input)}`).toBe(true);
          }
          expect(sent).toHaveLength(then === 'sketch' ? 1 : 2);
        }
      }
    }
  });
});

describe("a new part's id", () => {
  it('is the name in the letters an id takes (Appendix B, 1)', () => {
    expect(partId('plate')).toBe('plate');
    expect(partId('  Front wing ')).toBe('front_wing');
    expect(partId('Räder & Flügel (50%)')).toBe('raeder_fluegel_50');
    expect(partId('Café-Größe')).toBe('cafe_groesse');
    expect(partId('3D holder')).toBe('part_3d_holder');
    expect(partId('__a__b__')).toBe('a_b');
    expect(partId(' ?! ')).toBe('');
  });

  it('is free, and the name goes along where the id does not read so (D-03)', () => {
    const parts = [{ id: 'lid' }, { id: 'lid_2' }, { id: 'part' }] as unknown as PartView[];
    expect(newPart('Front wing', parts)).toEqual({ part: 'front_wing' });
    expect(newPart('front_wing', parts)).toEqual({ part: 'front_wing' });
    expect(newPart('  Räder &  Flügel ', parts)).toEqual({ part: 'raeder_fluegel', name: 'Räder & Flügel' });
    expect(newPart('Lid', parts)).toEqual({ part: 'lid_3', name: 'Lid' });
    // A name without a letter an id takes, and a long one.
    expect(newPart('Крышка', parts)).toEqual({ part: 'part_2', name: 'Крышка' });
    expect(newPart('Holder '.repeat(9), parts).part).toBe('holder_holder_holder_holder_holder_holder_holder_holder');
    expect(newPart('  ', parts)).toEqual({ part: '' });
  });

  it('has a number behind a name of the app that another part has (D-03)', () => {
    const called = (...parts: [string, string][]) => partCalled('Reference', parts.map(([id, name]) => ({ id, name })) as unknown as PartView[]);
    const makes = (part: string, name?: string) => ({ part, made: { tool: 'create_part', input: name === undefined ? { part } : { part, name } } });
    expect(called()).toEqual({ called: 'Reference', ...makes('reference') });
    expect(called(['reference', 'Reference'])).toEqual({ called: 'Reference 2', ...makes('reference_2') });
    expect(called(['reference', 'Reference'], ['reference_2', 'Reference 2'])).toEqual({ called: 'Reference 3', ...makes('reference_3') });
    // A part that was renamed keeps its id and frees its name.
    expect(called(['reference', 'Motor'])).toEqual({ called: 'Reference', ...makes('reference_2', 'Reference') });
    expect(called(['wheel', 'reference'])).toEqual({ called: 'Reference 2', ...makes('reference_2') });
  });
});
