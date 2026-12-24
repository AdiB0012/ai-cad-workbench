import { describe, expect, it } from 'vitest';
import type { Weight } from './core';
import type { MessageKey } from './i18n/index.svelte';
import { massLine, massTitle } from './mass';

const t = (key: MessageKey, params: Record<string, string | number> = {}) =>
  Object.keys(params).length === 0 ? key : `${key}(${Object.values(params).join(',')})`;

const WEIGHT: Weight = {
  volume_mm3: 4800,
  mass_g: 3.4567,
  centre_of_mass_mm: [20, 10.04, 2.96],
  inertia_g_mm2: [1, 2, 3, 0, 0, 0],
  material: 'PETG',
  material_source: 'default:petg',
  density_g_per_cm3: 1.24,
  wall_count: 2,
  line_width_mm: 0.42,
  infill_pct: 15,
  accuracy_pct: 15,
};

describe('the mass line of a part (F-600)', () => {
  it('gives the mass to 0.1 g with the material, walls and infill it assumed', () => {
    expect(massLine(WEIGHT, t)).toBe('mass.line(3.5,PETG,2,15)');
    expect(massLine({ ...WEIGHT, infill_pct: 12.5 }, t)).toBe('mass.line(3.5,PETG,2,12.5)');
  });

  it('gives the volume and the centre of mass in its tooltip', () => {
    expect(massTitle(WEIGHT, t)).toBe('mass.title(4.80,20.0,10.0,3.0)');
  });
});
