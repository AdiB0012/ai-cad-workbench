// A part's mass as the mocked core estimates it (F-600), after
// crates/acw-rules/src/mass.rs: a solid skin under every face, two walls
// of 0.42 mm, and 15 % infill inside, the P1S's defaults for its 0.4 mm
// nozzle. The mock's part is one box, so the skin is the box's surface and
// both centres are the box's. Inertia is the solid box's, scaled to the
// mass: the window shows no inertia.
import type { MockBox } from './mock-mesh';
import type { MaterialsView, PartView, Weight } from './types';

const WALL_LOOPS = 2;
const LINE_WIDTH_MM = 0.42;
const INFILL_PCT = 15;
/** The core's answer for these settings (F-608). */
const ACCURACY_PCT = 15;

/** The estimate for `part`, built as `box`, of the material its target names; `null` without a box or a target, and for a part that is bought. */
export function mockWeight(part: PartView, volume: number, box: MockBox | undefined, materials: MaterialsView): Weight | null {
  const material = part.made_for?.target?.material;
  const values = materials.materials.find((m) => m.id === material?.id)?.values;
  if (part.not_printed || !box || !material || !values || volume <= 0) return null;
  const [a, b, c] = [0, 1, 2].map((i) => box.max[i]! - box.min[i]!) as [number, number, number];
  const area = 2 * (a * b + b * c + a * c);
  const skin = WALL_LOOPS * LINE_WIDTH_MM * area;
  const infill = INFILL_PCT / 100;
  const filled = skin >= volume ? volume : infill * volume + (1 - infill) * skin;
  const mass = values.density_g_per_cm3 * 1e-3 * filled;
  const centre = [0, 1, 2].map((i) => (box.min[i]! + box.max[i]!) / 2) as [number, number, number];
  return {
    volume_mm3: volume,
    mass_g: mass,
    centre_of_mass_mm: centre,
    inertia_g_mm2: [(mass * (b * b + c * c)) / 12, (mass * (a * a + c * c)) / 12, (mass * (a * a + b * b)) / 12, 0, 0, 0],
    material: material.name,
    density_g_per_cm3: values.density_g_per_cm3,
    material_source: `default:${material.id}`,
    wall_count: WALL_LOOPS,
    line_width_mm: LINE_WIDTH_MM,
    infill_pct: INFILL_PCT,
    accuracy_pct: ACCURACY_PCT,
  };
}
