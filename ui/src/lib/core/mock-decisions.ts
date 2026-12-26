// The mocked core's memory of a project (F-212): what
// `acw-tools/src/decisions.rs` and `acw-app/src/memory.rs` do, as far as the
// window can tell.
import { decisionOf, DECISIONS_MAX, sameDecision } from '../decisions';
import type { ChatOffer, DecisionInput, DecisionView } from './types';

/** A decision as `decisions.json` keeps it. */
export interface MockDecision extends DecisionInput {
  made: string;
}

const words = ({ decision, why }: DecisionInput) => JSON.stringify([decision, why ?? null]);

/** The list `set_decisions` makes of `entries`: one worded as before keeps its date. A sentence says why it is refused. */
export function mockDecided(entries: DecisionInput[], before: MockDecision[], now: string): MockDecision[] | string {
  if (entries.length > DECISIONS_MAX) return `there are ${entries.length} decisions, and at most ${DECISIONS_MAX} fit`;
  const list = entries.map(({ decision, why }) => decisionOf(decision, why ?? null));
  const twin = list.findIndex((entry, i) => list.slice(0, i).some((other) => sameDecision(other.decision, entry.decision)));
  if (twin >= 0) return `decisions ${list.findIndex((other) => sameDecision(other.decision, list[twin]!.decision)) + 1} and ${twin + 1} say the same`;
  return list.map((entry) => before.find((old) => words(old) === words(entry)) ?? { ...entry, made: now });
}

/** The list with what the user keeps of `offer`: in place of the decision it changes, or of one that says the same, else at the end. */
export function mockKept(list: MockDecision[], offer: ChatOffer): DecisionInput[] {
  const entry = decisionOf(offer.decision, offer.why);
  const named = list.some((it) => it.decision === offer.replaces);
  const stands = (it: MockDecision) => (named ? it.decision === offer.replaces : sameDecision(it.decision, entry.decision));
  const rest = list.filter((it) => stands(it) || !sameDecision(it.decision, entry.decision));
  return rest.some(stands) ? rest.map((it) => (stands(it) ? entry : it)) : [...rest, entry];
}

/** Whose decisions they are: the library's word, which outlives the project. */
export class MockOwn {
  private readonly known = new Set<string>();

  add(entries: DecisionInput[]): void {
    for (const entry of entries) this.known.add(words(entry));
  }

  /** The entries of `after` that `before` does not have in the same words. */
  anew(before: MockDecision[], after: MockDecision[]): MockDecision[] {
    return after.filter((entry) => !before.some((old) => words(old) === words(entry)));
  }

  view(list: MockDecision[]): DecisionView[] {
    return list.map((entry) => ({ decision: entry.decision, why: entry.why ?? null, made: entry.made, own: this.known.has(words(entry)) }));
  }
}

/** Two decisions of the user, and one that came with the project. */
export const DECIDED: MockDecision[] = [
  { decision: 'Always M3 screws in heat inserts', why: 'One key for the whole car', made: '2026-12-18T10:12:00Z' },
  { decision: 'Walls of at least 1.6 mm', made: '2026-12-19T16:40:00Z' },
  { decision: 'All parts in PETG', why: 'It stays in the sun', made: '2026-11-02T08:00:00Z' },
];

/** What an accepted `propose_decision` call offers. */
export function mockOffer(input: unknown, at: number, reply: number, list: MockDecision[], outside: boolean): ChatOffer {
  const { decision, why, replaces } = input as { decision: string; why?: string; replaces?: number };
  const entry = decisionOf(decision, why ?? null);
  const was = replaces === undefined ? null : (list[replaces - 1]?.decision ?? null);
  return { at, reply, state: 'offered', decision: entry.decision, why: entry.why ?? null, replaces: was, outside };
}
