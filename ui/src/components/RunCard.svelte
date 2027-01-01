<script lang="ts">
  // The card of a run (F-215): the stages of a plan the assistant works
  // through alone, how each stands, and what the run used of its limits. It
  // stands under the run's last message, so it is where the user looks. A
  // stage that asks shows its questions here, and the others go on meanwhile
  // (F-203). Once the run waits, the user ticks the stages to keep: each
  // becomes a step in the history of its own (F-205). One that rests on
  // another stays and goes with it, and the card says so before the click. One
  // that stopped before its end can be kept too, and the card says that it is
  // not finished (F-209).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ChatPlan, ChatRun, RunStage } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { limitNote, usd, usedOf } from '../lib/costs';
  import { t } from '../lib/i18n/index.svelte';
  import { partNames } from '../lib/names.svelte';
  import { answers as somebodyAnswers } from '../lib/programs';
  import { carried, chosen, ticked, toggled } from '../lib/runs';
  import ActionButton from './ActionButton.svelte';
  import BuildPictures from './BuildPictures.svelte';
  import Icon from './Icon.svelte';
  import PreviewList from './PreviewList.svelte';
  import QuestionFields from './QuestionFields.svelte';

  let { run, plan, onstart }: { run: ChatRun; plan: ChatPlan | null; onstart: () => void } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  /** It waits for the user, who decides now. */
  const waits = $derived(run.state === 'waiting' && core.chat.waiting === 'run');
  const open = $derived(run.state === 'working' || run.state === 'waiting');
  /** The stages with something to keep, built to their end or not. */
  const built = $derived(run.stages.filter((stage) => stage.can_keep).length);
  const kept = $derived(run.stages.filter((stage) => stage.state === 'accepted').length);
  /** The stages that are not built yet, and that a decision now leaves out. */
  const left = $derived(run.stages.filter(({ state }) => state === 'waiting' || state === 'asked').length);
  const paused = $derived(run.stages.some((stage) => stage.state === 'paused'));
  /** Which stage works now, as the user counts. */
  const at = $derived(run.stages.findIndex((stage) => stage.state === 'working') + 1);

  let busy = $state(false);
  /** The user's ticks, while the run waits; `null` before the first click. */
  let own = $state.raw<ReadonlySet<number> | null>(null);
  const ticks = $derived(own ?? ticked(run));
  $effect.pre(() => {
    if (!waits) own = null;
  });

  /** What the user typed for each stage that asks. */
  let answers = $state<Record<string, string[]>>({});
  $effect.pre(() => {
    for (const { id, questions } of run.stages) answers[id] ??= questions.map(() => '');
  });

  async function doing(step: () => Promise<boolean>, starts: boolean): Promise<void> {
    busy = true;
    try {
      if ((await step()) && starts) onstart();
    } finally {
      busy = false;
    }
  }

  function answer(stage: number, proposals: boolean): void {
    const { id, questions } = run.stages[stage]!;
    const typed = questions.map((_, i) => answers[id]?.[i]?.trim() ?? '');
    const given = typed.map((text) => (proposals || text === '' ? null : text));
    // A run that was stopped goes on with Go on alone.
    void doing(() => core.answerStage(stage, given), waits && run.pause === null);
  }

  $effect.pre(() => {
    if (!open) return;
    const free = () => !busy && !core.stopping;
    const asks = run.stages.flatMap((stage, n) => (stage.state === 'asked' ? [n] : []));
    const removes = [
      actions.register({
        id: 'chat.run.accept',
        label: () => 'run.accept',
        title: () => 'run.acceptTitle',
        params: () => ({ kept: String(ticks.size), all: String(built) }),
        enabled: () => waits && free() && ticks.size > 0,
        why: () => (waits && ticks.size === 0 ? 'run.whyNone' : null),
        run: () => void doing(() => core.acceptStages(chosen(run, ticks, t)), false),
      }),
      actions.register({
        id: 'chat.run.reject',
        label: () => (built > 0 ? 'run.reject' : 'run.end'),
        title: () => 'run.rejectTitle',
        enabled: () => waits && free(),
        run: () => void doing(() => core.rejectBuild(), false),
      }),
      actions.register({
        id: 'chat.run.goOn',
        label: () => 'run.goOn',
        title: () => 'run.goOnTitle',
        enabled: () => waits && run.can_go_on && free() && somebodyAnswers(core.chat),
        run: () => void doing(() => core.goOn(), true),
      }),
      ...asks.flatMap((n) => [
        actions.register({
          id: `chat.run.answer.${n}`,
          label: () => 'chat.answer',
          title: () => (run.pause === null ? 'run.answerTitle' : 'run.answerLaterTitle'),
          enabled: free,
          run: () => answer(n, false),
        }),
        actions.register({
          id: `chat.run.answerDefaults.${n}`,
          label: () => 'chat.answerDefaults',
          title: () => (run.pause === null ? 'run.answerDefaultsTitle' : 'run.answerDefaultsLaterTitle'),
          enabled: free,
          run: () => answer(n, true),
        }),
      ]),
    ];
    return () => removes.forEach((remove) => remove());
  });

  /** Where the run stands, beside its title. */
  const standing = $derived.by((): string => {
    if (run.state === 'lost') return t('plan.state.lost');
    if (run.state === 'outdated') return t('run.state.outdated');
    if (run.state === 'decided') return t('run.state.decided', { kept: String(kept), all: String(run.stages.length) });
    if (run.state === 'working') return t('run.state.working', { n: String(at), all: String(run.stages.length) });
    if (run.pause !== null) return t(`run.state.${run.pause}`);
    return t(run.stages.some((stage) => stage.state === 'asked') ? 'run.state.asks' : 'run.state.waiting');
  });

  function stands({ state, sound, to_confirm, failure, can_keep }: RunStage): string {
    if (state === 'built' && to_confirm && open) return t('run.stage.toConfirm');
    if (state === 'built') return t(sound ? 'run.stage.built' : 'run.stage.unsound');
    // What was left when the user ended the run needs no other reason.
    if (state === 'left_out' && !open) return t('run.stage.failed');
    // What is there of it can be kept, so it reads as begun and not as built.
    if (state === 'paused' && can_keep) return t(failure === null || failure === 'no_plan' ? 'run.stage.paused' : `run.stage.paused.${failure}`);
    if (state === 'accepted' && failure !== null) return t('run.stage.kept');
    if (state === 'failed' || state === 'paused') return t(failure === null ? 'run.stage.failed' : `run.stage.failed.${failure}`);
    return t(`run.stage.${state}`);
  }

  /** The stages at `places`, in their own words. */
  const named = (places: number[]): string => places.map((n) => run.stages[n]!.builds).join('; ');

  const used = $derived(
    [
      run.cost_usd === null ? '' : t('run.cost', { used: usedOf(run.cost_usd, run.limits.cost_usd), allowed: usd(run.limits.cost_usd) }),
      t('run.minutes', { allowed: String(run.limits.minutes) }),
    ].filter((s) => s !== '').join(' · '),
  );
  const checks = $derived(run.verdict?.checks ?? []);
  const held = $derived(checks.filter((check) => check.status === 'passed').length);
  /** Whether the assistant looked at what each stage built: the least of it holds for the whole. */
  const seen = $derived.by(() => {
    const plans = run.stages.flatMap((stage) => (stage.can_keep ? (core.chat.plans.find((p) => p.reply === stage.plan) ?? []) : []));
    if (plans.some((p) => p.seen === false)) return false;
    return plans.length > 0 && plans.every((p) => p.seen === true) ? true : null;
  });

  const GLYPHS = { waiting: '○', working: '…', asked: '?', built: '✓', paused: '!', failed: '✗', left_out: '–', accepted: '✓', rejected: '✗' } as const;
</script>

<section class="run card" data-state={run.state} aria-label={t('run.card')}>
  <header>
    <span class="title">{t('run.title')}</span>
    <span class="state" role="status">{standing}</span>
  </header>
  {#if waits && built > 0}
    <!-- Above the ticks, so that these stay beside the buttons they are for. -->
    <PreviewList />
    {#if plan}<BuildPictures plan={{ ...plan, seen }} />{/if}
  {/if}
  <ol class="stages" class:divided={waits && built > 0} aria-label={t('run.stages')}>
    {#each run.stages as stage, n (stage.id)}
      {@const rests = carried(run, n)}
      <li data-stage={stage.id} data-state={stage.state} data-sound={stage.sound}>
        {#if waits && stage.can_keep}
          <input
            type="checkbox"
            id={`keep-${run.plan}-${n}`}
            checked={ticks.has(n)}
            disabled={busy}
            aria-describedby={`stands-${run.plan}-${n}`}
            onchange={() => (own = toggled(run, ticks, n))}
          />
          <label class="what" for={`keep-${run.plan}-${n}`}>{stage.builds}</label>
        {:else}
          <span class="mark" aria-hidden="true">{stage.state === 'built' && !stage.sound ? '!' : GLYPHS[stage.state]}</span>
          <span class="what">{stage.builds}</span>
        {/if}
        <span class="more" id={`stands-${run.plan}-${n}`}>
          {stands(stage)}{#if stage.parts.length > 0 && waits}{` · ${partNames(stage.parts).join(', ')}`}{/if}
        </span>
        {#if waits && rests.length > 0}<span class="more">{t('run.carries', { stages: named(rests) })}</span>{/if}
        {#if stage.state === 'asked' && open}
          <div class="questions" role="group" aria-label={t('run.questionsOf', { stage: stage.builds })}>
            <p class="more">{t('chat.questionsHint')}</p>
            {#if stage.questions.some((question) => question.planned)}<p class="more">{t('run.planned')}</p>{/if}
            <QuestionFields items={stage.questions} of={`${run.plan}-${n}`} bind:answers={answers[stage.id]!} onenter={() => actions.run(`chat.run.answer.${n}`)} />
            <div class="row">
              <ActionButton id={`chat.run.answerDefaults.${n}`} variant="text" tone="secondary" />
              <ActionButton id={`chat.run.answer.${n}`} variant="text" tone="primary" />
            </div>
          </div>
        {/if}
      </li>
    {/each}
  </ol>
  <p class="used" data-testid="run-used">{used}</p>
  {#if run.limit && waits}<p class="limit" role="note">{limitNote(run.limit, true)}</p>{/if}
  {#if checks.length > 0}
    <!-- AD-18: the app's word on the whole plan, once nothing is left to do. -->
    <p class="verified" data-all-hold={held === checks.length}>
      {#if held === checks.length}<Icon name="check" size={12} />{:else}<span class="dot" aria-hidden="true"></span>{/if}
      <span>{t('run.verified', { held: String(held), all: String(checks.length) })}</span>
    </p>
  {/if}
  {#if run.state === 'outdated'}<p class="hint">{t('run.outdatedHint')}</p>{/if}
  {#if waits}
    <p class="hint">
      {t(built > 0 ? 'run.reviewHint' : 'run.nothingHint')}{#if left > 0}{` ${t(built > 0 ? 'run.endsHint' : 'run.endsHintNothing')}`}{/if}{#if paused}{` ${t('run.pausedHint')}`}{/if}
    </p>
    <div class="foot">
      <ActionButton id="chat.run.reject" variant="text" tone="secondary" />
      {#if run.can_go_on}<ActionButton id="chat.run.goOn" variant="text" tone={built > 0 ? 'secondary' : 'primary'} />{/if}
      {#if built > 0}<ActionButton id="chat.run.accept" variant="text" tone="primary" />{/if}
    </div>
  {/if}
</section>

<style>
  .run {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .run[data-state='working'] {
    border-color: var(--accent);
  }
  /* The run waits for the user: the card stands out with a soft ring. */
  .run[data-state='waiting'] {
    border-color: var(--accent);
    box-shadow:
      var(--elev-1),
      0 0 0 3px var(--accent-soft);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 6px;
    min-height: 22px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
  }
  .title {
    font-weight: 600;
  }
  .state {
    font-size: 12px;
    color: var(--muted);
  }
  .state::before {
    content: '·';
    margin-right: 6px;
  }
  .stages {
    list-style: none;
    margin: 0;
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .stages li {
    display: grid;
    grid-template-columns: 18px 1fr;
    column-gap: 6px;
  }
  .stages input[type='checkbox'] {
    margin: 2px 0 0;
    justify-self: center;
    align-self: start;
    accent-color: var(--accent);
  }
  .what {
    overflow-wrap: anywhere;
  }
  .more {
    grid-column: 2;
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .mark {
    text-align: center;
    color: var(--muted);
  }
  [data-state='working'] .mark,
  [data-state='asked'] .mark {
    font-weight: 600;
    color: var(--accent);
  }
  [data-state='built'] .mark,
  [data-state='accepted'] .mark {
    color: var(--ok);
  }
  [data-state='paused'] .mark,
  [data-state='built'][data-sound='false'] .mark {
    font-weight: 600;
    color: var(--warn);
  }
  [data-state='failed'] .mark {
    color: var(--bad);
  }
  .questions {
    grid-column: 2;
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding: 8px 10px;
    border: 1px solid var(--accent);
    border-radius: 8px;
    background: var(--card-head);
  }
  .questions .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
  }
  .used,
  .limit,
  .hint {
    margin: 0;
    padding: 0 12px 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .limit {
    color: var(--warn);
  }
  .verified + .hint {
    padding-top: 8px;
  }
  /* Below the pictures. */
  .divided {
    border-top: 1px solid var(--divider);
  }
  .verified {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--warn);
    font-size: 12px;
    color: var(--muted);
    background: var(--warn-soft);
  }
  .verified[data-all-hold='true'] {
    border-top-color: var(--divider);
    color: var(--ok);
    background: var(--ok-soft);
  }
  .verified span:not(.dot) {
    color: var(--muted);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
    background: var(--warn);
  }
  .foot {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
</style>
