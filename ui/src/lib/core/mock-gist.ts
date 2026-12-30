// What the mocked core says of a feature in one line, and the bought parts
// it counts (F-107, F-401, F-407). The rules mirror
// crates/acw-core/src/gist.rs, as far as the mock's features need them.
import { resolve } from './mock-model';
import type { KeptComponents } from './mock-components';
import type { Bought, BoughtItem, FeatureView, Gist, InputValue, ParameterView, PartView } from './types';

/** How the core sorts the kinds. */
const KINDS: BoughtItem['kind'][] = ['heat_insert', 'screw', 'nut', 'bearing', 'shaft', 'gear', 'component'];

const HOLES: Record<string, Gist['what']> = {
  heat_insert: 'insert_hole',
  tapped: 'thread',
  captive_nut: 'nut_pocket',
  bearing_seat: 'bearing_seat',
};

type Group = Record<string, InputValue>;
const group = (value: InputValue | undefined): Group =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Group) : {};

/** How many copies a pattern makes, the original included. */
function instances({ linear, polar }: Group, parameters: ParameterView[]): number | null {
  const n = resolve(group(linear ?? polar).count, parameters);
  return n === null || n < 1 ? null : Math.round(n);
}

/** How many points `at` names: a list of them, a sketch's, or those of the hole it stands in. */
function points(at: InputValue | undefined, part: PartView, kept: KeptComponents): number | null {
  if (Array.isArray(at)) return at.length;
  const { sketch, hole, component, item } = group(at);
  const named = (id: InputValue | undefined) => part.features.find((f) => f.id === id);
  if (sketch !== undefined) {
    const entities = named(sketch)?.inputs.entities;
    return Array.isArray(entities) ? entities.filter((e) => 'point' in group(e)).length : null;
  }
  if (hole !== undefined) return points(named(hole)?.inputs.at, part, kept);
  if (component !== undefined && item !== 'shaft') {
    const holes = kept[String(named(component)?.inputs.component)]?.mount?.holes ?? [];
    return holes.reduce((sum, h) => sum + (h.count ?? (h.spacing_x_mm === undefined ? 1 : 2) * (h.spacing_y_mm === undefined ? 1 : 2)), 0);
  }
  return component === undefined ? null : 1;
}

/** What a gear is called where gears are sold: its pitch or module, and its teeth (F-410). */
function gearName(inputs: Group, parameters: ParameterView[]): string {
  const [pitch, module, teeth] = [inputs.diametral_pitch, inputs.module_mm, inputs.teeth].map((value) => resolve(value, parameters));
  return `${pitch != null ? `${pitch}P` : module != null ? `mod ${module}` : '?'} ${teeth ?? '?'}T`;
}

/** The component `id` as something to buy. */
export function boughtOf(id: string, kept: KeptComponents): BoughtItem {
  const spec = kept[id];
  const component = { id, maker: spec?.maker ?? '', model: spec?.model ?? id, category: spec?.category ?? null };
  return { kind: 'component', size: null, style: null, length_mm: null, component };
}

function itemOf({ kind, inputs }: FeatureView, parameters: ParameterView[], kept: KeptComponents): BoughtItem {
  if (kind === 'component') return boughtOf(String(inputs.component), kept);
  if (kind === 'gear') {
    const shaft = resolve(group(inputs.bore).diameter_mm, parameters);
    return { kind, size: `${gearName(inputs, parameters)}${shaft === null ? '' : ` ${shaft} mm`}`, style: null, length_mm: null, component: null };
  }
  const { size, style, length_mm } = inputs;
  return {
    kind: String(inputs.kind) as BoughtItem['kind'],
    size: String(size),
    style: style === 'button_head' || style === 'countersunk' || style === 'thin' ? style : null,
    length_mm: resolve(length_mm, parameters),
    component: null,
  };
}

/** The line of `feature`, one of `part`. */
export function mockGist(feature: FeatureView, part: PartView, parameters: ParameterView[], kept: KeptComponents = {}): Gist {
  const { kind, inputs } = feature;
  const size = (field: string) => resolve(inputs[field], parameters);
  const mm = (value: number | null): Gist['main'] => (value === null ? null : { length_mm: value });
  const across = (value: number | null): Gist['main'] => (value === null ? null : { diameter_mm: value });
  const count = () => points(inputs.at, part, kept);
  switch (kind) {
    case 'extrude': {
      const main = inputs.distance_mm === 'through' ? 'through' : mm(size('distance_mm'));
      if (inputs.operation !== 'cut') return { what: 'extrude', main, count: null };
      const drawn = part.features.find((f) => f.id === inputs.profile)?.inputs.entities;
      const shapes = Array.isArray(drawn) ? drawn.map(group).filter((e) => !('point' in e)) : [];
      const slots = shapes.length > 0 && shapes.every((e) => 'slot' in e);
      return { what: slots ? 'slot' : 'cut', main, count: slots ? shapes.length : null };
    }
    case 'hole':
      return {
        what: HOLES[String(inputs.kind)] ?? 'hole',
        main: typeof inputs.size === 'string' ? { size: inputs.size } : across(size('diameter_mm')),
        count: count(),
      };
    case 'revolve': {
      const angle = size('angle_deg');
      return { what: kind, main: angle === null ? null : { angle_deg: angle }, count: null };
    }
    case 'fillet': {
      const radius = size('radius_mm');
      return { what: kind, main: radius === null ? null : { radius_mm: radius }, count: null };
    }
    case 'chamfer':
      return { what: kind, main: mm(size('distance_mm')), count: null };
    case 'shell':
      return { what: kind, main: mm(size('thickness_mm')), count: null };
    case 'text':
      return { what: kind, main: mm(size('height_mm')), count: null };
    case 'pattern':
      return { what: kind, main: null, count: instances(inputs, parameters) };
    case 'import':
      return { what: 'import', main: null, count: null };
    case 'component':
      return { what: kind, main: { bought: itemOf(feature, parameters, kept) }, count: null };
    case 'standard_part':
      return { what: kind, main: { bought: itemOf(feature, parameters, kept) }, count: count() };
    case 'gear':
      return { what: kind, main: inputs.bought === true ? { bought: itemOf(feature, parameters, kept) } : { size: gearName(inputs, parameters) }, count: null };
    case 'pin':
      return { what: inputs.end === 'hole' ? 'pin_hole' : 'pin', main: across(size('diameter_mm')), count: count() };
    case 'alignment_pin':
      return { what: inputs.end === 'hole' ? 'alignment_hole' : 'alignment_pin', main: across(size('diameter_mm')), count: count() };
    case 'dovetail':
      return { what: inputs.end === 'slot' ? 'dovetail_slot' : 'dovetail', main: mm(size('depth_mm')), count: null };
    case 'snap_fit':
      return { what: inputs.end === 'catch' ? 'snap_catch' : 'snap_hook', main: mm(size('length_mm')), count: count() };
    case 'split_joint':
      return { what: kind, main: null, count: count() };
    default:
      return { what: kind as Gist['what'], main: null, count: null };
  }
}

/** The bought parts of `parts`, each kind once, where `stands` lists the part of each place. */
export function mockBought(parts: PartView[], stands: string[], parameters: ParameterView[], kept: KeptComponents): Bought[] {
  const all = new Map<string, Bought>();
  for (const part of parts) {
    const times = Math.max(1, stands.filter((id) => id === part.id).length);
    const placed: { feature: FeatureView; count: number }[] = [];
    /** How many of each placed one a feature adds itself. */
    const adds = new Map<string, Map<number, number>>();
    for (const feature of part.features.filter((f) => !f.suppressed)) {
      const gear = feature.kind === 'gear' && feature.inputs.bought === true;
      if (gear || feature.kind === 'component' || feature.kind === 'standard_part') {
        const count = feature.kind !== 'standard_part' ? 1 : (points(feature.inputs.at, part, kept) ?? 1);
        if (feature.kind === 'standard_part') adds.set(feature.id, new Map([[placed.length, count]]));
        placed.push({ feature, count });
      } else if (feature.kind === 'pattern' || feature.kind === 'mirror') {
        const copies = feature.kind === 'mirror' ? 1 : (instances(feature.inputs, parameters) ?? 1) - 1;
        const own = new Map<number, number>();
        const copied = Array.isArray(feature.inputs.features) ? feature.inputs.features : [];
        for (const [at, count] of copied.flatMap((id) => [...(adds.get(String(id)) ?? [])])) own.set(at, (own.get(at) ?? 0) + count * copies);
        for (const [at, more] of own) placed[at]!.count += more;
        adds.set(feature.id, own);
      }
    }
    for (const { feature, count } of placed) {
      const item = itemOf(feature, parameters, kept);
      const key = JSON.stringify(item);
      const bought = all.get(key) ?? { item, count: 0, at: [] };
      bought.count += count * times;
      bought.at.push({ part: part.id, feature: feature.id, count: count * times });
      all.set(key, bought);
    }
  }
  const number = ({ size }: BoughtItem) => Number(size?.match(/\d+(\.\d+)?/)?.[0] ?? 0);
  return [...all.values()].sort(
    ({ item: a }, { item: b }) =>
      KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || number(a) - number(b) || (a.length_mm ?? 0) - (b.length_mm ?? 0),
  );
}
