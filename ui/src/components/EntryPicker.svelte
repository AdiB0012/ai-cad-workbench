<script lang="ts">
  // Picks entries of the project plan: what a part needs first, or what a
  // question holds up (F-901). The picked ones stand as chips, and the menu
  // offers the rest.
  import { t } from '../lib/i18n/index.svelte';
  import Icon from './Icon.svelte';

  let {
    label,
    choices,
    picked,
    disabled,
    onpick,
  }: {
    label: string;
    /** The entries to pick from, in the plan's order; one with `why` cannot be picked, for that reason. */
    choices: { id: string; name: string; why?: string }[];
    picked: string[];
    disabled: boolean;
    /** The user picked the entry `id`, or took it out again. */
    onpick: (id: string, on: boolean) => void;
  } = $props();

  const uid = $props.id();
  const names = $derived(new Map(choices.map(({ id, name }) => [id, name])));
  const rest = $derived(choices.filter(({ id }) => !picked.includes(id)));

  function add(event: Event & { currentTarget: HTMLSelectElement }): void {
    const { value } = event.currentTarget;
    // The menu goes back to its first line, whatever comes of the pick.
    event.currentTarget.value = '';
    if (value !== '') onpick(value, true);
  }
</script>

<div class="field" role="group" aria-labelledby={`${uid}-label`}>
  <span id={`${uid}-label`}>{label}</span>
  <div class="picked">
    {#each picked as id (id)}
      {@const name = names.get(id) ?? id}
      <span class="chip">
        {name}
        <button type="button" {disabled} aria-label={t('projectPlan.unpick', { name })} title={t('projectPlan.unpick', { name })} onclick={() => onpick(id, false)}>
          <Icon name="close" size={10} />
        </button>
      </span>
    {/each}
    {#if rest.length > 0}
      <select {disabled} aria-label={t('projectPlan.pick', { label })} onchange={add}>
        <option value="">{t('projectPlan.pickOne')}</option>
        {#each rest as { id, name, why } (id)}<option value={id} disabled={why !== undefined}>{why === undefined ? name : `${name} (${why})`}</option>{/each}
      </select>
    {/if}
  </div>
</div>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--muted);
  }
  .picked {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 1px 4px 1px 8px;
    border-radius: 10px;
    background: var(--sunken);
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .chip button {
    display: flex;
    padding: 3px;
    border: 0;
    border-radius: 50%;
    background: none;
    color: var(--muted);
  }
  .chip button:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  select {
    min-width: 0;
    max-width: 100%;
    font: inherit;
    padding: 2px 4px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
</style>
