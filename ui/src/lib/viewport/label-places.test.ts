import { describe, expect, it } from 'vitest';
import { lineEnd, placeLabels, type Point, type Rect, type Wanted } from './label-places';

const CANVAS: Point = [800, 600];
const MIDDLE: Point = [400, 300];
const name = (spot: Point): Wanted => ({ kind: 'name', spot, size: [90, 26] });
const sign = (spot: Point): Wanted => ({ kind: 'sign', spot, size: [24, 24] });

const apart = (a: Rect, b: Rect) => a.left + a.width <= b.left || b.left + b.width <= a.left || a.top + a.height <= b.top || b.top + b.height <= a.top;
const inside = (r: Rect) => r.left >= 0 && r.top >= 0 && r.left + r.width <= CANVAS[0] && r.top + r.height <= CANVAS[1];
const holds = (r: Rect, [x, y]: Point) => x > r.left && x < r.left + r.width && y > r.top && y < r.top + r.height;

/** Fifty spots in a spiral about the middle, the same each run. */
const fifty = Array.from({ length: 50 }, (_, i): Wanted => {
  const [turn, away] = [i * 2.4, 24 * Math.sqrt(i)];
  return sign([MIDDLE[0] + away * Math.cos(turn), MIDDLE[1] + away * Math.sin(turn)]);
});

describe('placeLabels', () => {
  it('puts a name to the lower left, a size to the lower right and a sign to the upper right, as the mockups do', () => {
    const wanted: Wanted[] = [name(MIDDLE), { kind: 'size', spot: MIDDLE, size: [80, 26] }, sign(MIDDLE)];
    const [a, b, c] = wanted.map((w) => placeLabels([w], CANVAS, [], MIDDLE)[0]!);
    const middle = (r: Rect) => [r.left + r.width / 2 - MIDDLE[0], r.top + r.height / 2 - MIDDLE[1]];
    expect(middle(a!).map(Math.sign)).toEqual([-1, 1]);
    expect(middle(b!).map(Math.sign)).toEqual([1, 1]);
    expect(middle(c!).map(Math.sign)).toEqual([1, -1]);
  });

  it('stands away from the middle of the model at its rim', () => {
    const [right] = placeLabels([name([600, 300])], CANVAS, [], MIDDLE);
    expect(right!.left).toBeGreaterThan(600);
    const [high] = placeLabels([name([400, 120])], CANVAS, [], MIDDLE);
    expect(high!.top + high!.height).toBeLessThan(120);
  });

  it('covers no other label, spot, line or panel, and stays on the canvas', () => {
    const panel: Rect = { left: 380, top: 180, width: 120, height: 60 };
    const wanted = [name(MIDDLE), name([410, 300]), ...fifty.slice(1)];
    const places = placeLabels(wanted, CANVAS, [panel], MIDDLE);
    const shown = places.flatMap((place, i) => (place ? [{ place, spot: wanted[i]!.spot }] : []));
    expect(shown.length).toBeGreaterThan(20);
    shown.forEach(({ place, spot }, i) => {
      expect(inside(place) && apart(place, panel)).toBe(true);
      const end = lineEnd(spot, place);
      const half: Point = [(spot[0] + end[0]) / 2, (spot[1] + end[1]) / 2];
      shown.forEach((other, k) => {
        if (i === k) return;
        expect(apart(place, other.place)).toBe(true);
        expect(holds(place, other.spot)).toBe(false);
        expect(holds(other.place, half)).toBe(false);
      });
    });
  });

  it('leaves a label out that finds no room, and one whose spot lies under a panel', () => {
    const wall: Rect = { left: 0, top: 0, width: 800, height: 600 };
    expect(placeLabels([name(MIDDLE)], CANVAS, [wall], MIDDLE)).toEqual([null]);
    expect(placeLabels([name(MIDDLE)], [100, 40], [], [50, 20])).toEqual([null]);
    const panel: Rect = { left: 390, top: 290, width: 20, height: 20 };
    expect(placeLabels([name(MIDDLE), sign([100, 100])], CANVAS, [panel], MIDDLE).map((p) => p !== null)).toEqual([false, true]);
  });

  it('gives the same places for the same view, and moves them little with it', () => {
    expect(placeLabels(fifty, CANVAS, [], MIDDLE)).toEqual(placeLabels(fifty, CANVAS, [], MIDDLE));
    const [at] = placeLabels([sign([500, 250])], CANVAS, [], MIDDLE);
    const [then] = placeLabels([sign([502, 251])], CANVAS, [], MIDDLE);
    expect(Math.hypot(then!.left - at!.left, then!.top - at!.top)).toBeLessThan(5);
  });
});

describe('lineEnd', () => {
  it('meets the edge of the label on the way to its middle', () => {
    const box: Rect = { left: 100, top: 100, width: 80, height: 20 };
    expect(lineEnd([140, 200], box)).toEqual([140, 120]);
    expect(lineEnd([40, 110], box)).toEqual([100, 110]);
    // A spot inside the box needs no line.
    expect(lineEnd([150, 112], box)).toEqual([150, 112]);
  });
});
