// The project plan as the window edits it (F-901; architecture, "Project
// plan"): the changes a user makes to it, in the plan view and in the card
// of a plan the assistant proposed. Each is a function from the plan to the
// changed plan, so it is made on the plan as it is when the edit is sent and
// never takes back the one before it. The core checks every plan it is given
// and works out where each entry stands; nothing here decides that.
import type { PartView, PlanItemView, PlannedItem, PlannedQuestion, ProjectPlan, ProjectPlanView } from './core';
import { newPart } from './menu/shapes';
import type { MessageKey } from './i18n/index.svelte';
import { nameTaken, readable, tidied } from './names.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** The most characters of a note, a question or an answer, as the tools take them. */
export const TEXT_MAX = 500;

/** A plan with both of its lists. */
export interface Plan {
  items: PlannedItem[];
  questions: PlannedQuestion[];
}

/** One edit: it gets the plan as the edits before it left it. A plan that comes back the same is no edit. */
export type PlanChange = (plan: Plan) => Plan;

/** The plan as the tools and the cards give it, with nothing left out by being empty. */
export function whole(plan: ProjectPlan | null): Plan {
  return { items: plan?.items ?? [], questions: plan?.questions ?? [] };
}

/** An entry without the fields that say nothing, so two entries that mean the same read the same. */
function tidyItem({ id, name, task, needs, note, done }: PlannedItem): PlannedItem {
  return {
    id,
    ...(name ? { name } : {}),
    ...(task ? { task } : {}),
    ...(needs?.length ? { needs } : {}),
    ...(note?.trim() ? { note: note.trim() } : {}),
    ...(done ? { done } : {}),
  };
}

function tidyQuestion({ id, question, proposal, blocks, answer }: PlannedQuestion): PlannedQuestion {
  return {
    id,
    question: question.trim(),
    proposal: proposal.trim(),
    ...(blocks?.length ? { blocks } : {}),
    ...(answer?.trim() ? { answer: answer.trim() } : {}),
  };
}

export function tidy({ items, questions }: Plan): Plan {
  return { items: items.map(tidyItem), questions: questions.map(tidyQuestion) };
}

/** The plan the core shows, as `set_project_plan` takes it back. */
export function planOf(view: ProjectPlanView): Plan {
  return tidy({
    items: view.items.map(({ id, planned_name, task, needs, note, done }) => ({
      id,
      name: planned_name ?? undefined,
      task,
      needs,
      note: note ?? undefined,
      done,
    })),
    questions: view.questions.map((q) => ({ ...q, answer: q.answer ?? undefined })),
  });
}

export function samePlan(a: Plan, b: Plan): boolean {
  return JSON.stringify(tidy(a)) === JSON.stringify(tidy(b));
}

/** What an entry is called: a part of the project by its own name, any other by the plan's (D-03). */
export function entryName(item: PlannedItem, parts: readonly PartView[]): string {
  const part = item.task ? undefined : parts.find((p) => p.id === item.id);
  return part?.name ?? item.name ?? readable(item.id);
}

/** Puts `item` at the end of the plan. */
export const addItem =
  (item: PlannedItem): PlanChange =>
  (plan) =>
    plan.items.some((i) => i.id === item.id) ? plan : { ...plan, items: [...plan.items, item] };

/** Changes fields of the entry `id`; one that is gone stays gone. */
export const setItem =
  (id: string, fields: Partial<Omit<PlannedItem, 'id'>>): PlanChange =>
  (plan) => ({ ...plan, items: plan.items.map((item) => (item.id === id ? { ...item, ...fields } : item)) });

/** Takes the entry `id` out, also where others name it. */
export const removeItem =
  (id: string): PlanChange =>
  (plan) => ({
    items: plan.items.filter((item) => item.id !== id).map((item) => ({ ...item, needs: item.needs?.filter((n) => n !== id) })),
    questions: plan.questions.map((q) => ({ ...q, blocks: q.blocks?.filter((b) => b !== id) })),
  });

/** Moves the entry `id` behind `after`, or to the front for `null`. */
export const placeItem =
  (id: string, after: string | null): PlanChange =>
  (plan) => {
    const item = plan.items.find((i) => i.id === id);
    const rest = plan.items.filter((i) => i !== item);
    const at = after === null ? 0 : rest.findIndex((i) => i.id === after) + 1;
    if (!item || (after !== null && at === 0)) return plan;
    return { ...plan, items: [...rest.slice(0, at), item, ...rest.slice(at)] };
  };

/** Moves the entry `id` one place up or down. */
export const moveItem =
  (id: string, by: -1 | 1): PlanChange =>
  (plan) => {
    const at = plan.items.findIndex((i) => i.id === id);
    const other = plan.items[at + by];
    if (at < 0 || !other) return plan;
    return placeItem(id, by === 1 ? other.id : (plan.items[at - 2]?.id ?? null))(plan);
  };

const toggled = (ids: string[] = [], id: string, on: boolean): string[] => [...ids.filter((i) => i !== id), ...(on ? [id] : [])];

/** Says whether the entry `id` needs `other` first. */
export const setNeed =
  (id: string, other: string, on: boolean): PlanChange =>
  (plan) => ({ ...plan, items: plan.items.map((item) => (item.id === id ? { ...item, needs: toggled(item.needs, other, on) } : item)) });

export const addQuestion =
  (question: PlannedQuestion): PlanChange =>
  (plan) => ({ ...plan, questions: [...plan.questions, question] });

const setQuestion =
  (id: string, change: (question: PlannedQuestion) => PlannedQuestion): PlanChange =>
  (plan) => ({ ...plan, questions: plan.questions.map((q) => (q.id === id ? change(q) : q)) });

/** Words the question `id` anew. An answer belongs to the question it was given to, so it is open again. */
export const askAnew = (id: string, question: string): PlanChange => setQuestion(id, (q) => (q.question === question ? q : { ...q, question, answer: undefined }));

/** Proposes another answer to the question `id`. */
export const proposeAnswer = (id: string, proposal: string): PlanChange => setQuestion(id, (q) => ({ ...q, proposal }));

/** Says whether the question `id` holds up the entry `item`. */
export const setBlock = (id: string, item: string, on: boolean): PlanChange => setQuestion(id, (q) => ({ ...q, blocks: toggled(q.blocks, item, on) }));

/** Answers the question `id`, or opens it again without an answer. */
export const answerQuestion = (id: string, answer: string | null): PlanChange => setQuestion(id, (q) => ({ ...q, answer: answer ?? undefined }));

/** Answers the open questions with what stands in their fields, by the question's id. */
export const answerTyped =
  (typed: Record<string, string>): PlanChange =>
  (plan) => ({ ...plan, questions: plan.questions.map((q) => (q.answer ? q : { ...q, answer: typed[q.id]?.trim() || undefined })) });

export const removeQuestion =
  (id: string): PlanChange =>
  (plan) => ({ ...plan, questions: plan.questions.filter((q) => q.id !== id) });

/** The entries that need `id`, directly or through others: `id` cannot need them, or they would wait for each other. */
export function dependents(plan: Plan, id: string): Set<string> {
  const found = new Set<string>();
  const look = (of: string): void => {
    for (const item of plan.items) {
      if (!found.has(item.id) && item.needs?.includes(of)) {
        found.add(item.id);
        look(item.id);
      }
    }
  };
  look(id);
  return found;
}

/**
 * The entry that `typed` adds. A part the project has already comes in under
 * its own id; anything else gets an id made from its name, which it keeps.
 * `there`: the plan or the project calls something so already.
 */
export function newItem(typed: string, task: boolean, plan: Plan, parts: readonly PartView[]): { item: PlannedItem } | { there: string } | null {
  const name = tidied(typed);
  if (name === '') return null;
  const same = plan.items.find((item) => entryName(item, parts).toLowerCase() === name.toLowerCase());
  if (same) return { there: entryName(same, parts) };
  const part = nameTaken([...parts], null, name);
  if (part) {
    // A part of the project belongs in the plan as itself. As a task its name would say that it is one.
    return task || plan.items.some((item) => item.id === part.id) ? { there: part.name } : { item: { id: part.id } };
  }
  const { part: id, name: given } = newPart(name, [...parts, ...plan.items]);
  return { item: { id, ...(given === undefined && readable(id) === name ? {} : { name }), ...(task ? { task } : {}) } };
}

/** A new question, with an id of its own. */
export function newQuestion(question: string, proposal: string, plan: Plan): PlannedQuestion {
  const taken = new Set(plan.questions.map((q) => q.id));
  let n = plan.questions.length + 1;
  while (taken.has(`question_${n}`)) n += 1;
  return { id: `question_${n}`, question: question.trim(), proposal: proposal.trim() };
}

/** The name the plan keeps for the entry `id`: none when it is what the id reads as. */
export function plannedName(id: string, typed: string): string | undefined {
  const name = tidied(typed);
  return name === '' || name === readable(id) ? undefined : name;
}

/** What a proposed plan does to an entry or a question. */
export type Mark = 'new' | 'changed' | 'moved';

export interface Marks {
  items: Map<string, Mark>;
  questions: Map<string, Mark>;
  /** What the project's plan has and the proposed one does not. */
  removedItems: PlannedItem[];
  removedQuestions: PlannedQuestion[];
}

/** What `after` changes of `before`. An entry that only makes room for another one has not moved. */
export function marksOf(before: Plan, after: Plan): Marks {
  const [was, now] = [tidy(before), tidy(after)];
  const marked = <T extends { id: string }>(old: T[], next: T[]): Map<string, Mark> => {
    const marks = new Map<string, Mark>();
    for (const one of next) {
      const same = old.find((o) => o.id === one.id);
      if (!same) marks.set(one.id, 'new');
      else if (JSON.stringify(same) !== JSON.stringify(one)) marks.set(one.id, 'changed');
    }
    return marks;
  };
  const items = marked(was.items, now.items);
  for (const id of movedIds(was.items.map((i) => i.id), now.items.map((i) => i.id))) {
    if (!items.has(id)) items.set(id, 'moved');
  }
  const gone = <T extends { id: string }>(old: T[], next: T[]) => old.filter((o) => !next.some((n) => n.id === o.id));
  return {
    items,
    questions: marked(was.questions, now.questions),
    removedItems: gone(was.items, now.items),
    removedQuestions: gone(was.questions, now.questions),
  };
}

/** The fewest ids to move so that the ones both lists have stand as in `after`: those outside the longest run that kept its order. */
function movedIds(before: string[], after: string[]): string[] {
  const kept = after.filter((id) => before.includes(id));
  const at = kept.map((id) => before.indexOf(id));
  // For each entry, the longest run in order that ends with it.
  const runs: number[][] = [];
  at.forEach((place, i) => {
    const best = runs.filter((run) => at[run.at(-1)!]! < place).reduce<number[]>((a, b) => (b.length > a.length ? b : a), []);
    runs.push([...best, i]);
  });
  const longest = runs.reduce<number[]>((a, b) => (b.length > a.length ? b : a), []);
  return kept.filter((_, i) => !longest.includes(i));
}

/** Why there is nothing to work on now, or `null` while there is something, or no plan. */
export function nothingNext(plan: ProjectPlanView): MessageKey | null {
  if (plan.next.length > 0 || plan.items.length === 0) return null;
  if (plan.items.every((item) => item.finished)) return 'projectPlan.next.done';
  return plan.items.some((item) => item.asks.length > 0) ? 'projectPlan.next.questions' : 'projectPlan.next.busy';
}

/** What an entry waits for, in words, or `null` when nothing holds it. */
export function heldText(item: PlanItemView, plan: ProjectPlanView, t: Translate): string | null {
  const names = item.waits_for.map((id) => plan.items.find((i) => i.id === id)?.name ?? readable(id));
  const asked = item.asks.map((id) => plan.questions.find((q) => q.id === id)?.question ?? readable(id));
  const parts = [
    names.length > 0 ? t('projectPlan.waitsFor', { names: names.join(', ') }) : '',
    ...asked.map((question) => t('projectPlan.waitsForAnswer', { question })),
  ].filter((text) => text !== '');
  return parts.length === 0 ? null : parts.join(' · ');
}

/**
 * The request that starts the entry `item` with the assistant, for the user
 * to read, change and send. It names the entry and does not quote its note
 * or what was answered about it: they may have come with somebody else's
 * project, and the assistant reads them with a tool (NF-12).
 */
export function requestFor(item: PlanItemView, t: Translate): string {
  return t('projectPlan.request', { name: item.name, id: item.id });
}

/** The most parts one request names: as many as a plan takes stages (Appendix A, 2.8). */
export const TOGETHER_MAX = 20;

/** The request to build the parts `items` one after the other, each in a stage of its own (F-215), as {@link requestFor} words one. */
export function requestForAll(items: readonly PlanItemView[], t: Translate): string {
  return t('projectPlan.requestAll', { parts: items.map(({ name, id }) => t('projectPlan.requestPart', { name, id })).join(', ') });
}

/** The entries whose parts wait for their first body, in the plan's order. */
export const allToBuild = (items: readonly PlanItemView[], parts: readonly PartView[]): PlanItemView[] => items.filter((item) => toBeBuilt(item, parts));

/**
 * `ticks` with the entry `id` ticked, or without it. The parts to build that
 * it needs first are ticked with it, and the ones that need it go with it: a
 * part is not built before what it stands on. A task between two parts, such
 * as a test print, ties them too until it is done; a part that has a shape
 * waits for nothing any more, so it ties none.
 */
export function ticksWith(items: readonly PlanItemView[], parts: readonly PartView[], ticks: ReadonlySet<string>, id: string, on: boolean): Set<string> {
  const open = items.filter((item) => (item.task ? !item.done : item.status === 'planned'));
  const needs = (one: string, other: string) => open.find((item) => item.id === one)?.needs.includes(other) === true;
  // It grows while it is read, until nothing more is tied to what it holds.
  const along = [id];
  for (const at of along) {
    along.push(...open.map((item) => item.id).filter((other) => !along.includes(other) && (on ? needs(at, other) : needs(other, at))));
  }
  const toBuild = allToBuild(items, parts).filter((item) => along.includes(item.id));
  return new Set(on ? [...ticks, ...toBuild.map((item) => item.id)] : [...ticks].filter((tick) => !along.includes(tick)));
}

/** Whether the entry is a part that waits for its first body: it does not exist yet, or nothing in it has a shape. One that does not rebuild has features to mend. */
export function toBeBuilt(item: PlanItemView, parts: readonly PartView[]): boolean {
  if (item.task || item.status !== 'planned') return false;
  return !parts.some((part) => part.id === item.id && part.lifecycle.failed);
}

/** A text for the undo history, in short. */
export function short(text: string, chars = 60): string {
  return text.length > chars ? `${text.slice(0, chars - 1).trimEnd()}…` : text;
}
