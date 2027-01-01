import { describe, expect, it } from 'vitest';
import type { ChatRun, PlanCheck, RunStage } from './core';
import { emptyChat } from './core/mock';
import { t } from './i18n/index.svelte';
import { cardAt, carried, chosen, limitsHold, stepLabel, tally, ticked, toggled } from './runs';

const stage = (id: string, rests_on: number[] = [], more: Partial<RunStage> = {}): RunStage => ({
  id,
  builds: `The ${id}`,
  parts: [id],
  state: 'built',
  plan: null,
  sound: true,
  to_confirm: false,
  questions: [],
  answers: [],
  failure: null,
  can_keep: true,
  rests_on,
  ...more,
});

const run = (stages: RunStage[]): ChatRun => ({
  plan: 2,
  state: 'waiting',
  pause: null,
  limit: null,
  limits: { minutes: 30, cost_usd: 4 },
  tokens: 0,
  cost_usd: null,
  can_go_on: false,
  stages,
  verdict: null,
});

/** The bed stands on the frame, the lid on the bed, and the hitch by itself. */
const trailer = run([stage('frame'), stage('bed', [0]), stage('lid', [0, 1]), stage('hitch')]);

describe('the stages the user keeps', () => {
  it('are the built ones whose checks hold, at first', () => {
    expect([...ticked(trailer)]).toEqual([0, 1, 2, 3]);
    const mixed = run([
      stage('frame'),
      stage('bed', [0], { sound: false }),
      stage('lid', [0, 1]),
      stage('hitch', [], { state: 'failed', failure: 'limit', can_keep: false }),
    ]);
    // The lid cannot stay without the bed.
    expect([...ticked(mixed)]).toEqual([0]);
    // F-209: one that stopped before its end is not ticked, and the user can tick it.
    const begun = run([stage('frame'), stage('bed', [0], { state: 'paused', sound: false, failure: 'limit' })]);
    expect([...ticked(begun)]).toEqual([0]);
    expect([...toggled(begun, ticked(begun), 1)]).toEqual([0, 1]);
    expect(carried(begun, 0)).toEqual([1]);
    // A check of the frame waits for the user's yes, and the bed stands on it.
    const asks = run([stage('frame', [], { to_confirm: true }), stage('bed', [0]), stage('hitch')]);
    expect([...ticked(asks)]).toEqual([2]);
  });

  it('can rest on one further down, which was built first', () => {
    const late = run([stage('frame', [2]), stage('bed', [0, 2]), stage('hitch')]);
    expect([...ticked(late)]).toEqual([0, 1, 2]);
    expect([...toggled(late, ticked(late), 2)]).toEqual([]);
    expect([...toggled(late, new Set(), 1)].sort()).toEqual([0, 1, 2]);
    expect(carried(late, 2)).toEqual([0, 1]);
  });

  it('go with what rests on them, and come with what they rest on', () => {
    const all = ticked(trailer);
    const bare = toggled(trailer, all, 0);
    expect([...bare]).toEqual([3]);
    expect([...toggled(trailer, bare, 2)].sort()).toEqual([0, 1, 2, 3]);
    expect([...toggled(trailer, all, 2)]).toEqual([0, 1, 3]);
    expect(carried(trailer, 1)).toEqual([2]);
    expect(carried(trailer, 3)).toEqual([]);
  });

  it('each get a step of their own in the history', () => {
    expect(chosen(trailer, new Set([3, 0]), t)).toEqual([
      { stage: 0, label: 'Assistant: The frame' },
      { stage: 3, label: 'Assistant: The hitch' },
    ]);
    expect(stepLabel('x'.repeat(200), t)).toHaveLength('Assistant: '.length + 80);
    expect(stepLabel('  ', t)).toBe("Assistant's change");
  });
});

it('a run has its card under the last message of its stages', () => {
  const chat = emptyChat('m');
  const message = (id: number, stage: number | null) =>
    ({ id, stage: stage === null ? null : { run: 2, stage } }) as (typeof chat.messages)[number];
  chat.runs = [trailer];
  chat.messages = [message(1, null), message(2, null), message(3, null)];
  expect([...cardAt(chat).keys()]).toEqual([2]);
  chat.messages.push(message(4, 0), message(5, 1), message(6, null));
  expect([...cardAt(chat).keys()]).toEqual([5]);
});

it('a run goes by limits that are numbers in their range', () => {
  expect(limitsHold({ minutes: 30, cost_usd: 0.5 })).toBe(true);
  for (const wrong of [
    { minutes: 0, cost_usd: 1 },
    { minutes: 1.5, cost_usd: 1 },
    { minutes: 1441, cost_usd: 1 },
    { minutes: 30, cost_usd: 0 },
    { minutes: 30, cost_usd: 1001 },
    { minutes: undefined, cost_usd: 1 },
    { minutes: 30, cost_usd: Number.NaN },
  ]) {
    expect(limitsHold(wrong), JSON.stringify(wrong)).toBe(false);
  }
});

describe('the count of checks', () => {
  const of = (...all: PlanCheck['status'][]) => tally(all.map((status, n) => ({ id: `c${n}`, status, measured_mm: null, detail: null })));

  it('says that the rest waits only when nothing is wrong with it', () => {
    expect(of('passed', 'pending')).toEqual({ held: 1, all: 2, waits: true });
    expect(of('pending')).toEqual({ held: 0, all: 1, waits: true });
    expect(of('passed', 'passed').waits).toBe(false);
    expect(of('passed', 'pending', 'failed').waits).toBe(false);
    expect(of('pending', 'warned').waits).toBe(false);
  });
});
