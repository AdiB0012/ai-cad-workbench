<script lang="ts">
  // The bought parts of the project, each kind once with how many there are
  // (F-401, F-407): screws, nuts, inserts, bearings, shafts and components
  // such as motors. The core counts them, with the copies of patterns and
  // mirrors, and once more for each place a part stands at (F-111). A click
  // selects them in the view (F-110). A component's name comes from the
  // project's files and shows as text (F-810).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { boughtKey, boughtName } from '../lib/gist';
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
</script>

<TreeSection section="components" count={core.bought.length}>
  {#if core.bought.length === 0}
    <p class="empty">{t('bought.none')}</p>
  {:else}
    <ul>
      {#each core.bought as bought (boughtKey(bought.item))}
        <li>
          <ActionButton id={`bought.${boughtKey(bought.item)}`} variant="text">
            <span class="name">{boughtName(bought.item)}</span>
            <span class="count num">{t('bought.count', { count: bought.count })}</span>
          </ActionButton>
        </li>
      {/each}
    </ul>
  {/if}
  <!-- The list of what to buy also has what the holes ask for (F-706). -->
  <p class="more"><ActionButton id="checks.showShopping" variant="text" /></p>
</TreeSection>

<style>
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 35vh;
    overflow-y: auto;
  }
  li :global(.tb) {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 0 8px 0 22px;
    text-align: left;
  }
  li :global(.tb:focus-visible) {
    outline-offset: -2px;
  }
  li :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .more {
    margin: 0;
    padding: 2px 8px 2px 19px;
  }
  .more :global(.tb) {
    min-height: 24px;
    padding: 1px 3px;
    font-size: 12px;
    color: var(--accent);
  }
  .empty {
    margin: 0;
    padding: 4px 8px 4px 22px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
