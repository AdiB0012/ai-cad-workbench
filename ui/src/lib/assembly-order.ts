// Whether the placed parts can be put together (F-112): what no key, no
// soldering iron and no straight way reaches, in the words of the Checks tab
// and as the viewport shows it. The core takes the assembly apart and says
// what stays stuck; this file words that. Names come from the model and show
// as text (F-810).
import { bodiesOf, listed, mm, sideName, toggleFinding } from './collisions';
import type { AssemblyOrderView, CollisionSide, Unreachable } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import type { View } from './view.svelte';
import type { ClashDrawing } from './viewport/clash';
import type { Stand } from './viewport/stands';

/** Without a project, or a part at a place, there is nothing to put together. */
export const NO_ORDER: AssemblyOrderView = {
  state: 'nothing',
  findings: [],
  steps: [],
  batteries: [],
  screw_count: 0,
  insert_count: 0,
  part_count: 0,
  not_looked_at: [],
  waits: false,
  open_count: 0,
};

/** Names a finding as long as the same thing is stuck, whatever is in its way. No collision has such a name. */
export function orderKey({ kind, what }: Pick<Unreachable, 'kind' | 'what'>): string {
  return `${kind} ${what.place}/${what.item ?? ''}`;
}

/** The finding the viewport shows, or `null` when there is none, such as after an edit that ended it. */
export function orderShown(core: CoreState, view: View): Unreachable | null {
  return view.clash === null ? null : (core.assemblyOrder.findings.find((found) => orderKey(found) === view.clash) ?? null);
}

/** What is in the way, each thing once: a part may have several bodies there. */
function inTheWay(by: CollisionSide[]): string {
  return listed([...new Set(by.map(sideName))]);
}

/** What is stuck, in short. */
export function orderLabel({ kind }: Unreachable): string {
  return t(`order.${kind}`);
}

/** What is stuck, by its name, and what is in its way. */
export function orderDetail({ kind, what, by, tool }: Unreachable): string {
  const names = { what: sideName(what), by: inTheWay(by) };
  if (!tool) return t('order.straight', names);
  return t(kind === 'insert' ? 'order.iron' : 'order.key', { ...names, free: mm(tool.free_mm), needs: mm(tool.needs_mm) });
}

/** What the card over the view says of the finding it shows. */
export function orderLine(found: Unreachable): string {
  return t('order.line', { label: orderLabel(found), detail: orderDetail(found) });
}

/** How the assembly as a whole does: the row above its findings. */
export interface OrderSummary {
  status: 'pass' | 'warn' | 'none';
  detail: string;
}

/** The words for one and for several of each kind that is stuck. */
const OUT: Record<Unreachable['kind'], [MessageKey, MessageKey]> = {
  screw: ['order.screwOut', 'order.screwsOut'],
  insert: ['order.insertOut', 'order.insertsOut'],
  bought: ['order.boughtOut', 'order.boughtsOut'],
  part: ['order.partOut', 'order.partsOut'],
};

export function orderSummary(view: AssemblyOrderView): OrderSummary {
  const { state, findings, screw_count, insert_count, not_looked_at } = view;
  if (state === 'checking') return { status: 'none', detail: t('order.checking') };
  const count = (n: number, [one, more]: [MessageKey, MessageKey]) => (n === 0 ? [] : [t(n === 1 ? one : more, { count: n })]);
  if (findings.length > 0) {
    const kinds = Object.keys(OUT) as Unreachable['kind'][];
    return { status: 'warn', detail: kinds.flatMap((kind) => count(findings.filter((found) => found.kind === kind).length, OUT[kind])).join(' ') };
  }
  // What nobody could look at may be stuck, so nothing says that all is well.
  if (not_looked_at.length > 0) return { status: 'none', detail: t('order.someNot') };
  const reached = [...count(screw_count, ['order.oneScrew', 'order.screws']), ...count(insert_count, ['order.oneInsert', 'order.inserts'])];
  return { status: 'pass', detail: [...reached, t('order.parts')].join(' ') };
}

/** `found` as the scene draws it over the bodies `stands`: the way of its tool to what stops it, or the two things alone. What it is about is solid, since a see-through screw is as good as gone. */
export function orderDrawing({ what, by, tool }: Unreachable, stands: Stand[]): ClashDrawing {
  const keys = (sides: CollisionSide[]) => new Set(sides.flatMap((side) => bodiesOf(stands, side).map(({ key }) => key)));
  // A part goes in with all that is in it.
  const own = what.item === null ? new Set(stands.filter(({ place }) => place === what.place).map(({ key }) => key)) : keys([what]);
  return {
    kind: 'close',
    things: [own, keys(by)],
    solid: true,
    shape: null,
    gap: tool && [tool.from_mm, tool.at_mm],
    faces: [],
    at: tool?.at_mm ?? null,
    reach: 0,
  };
}

/** Shows a finding in the viewport, or ends it when it shows already. */
export function toggleOrder(view: View, found: Unreachable): void {
  toggleFinding(view, orderKey(found), [found.what, ...found.by].map(({ part }) => part));
}
