import { describe, expect, it } from 'vitest';
import type { InputValue } from '../core/types';
import { Coalescer } from './coalesce';
import { fieldText, fieldValue, inputAt, isScalar, propertyRows, setAt, setRow, withTilt } from './fields';
import { expressionAt, literal, sliderRange } from './slider';

describe('slider', () => {
  it('reads a plain number with its unit, and nothing else', () => {
    expect(literal('4 mm')).toEqual({ value: 4, unit: 'mm' });
    expect(literal(' -2.5mm ')).toEqual({ value: -2.5, unit: 'mm' });
    expect(literal('90 deg')).toEqual({ value: 90, unit: 'deg' });
    expect(literal('3')).toEqual({ value: 3, unit: '' });
    expect(literal('base_t * 12')).toBeNull();
    expect(literal('4 mm + 1 mm')).toBeNull();
    expect(literal('')).toBeNull();
  });

  it('spans zero to twice the value on a round step', () => {
    expect(sliderRange(4, 'mm')).toEqual({ min: 0, max: 8, step: 0.1 });
    expect(sliderRange(6, 'mm')).toEqual({ min: 0, max: 12, step: 0.1 });
    expect(sliderRange(90, 'deg')).toEqual({ min: 0, max: 180, step: 2 });
    expect(sliderRange(-3, 'mm')).toEqual({ min: -6, max: 0, step: 0.05 });
    expect(sliderRange(0, 'mm')).toEqual({ min: -10, max: 10, step: 0.5 });
    // A count moves in whole steps; a plain fraction does not.
    expect(sliderRange(3, '')).toEqual({ min: 0, max: 6, step: 1 });
    expect(sliderRange(0, '')).toEqual({ min: -10, max: 10, step: 1 });
    expect(sliderRange(120, '')).toEqual({ min: 0, max: 240, step: 2 });
    expect(sliderRange(0.5, '')).toEqual({ min: 0, max: 1, step: 0.01 });
    expect(sliderRange(3, 'mm')).toEqual({ min: 0, max: 6, step: 0.05 });
    const odd = sliderRange(3.3, 'mm');
    expect(odd.max).toBeGreaterThanOrEqual(6.6);
    expect(odd.min).toBe(0);
  });

  it('has the value itself on a step, unless that takes too fine a one', () => {
    expect(sliderRange(60, 'mm')).toEqual({ min: 0, max: 120, step: 1 });
    expect(sliderRange(48, 'mm')).toEqual({ min: 0, max: 96, step: 1 });
    expect(sliderRange(75, 'mm')).toEqual({ min: 0, max: 150, step: 1 });
    expect(sliderRange(62.5, 'mm')).toEqual({ min: 0, max: 125, step: 0.5 });
    expect(sliderRange(4.44, 'mm').step).toBe(0.02);
    expect(sliderRange(37.137, 'mm')).toEqual({ min: 0, max: 75, step: 1 });
    for (const value of [0.4, 1.6, 3.2, 5, 7, 16, 19, 28, 100, 125, 180, 256, 1000]) {
      const { min, max, step } = sliderRange(value, 'mm');
      expect(Math.abs(value / step - Math.round(value / step)), String(value)).toBeLessThan(1e-6);
      expect((max - min) / step, String(value)).toBeLessThanOrEqual(1200);
    }
  });

  it('writes a position with as many decimals as the step', () => {
    expect(expressionAt(4.6000000001, 'mm', 0.2)).toBe('4.6 mm');
    expect(expressionAt(7, 'mm', 0.5)).toBe('7 mm');
    expect(expressionAt(0.15, 'mm', 0.05)).toBe('0.15 mm');
    expect(expressionAt(3, '', 1)).toBe('3');
  });
});

describe('fields', () => {
  it('shows numbers, words and expressions as text', () => {
    expect(fieldText(6)).toBe('6');
    expect(fieldText('cut')).toBe('cut');
    expect(fieldText({ expr: 'base_t' })).toBe('base_t');
    expect(isScalar({ expr: 'base_t' })).toBe(true);
    expect(isScalar({ plane: 'XY' })).toBe(false);
    expect(isScalar([1, 2])).toBe(false);
  });

  it('sends a quantity as a number or an expression, and a word as typed', () => {
    expect(fieldValue('distance_mm', ' 3.5 ')).toBe(3.5);
    expect(fieldValue('distance_mm', '.5')).toBe(0.5);
    expect(fieldValue('distance_mm', '+2,5')).toBe(2.5);
    expect(fieldValue('distance_mm', 'base_t / 2')).toEqual({ expr: 'base_t / 2' });
    expect(fieldValue('angle_deg', '90')).toBe(90);
    expect(fieldValue('count', 'n', ['n'])).toEqual({ expr: 'n' });
    expect(fieldValue('count', 'n + 1')).toEqual({ expr: 'n + 1' });
    // A word that names no parameter is the tool's to read, such as a through hole.
    expect(fieldValue('depth_mm', 'through', ['base_t'])).toBe('through');
    expect(fieldValue('depth_mm', 'base_t', ['base_t'])).toEqual({ expr: 'base_t' });
    expect(fieldValue('operation', ' cut ')).toBe('cut');
  });
});

describe('property rows', () => {
  it('give each field of a group its own row, and send the whole group back', () => {
    const inputs = {
      id: 'ring',
      features: ['lightening'],
      polar: { axis: { axis: 'Z' }, count: 6, angle_deg: 360 },
      depth_mm: { expr: 'base_t' },
    };
    const rows = propertyRows(inputs);
    expect(rows.map((r) => r.path)).toEqual(['features', 'polar.axis', 'polar.count', 'polar.angle_deg', 'depth_mm']);
    const count = rows.find((r) => r.path === 'polar.count');
    if (!count) throw new Error('no count row');
    expect(isScalar(count.value)).toBe(true);
    expect(setAt(inputs, count.path, 8)).toEqual({ polar: { axis: { axis: 'Z' }, count: 8, angle_deg: 360 } });
    expect(setAt(inputs, 'depth_mm', 3)).toEqual({ depth_mm: 3 });
  });

  it('a tilted plane shows its tilt in rows of its own (F-101)', () => {
    const inputs: Record<string, InputValue> = {
      id: 'section',
      on: { plane: 'XY', offset_mm: 20, tilt: { about: 'Y', angle_deg: { expr: 'bend' }, hinge_mm: 40 } },
      entities: [],
    };
    const rows = propertyRows(inputs);
    expect(rows.map((row) => row.path)).toEqual(['on.plane', 'on.offset_mm', 'on.tilt.about', 'on.tilt.angle_deg', 'on.tilt.hinge_mm', 'entities']);
    expect(withTilt(rows, inputs)).toEqual(rows);
    const angle = rows[3]!;
    expect(setRow(inputs, angle, fieldValue(angle.key!, '45'))).toEqual({ on: { plane: 'XY', offset_mm: 20, tilt: { about: 'Y', angle_deg: 45, hinge_mm: 40 } } });
  });

  it('a flat base plane has a row for its first tilt, and a face has none', () => {
    const flat: Record<string, InputValue> = { id: 'section', on: { plane: 'YZ', offset_mm: 20 }, entities: [] };
    const rows = withTilt(propertyRows(flat), flat);
    expect(rows.map((row) => row.path)).toEqual(['on.plane', 'on.offset_mm', 'on.tilt.angle_deg', 'entities']);
    expect(setRow(flat, rows[2]!, 30)).toEqual({ on: { plane: 'YZ', offset_mm: 20, tilt: { about: 'Y', angle_deg: 30 } } });
    // The tilt has no hinge yet, so it runs through the origin, and a row moves it from there.
    const leaning = { ...flat, ...setRow(flat, rows[2]!, 30) };
    const tilted = withTilt(propertyRows(leaning), leaning);
    expect(tilted.map((row) => row.path)).toEqual(['on.plane', 'on.offset_mm', 'on.tilt.about', 'on.tilt.angle_deg', 'on.tilt.hinge_mm', 'entities']);
    expect(tilted[4]!.value).toBe(0);
    expect(setRow(leaning, tilted[4]!, 12)).toEqual({ on: { plane: 'YZ', offset_mm: 20, tilt: { about: 'Y', angle_deg: 30, hinge_mm: 12 } } });
    // Every other row sends what it did.
    expect(setRow(flat, rows[1]!, 5)).toEqual({ on: { plane: 'YZ', offset_mm: 5 } });
    const onFace: Record<string, InputValue> = { id: 'section', on: { face: 'body.end' }, entities: [] };
    expect(withTilt(propertyRows(onFace), onFace)).toEqual(propertyRows(onFace));
  });

  it('a number inside a list is read by its path, and sends its whole list back', () => {
    const inputs: Record<string, InputValue> = {
      id: 'outline',
      on: { plane: 'XY', offset_mm: 2 },
      entities: [
        { id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: { expr: 'w' } } },
        { id: 'c', circle: { centre_mm: [5, 0], d_mm: 8 } },
      ],
    };
    expect(inputAt(inputs, 'entities[r].rect.length_mm')).toBe(60);
    expect(inputAt(inputs, 'entities[r].rect.width_mm')).toEqual({ expr: 'w' });
    expect(inputAt(inputs, 'entities[1].circle.centre_mm[0]')).toBe(5);
    expect(inputAt(inputs, 'on.offset_mm')).toBe(2);
    expect(inputAt(inputs, 'entities[gone].circle.d_mm')).toBeUndefined();
    expect(setAt(inputs, 'entities[c].circle.d_mm', 9)).toEqual({
      entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: { expr: 'w' } } }, { id: 'c', circle: { centre_mm: [5, 0], d_mm: 9 } }],
    });
    expect(setAt(inputs, 'on.offset_mm', { expr: 'gap' })).toEqual({ on: { plane: 'XY', offset_mm: { expr: 'gap' } } });
    // The inputs in view stay as the core sent them.
    expect(inputAt(inputs, 'entities[c].circle.d_mm')).toBe(8);
  });
});

describe('coalescer', () => {
  it('sends the newest value once the one on its way has answered', async () => {
    const sent: number[] = [];
    const answers: (() => void)[] = [];
    const live = new Coalescer<number>((value) => {
      sent.push(value);
      return new Promise((resolve) => answers.push(resolve));
    });
    live.push(1);
    live.push(2);
    live.push(3);
    expect(sent).toEqual([1]);
    answers.shift()?.();
    await Promise.resolve();
    await Promise.resolve();
    expect(sent).toEqual([1, 3]);
    const settled = live.settled();
    answers.shift()?.();
    await settled;
    expect(sent).toEqual([1, 3]);
  });

  it('drops the value that waits, and goes on after a failure', async () => {
    const sent: number[] = [];
    let fail = true;
    const live = new Coalescer<number>(async (value) => {
      sent.push(value);
      if (fail) {
        fail = false;
        throw new Error('the core is gone');
      }
    });
    live.push(1);
    live.push(2);
    await live.settled();
    expect(sent).toEqual([1, 2]);
    live.push(3);
    live.push(4);
    live.drop();
    await live.settled();
    expect(sent).toEqual([1, 2, 3]);
  });
});
