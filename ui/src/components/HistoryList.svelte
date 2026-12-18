<script lang="ts">
  // The history tab: the steps undo can take back, newest first, with the
  // undone steps redo can make again above them (F-205).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';

  const core = getContext<CoreState>('core');
  // Furthest redo first, so the list reads newest to oldest.
  const undone = $derived([...core.history.redo].reverse());
</script>

{#if core.history.undo.length + core.history.redo.length === 0}
  <p class="empty">{t('history.empty')}</p>
{:else}
  <ol class="history" aria-label={t('history.list')}>
    {#each undone as label, index (`redo-${index}`)}
      <li class="undone"><span>{label}</span> <span class="tag">{t('history.undone')}</span></li>
    {/each}
    {#each core.history.undo as label, index (`undo-${index}`)}
      <li aria-current={index === 0 ? 'step' : undefined}>{label}</li>
    {/each}
  </ol>
{/if}

<style>
  .history {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
  }
  li {
    padding: 4px 0;
    border-bottom: 1px solid var(--divider);
  }
  li[aria-current='step'] {
    font-weight: 600;
  }
  .undone {
    color: var(--muted);
  }
  .tag {
    font-size: 11px;
  }
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
</style>
