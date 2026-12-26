// What the project remembers (F-212, D-17; architecture, "Project memory"):
// the user's decisions as the project panel changes them, and what of them
// can be kept. Each change is a function from the list to the changed list,
// so it is made on the list as it is when the edit is sent and never takes
// back the one before it. The core checks every list it is given.
import type { DecisionInput, DecisionView } from './core';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { lockedBy } from './menu/design-bar';

/** The most decisions a project keeps, and the most characters of one and of its reason, as the tools take them. */
export const DECISIONS_MAX = 20;
export const DECISION_CHARS = 200;

/** One edit: it gets the list as the edits before it left it. A list that comes back the same is no edit. */
export type DecisionsChange = (list: DecisionInput[]) => DecisionInput[];

/** A text as the core keeps it: one line with single spaces. */
export function oneLine(text: string): string {
  return text.trim().replace(/\s+/g, ' ');
}

/** Whether two texts decide the same, as the core tells it: capitals, spaces and a full stop at the end tell none apart. */
export function sameDecision(a: string, b: string): boolean {
  const plain = (text: string) => oneLine(text).replace(/[.!]+$/, '').toLowerCase();
  return plain(a) === plain(b);
}

/** A decision as `set_decisions` takes it. */
export function decisionOf(decision: string, why: string | null): DecisionInput {
  const reason = oneLine(why ?? '');
  return { decision: oneLine(decision), ...(reason === '' ? {} : { why: reason }) };
}

/** The list the core shows, as `set_decisions` takes it back. */
export function decisionsOf(views: DecisionView[]): DecisionInput[] {
  return views.map(({ decision, why }) => decisionOf(decision, why));
}

export function sameList(a: DecisionInput[], b: DecisionInput[]): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

export const addDecision =
  (entry: DecisionInput): DecisionsChange =>
  (list) => [...list, entry];

/** Puts `entry` in the place of the decision that reads `was`, as the core shows it. One that is gone by now is not made anew. */
export const changeDecision =
  (was: string, entry: DecisionInput): DecisionsChange =>
  (list) =>
    list.map((it) => (it.decision === oneLine(was) ? entry : it));

export const removeDecision =
  (was: string): DecisionsChange =>
  (list) =>
    list.filter((it) => it.decision !== oneLine(was));

/** Why the list cannot keep `text`, in place of the decision that reads `was` where there is one; `null` when it can. */
export function decisionProblem(text: string, views: DecisionView[], was: string | null): MessageKey | null {
  const others = views.filter((it) => it.decision !== was);
  if (others.some((it) => sameDecision(it.decision, text))) return 'decisions.twice';
  return others.length >= DECISIONS_MAX ? 'decisions.full' : null;
}

/** Why no decision can be kept or changed now, or `null`: as every hand edit, and while a tool of the assistant waits for the user. */
export function decisionsLocked(core: CoreState): MessageKey | null {
  return lockedBy(core) ?? (core.chat.waiting === 'confirmation' ? 'decisions.toolWaits' : null);
}
