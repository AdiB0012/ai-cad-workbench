<script lang="ts">
  // The places on a plan card while the user edits it (F-204, F-404, F-407):
  // where each component stands, how it is turned, and the rooms kept for
  // them. After each change the core tries them at their real size, and a
  // line for each misfit says by how much. Nothing is built meanwhile.
  import { getContext, untrack } from 'svelte';
  import type { Failure, PlanInput, PlanTried } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { componentTitle } from '../lib/component-text';
  import { Coalescer } from '../lib/edit/coalesce';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { isTyped, misfits, withLayout, type LayoutDraft } from '../lib/plan-layout';
  import TripleField from './TripleField.svelte';

  let {
    plan,
    draft = $bindable(),
    sound = $bindable(),
  }: {
    /** The plan the edit started from, with its sizes as the card has them now. */
    plan: PlanInput;
    draft: LayoutDraft;
    /** Whether nothing speaks against building it so. An edit whose answer is on its way counts as sound: the core tries it again. */
    sound: boolean;
  } = $props();

  const core = getContext<CoreState>('core');

  /** The rooms a component can stand in: the plan's own and the project's. */
  const rooms = $derived([
    ...new Set([...(plan.spaces ?? []).map((s) => s.name), ...core.skeleton.filter((e) => e.kind === 'space').map((e) => e.name)]),
  ]);

  let answer = $state.raw<{ asked: string; tried: PlanTried | null; refused: Failure | null } | null>(null);
  const asked = $derived(isTyped(draft) ? JSON.stringify(withLayout(plan, $state.snapshot(draft))) : null);
  const lines = $derived(answer?.tried ? misfits(answer.tried) : []);
  /** What may not go together either. It does not hold the approval up: Verify looks at the build again. */
  const unknown = $derived(answer?.tried?.not_compared ?? []);
  /** The answer is about the fields as they are. */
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
    sound = asked !== null && !(current && (lines.length > 0 || answer?.refused));
  });

  function bought(component: string): string {
    const spec = core.components.components.find((c) => c.id === component)?.spec;
    return spec ? componentTitle(spec) : component;
  }
</script>

{#each plan.components ?? [] as one, i (one.part)}
  <fieldset class="place" data-place={one.part}>
    <legend>{t('plan.bought', { part: partName(one.part), component: bought(one.component) })}</legend>
    {#if rooms.length > 0}
      <label class="room">
        <span>{t('plan.standsIn')}</span>
        <select bind:value={draft.components[i]!.space}>
          <option value="">{t('plan.noSpace')}</option>
          {#each rooms as room (room)}<option value={room}>{room}</option>{/each}
        </select>
      </label>
    {/if}
    <TripleField name={t(draft.components[i]!.space === '' ? 'plan.mountAt' : 'plan.mountFrom')} unit="mm" bind:values={draft.components[i]!.at} />
    <TripleField name={t('layout.turn')} unit="°" bind:values={draft.components[i]!.turn} />
  </fieldset>
{/each}
{#each plan.spaces ?? [] as room, i (room.name)}
  <fieldset class="place" data-room={room.name}>
    <legend>{t('plan.room', { name: room.name })}</legend>
    <TripleField name={t('layout.from')} unit="mm" bind:values={draft.spaces[i]!.from} />
    <TripleField name={t('layout.to')} unit="mm" bind:values={draft.spaces[i]!.to} />
  </fieldset>
{/each}
<div class="tried" role="status" data-testid="plan-tried" data-current={current}>
  {#if answer?.refused}
    <p class="refused">{answer.refused.detail || t('failure.plan_invalid')}</p>
  {:else if lines.length > 0}
    <p class="refused">{t('plan.notTogether')}</p>
    <ul>
      {#each lines as { key, status, label, detail } (key)}
        <li data-status={status}><span class="label">{label}</span> <span class="detail">{detail}</span></li>
      {/each}
    </ul>
  {:else if answer?.tried}
    <p>{t(unknown.length > 0 ? 'clash.someNot' : 'plan.together')}</p>
  {/if}
  {#if unknown.length > 0}
    <ul>
      {#each unknown as { places, message } (places.join())}
        <li data-status="none"><span class="label">{t('clash.notCompared')}</span> <span class="detail">{t('clash.notComparedWhy', { places: places.map(partName).join(', '), why: message })}</span></li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .place {
    margin: 0;
    padding: 8px 10px 10px;
    border: 1px solid var(--divider);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  legend {
    padding: 0 4px;
    font-size: 12px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .room {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .room select {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .place :global(input[type='text']),
  .place select {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 3px 7px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .place :global(.values) {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .tried {
    font-size: 12px;
    color: var(--muted);
  }
  .tried p,
  .tried ul {
    margin: 0;
  }
  .tried ul {
    margin-top: 4px;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .tried li {
    padding-left: 8px;
    border-left: 2px solid var(--warn);
    overflow-wrap: anywhere;
  }
  .tried li[data-status='fail'] {
    border-left-color: var(--bad);
  }
  .tried li[data-status='none'] {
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
