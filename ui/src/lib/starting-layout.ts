// The layout a project started from (F-413; docs/architecture.md, "Layouts
// to start from"): its slots for bought components and its rules, as the
// project panel words them, and the picture of a layout that the dialog for
// a new project offers. The core decides whether a rule holds.
import type { ComponentView, EditCall, LayoutOffer, LayoutShape, LayoutView, RuleMiss, RuleView, SlotView } from './core';
import { componentTitle } from './component-text';
import { mm } from './collisions';
import { t } from './i18n/index.svelte';

/** The most characters of the reason to let go of a rule, as `set_layout_rule@1` takes them. */
export const WHY_CHARS = 300;

/** A component of the library that a slot can take. */
export interface Candidate {
  id: string;
  name: string;
}

/** What the library has for `slot`: what the layout proposes comes first, the rest by name. */
export function candidates(slot: Pick<SlotView, 'kinds' | 'proposed'>, library: readonly ComponentView[]): Candidate[] {
  const fitting = library.flatMap(({ id, spec }) => (spec && slot.kinds.includes(spec.category) ? [{ id, name: componentTitle(spec) }] : []));
  const first = (one: Candidate) => (one.id === slot.proposed ? 0 : 1);
  return fitting.sort((a, b) => first(a) - first(b) || a.name.localeCompare(b.name));
}

/** The call that puts `component` in `slot`. */
export function fillCall(slot: Pick<SlotView, 'input'>, component: string): EditCall {
  return { tool: 'place_part', input: { ...slot.input, component } };
}

/** Whether the rules hold, in the row of the assembly's checks (F-411). One that the project let go of holds nothing. */
export function rulesCheck({ rules }: Pick<LayoutView, 'rules'>): { status: 'pass' | 'warn'; detail: string } {
  const [missed, held] = [rules.filter((rule) => rule.miss !== null), rules.filter((rule) => rule.miss === null && rule.left === null)];
  const count = String(rules.length);
  if (missed.length === 1) return { status: 'warn', detail: t('layouts.oneMissed', { rule: missed[0]!.text }) };
  if (missed.length > 1) return { status: 'warn', detail: t('layouts.someMissed', { missed: String(missed.length), count }) };
  return { status: 'pass', detail: held.length === rules.length ? t('layouts.allHold', { count }) : t('layouts.someHold', { held: String(held.length), count }) };
}

/**
 * What `who` asks for with a call of `set_layout_rule`, or `null` for any
 * other call and for a rule the project does not have. The rule stands in
 * quotes, so one that holds quotes or lines of its own shows by its id: a
 * project may come from elsewhere (NF-12).
 */
export function ruleAsked(who: string, tool: string, input: unknown, rules: readonly Pick<RuleView, 'id' | 'text'>[]): string | null {
  if (tool.split('@')[0] !== 'set_layout_rule') return null;
  const { rule, keep } = (input ?? {}) as { rule?: unknown; keep?: unknown };
  const asked = rules.find((one) => one.id === rule);
  if (!asked || typeof keep !== 'boolean') return null;
  const text = /["“”„«»\p{Cc}]/u.test(asked.text) ? asked.id : asked.text;
  return t(keep ? 'layouts.askKeep' : 'layouts.askLeave', { who, rule: text });
}

/** What a rule misses, in a sentence. */
export function missText(miss: RuleMiss, slots: readonly Pick<SlotView, 'id' | 'name'>[]): string {
  if (miss.why === 'elsewhere') return t('layouts.miss.elsewhere', { slot: slots.find((slot) => slot.id === miss.slot)?.name ?? miss.slot });
  if (miss.why === 'unreadable') return t('layouts.miss.unreadable');
  const is = mm(miss.is_mm);
  const [least, most] = [miss.least_mm, miss.most_mm].map((bound) => (bound === undefined ? null : mm(bound)));
  if (least && most) return least === most ? t('layouts.miss.exactly', { is, most }) : t('layouts.miss.between', { is, least, most });
  return least ? t('layouts.miss.least', { is, least }) : t('layouts.miss.most', { is, most: most ?? '' });
}

/** A box of the picture, with its corner as SVG takes it. */
export interface Box {
  kind: LayoutShape['kind'];
  slot: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** How far the picture reaches beyond its shapes, in mm. */
const EDGE_MM = 12;

/**
 * The picture of a layout from above, in mm, with its front to the right: Y
 * points up on it, as on a drawing. `null` for a layout without one.
 */
export function pictureOf({ picture }: Pick<LayoutOffer, 'picture'>): { viewBox: string; boxes: Box[] } | null {
  if (picture.length === 0) return null;
  const boxes = picture.map(({ kind, slot, at_mm: [x, y], size_mm: [width, height] }): Box => ({ kind, slot, x: x - width / 2, y: -y - height / 2, width, height }));
  const left = Math.min(...boxes.map((box) => box.x)) - EDGE_MM;
  const top = Math.min(...boxes.map((box) => box.y)) - EDGE_MM;
  const right = Math.max(...boxes.map((box) => box.x + box.width)) + EDGE_MM;
  const bottom = Math.max(...boxes.map((box) => box.y + box.height)) + EDGE_MM;
  return { viewBox: [left, top, right - left, bottom - top].map((n) => Number(n.toFixed(2))).join(' '), boxes };
}
