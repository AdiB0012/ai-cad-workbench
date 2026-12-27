// `gear_mesh` in the mocked core (F-410), as crates/acw-tools/src/gears.rs
// gives it, with its arithmetic cut down: the play opens the distance as a
// straight-sided tooth would, and every pair touches with the same contact
// ratio. The form of a pair shows what the call answers, never what this
// file works out for itself.
import { resolve } from './mock-model';
import type { FeatureView, InputValue, ParameterView, PartView } from './types';

/** The play the mocked core gives a pair that names none, in mm. */
const PLAY_MM = 0.1;
const TAN_20 = Math.tan(Math.PI / 9);
const INCH_MM = 25.4;

export interface GearRefusal {
  message: string;
  field: string;
}

type Mesh = { writes: Record<string, string>; measure: Record<string, unknown> };
type At = { part?: string; id?: string };

const thousandths = (mm: number) => Math.round(mm * 1000) / 1000;

export function mockGearMesh(args: Record<string, unknown>, parts: PartView[], parameters: ParameterView[]): Mesh | GearRefusal {
  const name = String(args.name);
  if (!/^[a-z][a-z0-9_]*$/.test(name)) return { message: 'an id is lower case letters, digits and _', field: 'name' };
  const size = (value: InputValue | undefined) => resolve(value, parameters);
  const mate = (field: 'pinion' | 'gear') => {
    const { part, id } = (args[field] ?? {}) as At;
    const gear = parts.find((p) => p.id === part)?.features.find((f) => f.id === id && f.kind === 'gear');
    return gear ? { teeth: size(gear.inputs.teeth) ?? 0, module: moduleOf(gear, size) } : null;
  };
  const [pinion, gear] = [mate('pinion'), mate('gear')];
  if (!pinion || !gear) {
    const field = pinion ? 'gear' : 'pinion';
    const { part, id } = (args[field] ?? {}) as At;
    return { message: `part "${String(part)}" has no gear "${String(id)}"`, field };
  }
  const [one, other] = [args.pinion, args.gear] as At[];
  if (one!.part === other!.part && one!.id === other!.id) return { message: 'a gear does not run with itself; name two', field: 'gear' };
  if (Math.abs(pinion.module - gear.module) > 1e-6) {
    return { message: 'the two gears do not mesh: their modules differ; give both the same pitch', field: 'gear' };
  }
  const play = typeof args.backlash_mm === 'number' ? args.backlash_mm : PLAY_MM;
  const range = args.pinion_teeth as { from: number; to: number } | undefined;
  if (range && !(range.from <= pinion.teeth && pinion.teeth <= range.to)) {
    return { message: `the pinion has ${pinion.teeth} teeth, which is not from ${range.from} to ${range.to}`, field: 'pinion_teeth' };
  }
  const nominal = (teeth: number) => ((teeth + gear.teeth) * pinion.module) / 2;
  const open = (mm: number) => mm / (2 * TAN_20);
  const mm = (value: number) => `${thousandths(value)} mm`;
  const centre = thousandths(nominal(pinion.teeth) + open(play));
  const writes: Record<string, string> = { [`${name}_centre`]: mm(centre), [`${name}_pinion_teeth`]: String(pinion.teeth), [`${name}_gear_teeth`]: String(gear.teeth) };
  if (range) {
    writes[`${name}_centre_min`] = mm(nominal(range.from));
    writes[`${name}_centre_max`] = mm(nominal(range.to) + open(2 * play));
  }
  writes[`${name}_turn`] = `${thousandths(180 + 180 / gear.teeth)} deg`;
  const measure = {
    centre_mm: centre,
    nominal_mm: nominal(pinion.teeth),
    backlash_mm: play,
    ratio: thousandths(gear.teeth / pinion.teeth),
    contact_ratio: 1.45,
    ...(range && { slot_length_mm: thousandths(nominal(range.to) + open(2 * play) - nominal(range.from)) }),
    parameters: Object.keys(writes),
  };
  return { writes, measure };
}

/** The module of a gear in mm, from its own or its pitch. */
export function moduleOf({ inputs }: FeatureView, size: (value: InputValue | undefined) => number | null): number {
  return size(inputs.module_mm) ?? INCH_MM / (size(inputs.diametral_pitch) ?? 1);
}
