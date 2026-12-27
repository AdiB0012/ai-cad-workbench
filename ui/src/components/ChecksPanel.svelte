<script lang="ts">
  import { getContext } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import { t } from '../lib/i18n/index.svelte';
  import type { BottomTab, PanelState, View } from '../lib/view.svelte';
  import { panelRoom } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import HistoryFilter from './HistoryFilter.svelte';
  import HistoryList from './HistoryList.svelte';
  import Icon from './Icon.svelte';
  import IssuesList from './IssuesList.svelte';
  import NextStep from './NextStep.svelte';
  import PrintRecords from './PrintRecords.svelte';
  import ResizeGrip from './ResizeGrip.svelte';
  import ShoppingList from './ShoppingList.svelte';
  import VersionsList from './VersionsList.svelte';

  let { state, tab }: { state: PanelState; tab: BottomTab } = $props();

  const view = getContext<View>('view');
  // Never more than the window leaves the list (see panelRoom).
  const height = $derived(view.shown('checks', panelRoom('checks', innerWidth.current ?? Infinity, innerHeight.current ?? Infinity)));
</script>

{#if state !== 'hidden'}
  <section class="checks" aria-label={t('panel.checks')}>
    {#if state === 'open'}<ResizeGrip panel="checks" edge="top" label="panel.checks.resize" />{/if}
    <div class="bar">
      <!-- For want of room the next step goes below the tabs, and the button stays at the edge. -->
      <div class="row">
        <div class="tabs" role="tablist" aria-label={t('panel.checks.tabs')}>
          {#if view.mode === 'print'}<ActionButton id="checks.showPrints" variant="text" role="tab" />{/if}
          <ActionButton id="checks.showChecks" variant="text" role="tab" />
          <ActionButton id="checks.showShopping" variant="text" role="tab" />
          <ActionButton id="checks.showHistory" variant="text" role="tab" />
          <ActionButton id="checks.showVersions" variant="text" role="tab" />
        </div>
        {#if state === 'open' && tab === 'history'}<HistoryFilter />{/if}
        <span class="fill"></span>
        <!-- The next step of the part in view, also while the panel is minimized (F-906). -->
        <NextStep />
      </div>
      {#if state === 'open'}
        <ActionButton id="panel.checks.minimize"><Icon name="chevronDown" /></ActionButton>
      {:else}
        <ActionButton id="panel.checks.expand"><Icon name="chevronUp" /></ActionButton>
      {/if}
    </div>
    {#if state === 'open'}
      <div class={['list', { history: tab === 'history' }]} role="tabpanel" style:height={`${height}px`}>
        {#if tab === 'checks'}
          <IssuesList />
        {:else if tab === 'prints'}
          <PrintRecords />
        {:else if tab === 'shopping'}
          <ShoppingList />
        {:else if tab === 'versions'}
          <VersionsList />
        {:else}
          <HistoryList />
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .checks {
    position: relative;
    background: var(--panel);
    border-top: 1px solid var(--input-border);
  }
  .bar {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 5px 6px 5px 8px;
    background: var(--card-head);
  }
  .row {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
  }
  /* A sunken track with the chosen tab raised out of it, as the modes are. */
  .tabs {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .tabs :global(.tb) {
    padding: 4px 10px;
    font-weight: 500;
    color: var(--muted);
  }
  .tabs :global(.tb[aria-selected='true']) {
    background: var(--raised);
    box-shadow: var(--elev-1);
    color: var(--text);
  }
  .fill {
    flex: 1;
  }
  .list {
    box-sizing: border-box;
    border-top: 1px solid var(--input-border);
    padding: 2px 8px 8px;
    overflow: auto;
  }
  /* The timeline scrolls by itself, below what it has to say. */
  .history {
    display: flex;
    flex-direction: column;
    padding: 0 4px;
    overflow: hidden;
  }
</style>
