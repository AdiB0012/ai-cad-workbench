import { describe, expect, it } from 'vitest';
import { couponNumbers, couponPicture, type Tried } from './coupon-pictures';

const TRIED: Tried[] = ['peg', 'steel', 'key'];

/** The points of an SVG path, which holds only lines. */
const points = (d: string): [number, number][] =>
  [...d.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]);

describe('the pictures of the fit coupon', () => {
  it('show the same plate at one place, each with its piece and an arrow, and nothing cut off', () => {
    const [plate] = couponPicture('peg').shapes;
    for (const tried of TRIED) {
      const { viewBox, shapes } = couponPicture(tried);
      expect(viewBox, tried).toBe(couponPicture('peg').viewBox);
      expect(shapes[0], tried).toEqual(plate);
      const roles = shapes.map((shape) => shape.role);
      expect(roles, tried).toEqual(expect.arrayContaining(['b', 'open', 'arrow', tried === 'steel' ? 'metal' : 'a']));
      const [x, y, width, height] = viewBox.split(' ').map(Number) as [number, number, number, number];
      for (const [u, v] of shapes.flatMap((shape) => points(shape.d))) {
        expect(u >= x && u <= x + width && v >= y && v <= y + height, `${tried} at ${u} ${v}`).toBe(true);
      }
    }
  });

  it('number the columns that show, and no piece hides a number', () => {
    const numbers = couponNumbers(['10', '15', '20', '25']);
    expect(numbers.map(({ text }) => text)).toEqual(['10', '15', '20']);
    for (const tried of TRIED) {
      const piece = couponPicture(tried).shapes.filter(({ role }) => role === 'a' || role === 'metal');
      for (const { text, transform } of numbers) {
        // The number runs along X from its middle, and up by its height.
        const [a, b, c, d, u, v] = transform.match(/-?[\d.]+/g)!.map(Number) as [number, number, number, number, number, number];
        for (const [along, up] of [[-4, 0], [4, 0], [4, -5], [-4, -5]] as const) {
          const at = [u + a * along + c * up, v + b * along + d * up] as const;
          const under = piece.some((shape) => shape.light !== null && inside(points(shape.d), at));
          expect(under, `${text} under the ${tried}`).toBe(false);
        }
      }
    }
  });
});

function inside(outline: [number, number][], [u, v]: readonly [number, number]): boolean {
  return outline.reduce((within, [p, q], i) => {
    const [r, s] = outline[(i + 1) % outline.length]!;
    return q > v !== s > v && u < p + ((v - q) * (r - p)) / (s - q) ? !within : within;
  }, false);
}
