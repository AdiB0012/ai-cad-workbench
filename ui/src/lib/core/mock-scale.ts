// The mocked core's scale (F-103) and the vehicle's measures (F-411). It is
// test data: which sizes may follow, and what the placed parts measure, is the
// core's to work out. Here a size goes by its name, and a measure is as its
// limit says until a test says otherwise.
import type { Brought } from './mock-imports';
import { evaluated, followers, valueOf } from './mock-model';
import type { MeasuredIs, ParameterView, PartView, PlaceView, VehicleMeasure, VehicleView } from './types';

export interface MockScaled {
  brought: Brought;
  parameters: ParameterView[];
  /** The parameters that are another size now. */
  moved: string[];
  measure: Record<string, unknown>;
}

/** `set_scale`: the scale, with the sizes in `follow` tied to it at the size they have, or why not. */
export function mockScale({ one_to, follow = [] }: Record<string, unknown>, brought: Brought, { parts, parameters }: { parts: PartView[]; parameters: ParameterView[] }): MockScaled | { why: string; field: string } {
  if (!(typeof one_to === 'number' && one_to >= 0.01 && one_to <= 1000)) return { why: 'a scale is 1:0.01 to 1:1000', field: 'one_to' };
  const already = followers(parameters);
  let tied = parameters;
  for (const [i, name] of (follow as string[]).entries()) {
    if (already.has(name)) continue;
    const from = parameters.find((p) => p.name === name);
    if (!from?.to_scale) return { why: `${name} has its real size at every scale`, field: `follow.${i}` };
    const real = Number((valueOf(name, parameters)!.n * brought.one_to).toFixed(6));
    tied = tied.map((p) => (p === from ? { ...p, expression: `${real} mm / scale` } : p));
  }
  const now = evaluated(tied, one_to);
  const moves = now.flatMap(({ name }) => {
    const [was, is] = [valueOf(name, parameters), valueOf(name, now)];
    return was && is && was.n !== is.n ? [{ name, was: was.n, now: is.n, unit: is.unit }] : [];
  });
  const moved = moves.map((one) => one.name);
  return {
    brought: { ...brought, one_to },
    parameters: now,
    moved,
    measure: {
      one_to,
      was_one_to: brought.one_to,
      parameters: moves,
      used_by: [],
      elements: [],
      interfaces: [],
      places: [],
      joints: [],
      import_count: parts.filter((p) => p.features.some((f) => f.inputs.full_size === true)).length,
      blueprint_count: Object.values(brought.blueprints).filter((b) => b.full_size).length,
      stays: now.filter((p) => p.to_scale === 'proposed').map((p) => p.name),
    },
  };
}

/** The parameters that hold a limit, in the order the core looks for them. */
const LIMITS: Record<VehicleMeasure, string[]> = {
  wheelbase: ['wheelbase'],
  front_track: ['front_track', 'track_front', 'track', 'track_width'],
  rear_track: ['rear_track', 'track_rear', 'track', 'track_width'],
  ground_clearance: ['ground_clearance', 'ride_height'],
};

/** What a test says the core measured (mm): the size, and the places it is measured at. */
export type MockMeasured = Partial<Record<VehicleMeasure, { mm: number; places?: string[]; item?: string } | 'checking'>>;

/** The vehicle's measures. Wheels are parts that are called so. */
export function mockVehicle(parameters: ParameterView[], places: PlaceView[], said: MockMeasured): VehicleView {
  const stand = places.filter((place) => place.pose);
  const wheels = stand.filter((place) => place.part.includes('wheel'));
  const measures = (Object.keys(LIMITS) as VehicleMeasure[]).flatMap((measure) => {
    const parameter = LIMITS[measure].find((name) => valueOf(name, parameters)?.unit === 'mm');
    if (!parameter) return [];
    const limit_mm = valueOf(parameter, parameters)!.n;
    return [{ measure, parameter, limit_mm, ...isNow(measure, limit_mm) }];
  });
  return { measures, left_out: measures.length === 0 ? [] : places.filter((place) => !place.pose).map((place) => place.place) };

  function isNow(measure: VehicleMeasure, limit: number): MeasuredIs {
    const [told, at] = [said[measure], measure === 'ground_clearance' ? stand : wheels];
    if (told === 'checking') return { state: 'checking' };
    if (at.length === 0) return { state: stand.length === 0 ? 'nothing' : 'no_wheels' };
    const { mm, places: named, item } = told ?? { mm: limit };
    const off = measure === 'ground_clearance' ? Math.min(mm - limit, 0) : mm - limit;
    return { state: 'known', mm, off_mm: Math.abs(off) < 0.1 ? null : off, places: named ?? at.slice(0, 1).map((place) => place.place), item: item ?? null };
  }
}
