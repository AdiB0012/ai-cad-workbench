<script lang="ts">
  // F-312: how good a model is at designing parts. The card in Settings, AI
  // providers names what a test costs and how long it takes before the click
  // that starts it, shows the one under way, and sets what each test gave
  // side by side. The core runs the tasks, keeps the results and starts
  // nothing that costs more than the button said.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { about, costLine, modelToTest, notWhole, startedAt, took } from '../lib/benchmark';
  import type { BenchmarkRun, Failure, ModelProvider, TaskSet } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { usd } from '../lib/costs';
  import { failureMessage, locale, t } from '../lib/i18n/index.svelte';
  import { MODEL_PROVIDERS, modelLabel, sourceName } from '../lib/project-actions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const SETS: TaskSet[] = ['short', 'whole'];

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');
  const running = $derived(core.benchmark.running);

  let provider = $state<ModelProvider>(modelToTest(core.benchmark, core.models.provider));
  let set = $state<TaskSet>(core.benchmark.running?.set ?? 'short');
  let busy = $state(false);
  /** Why the core refused the last click, until the next one. */
  let failure = $state<Failure | null>(null);
  let card = $state<HTMLElement>();

  const offer = $derived(core.benchmark.offers.find((o) => o.provider === provider) ?? null);
  const chosen = $derived(offer?.sets.find((s) => s.set === set) ?? null);
  const cost = $derived(offer && chosen ? costLine(core, offer, chosen) : null);
  const runs = $derived(core.benchmark.runs.filter((run) => run.set === set));
  const nameOf = (model: string) => modelLabel(core.models, model) || t('benchmark.noModel');

  // A button elsewhere in the window leads here.
  $effect(() => {
    if (view.testOf === null) return;
    provider = view.testOf === 'in_use' ? modelToTest(core.benchmark, core.models.provider) : view.testOf;
    if (running) set = running.set;
    failure = null;
    view.testOf = null;
    void tick().then(() => {
      card?.scrollIntoView({ block: 'start' });
      card?.focus({ preventScroll: true });
    });
  });

  async function change(send: () => Promise<boolean>): Promise<void> {
    busy = true;
    failure = null;
    try {
      if (!(await send())) failure = core.failure;
    } finally {
      busy = false;
    }
  }

  function start(): void {
    const [of, tasks] = [offer, chosen];
    if (of && tasks) void change(() => core.startBenchmark(of, tasks));
  }

  // The card's actions need its choices, so they live here (NF-20).
  $effect.pre(() => {
    const removes = [
      ...MODEL_PROVIDERS.map((of) =>
        actions.register({
          id: `benchmark.model.${of}`,
          label: () => sourceName(core.models, of),
          title: () => 'benchmark.modelTitle',
          params: () => ({ model: nameOf(core.models[of].model) }),
          palette: false,
          pressed: () => provider === of,
          run: () => (provider = of),
        }),
      ),
      ...SETS.map((of) =>
        actions.register({
          id: `benchmark.set.${of}`,
          label: () => `benchmark.set.${of}` as const,
          title: () => `benchmark.set.${of}Title` as const,
          params: () => ({ count: String(offer?.sets.find((s) => s.set === of)?.tasks ?? '') }),
          palette: false,
          pressed: () => set === of,
          run: () => (set = of),
        }),
      ),
      actions.register({
        id: 'benchmark.start',
        label: () => (chosen?.about_usd ? 'benchmark.start.paid' : 'benchmark.start'),
        title: () => 'benchmark.startTitle',
        params: () => ({ about: usd(chosen?.about_usd ?? 0), model: nameOf(offer?.model ?? ''), count: String(chosen?.tasks ?? 0) }),
        palette: false,
        enabled: () => !busy && running === null && offer?.blocked === null && cost !== null,
        run: start,
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each result has its own Remove.
  $effect.pre(() => {
    const removes = runs.map((run) =>
      actions.register({
        id: `benchmark.remove.${run.id}`,
        label: () => 'benchmark.remove',
        title: () => 'benchmark.removeTitle',
        params: () => ({ model: nameOf(run.model) }),
        palette: false,
        enabled: () => !busy,
        run: () => void change(() => core.removeBenchmark(run.id)),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  const missed = (run: BenchmarkRun) => run.tasks.filter((task) => task.why !== null);
</script>

{#snippet details(run: BenchmarkRun)}
  <details>
    <summary>{t('benchmark.details')}</summary>
    {#if run.tasks.length > 0}
      <div class="parts">
        <div>
          <h6>{t('benchmark.byGroup')}</h6>
          <ul>
            {#each run.groups as of (of.group)}
              <li>
                {t(`benchmark.group.${of.group}`)}:
                <span class="num">{t('benchmark.of', { count: String(of.passed), all: String(of.tasks) })}</span>
              </li>
            {/each}
          </ul>
        </div>
        <div>
          <h6>{t('benchmark.missed')}</h6>
          {#if missed(run).length === 0}
            <p class="note">{t('benchmark.allPassed')}</p>
          {:else}
            <ul>
              {#each missed(run) as task (task.id)}
                <!-- The suite's own words, in English. -->
                <li><span lang="en">{task.title}</span>: <span class="muted">{t(`benchmark.why.${task.why ?? 'wrong'}`)}</span></li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>
    {/if}
    <div class="row">
      <p class="note">{t('benchmark.version', { version: run.app })}</p>
      <ActionButton id={`benchmark.remove.${run.id}`} variant="text" tone="secondary" />
    </div>
  </details>
{/snippet}

<div class="card" role="group" aria-labelledby="settings-benchmark" tabindex="-1" bind:this={card} data-testid="model-test">
  <h4 id="settings-benchmark">{t('benchmark.title')}</h4>
  <p class="note">{t('benchmark.about')} {locale() === 'en' ? '' : t('benchmark.english')}</p>

  {#if running}
    <div class="under-way" role="group" aria-label={t('benchmark.running', { model: nameOf(running.model) })}>
      <div class="row">
        <strong>{t('benchmark.running', { model: nameOf(running.model) })}</strong>
        <span class="muted">{t(sourceName(core.models, running.provider))}</span>
      </div>
      <progress max={running.of} value={running.done} aria-label={t('benchmark.running', { model: nameOf(running.model) })}></progress>
      <p class="line">
        <span role="status">
          {running.stopping
            ? t('benchmark.stopping')
            : t('benchmark.progress', { done: String(running.done), of: String(running.of), passed: String(running.passed) })}
        </span>
        {#if running.stop_at_usd !== null}
          <span class="num">{t('benchmark.spent', { cost: usd(running.cost_usd), most: usd(running.stop_at_usd) })}</span>
        {/if}
        {#if !running.stopping}<span>{t('benchmark.left', { time: about(running.seconds_left) })}</span>{/if}
      </p>
      <div class="row">
        <p class="note">
          {#if running.task === null}{t('benchmark.ready')}{:else}{t('benchmark.works')} <span lang="en">{running.task}</span>{/if}
        </p>
        <ActionButton id="benchmark.stop" variant="text" tone="secondary" />
      </div>
    </div>
  {:else}
    <div class="pick">
      <span class="label" id="benchmark-model">{t('benchmark.model')}</span>
      <div class="options" role="group" aria-labelledby="benchmark-model">
        {#each MODEL_PROVIDERS as of (of)}<ActionButton id={`benchmark.model.${of}`} variant="text" />{/each}
      </div>
      <span class="name">{nameOf(offer?.model ?? '')}</span>
    </div>
    <div class="pick">
      <span class="label" id="benchmark-tasks">{t('benchmark.tasks')}</span>
      <div class="options" role="group" aria-labelledby="benchmark-tasks">
        {#each SETS as of (of)}<ActionButton id={`benchmark.set.${of}`} variant="text" />{/each}
      </div>
    </div>
    <div class="row">
      <div class="takes" data-testid="model-test-cost" aria-live="polite">
        {#if offer?.blocked}
          <p class="warn">{failureMessage(offer.blocked.code)}</p>
        {:else if chosen && cost}
          <p>{cost}</p>
          <p class="note">{t(chosen.guess ? 'benchmark.time.guess' : 'benchmark.time', { time: about(chosen.seconds) })}</p>
        {/if}
      </div>
      <ActionButton id="benchmark.start" variant="text" tone="primary" />
    </div>
  {/if}

  {#if failure}
    <p class="bad" role="alert">{failureMessage(failure.code)} <span class="muted">{failure.detail}</span></p>
  {:else if core.benchmark.error}
    <p class="bad" role="alert">{failureMessage(core.benchmark.error.code)} <span class="muted">{core.benchmark.error.detail}</span></p>
  {/if}

  <h5 id="benchmark-results">{t(`benchmark.results.${set}`)}</h5>
  {#if runs.length === 0}
    <p class="note">{t('benchmark.none')}</p>
  {:else}
    <table aria-labelledby="benchmark-results">
      <thead>
        <tr>
          <th scope="col">{t('benchmark.model')}</th>
          <th scope="col">{t('benchmark.column.date')}</th>
          <th scope="col" class="num">{t('benchmark.column.passed')}</th>
          <th scope="col" class="num" title={t('benchmark.column.wrongTitle')}>{t('benchmark.column.wrong')}</th>
          <th scope="col" class="num">{t('benchmark.column.cost')}</th>
          <th scope="col" class="num">{t('benchmark.column.time')}</th>
        </tr>
      </thead>
      {#each runs as run (run.id)}
        {@const why = notWhole(run)}
        {@const at = startedAt(run.started)}
        <tbody>
          <tr>
            <th scope="row">{nameOf(run.model)} <span class="muted of">{t(sourceName(core.models, run.provider))}</span></th>
            <td><span class="of">{at.day}</span> <span class="muted of">{at.time}</span></td>
            <td class="num"><strong>{t('benchmark.of', { count: String(run.passed), all: String(run.tasks.length) })}</strong></td>
            <td class="num">{t('benchmark.of', { count: String(run.usage.failed_calls), all: String(run.usage.tool_calls) })}</td>
            <td class="num">{usd(run.spent_usd)}</td>
            <td class="num">{took(run.usage.seconds)}</td>
          </tr>
          <tr class="more">
            <td colspan="6">
              {#if why}<p class="note warn">{why}</p>{/if}
              {@render details(run)}
            </td>
          </tr>
        </tbody>
      {/each}
    </table>
  {/if}
</div>

<style>
  /* The card's look comes from app.css; this is its layout. */
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    margin: 12px 0;
    scroll-margin-top: 8px;
  }
  .card:focus {
    outline: none;
  }
  .card:focus-visible {
    outline: 2px solid var(--accent);
  }
  h4,
  h5,
  h6,
  p {
    margin: 0;
  }
  h5 {
    margin-top: 4px;
    font-size: 12px;
  }
  h6 {
    font-size: 11px;
    color: var(--muted);
  }
  .note,
  .muted,
  .label {
    color: var(--muted);
  }
  .note,
  .takes {
    font-size: 12px;
  }
  .takes {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .muted {
    font-size: 12px;
    font-weight: 400;
  }
  .of {
    white-space: nowrap;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  .pick,
  .row,
  .line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 12px;
  }
  .row {
    flex-wrap: nowrap;
  }
  .row > :first-child {
    flex: 1;
    min-width: 0;
  }
  .row > strong:first-child {
    flex: none;
  }
  .line {
    gap: 2px 16px;
    font-size: 12px;
  }
  .label {
    width: 70px;
    flex: none;
  }
  .options {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border: 1px solid var(--card-line);
    border-radius: 8px;
  }
  .options :global(.tb) {
    padding: 3px 10px;
    white-space: nowrap;
    color: var(--muted);
  }
  .options :global(.tb[aria-pressed='true']) {
    background: var(--card);
    color: var(--text);
    font-weight: 600;
    box-shadow: var(--elev-1);
  }
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .under-way {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--sunken);
  }
  progress {
    width: 100%;
    height: 6px;
    accent-color: var(--accent);
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }
  th,
  td {
    padding: 4px 8px 4px 0;
    text-align: left;
    vertical-align: baseline;
  }
  thead th {
    font-weight: 400;
    color: var(--muted);
  }
  th.num,
  td.num {
    text-align: right;
    padding-right: 0;
    padding-left: 8px;
    white-space: nowrap;
  }
  thead th.num {
    white-space: normal;
  }
  tbody {
    border-top: 1px solid var(--divider);
  }
  tbody th {
    min-width: 110px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .more td {
    padding: 0 0 6px;
  }
  details[open] {
    padding-bottom: 4px;
  }
  summary {
    width: fit-content;
    color: var(--muted);
    cursor: pointer;
  }
  .parts {
    display: grid;
    grid-template-columns: 1fr 2fr;
    gap: 14px;
    padding: 6px 0;
  }
  ul {
    margin: 4px 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
</style>
