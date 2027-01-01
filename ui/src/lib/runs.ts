// A run of several stages in words and ticks (F-215): which of its stages the
// user keeps, and what goes with a stage that stays or goes. The core refuses
// a choice that does not go together; the window never offers one.
import type { ChatPlan, ChatRun, ChatView, ChosenStage, PlanCheck, RunLimits } from './core';
import type { MessageKey } from './i18n/index.svelte';

type Translate = (key: MessageKey, params?: Record<string, string>) => string;

/** The longest name of an undo step made from the assistant's words. */
const LABEL_CHARS = 80;

/** What the history calls what the assistant did: its own words, in short (F-205). */
export function stepLabel(words: string, t: Translate): string {
  const said = words.trim();
  if (said === '') return t('plan.acceptLabelPlain');
  return t('plan.acceptLabel', { summary: said.length > LABEL_CHARS ? `${said.slice(0, LABEL_CHARS - 1)}…` : said });
}

/** How many of Verify's checks hold, and whether all others are sizes that wait for a later stage to use them. */
export function tally(checks: PlanCheck[]): { held: number; all: number; waits: boolean } {
  const held = checks.filter(({ status }) => status === 'passed').length;
  const open = checks.filter(({ status }) => status === 'pending').length;
  return { held, all: checks.length, waits: open > 0 && held + open === checks.length };
}

/** Why no plan can be built alone in stages now, or `null` when one can. */
export const modelGap = (chat: ChatView): MessageKey | null => {
  if (chat.can_run) return null;
  return chat.program === null ? 'work.needsModel' : 'work.needsOwn';
};

/** The run of the plan card `plan`. */
export const runOf = (chat: ChatView, { reply }: ChatPlan): ChatRun | null => chat.runs.find((run) => run.plan === reply) ?? null;

/** The run that works, or waits for the user. */
export const openRun = (chat: ChatView): ChatRun | null => chat.runs.find((run) => run.state === 'working' || run.state === 'waiting') ?? null;

/** The message each run's card stands under: the last one of its stages, and before those the plan's own. */
export function cardAt(chat: ChatView): Map<number, ChatRun> {
  const at = new Map<number, ChatRun>();
  for (const run of chat.runs) {
    const last = chat.messages.reduce((id, message) => (message.stage?.run === run.plan ? message.id : id), run.plan);
    at.set(last, run);
  }
  return at;
}

/** The stages of `run`, by their places, that go when the one at `n` goes. */
export const carried = (run: ChatRun, n: number): number[] =>
  run.stages.flatMap((stage, at) => (stage.can_keep && stage.rests_on.includes(n) ? [at] : []));

/** What is ticked before the user changes it: every stage that is built to its end and whose checks hold, on ones of which the same is true. */
export function ticked(run: ChatRun): Set<number> {
  const good = (at: number): boolean => {
    const stage = run.stages[at];
    return stage?.state === 'built' && stage.sound && !stage.to_confirm;
  };
  // What a stage rests on may stand further down: it was built first when this one waited for an answer.
  return new Set(run.stages.flatMap((stage, at) => ([at, ...stage.rests_on].every(good) ? [at] : [])));
}

/** `ticks` with the stage at `n` turned over, and with it the ones it rests on, or the ones that rest on it. */
export function toggled(run: ChatRun, ticks: ReadonlySet<number>, n: number): Set<number> {
  const next = new Set(ticks);
  if (ticks.has(n)) for (const at of [n, ...carried(run, n)]) next.delete(at);
  else for (const at of [n, ...(run.stages[n]?.rests_on ?? [])]) next.add(at);
  return next;
}

/** The stages that stay, as the core takes them. */
export const chosen = (run: ChatRun, ticks: ReadonlySet<number>, t: Translate): ChosenStage[] =>
  run.stages.flatMap(({ builds }, stage) => (ticks.has(stage) ? [{ stage, label: stepLabel(builds, t) }] : []));

/** The most a run may take, as the core checks it. */
const MOST: RunLimits = { minutes: 24 * 60, cost_usd: 1000 };

/** Whether a run can go by `limits`, as they were typed. */
export function limitsHold({ minutes, cost_usd }: { minutes: unknown; cost_usd: unknown }): boolean {
  const within = (value: unknown, most: number) => typeof value === 'number' && value > 0 && value <= most;
  return within(minutes, MOST.minutes) && Number.isInteger(minutes) && within(cost_usd, MOST.cost_usd);
}
