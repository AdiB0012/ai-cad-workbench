<script lang="ts">
  // What the core says to the places of a plan that waits for approval
  // (F-407): it tries the components there at their real size, again after
  // each change of the plan or of the project. A line for each misfit says by
  // how much, and one what could not be compared. Nothing is built meanwhile.
  import { getContext, untrack } from 'svelte';
  import type { Failure, PlanInput, PlanTried } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { misfits, trialOf, type Standing } from '../lib/plan-layout';

  let {
    plan,
    quiet = false,
    standing = $bindable('sound'),
  }: {
    /** The plan to try, or `null` while one of its places is still being typed. */
    plan: PlanInput | null;
    /** Says only what speaks against the plan. */
    quiet?: boolean;
    /** What speaks against building it so. A plan whose answer is on its way counts as sound: the core tries an edit again before its build. */
    standing?: Standing;
  } = $props();

  const core = getContext<CoreState>('core');

  let answer = $state.raw<{ asked: string; tried: PlanTried | null; refused: Failure | null } | null>(null);
  const asked = $derived(plan && JSON.stringify(trialOf(plan)));
  const lines = $derived(answer?.tried ? misfits(answer.tried) : []);
  /** What may not go together either. It does not hold the approval up: Verify looks at the build again. */
  const unknown = $derived(answer?.tried?.not_compared ?? []);
  /** The answer is about the plan as it is. */
  const current = $derived(answer !== null && answer.asked === asked);

  const live = new Coalescer<string>(async (input) => {
    const result = await core.tryPlan(JSON.parse(input) as PlanInput);
    if (input === asked) answer = { asked: input, ...result };
  });
  $effect(() => {
    const input = asked;
    // The model below the plan may change while the card waits.
    void core.project?.revision;
    untrack(() => (input === null ? live.drop() : live.push(input)));
  });
  $effect.pre(() => {
    if (asked === null) standing = 'empty';
    else if (current && answer?.refused) standing = 'refused';
    else standing = current && lines.length > 0 ? 'misfit' : 'sound';
  });
</script>

<div class="tried" role="status" data-testid="plan-tried" data-current={current}>
  {#if asked === null}
    <p>{t('plan.whyEmpty')}</p>
  {:else if answer?.refused}
    <p class="refused">{answer.refused.detail || t('failure.plan_invalid')}</p>
  {:else if lines.length > 0}
    <p class="refused">{t('plan.notTogether')}</p>
    <ul>
      {#each lines as { key, status, label, detail } (key)}
        <li data-status={status}><span class="label">{label}</span> <span class="detail">{detail}</span></li>
      {/each}
    </ul>
  {:else if unknown.length > 0}
    <p>{t('clash.someNot')}</p>
  {:else if answer?.tried && !quiet}
    <p>{t('plan.together')}</p>
  {/if}
  {#if asked !== null && unknown.length > 0}
    <ul>
      {#each unknown as { places, message } (places.join())}
        <li data-status="none">
          <span class="label">{t('clash.notCompared')}</span>
          <span class="detail">{t('clash.notComparedWhy', { places: places.map(partName).join(', '), why: message })}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .tried {
    font-size: 12px;
    color: var(--muted);
  }
  p,
  ul {
    margin: 0;
  }
  ul {
    margin-top: 4px;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  li {
    padding-left: 8px;
    border-left: 2px solid var(--warn);
    overflow-wrap: anywhere;
  }
  li[data-status='fail'] {
    border-left-color: var(--bad);
  }
  li[data-status='none'] {
    border-left-color: var(--divider);
  }
  .refused,
  .label {
    color: var(--text);
  }
  .label {
    font-weight: 600;
  }
</style>
