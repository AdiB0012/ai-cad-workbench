// A part's estimated mass as the window words it (F-600). The core weighs
// the part for its target; this only formats what it sent. Mass shows to
// 0.1 g, the centre of mass to 0.1 mm and the volume to 0.01 cm³.
import type { Weight } from './core';
import type { MessageKey } from './i18n/index.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** A number as the line shows it: no trailing zeros, so 15 % is not 15.0 %. */
function plain(n: number): string {
  return String(Number(n.toFixed(1)));
}

/** The mass in grams, to 0.1 g. */
export function grams(weight: Weight): string {
  return weight.mass_g.toFixed(1);
}

/** The line under a part: the mass, and what the estimate assumed. */
export function massLine(weight: Weight, t: Translate): string {
  return t('mass.line', {
    mass: grams(weight),
    material: weight.material,
    walls: weight.wall_count,
    infill: plain(weight.infill_pct),
  });
}

/** The line's tooltip: that it is an estimate, the volume and the centre of mass. */
export function massTitle(weight: Weight, t: Translate): string {
  const [x, y, z] = weight.centre_of_mass_mm.map((n) => n.toFixed(1));
  return t('mass.title', { volume: (weight.volume_mm3 / 1000).toFixed(2), x: x!, y: y!, z: z! });
}
