import { describe, expect, it } from 'vitest';
import { realSize, scaled, untied } from './full-size';

const follows = (expression: string) => realSize({ expression, to_scale: 'follows' });

describe('a size of the real thing (F-103)', () => {
  it('is what stands before the scale, and goes back as it was', () => {
    for (const [expression, real] of [
      ['3400 mm / scale', '3400 mm'],
      ['axles / scale', 'axles'],
      ['(3400 mm + gap) / scale', '3400 mm + gap'],
      ['((a + b) * (c + d)) / scale', '(a + b) * (c + d)'],
    ] as const) {
      expect(follows(expression)).toBe(real);
      expect(scaled(real)).toBe(expression);
    }
  });

  it('is read only where dividing all of it by the scale is what the expression says', () => {
    // Each of these has the same value with brackets, or another one: the field then shows the whole expression.
    for (const expression of ['wheelbase / 2', '4 mm + 3400 mm / scale', '(a + b) * (c + d) / scale', '3400 mm / scale + 1 mm', '3400 mm / rescale']) {
      expect(follows(expression)).toBeNull();
    }
    // In a project with a parameter of its own called scale nothing follows.
    expect(realSize({ expression: '3400 mm / scale' })).toBeNull();
  });

  it('keeps an expression that names the scale itself', () => {
    expect(scaled('3400 mm / scale + 1 mm')).toBe('3400 mm / scale + 1 mm');
    expect(scaled('')).toBe('');
  });

  it('stays where it is once it no longer follows', () => {
    expect(untied('3400 mm', 7)).toBe('3400 mm / 7');
    expect(untied('3400 mm + gap', 7.5)).toBe('(3400 mm + gap) / 7.5');
  });
});
