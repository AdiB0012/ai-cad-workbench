<script lang="ts">
  // What to do next in a project, for which part, and what comes then (F-901):
  // each with the click that starts it. The core says which entries of the
  // plan nothing blocks; one that waits shows with what it waits for.
  import { getContext } from 'svelte';
  import type { PlanItemView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { stepOf, stepTitle, upcoming } from '../lib/plan-page';
  import { nothingNext, toBeBuilt } from '../lib/project-plan';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');

  const plan = $derived(core.plan);
  const empty = $derived(plan.items.length + plan.questions.length === 0);
  const first = $derived(plan.items.find((item) => item.id === plan.next[0]));
  const step = $derived(first && stepOf(core, first));
  const later = $derived(upcoming(plan));
  /** Nothing to start: the plan has no entry yet, or all of them are done or wait. */
  const nothing = $derived(nothingNext(plan) ?? 'planPage.noEntries');
  const talked = $derived(core.chat.messages.length > 0);
</script>

<!-- The ways to start an entry: a task is ticked off, a part to be built has two, any other part one. -->
{#snippet start(item: PlanItemView, main = false)}
  {@const tone = main ? 'primary' : undefined}
  {#if item.task}
    <ActionButton id={`project.plan.done.${item.id}`} variant="text" {tone} />
  {:else if toBeBuilt(item, core.parts)}
    <ActionButton id={`project.plan.assistant.${item.id}`} variant="text" {tone} />
    <ActionButton id={`project.plan.byHand.${item.id}`} variant="text" tone={main ? 'secondary' : undefined} />
  {:else}
    <ActionButton id={`project.plan.start.${item.id}`} variant="text" {tone} />
  {/if}
{/snippet}

<section class="card next" aria-label={t('planPage.nextStep')}>
  <p class="small">{t('planPage.nextStep')}</p>
  {#if empty}
    <p>{t('projectPlan.empty')}</p>
    <div class="row">
      <ActionButton id="project.plan.ask" variant="text" tone="primary" />
      {#if core.parts.length > 0}<ActionButton id="project.plan.addParts" variant="text" tone="secondary" />{/if}
    </div>
  {:else}
    {#if first && step}
      <h2 data-testid="plan-next" data-entry={first.id}>{stepTitle(step)}</h2>
      {#if step.about}<p class="about">{step.about}</p>{/if}
      {#if first.note}<p class="about">{first.note}</p>{/if}
    {:else}
      <h2 role="status" data-testid="plan-next">{t(nothing)}</h2>
    {/if}
    {#if first || talked}
      <div class="row">
        {#if first}{@render start(first, true)}{/if}
        {#if talked}<ActionButton id="project.plan.continue" variant="text" tone="secondary" />{/if}
      </div>
    {/if}
    {#if later.length > 0}
      <ol class="later" aria-label={t('planPage.later')}>
        {#each later as { item, held }, i (item.id)}
          {@const then = stepOf(core, item)}
          <li data-later={item.id}>
            <span class="when">{t(i === 0 ? 'planPage.then' : 'planPage.after')}</span>
            <div class="what">
              <p>{stepTitle(then)}</p>
              {#if held ?? then.about}<p class="note">{held ?? then.about}</p>{/if}
            </div>
            {#if held === null}<div class="start">{@render start(item)}</div>{/if}
          </li>
        {/each}
      </ol>
    {/if}
  {/if}
</section>

<style>
  .next {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 20px;
  }
  .small,
  .when {
    font-size: 13px;
    color: var(--muted);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .about {
    max-width: 62ch;
    color: var(--muted);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
  .row :global(.tb.btn) {
    min-height: 36px;
    padding: 0 14px;
    font-weight: 500;
  }
  .later {
    list-style: none;
    margin: 12px 0 0;
    padding: 12px 0 0;
    border-top: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .later li {
    display: flex;
    align-items: baseline;
    gap: 4px 12px;
  }
  .when {
    flex: 0 0 64px;
  }
  .what {
    flex: 1;
    min-width: 0;
  }
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .start {
    flex: 0 1 auto;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
  }
  .start :global(.tb) {
    padding: 2px 8px;
    font-weight: 500;
  }
  .start :global(.tb:enabled) {
    color: var(--accent);
  }
</style>
