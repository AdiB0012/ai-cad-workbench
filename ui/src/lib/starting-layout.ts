// The layout a project started from (F-413; docs/architecture.md, "Layouts
// to start from"): its slots for bought components and its rules, as the
// project panel words them, and the picture of a layout that the dialog for
// a new project offers. The core decides whether a rule holds.
import type { BesideView, ComponentView, EditCall, LayoutOffer, LayoutShape, LayoutView, RuleMiss, RuleView, SlotView } from './core';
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

/** Why a component is not in the place that a slot has for it, in a sentence: one that a part holds, or one that was moved. */
export function besideText({ why, off_mm }: Pick<BesideView, 'why' | 'off_mm'>): string {
  // Less than shows is not nothing.
  return why === 'off' ? t('layouts.beside.off', { off: mm(Math.max(off_mm ?? 0, 0.01)) }) : t(`layouts.beside.${why}`);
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

/** The room a number of two digits takes on the picture, in mm. */
const NUMBER = { width: 18, height: 12 };

/** In how many steps a number may leave the middle of its shape, along each side. */
const STEPS = 16;

const meet = (a: Omit<Box, 'kind' | 'slot'>, b: Omit<Box, 'kind' | 'slot'>) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/**
 * Where the middle of the number of the shape `at` goes: the middle of the
 * shape, or the nearest point to it that no shape drawn later covers. In a car
 * the shocks lie over the motor.
 */
export function numberAt(boxes: Box[], at: number): { x: number; y: number } {
  const box = boxes[at]!;
  const above = boxes.slice(at + 1);
  const shares = Array.from({ length: STEPS - 1 }, (_, i) => (i + 1) / STEPS);
  const points = shares.flatMap((u) => shares.map((v) => ({ x: box.x + u * box.width, y: box.y + v * box.height })));
  const middle = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const away = (point: { x: number; y: number }) => Math.hypot(point.x - middle.x, point.y - middle.y);
  // It stays within a shape that has room for it.
  const within = (size: number, from: number, middle: number, room: number) => size < room || (middle - room / 2 >= from && middle + room / 2 <= from + size);
  const free = points
    .filter(({ x, y }) => within(box.width, box.x, x, NUMBER.width) && within(box.height, box.y, y, NUMBER.height))
    .filter(({ x, y }) => !above.some((other) => meet(other, { x: x - NUMBER.width / 2, y: y - NUMBER.height / 2, ...NUMBER })));
  return free.reduce((best, point) => (away(point) < away(best) ? point : best), free[0] ?? middle);
}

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
