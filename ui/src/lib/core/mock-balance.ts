// The balance slice of the mocked core (F-406), after
// crates/acw-tools/src/geometry/balance.rs, with `nudge_part` and
// `set_cable`. It is test data: a part weighs its estimate in the middle of
// its box, a component what its spec says, the axles are the skeleton's
// `front_axle` and `rear_axle`, and a cable runs along the axes from one
// component's middle to the other's. Screws weigh nothing here.
import type { MockLayout, Refused } from './mock-assembly';
import { boughtOf } from './mock-gist';
import { componentBoxes, type MockBox } from './mock-mesh';
import type { KeptComponents } from './mock-components';
import { valueOf } from './mock-model';
import type { AxleLoads, BalanceView, CableEnd, InputValue, ElementView, ParameterView, PartView, PlaceView, Vec3, Weight } from './types';

/** A cable as the mocked project keeps it. */
export interface MockCable {
  from: CableEnd;
  to: CableEnd;
  margin_pct: number;
}

/** Without a project there is nothing to weigh. */
export function noBalance(): BalanceView {
  const none = { mass_g: 0, count: 0 };
  return { placed: false, waits: false, all: null, printed: none, components: none, standard: none, missing: [], axles: { state: 'none' }, wanted_pct: null, off_points: null, batteries: [], cables: [], ends: [] };
}

/** The most a split may lie from the wanted one and still be it, in points. */
const HOLDS_POINTS = 1;
const WANTED = 'front_weight_pct';

interface Load {
  mass_g: number;
  at: Vec3;
}

export interface MockCar {
  parts: PartView[];
  parameters: ParameterView[];
  places: PlaceView[];
  skeleton: ElementView[];
  layout: MockLayout;
  boxes: Map<string, MockBox>;
  kept: KeptComponents;
  weightOf: (part: string) => Weight | null;
}

/** The balance of a mocked project. */
export function mockBalance({ parts, parameters, places, skeleton, layout, boxes, kept, weightOf }: MockCar): BalanceView {
  const found: BalanceView = { ...noBalance(), placed: places.some((place) => place.pose !== null) };
  const loads: Load[] = [];
  let off = 0;
  const middles = new Map<string, Vec3>();
  /** A component by itself at `place`, or the `item` of the part there. */
  const holds = (part: PartView, place: string, item: string | null, id: string, at: Vec3): void => {
    const [spec, component] = [kept[id], boughtOf(id, kept)];
    const mass_g = spec?.mass?.g ?? null;
    middles.set(JSON.stringify([place, item]), at);
    found.ends.push({ place, item, component, plug_known: false });
    if (mass_g === null) {
      found.missing.push({ why: 'unknown', part: part.id, item: component, count: 1, mass_g: null });
    } else {
      loads.push({ mass_g, at });
      found.components = { mass_g: found.components.mass_g + mass_g, count: found.components.count + 1 };
    }
    if (spec?.category !== 'battery') return;
    const moves = item === null && (layout.places[place]?.input.on as Record<string, InputValue> | undefined)?.skeleton !== undefined;
    found.batteries.push({ place, part: part.id, item, mass_g, at_mm: at, points_per_10_mm: null, to_wanted_mm: null, moves });
  };
  for (const { place, part: id, pose } of places) {
    const part = parts.find((one) => one.id === id);
    const alone = part?.features.length === 1 && part.features[0]!.kind === 'component' ? String(part.features[0]!.inputs.component) : null;
    const box = alone === null ? boxes.get(id) : aloneIn(part!, kept, parameters);
    if (!part || !pose || !box) continue;
    const at = (body: { min: Vec3; max: Vec3 }): Vec3 => {
      const middle = body.min.map((low, i) => (low + body.max[i]!) / 2);
      return pose.move_mm.map((move, i) => pose.rotation[i]!.reduce((sum, r, j) => sum + r * middle[j]!, 0) + move) as Vec3;
    };
    const weight = weightOf(id);
    if (alone !== null) {
      holds(part, place, null, alone, at(box));
      continue;
    }
    if (weight) {
      loads.push({ mass_g: weight.mass_g, at: at(box) });
      off += (weight.mass_g * weight.accuracy_pct) / 100;
      found.printed = { mass_g: found.printed.mass_g + weight.mass_g, count: found.printed.count + 1 };
    } else {
      found.missing.push({ why: part.not_printed ? 'unknown' : 'no_target', part: id, item: null, count: 1, mass_g: null });
    }
    for (const { id: item, inputs } of part.features.filter((feature) => feature.kind === 'component' && !feature.suppressed)) {
      const body = boxes.get(id)?.bought?.find((one) => one.item === item);
      if (body) holds(part, place, item, String(inputs.component), at(body));
    }
  }
  for (const { id } of parts.filter((part) => !places.some((place) => place.part === part.id && place.pose !== null))) {
    found.missing.push({ why: 'nowhere', part: id, item: null, count: 1, mass_g: weightOf(id)?.mass_g ?? null });
  }
  const mass_g = loads.reduce((sum, load) => sum + load.mass_g, 0);
  if (mass_g > 0) {
    const centre_mm = [0, 1, 2].map((i) => loads.reduce((sum, load) => sum + load.mass_g * load.at[i]!, 0) / mass_g) as Vec3;
    found.all = { mass_g, centre_mm, off_g: off };
  }
  found.wanted_pct = valueOf(WANTED, parameters)?.n ?? null;
  found.axles = axlesOf(skeleton, found.all);
  const { axles, wanted_pct } = found;
  if (axles.state === 'two' && axles.split) {
    const [base, front_pct] = [axles.front_mm - axles.rear_mm, axles.split.front_pct];
    const above = wanted_pct === null ? 0 : front_pct - wanted_pct;
    found.off_points = Math.abs(above) > HOLDS_POINTS ? above : null;
    for (const battery of found.batteries) {
      if (battery.mass_g === null) continue;
      battery.points_per_10_mm = (100 * battery.mass_g * 10) / (mass_g * Math.abs(base));
      if (wanted_pct === null) continue;
      const to = (-above / battery.points_per_10_mm) * 10;
      const there = battery.at_mm[axles.along]! + Math.sign(base) * to;
      const [low, high] = [Math.min(axles.rear_mm, axles.front_mm), Math.max(axles.rear_mm, axles.front_mm)];
      battery.to_wanted_mm = there >= low && there <= high ? to : null;
    }
  }
  found.cables = Object.entries(layout.cables ?? {})
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([name, cable]) => {
      const [from, to] = [cable.from, cable.to].map(({ place, item }) => middles.get(JSON.stringify([place, item ?? null])));
      if (!from || !to) return { name, ...cable, run: null };
      const corners: Vec3[] = [from, [to[0], from[1], from[2]], [to[0], to[1], from[2]], to];
      const way_mm = from.reduce((sum, n, i) => sum + Math.abs(n - to[i]!), 0);
      return { name, ...cable, run: { way_mm, cut_mm: Math.ceil(way_mm * (1 + cable.margin_pct / 100)), corners, plugs_known: false } };
    });
  return found;
}

/** The box around a component that is a part by itself. */
function aloneIn(part: PartView, kept: KeptComponents, parameters: ParameterView[]): { min: Vec3; max: Vec3 } | null {
  const [body] = componentBoxes(part, kept, [0, 0, 0], parameters);
  return body ? { min: body.low, max: body.high } : null;
}

function axlesOf(skeleton: ElementView[], all: BalanceView['all']): AxleLoads {
  const at = (name: string) => skeleton.find((element) => element.name === name)?.frame?.point ?? null;
  const [front, rear] = [at('front_axle'), at('rear_axle')];
  if (!front || !rear) return { state: 'none' };
  const along = Math.abs(front[0] - rear[0]) >= Math.abs(front[1] - rear[1]) ? 0 : 1;
  const [front_mm, rear_mm] = [front[along], rear[along]];
  const share = all && (all.centre_mm[along] - rear_mm) / (front_mm - rear_mm);
  const ahead = Math.sign(front_mm - rear_mm);
  return {
    state: 'two',
    along,
    rear_mm,
    front_mm,
    rear_at_mm: [rear[0], rear[1], 0],
    front_at_mm: [front[0], front[1], 0],
    from_wheels: false,
    split: all && share !== null ? { front_g: share * all.mass_g, rear_g: (1 - share) * all.mass_g, front_pct: 100 * share, off_points: (50 * all.off_g) / all.mass_g } : null,
    centre: all && {
      ahead_mm: ahead * (all.centre_mm[along] - rear_mm),
      left_mm: along === 0 ? ahead * all.centre_mm[1] : -ahead * all.centre_mm[0],
      above_mm: all.centre_mm[2],
    },
  };
}

/** `source` with `mm` more, as the core writes it: a plain length at its end grows. */
export function mockPlusMm(source: string, mm: number): string {
  const [, rest = '', sign, number] = /^(.*?)\s*(?:^|([+-])\s*)(-?[\d.]+) mm$/.exec(source.trim()) ?? [null, source.trim(), undefined, '0'];
  const sum = Number(((sign === '-' ? -1 : 1) * Number(number) + mm).toFixed(3));
  if (rest === '') return `${sum} mm`;
  return sum === 0 ? rest : `${rest} ${sum < 0 ? '-' : '+'} ${Math.abs(sum)} mm`;
}

/** `nudge_part@1`: the input of `place_part` that moves the part, or why not. */
export function mockNudge({ place, by_mm }: Record<string, unknown>, layout: MockLayout): Record<string, InputValue> | Refused {
  const was = layout.places[String(place)];
  if (!was) return { code: 'INVALID_INPUT', message: `no part stands at a place ${JSON.stringify(place)}`, field: 'place' };
  if ((was.input.on as Record<string, InputValue>).skeleton === undefined) {
    return { code: 'INVALID_INPUT', message: `${JSON.stringify(place)} does not stand on the skeleton by itself: move what it stands on`, field: 'place', part: was.part };
  }
  const offset = (was.input.offset_mm as InputValue[] | undefined) ?? [0, 0, 0];
  const moved = offset.map((had, i): InputValue => {
    const by = (by_mm as number[])[i]!;
    if (typeof had === 'number') return Number((had + by).toFixed(3));
    return by === 0 ? had : { expr: mockPlusMm(String((had as { expr: string }).expr), by) };
  });
  return { ...was.input, part: was.part, place: String(place), offset_mm: moved };
}

/** `set_cable@1`: a cable comes or is replaced, or with its name alone it goes. */
export function mockSetCable({ name, from, to, margin_pct = 10 }: Record<string, unknown>, layout: MockLayout): MockLayout | Refused {
  const id = String(name);
  const { [id]: was, ...others } = layout.cables ?? {};
  if (from === undefined && to === undefined) {
    return was ? { ...layout, cables: others } : { code: 'INVALID_INPUT', message: `the project has no cable ${JSON.stringify(id)} to take out`, field: 'name' };
  }
  if (from === undefined || to === undefined) return { code: 'INVALID_INPUT', message: 'a cable has two ends', field: from === undefined ? 'from' : 'to' };
  const cable = { from, to, margin_pct } as MockCable;
  for (const [field, end] of [['from', cable.from], ['to', cable.to]] as const) {
    if (!layout.places[end.place]) return { code: 'INVALID_INPUT', message: `no part stands at a place ${JSON.stringify(end.place)}`, field: `${field}.place` };
  }
  return { ...layout, cables: { ...others, [id]: cable } };
}
