import { afterEach, describe, expect, it } from 'vitest';
import type { PartView, ScrewHole } from './core';
import { MOCK_EXPORT_SIZES, mockResolution } from './core/mock-resolution';
import { mockDefaultTarget } from './core/mock-targets';
import { setLocale, t } from './i18n/index.svelte';
import { EDGE, edgeOf, fileSize, LARGER, mm, outline, sizeable, sizeLines } from './resolution';

const hole = mockResolution('fine', mockDefaultTarget()).hole as ScrewHole;
const scale = (LARGER * 96) / 25.4;

/** The corners a path of lines goes through. */
const points = (path: string) => [...path.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)] as const);

describe('the picture of a hole that triangles make', () => {
  afterEach(() => setLocale('en'));

  it('draws the flat sides true to scale, with the pin that touches them', () => {
    for (const cut of hole.cut) {
      const drawn = edgeOf(hole, cut);
      const corners = points(drawn.sides);
      const middle = corners.length / 2;
      const [a, b] = [corners[middle - 1]!, corners[middle]!];
      // The middle side lies level, as long as a side of the hole is.
      expect(a[1]).toBeCloseTo(b[1], 1);
      const side = hole.hole_d_mm * Math.sin(Math.PI / cut.sides) * scale;
      expect(b[0] - a[0]).toBeCloseTo(side, 0);
      // It reaches past both edges of the box.
      expect(corners[0]![0]).toBeLessThanOrEqual(0);
      expect(corners.at(-1)![0]).toBeGreaterThanOrEqual(EDGE.width);
      // The pin's highest point is on that side, and the round hole's above it.
      const top = (path: string, d_mm: number) => {
        const r = (d_mm / 2) * scale;
        const down = points(path)[0]![1];
        return down + Math.sqrt(r ** 2 - (EDGE.width / 2) ** 2) - r;
      };
      expect(top(drawn.pin, cut.admits_mm)).toBeCloseTo(a[1], 0);
      expect(top(drawn.round, hole.hole_d_mm)).toBeLessThanOrEqual(a[1]);
    }
    // At the coarsest, the flat stands far enough inside to be seen.
    const flat = points(edgeOf(hole, hole.cut[2]!).sides);
    expect(flat[flat.length / 2]![1] - 30).toBeGreaterThan(4);
    expect(outline(24, 36, 110, 134).split(' ')).toHaveLength(24);
  });

  it('writes lengths and sizes in the language of the window (NF-19)', () => {
    expect([mm(3.3992), mm(3.3709), mm(0.01), mm(0.015), mm(0.1)]).toEqual(['3.40', '3.37', '0.01', '0.015', '0.10']);
    expect([fileSize(420, t), fileSize(156_810, t), fileSize(999_700, t), fileSize(1_481_484, t)]).toEqual(['1 kB', '157 kB', '1 MB', '1.5 MB']);
    expect(sizeLines(MOCK_EXPORT_SIZES[0]!, t)).toEqual({ triangles: '29,628 triangles', files: '3MF 401 kB, STL 1.5 MB' });
    setLocale('de');
    expect(mm(3.3709)).toBe('3,37');
    expect(sizeLines(MOCK_EXPORT_SIZES[0]!, t)).toEqual({ triangles: '29.628 Dreiecke', files: '3MF 401 kB, STL 1,5 MB' });
  });

  it('lists the parts that have something to export', () => {
    const part = (id: string, kinds: string[]) => ({ id, features: kinds.map((kind) => ({ kind, suppressed: false })) }) as unknown as PartView;
    const parts = [part('plate', ['sketch', 'extrude']), part('motor', ['import']), part('new', [])];
    expect(sizeable(parts).map((p) => p.id)).toEqual(['plate']);
  });
});
