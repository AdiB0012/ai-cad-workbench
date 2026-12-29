// The mock core's runs of several stages (F-215): what `acw-agent`'s `run.rs`
// and `mode.rs` do with a plan the assistant works through alone, by script.
// The staged models and the messages are `mock.ts`'s.
import type { ChatQuestion, ChatRun, Limits, PlanInput, PlanPick, RunLimits, RunStage, WorkMode } from './types';

/** How a scripted reply ends the stage it belongs to: built with checks that hold, unless it says otherwise. */
export interface MockStageEnd {
  state?: 'built' | 'asked' | 'failed';
  /** What it asks, for `asked`. */
  questions?: ChatQuestion[];
  /** Whether its checks hold. */
  sound?: boolean;
  /** A check of it waits for the user's yes to its correction. */
  to_confirm?: boolean;
  failure?: RunStage['failure'];
  /** Earlier stages it takes something from, by id. Default: those it needs. */
  rests_on?: string[];
}

/** The calls from which Auto lets the assistant work alone (`LONG_PLAN`). */
const LONG = 30;

/** What the card of `plan` proposes. */
export function pickWay(plan: PlanInput, mode: WorkMode, limits: Limits, can_run: boolean): PlanPick {
  const stages = plan.stages ?? [];
  const calls = Math.max(plan.call_count ?? 0, plan.steps.length, stages.reduce((sum, stage) => sum + stage.call_count, 0));
  const count = Math.max(stages.length, 1);
  const by = (): Pick<PlanPick, 'mode' | 'why'> => {
    if (!can_run) return { mode: 'assistant', why: 'model' };
    if (mode !== 'auto') return { mode, why: 'chosen' };
    if (stages.length < 2) return { mode: 'assistant', why: 'one_piece' };
    return calls < LONG ? { mode: 'assistant', why: 'short' } : { mode: 'agent', why: 'long' };
  };
  return {
    ...by(),
    stages: stages.length,
    limits: { minutes: Math.min(limits.minutes * count, 1440), cost_usd: Math.min(limits.cost_usd * count, 1000) },
  };
}

export function newRun(plan: number, input: PlanInput, limits: RunLimits): ChatRun {
  return {
    plan,
    state: 'working',
    pause: null,
    limit: null,
    limits,
    tokens: 0,
    cost_usd: 0,
    can_go_on: false,
    stages: (input.stages ?? []).map((stage) => ({
      id: stage.id,
      builds: stage.builds,
      parts: stage.parts ?? [],
      state: 'waiting',
      plan: null,
      sound: false,
      to_confirm: false,
      questions: [],
      answers: [],
      failure: null,
      rests_on: [],
    })),
    verdict: null,
  };
}

/** `run` with the stage at `n` ended as `end` says, and what needs it left out when it is not there. */
export function endStage(run: ChatRun, input: PlanInput, n: number, end: MockStageEnd): ChatRun {
  const state = end.state ?? 'built';
  const stages: RunStage[] = run.stages.map((stage, at) =>
    at === n
      ? {
          ...stage,
          state,
          sound: state === 'built' && (end.sound ?? true),
          to_confirm: end.to_confirm ?? false,
          questions: end.questions ?? [],
          failure: end.failure ?? null,
        }
      : stage,
  );
  stages.forEach((stage, at) => {
    const gone = needs(input, at).some((need) => {
      const on = stages[need]!;
      return on.state === 'failed' || on.state === 'left_out' || (on.state === 'built' && !on.sound);
    });
    if (gone && (stage.state === 'waiting' || stage.state === 'asked')) stages[at] = { ...stage, state: 'left_out' };
  });
  return { ...run, stages };
}

/** The next stage to work on: one that waits, with all it needs there. */
export function nextStage(run: ChatRun, input: PlanInput): number | null {
  const at = run.stages.findIndex(
    ({ state }, n) => state === 'waiting' && needs(input, n).every((need) => run.stages[need]!.state === 'built'),
  );
  return at < 0 ? null : at;
}

/** The stages that `n` needs, by their places. */
export function needs(input: PlanInput, n: number): number[] {
  const stages = input.stages ?? [];
  return (stages[n]?.needs ?? []).map((id) => stages.findIndex((stage) => stage.id === id));
}

/** `run` as it waits for the user: which stages rest on which, and whether there is something to go on with. */
export function waits(run: ChatRun, input: PlanInput, pause: ChatRun['pause'], ends: ReadonlyMap<number, MockStageEnd>): ChatRun {
  const built = (n: number): boolean => run.stages[n]!.state === 'built';
  /** All that `n` rests on, directly or not. */
  const under = (n: number): number[] => {
    const named = ends.get(n)?.rests_on;
    const on = (named ? named.map((id) => run.stages.findIndex((s) => s.id === id)) : needs(input, n)).filter(built);
    return on.flatMap((at) => [at, ...under(at)]);
  };
  return {
    ...run,
    state: 'waiting',
    pause,
    can_go_on: nextStage(run, input) !== null,
    stages: run.stages.map((stage, n) => ({ ...stage, rests_on: built(n) ? [...new Set(under(n))].sort((a, b) => a - b) : [] })),
  };
}
