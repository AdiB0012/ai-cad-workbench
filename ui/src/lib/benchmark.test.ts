import { afterEach, describe, expect, it } from 'vitest';
import { about, modelToTest, notWhole, startedAt, took } from './benchmark';
import type { BenchmarkRun, BenchmarkTask } from './core';
import { setLocale } from './i18n/index.svelte';

const task = (id: string): BenchmarkTask => ({ id, title: id, group: 'simple', why: null, seconds: 12 });

function run(ran: number, of: number, stopped: BenchmarkRun['stopped']): BenchmarkRun {
  const tasks = Array.from({ length: ran }, (_, n) => task(`task-${n}`));
  return {
    id: 1,
    started: '2026-12-30T21:05:00Z',
    provider: 'anthropic',
    model: 'a-model',
    set: 'short',
    app: '0.1.0',
    passed: ran,
    of,
    tasks,
    groups: [{ group: 'simple', passed: ran, tasks: ran }],
    usage: { tool_calls: 10, failed_calls: 1, seconds: 60 },
    spent_usd: 0.5,
    stopped,
  };
}

// F-312: how the window words a test of a model.
describe('the test of a model', () => {
  afterEach(() => setLocale('en'));

  it('gives a time that is a guess in whole minutes, and a long one in hours', () => {
    expect(about(5)).toBe('1 minute');
    expect(about(400)).toBe('7 minutes');
    expect(about(89 * 60)).toBe('89 minutes');
    expect(about(90 * 60)).toBe('1.5 hours');
    setLocale('de');
    expect(about(400)).toBe('7 Minuten');
    expect(about(90 * 60)).toBe('1,5 Stunden');
  });

  it('gives a measured time in the unit that says most', () => {
    expect(took(45)).toBe('45 sec');
    expect(took(400)).toBe('7 min');
    expect(took(3 * 3600)).toBe('3 hr');
    setLocale('de');
    expect(took(400)).toBe('7 Min.');
  });

  it('dates a test where the user is', () => {
    const at = '2026-12-30T23:30:00Z';
    expect(startedAt(at, 'en', 'Europe/Berlin')).toEqual({ day: 'Dec 31, 2026', time: expect.stringMatching(/^12:30\sAM$/) });
    expect(startedAt(at, 'de', 'Europe/Berlin')).toEqual({ day: '31.12.2026', time: '00:30' });
  });

  it('says why a test is not whole, and how far it came', () => {
    expect(notWhole(run(5, 5, null))).toBeNull();
    expect(notWhole(run(2, 5, 'user'))).toBe('2 of 5 tasks ran. You stopped the test.');
    expect(notWhole(run(2, 5, 'cost'))).toBe('2 of 5 tasks ran. The test reached its cost limit.');
    // Every task ran, but a reply was missing in one.
    expect(notWhole(run(5, 5, 'no_reply'))).toBe('The model did not reply to every task, so the result says little.');
  });

  it('offers the model under test first, then the one in use', () => {
    const idle = { offers: [], running: null, runs: [], error: null };
    expect(modelToTest(idle, null)).toBe('claude_code');
    expect(modelToTest(idle, 'openai_compatible')).toBe('openai_compatible');
    const running = {
      provider: 'anthropic' as const,
      model: 'a-model',
      set: 'short' as const,
      done: 0,
      passed: 0,
      of: 5,
      task: null,
      cost_usd: 0,
      stop_at_usd: 1,
      seconds_left: 60,
      stopping: false,
    };
    expect(modelToTest({ ...idle, running }, 'openai_compatible')).toBe('anthropic');
  });
});
