<script lang="ts">
  // The places on a plan card while the user edits it (F-204, F-404, F-407):
  // where each component stands, how it is turned, how long a shock is
  // there, and the rooms kept for them. The core tries them after each change ([`PlanTrial`]).
  import { getContext } from 'svelte';
  import type { PlanInput } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { componentTitle, rangeOf, rangeText } from '../lib/component-text';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { isTyped, withLayout, type LayoutDraft, type Standing } from '../lib/plan-layout';
  import PlanTrial from './PlanTrial.svelte';
  import TripleField from './TripleField.svelte';

  let {
    plan,
    draft = $bindable(),
    standing = $bindable(),
  }: {
    /** The plan the edit started from, with its sizes as the card has them now. */
    plan: PlanInput;
    draft: LayoutDraft;
    /** What speaks against building it so. */
    standing: Standing;
  } = $props();

  const core = getContext<CoreState>('core');

  /** The rooms a component can stand in: the plan's own and the project's. */
  const rooms = $derived([
    ...new Set([...(plan.spaces ?? []).map((s) => s.name), ...core.skeleton.filter((e) => e.kind === 'space').map((e) => e.name)]),
  ]);

  const edited = $derived(isTyped(draft) ? withLayout(plan, $state.snapshot(draft)) : null);

  const known = (component: string) => core.components.components.find((c) => c.id === component)?.spec;

  function bought(component: string): string {
    const spec = known(component);
    return spec ? componentTitle(spec) : component;
  }
</script>

{#each plan.components ?? [] as one, i (one.part)}
  {@const range = rangeOf(known(one.component))}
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
    {#if range || draft.components[i]!.length !== ''}
      <label class="room">
        <span>{t('field.length_mm')}</span>
        <input
          type="text"
          spellcheck="false"
          autocomplete="off"
          aria-label={t('field.length_mm')}
          title={range ? rangeText(range) : t('layout.quantityTitle', { unit: 'mm' })}
          bind:value={draft.components[i]!.length}
        />
        <span aria-hidden="true">mm</span>
      </label>
    {/if}
  </fieldset>
{/each}
{#each plan.spaces ?? [] as room, i (room.name)}
  <fieldset class="place" data-room={room.name}>
    <legend>{t('plan.room', { name: room.name })}</legend>
    <TripleField name={t('layout.from')} unit="mm" bind:values={draft.spaces[i]!.from} />
    <TripleField name={t('layout.to')} unit="mm" bind:values={draft.spaces[i]!.to} />
  </fieldset>
{/each}
<PlanTrial plan={edited} bind:standing />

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
  .room select,
  .room input {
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
</style>
