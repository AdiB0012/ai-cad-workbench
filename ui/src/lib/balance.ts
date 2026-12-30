// What the whole car weighs, how that splits between its axles, whether the
// battery comes out and how long its cables are (F-406), in the words of
// Analyze mode and of the Checks tab. The core weighs and measures; this file
// words that, and turns a push of the battery into the calls that make it.
// Names come from the model and show as text (F-810).
import { massText } from './analyze-results';
import { listed, sideName } from './collisions';
import type { AxleLoads, BalanceView, BatteryView, BoughtItem, CableEnd, CableView, EditCall, NoWeight, PreviewView, Uncounted, Vec3 } from './core';
import type { CoreState } from './core-state.svelte';
import { boughtName } from './gist';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { featureName, isAlone, partName } from './names.svelte';

/** Without a project there is nothing to weigh. */
export const NO_BALANCE: BalanceView = {
  placed: false,
  waits: false,
  all: null,
  printed: { mass_g: 0, count: 0 },
  components: { mass_g: 0, count: 0 },
  standard: { mass_g: 0, count: 0 },
  missing: [],
  axles: { state: 'none' },
  wanted_pct: null,
  off_points: null,
  batteries: [],
  cables: [],
  ends: [],
};

/** The parameter that holds the share the front axle is wanted to carry, in %. */
export const WANTED = 'front_weight_pct';

/** A battery on its way: how far ahead of its place the user pushed it, in mm. Nothing in the project moves until they keep it. */
export interface Pushed {
  place: string;
  mm: number;
}

/** The two axles, where the car has two. */
export type TwoAxles = Extract<AxleLoads, { state: 'two' }>;

/** At most one decimal, and no "-0". */
export function tenths(value: number): string {
  const near = Math.abs(value) < 0.05 ? 0 : value;
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(near);
}

/** With its sign, for what comes on top. */
function signed(value: number): string {
  const near = Math.abs(value) < 0.05 ? 0 : value;
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 1, signDisplay: 'exceptZero' }).format(near);
}

/** The balance as the change that waits, or a battery on its way, leaves it; `null` while neither alters it. */
export function balanceThen(core: CoreState, draft: PreviewView | null): BalanceView | null {
  return (core.pendingChange ?? draft)?.balance ?? null;
}

/** The way ahead, from the rear axle to the front one. */
export function aheadOf({ along, rear_mm, front_mm }: TwoAxles): Vec3 {
  const way: Vec3 = [0, 0, 0];
  way[along] = front_mm < rear_mm ? -1 : 1;
  return way;
}

/** How far `battery` may be pushed back and ahead, in whole mm: its middle stays between the axles. */
export function reachOf(axles: TwoAxles, { at_mm }: BatteryView): [number, number] {
  const ahead = (to: number) => (to - at_mm[axles.along]) * aheadOf(axles)[axles.along];
  // Not "-0": the slider would say it.
  return [Math.min(0, Math.ceil(ahead(axles.rear_mm))) + 0, Math.max(0, Math.floor(ahead(axles.front_mm)))];
}

/** The call that puts the battery where it was pushed to, or `null` where it stands there already. */
export function pushCalls({ axles, batteries }: BalanceView, pushed: Pushed | null): EditCall[] | null {
  const battery = batteries.find(({ place }) => place === pushed?.place);
  if (!pushed || !battery?.moves || axles.state !== 'two' || pushed.mm === 0) return null;
  return [{ tool: 'nudge_part', input: { place: pushed.place, by_mm: aheadOf(axles).map((n) => (n === 0 ? 0 : n * pushed.mm)) } }];
}

/** A distance of a push, such as "12 mm ahead". */
export function pushText(mm: number): string {
  if (mm === 0) return t('balance.pushed.none');
  return t(mm > 0 ? 'balance.pushed.ahead' : 'balance.pushed.back', { mm: tenths(Math.abs(mm)) });
}

/** What a component at a place is called, or one in the part there. */
export function thingAt(core: CoreState, { place, item }: { place: string; item?: string | null }): string {
  const part = core.places.find((one) => one.place === place)?.part ?? place;
  return sideName({ place, part, item: item ?? null, body: null, faces: [] });
}

/** The shares of the two axles, such as "43.2 : 56.8". */
export function splitText(axles: AxleLoads): string | null {
  const split = axles.state === 'two' ? axles.split : null;
  if (!split) return null;
  // They add up to 100 as they are written, too.
  const front = Math.round(split.front_pct * 10) / 10;
  return t('balance.split', { front: tenths(front), rear: tenths(100 - front) });
}

/** What the front axle carries beside what it should. */
export function wantedText({ off_points, wanted_pct }: BalanceView): string {
  if (wanted_pct === null) return '';
  if (off_points === null) return t('balance.holds');
  return t(off_points > 0 ? 'balance.tooMuch' : 'balance.tooLittle', { points: tenths(Math.abs(off_points)) });
}

/** The lines of the centre of mass, as a driver sees it. */
export function centreLines(axles: AxleLoads): [string, string][] {
  const centre = axles.state === 'two' ? axles.centre : null;
  if (!centre) return [];
  const { ahead_mm, left_mm, above_mm } = centre;
  const far = (value: number) => t('balance.mm', { mm: tenths(value) });
  return [
    [t(ahead_mm < 0 ? 'balance.behindRear' : 'balance.aheadOfRear'), far(Math.abs(ahead_mm))],
    [t(Math.abs(left_mm) < 0.05 ? 'balance.inMiddle' : left_mm > 0 ? 'balance.left' : 'balance.right'), far(Math.abs(left_mm))],
    [t('balance.aboveGround'), far(above_mm)],
  ];
}

/** What the sum is made of. */
export function sumLines({ printed, components, standard }: BalanceView): [string, string][] {
  const rows = [
    ['balance.printed', printed],
    ['balance.components', components],
    ['balance.standard', standard],
  ] as const;
  return rows.filter(([, { count }]) => count > 0).map(([key, { mass_g, count }]) => [t(key, { count }), massText(mass_g)]);
}

const WHY: Record<NoWeight, MessageKey> = {
  unknown: 'balance.why.unknown',
  no_target: 'analyze.missing.noTarget',
  not_built: 'analyze.missing.notBuilt',
  waits: 'analyze.missing.waits',
  empty: 'analyze.missing.empty',
  refused: 'analyze.missing.refused',
  nowhere: 'balance.why.nowhere',
  not_drawn: 'balance.why.notDrawn',
};

/** One thing that is not in the sum: what it is, and why. */
export interface MissingRow {
  key: string;
  name: string;
  why: string;
}

function missingName({ part, item, count }: Uncounted): string {
  const many = (name: string) => (count > 1 ? t('balance.times', { name, count }) : name);
  if (!item) return many(part === null ? '' : partName(part));
  // A component that stands by itself is named as its part is.
  if (part === null || isAlone(part)) return many(part === null ? boughtName(item) : partName(part));
  return t('clash.item', { item: many(boughtName(item)), at: partName(part) });
}

export function missingRows({ missing }: BalanceView): MissingRow[] {
  return missing.map((one, i) => ({
    key: `${i} ${one.why}`,
    name: missingName(one),
    why: one.mass_g === null || one.why === 'waits' ? t(WHY[one.why]) : t('balance.whyWith', { why: t(WHY[one.why]), mass: massText(one.mass_g) }),
  }));
}

/** Whether a battery comes out with nothing else taken off. */
export interface Access {
  status: 'pass' | 'warn' | 'none';
  text: string;
}

export function accessOf({ assemblyOrder, balance }: CoreState, battery: Pick<BatteryView, 'place' | 'item'>): Access {
  if (assemblyOrder.state !== 'checked' || assemblyOrder.waits) return { status: 'none', text: t('balance.access.checking') };
  // One that stands there by itself is all there is at its place.
  const found = assemblyOrder.batteries.find(({ what }) => what.place === battery.place && (battery.item === null || what.item === battery.item));
  if (!found) return { status: 'none', text: t('balance.access.unknown') };
  if (found.by.length === 0) return { status: 'pass', text: found.way ? t('balance.access.free', { way: wayWord(found.way, balance.axles) }) : t('balance.access.freeAnyway') };
  return { status: 'warn', text: t('balance.access.blocked', { by: listed([...new Set(found.by.map(sideName))]) }) };
}

/** A straight way out, as a driver sees it. */
function wayWord(way: Vec3, axles: AxleLoads): string {
  if (Math.abs(way[2]) > 0.99) return t(way[2] > 0 ? 'balance.way.up' : 'balance.way.down');
  if (axles.state !== 'two') return t('balance.way.side');
  const [x, y] = aheadOf(axles);
  const [ahead, left] = [way[0] * x + way[1] * y, way[1] * x - way[0] * y];
  if (Math.abs(ahead) > 0.99) return t(ahead > 0 ? 'balance.way.ahead' : 'balance.way.back');
  if (Math.abs(left) > 0.99) return t(left > 0 ? 'balance.way.left' : 'balance.way.right');
  return t('balance.way.slanted');
}

/** A component a cable can go to: names the end in a list, and says which it is. */
export const endKey = ({ place, item }: { place: string; item?: string | null }): string => JSON.stringify([place, item ?? null]);

export function endOf(key: string): CableEnd {
  const [place, item] = JSON.parse(key) as [string, string | null];
  return item === null ? { place } : { place, item };
}

/** What a list of components calls one: what it is at its place, and the component itself where that says more. */
export function endName(core: CoreState, end: { place: string; item: string | null; component: BoughtItem }): string {
  const [here, component] = [thingAt(core, end), boughtName(end.component)];
  return here.includes(component) ? here : t('balance.cable.end', { here, component });
}

/** The name of a new cable, as the project keeps it: from the two ends it has. */
export function cableName(core: CoreState, from: CableEnd, to: CableEnd, taken: readonly string[]): string {
  const word = ({ place, item }: CableEnd) => {
    const part = core.places.find((one) => one.place === place)?.part ?? place;
    return (item === undefined ? place : featureName(part, item)).toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^[_\d]+|_+$/g, '');
  };
  const made = [word(from), word(to)].filter(Boolean).join('_to_').slice(0, 56) || 'cable';
  return [made, ...Array.from({ length: taken.length + 1 }, (_, i) => `${made}_${i + 2}`)].find((name) => !taken.includes(name))!;
}

/** How long to cut a cable, and what that rests on. */
export function cableText({ run, margin_pct }: CableView): { cut: string; detail: string } {
  if (!run) return { cut: t('balance.cable.none'), detail: t('balance.cable.noneWhy') };
  return {
    cut: t('balance.cable.cut', { mm: run.cut_mm }),
    detail: t('balance.cable.way', { mm: Math.round(run.way_mm), margin: tenths(margin_pct) }),
  };
}

/** How exact the sum and the split are, or '' while there is none. */
export function exactText({ all, axles }: BalanceView): string {
  if (!all) return '';
  const split = axles.state === 'two' ? axles.split : null;
  const words = { mass: tenths(all.off_g), points: tenths(split?.off_points ?? 0) };
  return t(split ? 'balance.exactSplit' : 'balance.exact', words);
}

/** How a battery changes the split when it goes 10 mm ahead. */
export function stepText({ mass_g, points_per_10_mm }: BatteryView): string {
  if (mass_g === null) return t('balance.battery.noMass');
  return points_per_10_mm === null ? t('balance.battery.noAxles') : t('balance.battery.step', { points: signed(points_per_10_mm) });
}

/** A row of the Checks tab about the balance. */
export interface BalanceRow {
  key: string;
  status: 'pass' | 'warn' | 'none';
  label: string;
  detail: string;
}

/** The rows of the Checks tab: the split where one is wanted, and whether each battery comes out. */
export function balanceRows(core: CoreState): BalanceRow[] {
  const { balance } = core;
  if (!balance.placed) return [];
  const rows: BalanceRow[] = [];
  if (balance.wanted_pct !== null) {
    const label = t('balance.row.split');
    const words = { is: splitText(balance.axles) ?? '', wanted: tenths(balance.wanted_pct), off: wantedText(balance), count: balance.missing.length };
    if (words.is === '') rows.push({ key: 'balance', status: 'none', label, detail: t('balance.row.unknown', words) });
    else if (balance.waits) rows.push({ key: 'balance', status: 'none', label, detail: t('balance.row.waits', words) });
    // What is missing can be one screw that nobody drew, so a split that is
    // off warns all the same. One that holds without it is not known to hold.
    else if (balance.missing.length > 0) rows.push({ key: 'balance', status: balance.off_points === null ? 'none' : 'warn', label, detail: t(balance.off_points === null ? 'balance.row.incomplete' : 'balance.row.offSoFar', words) });
    else rows.push({ key: 'balance', status: balance.off_points === null ? 'pass' : 'warn', label, detail: t(balance.off_points === null ? 'balance.row.holds' : 'balance.row.off', words) });
  }
  for (const battery of balance.batteries) {
    const { status, text } = accessOf(core, battery);
    rows.push({ key: `battery ${endKey(battery)}`, status, label: t('balance.row.battery', { battery: thingAt(core, battery) }), detail: text });
  }
  return rows;
}
