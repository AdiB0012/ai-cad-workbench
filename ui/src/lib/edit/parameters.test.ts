import { describe, expect, it } from 'vitest';
import type { Size } from '../core/types';
import { t } from '../i18n/index.svelte';
import { nameProblem, sizeLabel, suggestName, typedValue, usersOf } from './parameters';

// Named sizes (F-102, F-107): the names the window proposes and refuses.

const size = (field: string, more: Partial<Size> = {}): Size => ({ field, value: '60 mm', axis: null, centred: false, places: 1, ...more });

describe('a name for a parameter', () => {
  it('is lower case letters, digits and _, and not taken', () => {
    expect(nameProblem('plate_length', [])).toBeNull();
    expect(nameProblem('plate_2', ['plate'])).toBeNull();
    for (const name of ['', 'Plate', '2nd', 'plate length', '_plate', 'länge', 'a'.repeat(65)]) {
      expect(nameProblem(name, []), name).toBe('parameter.badName');
    }
    expect(nameProblem('length', ['length'])).toBe('parameter.nameTaken');
  });

  it('is proposed from the part, the feature and the field', () => {
    const sketch = { id: 'outline', kind: 'sketch' };
    const holes = { id: 'holes', kind: 'hole' };
    const x = { axis: 'x', centred: true } as const;
    const y = { axis: 'y', centred: true } as const;
    expect(suggestName('plate', sketch, size('entities[r].line.from_mm[0]', x), [])).toBe('plate_length');
    expect(suggestName('plate', sketch, size('entities[r].line.from_mm[1]', y), [])).toBe('plate_width');
    // Where something stands is no length of the part.
    expect(suggestName('plate', sketch, size('entities[c].circle.centre_mm[0]', { axis: 'x' }), [])).toBe('outline_x');
    // Two slots of a sketch, and the shapes' own sizes (ACW-93).
    expect(suggestName('plate', sketch, size('entities[l].slot.centre_mm[0]', x), [])).toBe('outline_spacing_x');
    expect(suggestName('plate', sketch, size('entities[l].slot.from_mm[1]', y), [])).toBe('outline_spacing_y');
    expect(suggestName('plate', sketch, size('entities[l].slot.to_mm[0]', { axis: 'x' }), [])).toBe('outline_x');
    expect(suggestName('plate', sketch, size('entities[p].rect.corner_radius_mm'), [])).toBe('outline_corner_radius');
    expect(suggestName('plate', sketch, size('entities[n].polygon.sides'), [])).toBe('outline_sides');
    expect(suggestName('plate', sketch, size('entities[w].wing.chord_mm'), [])).toBe('outline_chord');
    expect(suggestName('plate', sketch, size('on.tilt.angle_deg'), [])).toBe('outline_tilt');
    expect(suggestName('plate', sketch, size('on.tilt.hinge_mm'), [])).toBe('outline_hinge');
    expect(suggestName('plate', sketch, size('entities[w].wing.leading_edge_mm[1]', y), [])).toBe('outline_spacing_y');
    expect(suggestName('plate', holes, size('at[a].at_mm[0]', x), [])).toBe('holes_spacing_x');
    expect(suggestName('plate', holes, size('at[a].at_mm[1]', { axis: 'y' }), [])).toBe('holes_y');
    expect(suggestName('plate', holes, size('diameter_mm'), [])).toBe('holes_diameter');
    expect(suggestName('plate', sketch, size('entities[c].circle.d_mm'), [])).toBe('outline_diameter');
    expect(suggestName('plate', { id: 'base', kind: 'extrude' }, size('distance_mm'), [])).toBe('base_height');
    expect(suggestName('plate', { id: 'row', kind: 'pattern' }, size('linear.count'), [])).toBe('row_count');
  });

  it('is proposed with a number when it is taken, and never too long', () => {
    const height = size('distance_mm');
    expect(suggestName('plate', { id: 'base', kind: 'extrude' }, height, ['base_height'])).toBe('base_height_2');
    expect(suggestName('plate', { id: 'base', kind: 'extrude' }, height, ['base_height', 'base_height_2'])).toBe('base_height_3');
    const long = suggestName('plate', { id: 'b'.repeat(64), kind: 'extrude' }, height, ['b'.repeat(60)]);
    expect(nameProblem(long, ['b'.repeat(60)])).toBeNull();
  });
});

it('a size is named by its axis, its entry or its field', () => {
  expect(sizeLabel(size('entities[r].line.from_mm[0]', { axis: 'x', centred: true }), t)).toBe('Span along X');
  expect(sizeLabel(size('at[h1].at_mm[1]', { axis: 'y' }), t)).toBe('Position along Y');
  expect(sizeLabel(size('entities[c].circle.d_mm'), t)).toBe('C: Diameter');
  expect(sizeLabel(size('distance_mm'), t)).toBe('Distance');
  expect(sizeLabel(size('linear.count'), t)).toBe('Count');
});

it('the users of a parameter stand with the features first', () => {
  expect(usersOf({ features: ['plate/base'], parameters: ['half'], elements: ['axle'], interfaces: ['deck_mount'], places: ['wheel_fl'], joints: ['steer'], rules: ['width'], slots: ['motor'] })).toEqual([
    'Plate · Base',
    'half',
    'axle',
    'deck_mount',
    'wheel_fl',
    'steer',
    'width',
    'motor',
  ]);
});

describe('a value typed for a parameter', () => {
  it('takes the unit the parameter has when it is a plain number', () => {
    expect(typedValue('0.3', '2.00 mm')).toBe('0.3 mm');
    expect(typedValue(' 45 ', '30.00 deg')).toBe('45 deg');
    expect(typedValue('-2', '1.50 mm')).toBe('-2 mm');
    // A decimal comma, and the ways a number is typed in a hurry.
    expect(typedValue('0,3', '2.00 mm')).toBe('0.3 mm');
    expect(typedValue('.5', '2.00 mm')).toBe('0.5 mm');
    expect(typedValue('+5.', '2.00 mm')).toBe('5 mm');
  });

  it('keeps a unit of its own', () => {
    expect(typedValue('0,3 mm', '2.00 mm')).toBe('0.3 mm');
    expect(typedValue('2.5cm', '2.00 mm')).toBe('2.5 cm');
    expect(typedValue('30 deg', '2.00 mm')).toBe('30 deg');
  });

  it('leaves a number without a unit, a new parameter and an expression as typed', () => {
    expect(typedValue('24', '20.00')).toBe('24');
    expect(typedValue('60', null)).toBe('60');
    // An area has no unit a number could take.
    expect(typedValue('5', '12.00 mm²')).toBe('5');
    expect(typedValue(' wall / 2 ', '2.00 mm')).toBe('wall / 2');
    // The core gives such an expression its unit.
    expect(typedValue('1 / 2', '2.00 mm')).toBe('1 / 2');
    expect(typedValue('', '2.00 mm')).toBe('');
  });
});
