<script lang="ts">
  // What the History tab lists: one part's entries or all, and whose. It
  // stands beside the tabs, so the list keeps its few lines (F-213).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { MAKERS, partsIn, type Maker } from '../lib/history';
  import { t } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const parts = $derived(partsIn(core.timeline.entries, new Set(core.parts.map((part) => part.id))));
</script>

{#if core.timeline.entries.length > 0}
  <div class="filter">
    <select aria-label={t('history.part')} bind:value={view.historyFilter.part}>
      <option value={null}>{t('history.part.all')}</option>
      {#each parts as part (part.id)}
        <option value={part.id}>{part.there ? part.name : t('history.part.gone', { name: part.name })}</option>
      {/each}
    </select>
    <select
      aria-label={t('history.by')}
      value={view.historyFilter.by}
      onchange={(event) => (view.historyFilter.by = event.currentTarget.value as Maker)}
    >
      {#each MAKERS as by (by)}
        <option value={by}>{t(`history.by.${by}`)}</option>
      {/each}
    </select>
  </div>
{/if}

<style>
  .filter {
    display: flex;
    gap: 6px;
    min-width: 0;
  }
  select {
    min-width: 0;
    max-width: 150px;
    height: 26px;
    padding: 0 4px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--raised);
    color: var(--text);
    font: inherit;
    font-size: 12px;
    text-overflow: ellipsis;
  }
  select:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
</style>
