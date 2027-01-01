// The shopping slice of the mocked core (F-706, F-409), after
// crates/acw-core/src/shopping.rs and crates/acw-tools/src/shopping.rs: what
// stands in the parts, what their holes ask for, and the prices the user
// noted. Flanges, components with threads and loose pins are left out.
import { isMade } from '../references';
import type { Analysis, Bought, BoughtItem, InputValue, ItemPrice, ParameterView, PartSlicing, PartView, ShoppingList, ShoppingRow } from './types';
import type { KeptComponents } from './mock-components';
import { mockBought } from './mock-gist';

/** What `set_prices` keeps: the core's prices.json. */
export interface MockPrices {
  currency: string;
  items: Record<string, ItemPrice>;
}

export const NO_PRICES: MockPrices = { currency: 'EUR', items: {} };

export const noShopping = (): ShoppingList => ({ printed: [], filament: [], time_s: null, untimed: 0, bought: [], passing: [], currency: 'EUR', total: 0, unpriced: [] });

const KINDS: BoughtItem['kind'][] = ['heat_insert', 'screw', 'nut', 'bearing', 'shaft', 'gear', 'component', 'part'];
const ASKS: Record<string, BoughtItem['kind']> = { heat_insert: 'heat_insert', captive_nut: 'nut', bearing_seat: 'bearing' };
/** The core's tables: an insert's thread, and the size a bare thread stands for. */
const INSERTS: Record<string, string> = { M3: 'M3x5.7', M4: 'M4x8.1' };
const threadOf = (size: string) => size.split('x')[0]!;

const key = ({ kind, size, style, length_mm, component, part }: BoughtItem) =>
  part ? `part.${part.id}` : component ? `${kind}.${component.id}` : [kind, size, style, length_mm].filter((v) => v !== null).join('.');
const total = (at: { count: number }[]) => at.reduce((sum, { count }) => sum + count, 0);

/** What the mock knows of a standard: a socket screw, a nut and an insert. */
function standardOf({ kind, style, length_mm }: BoughtItem): string | null {
  if (kind === 'screw') return length_mm === null ? null : style === 'button_head' ? 'ISO 7380-1' : style === 'countersunk' ? 'ISO 10642' : 'ISO 4762';
  if (kind === 'nut') return style === 'thin' ? 'ISO 4035' : 'ISO 4032';
  return kind === 'heat_insert' ? 'CNC Kitchen' : null;
}

/** Everything to buy: what stands in the parts, and what their holes ask for besides. */
function needed(parts: PartView[], stands: string[], parameters: ParameterView[], kept: KeptComponents): { items: Bought[]; passing: ShoppingList['passing'] } {
  const items = mockBought(parts, stands, parameters, kept);
  const bought = items.map((b) => ({ ...b, at: [...b.at] }));
  const add = (item: BoughtItem, at: Bought['at'][number]) => {
    const same = items.find((b) => key(b.item) === key(item));
    if (same) {
      same.count += at.count;
      same.at.push(at);
    } else items.push({ item, count: at.count, at: [at] });
  };
  const ends = new Map<string, Bought['at']>();
  const through = new Map<string, Bought['at']>();
  const into = (map: Map<string, Bought['at']>, thread: string, at: Bought['at'][number]) => map.set(thread, [...(map.get(thread) ?? []), at]);
  for (const { item, at } of items) {
    if (item.kind === 'heat_insert' || item.kind === 'nut') at.forEach((one) => into(ends, threadOf(item.size ?? ''), one));
  }
  for (const part of parts) {
    const times = Math.max(1, stands.filter((id) => id === part.id).length);
    for (const hole of part.features.filter((f) => f.kind === 'hole' && !f.suppressed && Array.isArray(f.inputs.at))) {
      const size = String(hole.inputs.size ?? '');
      const holes = (hole.inputs.at as InputValue[]).length * times;
      const at = { part: part.id, feature: hole.id, count: holes };
      const kind = ASKS[String(hole.inputs.kind)];
      if (hole.inputs.kind === 'tapped') into(ends, size, at);
      if (hole.inputs.kind === 'clearance') into(through, size, at);
      if (!kind) continue;
      const item: BoughtItem = { kind, size: kind === 'heat_insert' ? (INSERTS[size] ?? size) : size, style: null, length_mm: null, component: null };
      const standing = bought.filter((b) => key(b.item) === key(item)).flatMap((b) => b.at.filter((one) => one.part === part.id));
      // What stands in the part already counts once.
      const open = holes - Math.min(holes, total(standing));
      if (open === 0) continue;
      const wanted = { ...at, count: open };
      add(item, wanted);
      if (kind !== 'bearing') into(ends, threadOf(size), wanted);
    }
  }
  const screws = (thread: string) => total(items.filter((b) => b.item.kind === 'screw' && b.item.size === thread));
  for (const [thread, at] of ends) {
    const open = total(at) - screws(thread);
    if (open > 0) items.push({ item: { kind: 'screw', size: thread, style: null, length_mm: null, component: null }, count: open, at });
  }
  // F-404: a part of the project that is bought, once for each place.
  for (const { id, name } of parts.filter((part) => part.not_printed)) {
    const count = Math.max(1, stands.filter((place) => place === id).length);
    items.push({ item: { kind: 'part', size: null, style: null, length_mm: null, component: null, part: { id, name } }, count, at: [] });
  }
  const number = ({ size }: BoughtItem) => Number(size?.match(/\d+(\.\d+)?/)?.[0] ?? 0);
  items.sort(({ item: a }, { item: b }) => KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || number(a) - number(b) || (a.length_mm ?? 0) - (b.length_mm ?? 0));
  const passing = [...through].map(([thread, at]) => ({ thread, holes: total(at), screws: screws(thread), at }));
  return { items, passing: passing.filter((p) => p.holes > p.screws) };
}

/** The list of the model, whose masses `analysis` holds. */
export function mockShopping(
  parts: PartView[],
  analysis: Analysis,
  stands: string[],
  parameters: ParameterView[],
  kept: KeptComponents,
  prices: MockPrices,
): ShoppingList {
  const { items, passing } = needed(parts, stands, parameters, kept);
  const list: ShoppingList = { ...noShopping(), passing, currency: prices.currency };
  for (const part of parts.filter(isMade)) {
    const { count, mass_g, missing } = analysis.parts.find((p) => p.part === part.id)!;
    if (missing === 'empty' && items.some(({ at }) => at.some((holder) => holder.part === part.id))) continue;
    const material = part.made_for?.target?.material.name ?? null;
    list.printed.push({ part: part.id, name: part.name, count, material, mass_g: mass_g === null ? null : mass_g / count, total_g: mass_g, missing, time_s: null, total_time_s: null });
    if (material === null || missing === 'empty') continue;
    let filament = list.filament.find((f) => f.material === material);
    if (!filament) list.filament.push((filament = { material, mass_g: 0, unweighed: 0 }));
    filament.mass_g += mass_g ?? 0;
    filament.unweighed += mass_g === null ? 1 : 0;
  }
  let cents = 0;
  list.bought = items.map((bought): ShoppingRow => {
    const noted = prices.items[key(bought.item)];
    const spec = bought.item.component ? kept[bought.item.component.id]?.price : null;
    const library = spec ? { ...spec, counts: noted?.price === undefined && spec.currency === prices.currency } : null;
    const pack = noted?.pack_count ?? 1;
    const price = library?.counts ? Math.round(library.amount * 100 * pack) / 100 : (noted?.price ?? null);
    const packs = Math.ceil(bought.count / pack);
    const cost = price === null ? null : (Math.round(price * 100) * packs) / 100;
    cents += Math.round((cost ?? 0) * 100);
    return { ...bought, key: key(bought.item), standard: standardOf(bought.item), price, pack, supplier: noted?.supplier ?? null, packs, cost, library };
  });
  list.total = cents / 100;
  list.unpriced = list.bought.filter((row) => row.price === null).map((row) => row.key);
  return list;
}

/** The list with the slicer's times, as the core's `timed` puts them in. */
export function mockTimed(list: ShoppingList, slicing: PartSlicing[]): ShoppingList {
  const printed = list.printed.map((row) => {
    const time_s = slicing.find((s) => s.part === row.part)?.sliced?.time_s ?? null;
    return { ...row, time_s, total_time_s: time_s === null ? null : time_s * row.count };
  });
  const times = printed.flatMap((row) => row.total_time_s ?? []);
  const untimed = printed.filter((row) => row.total_time_s === null && row.missing !== 'empty').length;
  return { ...list, printed, time_s: times.length === 0 ? null : times.reduce((a, b) => a + b), untimed };
}

/** `set_prices`: the new prices, or where the call is wrong and why. */
export function mockSetPrices(args: Record<string, unknown>, before: MockPrices, onList: string[]): MockPrices | { field: string; message: string } {
  const { currency, items } = args as { currency?: string; items?: ItemPrice[] };
  const after: MockPrices = { currency: currency ?? before.currency, items: { ...before.items } };
  if (!/^[A-Z]{3}$/.test(after.currency)) return { field: 'currency', message: 'a currency is three capital letters, such as EUR' };
  for (const [n, given] of (items ?? []).entries()) {
    if (!onList.includes(given.item) && !(given.item in after.items)) {
      return { field: `items[${n}].item`, message: `there is nothing "${given.item}" on the shopping list` };
    }
    if (given.price !== undefined && !(given.price >= 0 && given.price <= 1_000_000)) return { field: `items[${n}]`, message: 'a price is from 0 to 1000000' };
    const { item: _item, ...noted } = given;
    if (Object.keys(noted).length === 0) delete after.items[given.item];
    else after.items[given.item] = given;
  }
  return after;
}
