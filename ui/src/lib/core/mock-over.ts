// `add_body_over` in the mocked core (F-704), as crates/acw-tools/src/body_over.rs
// answers it, with the look at the model cut down: the mocked model is a box,
// and the body over it the same box, a little wider. The form shows what the
// call answers, never what this file works out for itself.
import { importBoxes } from './mock-imports';
import { outlineOf, resolve } from './mock-model';
import type { InputValue, ParameterView, PartView, Vec3, Why } from './types';

/** How far the mocked body lies from the model, in mm. */
const OFF_MM = 0.4;
/** From this wall on, in mm, the mocked body bends too tightly for it. */
const TIGHT_MM = 5;
const DETAIL_MM = 2;

type Axis = 'X' | 'Y' | 'Z';
/** The plane square to an axis, the axes its sketches' own run along, and which way it faces. */
const ACROSS: Record<Axis, { plane: string; u: number; v: number; along: number; facing: 1 | -1 }> = {
  X: { plane: 'YZ', u: 1, v: 2, along: 0, facing: 1 },
  Y: { plane: 'XZ', u: 0, v: 2, along: 1, facing: -1 },
  Z: { plane: 'XY', u: 0, v: 1, along: 2, facing: 1 },
};

export interface OverRefusal {
  message: string;
  field: string;
  why?: Why;
}

interface Over {
  features: { id: string; kind: string; inputs: Record<string, InputValue> }[];
  /** The model's file, which the sketches keep for its license (F-709). */
  file: string;
  measure: Record<string, unknown>;
}

export function mockOver(args: Record<string, unknown>, part: PartView, oneTo: number, parameters: ParameterView[]): Over | OverRefusal {
  const { id, over, along, flat_at_mm, wall_mm, open } = args as { id: string; over: string; along?: Axis; flat_at_mm?: number; wall_mm?: InputValue; open?: string[] };
  const model = part.features.find((f) => f.id === over && f.kind === 'import' && !f.suppressed);
  const box = importBoxes(part, oneTo, [0, 0, 0], parameters).find((made) => made.id === over);
  if (!model || !box) return { message: `part "${part.id}" has no imported model "${over}"; the user brings one in`, field: 'over' };
  const wall = wall_mm === undefined ? null : resolve(wall_mm, parameters);
  if (wall !== null && wall <= 0) return { message: `a wall is thicker than 0 mm, not ${wall} mm`, field: 'wall_mm', why: { kind: 'not_above_zero', value: String(wall) } };
  const low = box.low.map((v) => v - OFF_MM) as Vec3;
  const high = box.high.map((v) => v + OFF_MM) as Vec3;
  if (flat_at_mm !== undefined) low[2] = flat_at_mm;
  const size = high.map((v, i) => v - low[i]!);
  const axis = along ?? (['X', 'Y', 'Z'] as const).slice(0, flat_at_mm === undefined ? 3 : 2).reduce((best, next, i) => (size[i]! > size['XYZ'.indexOf(best)]! + 1e-6 ? next : best), 'X' as Axis);
  const { plane, u, v, along: a, facing } = ACROSS[axis];
  const [from, to] = [(args.from_mm as number | undefined) ?? box.low[a]!, (args.to_mm as number | undefined) ?? box.high[a]!];
  const at = [from, (from + to) / 2, to];
  if (wall !== null && wall >= TIGHT_MM) {
    const why: Why = { kind: 'too_tight', along: axis, at: String(at[1]), wall: String(wall), detail: String(args.detail_mm ?? DETAIL_MM) };
    return { message: `at ${axis} ${at[1]} mm the body bends too tightly for a wall of ${wall} mm`, field: 'detail_mm', why };
  }
  const profiles = at.map((_, n) => `${id}_${n + 1}`);
  const rect = { centre_mm: [(low[u]! + high[u]!) / 2, (low[v]! + high[v]!) / 2], length_mm: size[u]!, width_mm: size[v]! };
  const sketches = at.map((mm, n) => ({ id: profiles[n]!, kind: 'sketch', inputs: { on: { plane, offset_mm: mm * facing }, entities: [{ id: 'skin', rect }] } }));
  const loft = { id, kind: 'loft', inputs: { profiles, operation: 'new' } };
  const faces = (open ?? [flat_at_mm === undefined ? 'end' : 'under']).map((opening) => ({ face: opening === 'under' ? `${id}.side[under]` : `${id}.${opening}` }));
  const shell = { id: `${id}_hollow`, kind: 'shell', inputs: { open: faces, thickness_mm: wall_mm!, direction: 'inward' } };
  const volume_mm3 = Math.round((to - from) * size[u]! * size[v]! * 10) / 10;
  const measure = {
    volume_mm3,
    volume_change_mm3: volume_mm3,
    body: 'main',
    section_count: at.length,
    along: axis,
    from_mm: from,
    to_mm: to,
    every_mm: (to - from) / 2,
    left_out_mm: 0,
    detail_mm: args.detail_mm ?? DETAIL_MM,
    off_mm: OFF_MM,
    most_off_mm: 2 * OFF_MM,
    most_off_at_mm: at[1],
  };
  return { features: [...sketches, loft, ...(wall === null ? [] : [shell])], file: String(model.inputs.file), measure };
}

/** The box of the body that `part` has over a model, on `origin`, or `null` without one. */
export function overBox(part: PartView, origin: Vec3, parameters: ParameterView[]): { id: string; low: Vec3; high: Vec3 } | null {
  const loft = part.features.find((f) => f.kind === 'loft' && !f.suppressed);
  const profiles = Array.isArray(loft?.inputs.profiles) ? loft.inputs.profiles : [];
  const ends = [profiles[0], profiles.at(-1)].map((name) => part.features.find((f) => f.id === name)?.inputs);
  const [first, last] = ends.map((inputs) => inputs?.on as { plane?: string; offset_mm?: InputValue } | undefined);
  const outline = outlineOf(ends[0]?.entities, parameters);
  const [from, to] = [first, last].map((on) => resolve(on?.offset_mm, parameters));
  const across = Object.values(ACROSS).find(({ plane }) => plane === first?.plane);
  if (!loft || !outline || !across || from == null || to == null || from === to) return null;
  const low: Vec3 = [0, 0, 0];
  const high: Vec3 = [0, 0, 0];
  for (const [i, n] of [[across.u, 0], [across.v, 1]] as const) {
    low[i] = outline.centre[n] - outline.size[n] / 2;
    high[i] = outline.centre[n] + outline.size[n] / 2;
  }
  low[across.along] = Math.min(from * across.facing, to * across.facing);
  high[across.along] = Math.max(from * across.facing, to * across.facing);
  const moved = (corner: Vec3) => corner.map((mm, i) => mm + origin[i]!) as Vec3;
  return { id: loft.id, low: moved(low), high: moved(high) };
}
