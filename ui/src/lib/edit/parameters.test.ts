import { describe, expect, it } from 'vitest';
import type { Size } from '../core/types';
import { t } from '../i18n/index.svelte';
import { nameProblem, sizeLabel, suggestName, usersOf } from './parameters';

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
  expect(sizeLabel(size('entities[c].circle.d_mm'), t)).toBe('c: d_mm');
  expect(sizeLabel(size('distance_mm'), t)).toBe('distance_mm');
  expect(sizeLabel(size('linear.count'), t)).toBe('linear.count');
});

it('the users of a parameter stand with the features first', () => {
  expect(usersOf({ features: ['plate/base'], parameters: ['half'], elements: ['axle'], places: ['wheel_fl'] })).toEqual([
    'Plate · Base',
    'half',
    'axle',
    'wheel_fl',
  ]);
});
