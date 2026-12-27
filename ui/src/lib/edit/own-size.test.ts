import { afterEach, describe, expect, it } from 'vitest';
import type { FeatureView, ModelSize, ParameterView } from '../core/types';
import { setLocale } from '../i18n/index.svelte';
import { draggable, draggedTo, isNumber, ownSize, ownSizeText, sizeCall, startText, type OwnSize } from './own-size';

const feature = (id: string, inputs: FeatureView['inputs']) => ({ id, inputs }) as unknown as FeatureView;
const FEATURES = [
  feature('outline', { entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: { expr: 'base_t * 10' } } }] }),
  feature('base', { distance_mm: { expr: 'base_t' } }),
  feature('bore', { diameter_mm: 3 }),
  feature('lean', { angle_deg: 30 }),
];
const parameter = (name: string, expression: string, value: string | null = expression): ParameterView => ({ name, expression, value, error: value === null ? 'no' : null, used_by: [] as never });
const PARAMETERS = [parameter('base_t', '4 mm', '4.00 mm')];

const size = (over: Partial<ModelSize>): ModelSize => ({ feature: 'base', name: 'distance_mm', value: 4, unit: 'mm', faces: ['base.end'], field: 'distance_mm', moves: 1, ...over });
const own = (over: Partial<ModelSize> = {}, parameters = PARAMETERS): OwnSize => ownSize('plate', size(over), FEATURES, parameters)!;
const BORE: Partial<ModelSize> = { feature: 'bore', name: 'diameter_mm', field: 'diameter_mm', value: 3, moves: null };
const LENGTH: Partial<ModelSize> = { feature: 'outline', name: 'r.length_mm', field: 'entities[r].rect.length_mm', value: 60, moves: 0.5 };
const WIDTH: Partial<ModelSize> = { feature: 'outline', name: 'r.width_mm', field: 'entities[r].rect.width_mm', value: 40, moves: 0.5 };
const call = (of: OwnSize, text: string, here = false) => sizeCall(of, text, here, FEATURES, PARAMETERS);

afterEach(() => setLocale('en'));

describe('ownSize', () => {
  it('knows the parameter that is all a field says, and what holds the rest', () => {
    expect(own().parameter?.name).toBe('base_t');
    expect(own(BORE)).toMatchObject({ held: 3, parameter: null });
    expect(own(LENGTH)).toMatchObject({ held: 60, parameter: null });
    // A sum of a parameter is no parameter.
    expect(own(WIDTH)).toMatchObject({ held: { expr: 'base_t * 10' }, parameter: null });
  });

  it('has no field for a size the app works out, and none at all for one that is gone', () => {
    expect(own({ ...BORE, name: 'hole_diameter', field: null })).toMatchObject({ held: null, parameter: null });
    expect(ownSize('plate', size({ feature: 'gone' }), FEATURES, PARAMETERS)).toBeNull();
    expect(ownSize('plate', size({ field: 'taper_deg' }), FEATURES, PARAMETERS)).toBeNull();
  });
});

describe('ownSizeText', () => {
  it('writes a number as a drawing does, and names its parameter', () => {
    expect(ownSizeText(own(), 4)).toBe('base_t = 4.00 mm');
    expect(ownSizeText(own(BORE), 3)).toBe('Ø 3.00 mm');
    expect(ownSizeText(own({ ...BORE, name: 'radius_mm' }), 5)).toBe('R 5.00 mm');
    expect(ownSizeText(own({ ...LENGTH, name: 'r.corner_radius_mm' }), 5)).toBe('R 5.00 mm');
    expect(ownSizeText(own({ ...LENGTH, name: 'c.d_mm' }), 12.5)).toBe('Ø 12.50 mm');
    expect(ownSizeText(own({ feature: 'lean', name: 'angle_deg', field: 'angle_deg', unit: 'deg' }), 30)).toBe('30°');
    setLocale('de');
    expect(ownSizeText(own(BORE), 3)).toBe('Ø 3,00 mm');
  });
});

describe('the field', () => {
  it('starts with the number, or with the expression as written', () => {
    expect(startText(own(), false)).toBe('4');
    expect(startText(own(BORE), false)).toBe('3');
    expect(startText(own(WIDTH), false)).toBe('base_t * 10');
    // A parameter worked out from others shows how; alone, the feature takes the number it has now.
    const worked = own({}, [parameter('base_t', 'wall * 2', '4.00 mm')]);
    expect(startText(worked, false)).toBe('wall * 2');
    expect(startText({ ...worked, value: 4.123456789 }, true)).toBe('4.123457');
  });

  it('knows a number from an expression', () => {
    for (const text of ['7', ' 7.5 ', '7,5', '.5', '-3']) expect(isNumber(text), text).toBe(true);
    for (const text of ['', '7 mm', 'base_t', '7 + 1', '7.5.1']) expect(isNumber(text), text).toBe(false);
  });
});

describe('sizeCall', () => {
  it('goes to the parameter, and with `here` to the feature alone', () => {
    expect(call(own(), '7')).toMatchObject({ tool: 'set_parameter', input: { name: 'base_t', value: '7 mm' }, label: 'Set base_t = 7 mm' });
    expect(call(own(), '7', true)).toMatchObject({ tool: 'set_feature', input: { part: 'plate', id: 'base', set: { distance_mm: 7 } } });
  });

  it('sends what the form of the feature sends', () => {
    expect(call(own(BORE), '4')).toMatchObject({ tool: 'set_feature', input: { part: 'plate', id: 'bore', set: { diameter_mm: 4 } } });
    // With the unit the field shows beside the number, it is that number too.
    expect(call(own(BORE), '4 mm')).toMatchObject({ input: { set: { diameter_mm: 4 } } });
    expect(call(own(BORE), 'base_t - 1 mm')).toMatchObject({ input: { set: { diameter_mm: { expr: 'base_t - 1 mm' } } } });
  });

  it('keeps the rest of the sketch a shape stands in', () => {
    expect(call(own(LENGTH), '70')?.input).toHaveProperty('set', {
      entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 70, width_mm: { expr: 'base_t * 10' } } }],
    });
  });

  it('is none for a size the app works out', () => {
    expect(call(own({ ...BORE, field: null }), '4')).toBeNull();
  });
});

describe('a drag', () => {
  it('changes a plain number, or a parameter that is one', () => {
    expect(draggable(own())).toBe(true);
    expect(draggable(own(LENGTH))).toBe(true);
    expect(draggable(own(BORE))).toBe(false);
    expect(draggable(own(WIDTH))).toBe(false);
    expect(draggable(own({}, [parameter('base_t', 'wall * 2', '4.00 mm')]))).toBe(false);
  });

  it('goes in steps of half a millimetre, stops above zero, and leaves the value alone until the first step', () => {
    const [plate, cut, side] = [{ value: 4.2, moves: 1 }, { value: 4.2, moves: -1 }, { value: 60, moves: 0.5 }];
    expect(draggedTo(plate, 0.2)).toBe(4.2);
    expect(draggedTo(plate, 0.4)).toBe(4.5);
    expect(draggedTo(plate, 3)).toBe(7);
    expect(draggedTo(plate, -50)).toBe(0.5);
    expect(draggedTo(cut, -1)).toBe(5);
    // The floor of an engraving, 0.4 mm deep: dragged towards the face it gets no deeper.
    const shallow = { value: 0.4, moves: -1 };
    expect(draggedTo(shallow, 0.3)).toBe(0.4);
    expect(draggedTo(shallow, -0.3)).toBe(0.5);
    // One side of a shape that grows round its middle takes half of what it grows.
    expect(draggedTo(side, 5)).toBe(70);
  });
});
