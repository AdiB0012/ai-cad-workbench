// What the joint picker asks for a kind of joint, and the call it makes
// (F-507). Which kinds fit, how strong they are and every size come from
// `suggest_joints` and `add_joint` (AD-04); this only words and orders them.
import type { AddedJoint, JointKind, JointOption, NeedsSupport, PartView } from '../core/types';
import { locale, t, type MessageKey } from '../i18n/index.svelte';
import type { JointWish } from '../menu/cuts';
import { partName } from '../names.svelte';
import type { Piece } from './pieces';

/**
 * What a kind lets the user choose beside its fit (Appendix A, 2.23):
 * `count` for one that stands in several places, `flip` for one that has two
 * sides to stand on or to open to, `screw` for a screwed one.
 */
const ASKS: Record<JointKind, readonly ('count' | 'flip' | 'screw')[]> = {
  screw_flange: ['count', 'screw', 'flip'],
  pins: ['count'],
  glue_tabs: ['count', 'flip'],
  lap: ['flip'],
  scarf: ['flip'],
  finger: ['count'],
  puzzle: ['count'],
  bow_tie: ['count', 'flip'],
  dovetail: ['count'],
  slide_catch: ['count', 'flip'],
  v_guide: [],
  tongue_groove: [],
};

export function asks(kind: JointKind, field: 'count' | 'flip' | 'screw'): boolean {
  return ASKS[kind].includes(field);
}

/** The most places a joint may have (Appendix A, 2.23). */
export const MOST_PLACES = 12;

/** Whether the pieces must come apart again: `null` when the user does not mind. */
export type Apart = boolean | null;

/**
 * The kinds the picker shows, in the order it shows them: those that fit
 * before those that do not. When the pieces must come apart, a joint that
 * holds only with glue is no choice.
 */
export function listed(joints: JointOption[], apart: Apart): JointOption[] {
  const shown = joints.filter((joint) => apart !== true || joint.comes_apart);
  return [...shown.filter((joint) => joint.fits), ...shown.filter((joint) => !joint.fits)];
}

/** The joint the picker shows as picked: the user's while it fits, else the recommended one. */
export function pickedOf(joints: JointOption[], chosen: JointKind | null): JointOption | null {
  return joints.find((joint) => joint.fits && joint.kind === chosen) ?? joints.find((joint) => joint.fits && joint.recommended) ?? null;
}

/** A length as the picker shows it: to 0.01 mm, without zeros at the end (NF-21). */
export function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 2, useGrouping: false }).format(value);
}

export function jointName(kind: JointKind): string {
  return t(`joint.${kind}`);
}

/** Why a kind does not fit, in the window's language. */
export function whyNot(joint: JointOption, thickness_mm: number): string {
  const thickness = mm(thickness_mm);
  switch (joint.why_not) {
    case 'too_thin':
      return t('joint.why.too_thin', { thickness, least: mm(joint.least_mm ?? 0) });
    case 'too_thick':
      return t('joint.why.too_thick', { thickness, most: mm(joint.most_mm ?? 0) });
    default:
      return joint.why_not ? t(`joint.why.${joint.why_not}`) : t('joint.why.other');
  }
}

const STRENGTHS: MessageKey[] = ['joint.weak', 'joint.medium', 'joint.strong'];

export function strengthName(joint: JointOption): string {
  return t(STRENGTHS[joint.strength - 1] ?? 'joint.medium');
}

/** Whether a joint comes apart and what holds it, in the few words a card has room for. */
export function holds(joint: JointOption): string {
  if (!joint.comes_apart) return t('joint.card.glued');
  if (joint.screws) return t('joint.card.screws');
  return t(joint.kind === 'bow_tie' ? 'joint.card.key' : 'joint.card.apart');
}

/** What a joint takes besides the two pieces, in a few words. */
export function needs(joint: JointOption): string {
  const all: MessageKey[] = [];
  if (joint.screws) all.push('joint.needs.screws');
  if (joint.kind === 'bow_tie') all.push('joint.needs.key');
  if (joint.kind === 'pins') all.push('joint.needs.pins');
  if (joint.glue === 'needed') all.push('joint.needs.glue');
  if (joint.glue === 'for_strength') all.push('joint.needs.glueForStrength');
  return all.length > 0 ? all.map((key) => t(key)).join(', ') : t('joint.needs.nothing');
}

/** The pieces that need support for a joint on the side of the cut the user chose, and why (F-504). */
export function supports(joint: JointOption, flip: boolean): NeedsSupport[] {
  return (flip && asks(joint.kind, 'flip') ? joint.needs_support_flipped : undefined) ?? joint.needs_support ?? [];
}

/**
 * Which piece needs support for a joint and why, in words, and what helps: the other side of the
 * cut where that needs none, or else a piece with its other side on the plate. Empty where no
 * piece needs any.
 */
export function supportWhy(joint: JointOption, flip: boolean, a: Piece, b: Piece): string {
  const needs = supports(joint, flip);
  const [first, second] = needs;
  if (!first) return '';
  const nameOf = (need: NeedsSupport) => partName((need.piece === 'a' ? a : b).part);
  const reasonOf = (need: NeedsSupport) => t(`joint.support.${need.why}`);
  const lines =
    second?.why === first.why
      ? [t('joint.support.both', { reason: reasonOf(first) })]
      : needs.map((need) => t('joint.support.one', { part: nameOf(need), reason: reasonOf(need) }));
  const hasOther = asks(joint.kind, 'flip') && joint.needs_support_flipped !== undefined;
  const turns = needs.filter((need) => need.turn_over);
  if (hasOther && supports(joint, !flip).length === 0) lines.push(t(flip ? 'joint.support.unflip' : 'joint.support.flip'));
  else if (turns.length === 2) lines.push(t('joint.support.turnBoth'));
  else lines.push(...turns.map((need) => t('joint.support.turn', { part: nameOf(need) })));
  return lines.join(' ');
}

/** The lowest `joint_<n>` that starts the id of no feature of the two pieces, and of no part. */
export function freeJointId(pieces: Piece[], parts: PartView[]): string {
  const used = [
    ...parts.map((part) => part.id),
    ...parts.filter((part) => pieces.some((piece) => piece.part === part.id)).flatMap((part) => part.features.map((f) => f.id)),
  ];
  let n = 1;
  while (used.some((id) => id === `joint_${n}` || id.startsWith(`joint_${n}_`))) n += 1;
  return `joint_${n}`;
}

/** What the user typed for the picked kind. An empty text leaves the choice to the app. */
export interface Typed {
  id: string;
  intent: string;
  count: string;
  fit: string;
  screw: string;
  flip: boolean;
}

/** What the user asked of a joint of `kind` beside its fit, or `null` while a field holds what the tools cannot take. */
export function wishFor(kind: JointKind, typed: Pick<Typed, 'count' | 'screw' | 'flip'>): JointWish | null {
  const [count, screw] = [typed.count.trim(), typed.screw.trim()];
  const wish: JointWish = { kind };
  if (asks(kind, 'count') && count !== '') {
    const places = Number(count);
    if (!Number.isInteger(places) || places < 1 || places > MOST_PLACES) return null;
    wish.count = places;
  }
  if (asks(kind, 'screw') && screw !== '') wish.screw = screw;
  if (asks(kind, 'flip') && typed.flip) wish.flip = true;
  return wish;
}

/** The input of `add_joint` for `kind`, or `null` while a field holds what the tool cannot take. */
export function inputFor(kind: JointKind, a: Piece, b: Piece, typed: Typed): Record<string, unknown> | null {
  const [id, intent, wish] = [typed.id.trim(), typed.intent.trim(), wishFor(kind, typed)];
  if (id === '' || intent === '' || !wish) return null;
  return { id, intent, a, b, ...wish, ...(typed.fit !== '' && { fit: typed.fit }) };
}

/** What the user needs to know once the joint is built: what to buy, print and glue, and which piece grew. */
export function afterwards(added: AddedJoint, a: Piece, b: Piece): string[] {
  const lines: string[] = [];
  const bought = added.buy.map(({ what, size, count }) => t(`joint.buy.${what}`, { count: String(count), size }));
  if (bought.length > 0) lines.push(t('joint.buy', { list: bought.join(', ') }));
  for (const { part, count } of added.print) {
    lines.push(t('joint.print', { part: partName(part), count: String(count) }));
  }
  for (const [side, piece] of [['a', a], ['b', b]] as const) {
    const need = added.needs_support.find((need) => need.piece === side);
    if (need) lines.push(t(need.turn_over ? 'joint.support.printOrTurn' : 'joint.support.print', { part: partName(piece.part) }));
  }
  if (added.glue === 'needed') lines.push(t('joint.glue.needed'));
  if (added.glue === 'for_strength') lines.push(t('joint.glue.for_strength'));
  if (bought.length === 0 && added.print.length === 0 && added.glue === 'none') lines.push(t('joint.nothingToBuy'));
  for (const [piece, longer] of [[a, added.adds_mm], [b, added.adds_b_mm ?? 0]] as const) {
    if (longer > 0) lines.push(t('joint.longer', { part: partName(piece.part), mm: mm(longer) }));
  }
  return lines;
}
