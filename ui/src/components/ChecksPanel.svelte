<script lang="ts">
  import { t } from '../lib/i18n/index.svelte';
  import type { BottomTab, PanelState } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import HistoryList from './HistoryList.svelte';
  import Icon from './Icon.svelte';

  let { state, tab }: { state: PanelState; tab: BottomTab } = $props();
</script>

{#if state !== 'hidden'}
  <section class="checks" aria-label={t('panel.checks')}>
    <div class="bar">
      <div class="tabs" role="tablist" aria-label={t('panel.checks.tabs')}>
        <ActionButton id="checks.showChecks" variant="text" role="tab" />
        <ActionButton id="checks.showHistory" variant="text" role="tab" />
      </div>
      <span class="fill"></span>
      {#if state === 'open'}
        <ActionButton id="panel.checks.minimize"><Icon name="chevronDown" /></ActionButton>
      {:else}
        <ActionButton id="panel.checks.expand"><Icon name="chevronUp" /></ActionButton>
      {/if}
    </div>
    {#if state === 'open'}
      <div class="list" role="tabpanel">
        {#if tab === 'checks'}
          <p class="empty">{t('checks.empty')}</p>
        {:else}
          <HistoryList />
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .checks {
    background: var(--panel);
    border-top: 1px solid var(--border);
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    padding: 5px 6px 5px 8px;
  }
  .tabs {
    display: flex;
    gap: 2px;
  }
  .tabs :global(.tb) {
    padding: 5px 10px;
    font-weight: 500;
    color: var(--muted);
  }
  .tabs :global(.tb[aria-selected='true']) {
    background: var(--sunken);
    color: var(--text);
  }
  .fill {
    flex: 1;
  }
  .list {
    border-top: 1px solid var(--divider);
    padding: 2px 16px 8px;
    min-height: 120px;
  }
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
</style>
