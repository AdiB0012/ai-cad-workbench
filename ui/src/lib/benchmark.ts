// "Test this model" (F-312): the ways into it, and how the window words what
// a test takes and what it gave. The core counts; this file only words its
// benchmark slice.
import type { Actions } from './actions';
import type { BenchmarkOffer, BenchmarkRun, BenchmarkView, ModelProvider, SetOffer } from './core';
import type { CoreState } from './core-state.svelte';
import { costsNothing, usd } from './costs';
import { locale, t } from './i18n/index.svelte';
import { MODEL_PROVIDERS, modelLabel } from './project-actions';
import type { View } from './view.svelte';

const MINUTE = 60;
/** From here on hours say more than minutes. */
const LONG = 90 * MINUTE;

function time(value: number, unit: 'second' | 'minute' | 'hour', unitDisplay: 'long' | 'short'): string {
  return new Intl.NumberFormat(locale(), { style: 'unit', unit, unitDisplay, maximumFractionDigits: unit === 'hour' ? 1 : 0 }).format(value);
}

/** A time that is a guess, in words such as "7 minutes": never less than a minute. */
export function about(seconds: number): string {
  return seconds < LONG ? time(Math.max(1, seconds / MINUTE), 'minute', 'long') : time(seconds / 3600, 'hour', 'long');
}

/** A time that was measured, such as "45 sec". */
export function took(seconds: number): string {
  if (seconds < MINUTE) return time(seconds, 'second', 'short');
  return seconds < LONG ? time(seconds / MINUTE, 'minute', 'short') : time(seconds / 3600, 'hour', 'short');
}

/** When a test started where the user is: its day, and its time. */
export function startedAt(at: string, lang: string = locale(), timeZone?: string): { day: string; time: string } {
  const write = (style: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(lang, { ...style, timeZone }).format(new Date(at));
  return { day: write({ dateStyle: 'medium' }), time: write({ timeStyle: 'short' }) };
}

/** What the test costs, in a sentence, or `null` while the core knows no price. */
export function costLine(core: CoreState, offer: BenchmarkOffer, set: SetOffer): string | null {
  if (set.about_usd === null) return null;
  if (set.stop_at_usd !== null) {
    const amounts = { about: usd(set.about_usd), most: usd(set.stop_at_usd) };
    return t(set.stop_at_usd < set.about_usd ? 'benchmark.cost.held' : 'benchmark.cost', amounts);
  }
  if (offer.provider === 'claude_code') return t('benchmark.cost.plan');
  const own = core.costs.providers.find((p) => p.provider === offer.provider);
  return t(own?.price.state === 'set' && costsNothing(own.price) ? 'benchmark.cost.free' : 'benchmark.cost.local');
}

/** Why a test is not whole, or `null` for a whole one. */
export function notWhole(run: BenchmarkRun): string | null {
  if (run.stopped === null) return null;
  const why = t(`benchmark.stopped.${run.stopped}`);
  return run.tasks.length < run.of ? `${t('benchmark.ran', { count: String(run.tasks.length), all: String(run.of) })} ${why}` : why;
}

/** Whose model the test is of when the user names none: the one under way, else the one the assistant talks to. */
export function modelToTest(benchmark: BenchmarkView, inUse: ModelProvider | null): ModelProvider {
  return benchmark.running?.provider ?? inUse ?? 'claude_code';
}

/** Registers the ways to the test, its Stop, and the button in the status bar. */
export function registerBenchmarkActions(actions: Actions, state: CoreState, view: View): void {
  const running = () => state.benchmark.running;
  const model = () => modelLabel(state.models, running()?.model ?? '');
  actions.register({
    id: 'benchmark.open',
    label: () => 'benchmark.open',
    title: () => 'benchmark.openTitle',
    run: () => view.openModelTest(),
  });
  for (const provider of MODEL_PROVIDERS) {
    actions.register({
      id: `benchmark.this.${provider}`,
      label: () => 'benchmark.this',
      title: () => 'benchmark.thisTitle',
      params: () => ({ model: modelLabel(state.models, state.models[provider].model) || t('benchmark.noModel') }),
      palette: false,
      run: () => view.openModelTest(provider),
    });
  }
  actions.register({
    id: 'benchmark.stop',
    label: () => 'benchmark.stop',
    title: () => 'benchmark.stopTitle',
    params: () => ({ model: model() }),
    enabled: () => running()?.stopping === false,
    run: () => void state.stopBenchmark(),
  });
  actions.register({
    id: 'status.benchmark',
    label: () => 'benchmark.status',
    title: () => 'benchmark.statusTitle',
    params: () => ({ model: model(), done: String(running()?.done ?? 0), of: String(running()?.of ?? 0) }),
    palette: false,
    enabled: () => running() !== null,
    run: () => view.openModelTest(),
  });
}
