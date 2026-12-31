// The mocked core's tests of the user's models (F-312): what one takes, the
// one under way, and what the others gave. It mirrors
// crates/acw-app/src/benchmark.rs with round numbers for what the tasks take.
// A test of the UI says when a task ends, so nothing here runs by itself.
import type { BenchmarkOffer, BenchmarkRun, BenchmarkTask, BenchmarkView, Commands, Failure, KeysView, ModelProvider, ModelsView, PriceView, SetOffer, TaskSet } from './types';

/** What each set takes: its tasks and replies, and its tokens in millions as a plan counts them, with and without Claude's prompt cache. */
const TAKES: Record<TaskSet, { tasks: number; runs: number; replies: number; cached: number; all: number; output: number }> = {
  short: { tasks: 5, runs: 0, replies: 80, cached: 0.4, all: 2.4, output: 0.015 },
  whole: { tasks: 70, runs: 1, replies: 1000, cached: 5, all: 31, output: 0.18 },
};

const SETS: TaskSet[] = ['short', 'whole'];
const PROVIDERS: ModelProvider[] = ['claude_code', 'anthropic', 'openai_compatible'];

const STARTED = '2026-12-30T12:00:00Z';

/** What an offer goes by. */
export interface MockFacts {
  models: ModelsView;
  keys: KeysView;
  localOnly: boolean;
  price: (provider: ModelProvider) => PriceView;
  /** What is left of the provider's budget for the month; `null` without one. */
  left: (provider: ModelProvider) => number | null;
}

const refusal = (code: string, detail: string): Failure => ({ code, detail });

function blocked({ models, keys, localOnly, price, left }: MockFacts, provider: ModelProvider): Failure | null {
  if (models[provider].model.trim() === '') return refusal('benchmark_no_model', 'no model is named');
  if (localOnly && (provider !== 'openai_compatible' || !models.openai_compatible.local)) return refusal('local_only', 'the model is not on this computer');
  if (provider === 'anthropic' && keys.providers.find((k) => k.provider === provider)?.saved === false) return refusal('benchmark_no_key', 'no key is saved');
  if (provider === 'claude_code' && !models.claude_code.found) return refusal('benchmark_no_program', 'Claude Code is not installed');
  if (provider === 'claude_code' && models.claude_code.signed_in === false) return refusal('benchmark_signed_out', 'Claude Code is not signed in');
  if (price(provider).state === 'unknown') return refusal('benchmark_no_price', "the model's price is unknown");
  if (left(provider) === 0) return refusal('budget_reached', "the month's budget is used up");
  return null;
}

export class MockBenchmark {
  private running: BenchmarkView['running'] = null;
  private ended: BenchmarkTask[] = [];
  private runs: BenchmarkRun[] = [];
  private error: Failure | null = null;
  private ids = 0;

  private offer(facts: MockFacts, provider: ModelProvider, set: TaskSet): SetOffer {
    const takes = TAKES[set];
    const price = facts.price(provider);
    const input = provider === 'anthropic' ? takes.cached : takes.all;
    const about = price.input_usd_per_mtok === null || price.output_usd_per_mtok === null ? null : input * price.input_usd_per_mtok + takes.output * price.output_usd_per_mtok;
    const left = facts.left(provider);
    const pace = this.pace(provider, facts.models[provider].model);
    const reply = provider === 'openai_compatible' && facts.models.openai_compatible.local ? 15 : 5;
    return {
      set,
      tasks: takes.tasks - (provider === 'claude_code' ? takes.runs : 0),
      about_usd: about,
      stop_at_usd: about ? Math.min(2 * about, left ?? Infinity) : null,
      seconds: pace === null ? takes.replies * reply : pace * takes.tasks,
      guess: pace === null,
    };
  }

  /** The time of a task in the last test in which the model worked on any. */
  private pace(provider: ModelProvider, model: string): number | null {
    for (const run of this.runs.filter((of) => of.provider === provider && of.model === model)) {
      const ran = run.tasks.filter((task) => task.why !== 'no_reply' && task.why !== 'not_run');
      if (ran.length > 0) return ran.reduce((sum, task) => sum + task.seconds, 0) / ran.length;
    }
    return null;
  }

  private offers(facts: MockFacts): BenchmarkOffer[] {
    return PROVIDERS.map((provider) => ({
      provider,
      model: facts.models[provider].model,
      blocked: blocked(facts, provider),
      sets: SETS.map((set) => this.offer(facts, provider, set)),
    }));
  }

  view(facts: MockFacts): BenchmarkView {
    return structuredClone({ offers: this.offers(facts), running: this.running, runs: this.runs, error: this.error });
  }

  /** Starts a test, or says why none starts. */
  start(facts: MockFacts, asked: Commands['benchmark_start']['args']): Failure | null {
    if (this.running) return refusal('benchmark_running', 'a test of a model is under way');
    const offer = this.offers(facts).find((o) => o.provider === asked.provider);
    const set = offer?.sets.find((s) => s.set === asked.set);
    if (!offer || !set) return refusal('model_invalid', `"${asked.provider}" is not a provider`);
    if (offer.blocked) return offer.blocked;
    const about = set.about_usd ?? 0;
    if (asked.model !== offer.model || about > asked.about_usd + 0.01 || (about > 0 && asked.stop_at_usd === null)) {
      return refusal('benchmark_changed', 'the model or its cost is no longer what the window showed');
    }
    this.error = null;
    this.ended = [];
    this.running = {
      provider: offer.provider,
      model: offer.model,
      set: set.set,
      done: 0,
      passed: 0,
      of: set.tasks,
      task: null,
      cost_usd: 0,
      stop_at_usd: set.stop_at_usd,
      seconds_left: set.seconds,
      stopping: false,
    };
    return null;
  }

  stop(): void {
    if (this.running) this.running.stopping = true;
  }

  /** The test works on a task. */
  works(task: string): void {
    if (this.running) this.running.task = task;
  }

  /** Replies of the task under way cost `usd`. */
  pays(usd: number): void {
    if (this.running) this.running.cost_usd += usd;
  }

  /** A task ended, at `cost`. */
  ends(task: BenchmarkTask, cost: number): void {
    if (!this.running) return;
    this.ended.push(task);
    this.running.done += 1;
    if (task.why === null) this.running.passed += 1;
    this.running.cost_usd += cost;
    this.running.seconds_left = (this.running.of - this.running.done) * 70;
    this.running.task = null;
  }

  /** The test is over: it joins the others unless no task ended and it cost nothing. */
  over(stopped: BenchmarkRun['stopped'], error: Failure | null = null): void {
    const running = this.running;
    if (!running) return;
    this.running = null;
    this.error = error;
    if (this.ended.length === 0 && running.cost_usd === 0) return;
    const { provider, model, set, of, passed, cost_usd } = running;
    this.add({ started: STARTED, provider, model, set, of, passed, tasks: this.ended, spent_usd: cost_usd, stopped });
  }

  /** Puts what an earlier test gave in the library, as the newest one. */
  add(run: Omit<BenchmarkRun, 'id' | 'groups' | 'usage' | 'app'> & Partial<BenchmarkRun>): void {
    const groups = [...new Set(run.tasks.map((task) => task.group))].map((group) => {
      const of = run.tasks.filter((task) => task.group === group);
      return { group, passed: of.filter((task) => task.why === null).length, tasks: of.length };
    });
    const usage = { tool_calls: 12 * run.tasks.length, failed_calls: run.tasks.length, seconds: run.tasks.reduce((sum, task) => sum + task.seconds, 0) };
    this.runs.unshift({ groups, usage, app: '0.1.0', ...run, id: ++this.ids });
  }

  remove(id: number): void {
    this.runs = this.runs.filter((run) => run.id !== id);
  }
}
