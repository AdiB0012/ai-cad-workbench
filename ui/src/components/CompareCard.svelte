<script lang="ts">
  // A kept version held against the project (F-114, F-205): what differs in
  // the list, and the version as a ghost in the view. Nothing changes until
  // the user goes back to it, which is one undo step, and what it takes the
  // place of is kept first (F-209). Names come from the project and show as
  // text, never as HTML (F-810).
  import { getContext, onMount } from 'svelte';
  import type { VersionView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { brokenParts, comparedRows } from '../lib/compared';
  import { t } from '../lib/i18n/index.svelte';
  import { keptAt, versionName } from '../lib/versions';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import PreviewList from './PreviewList.svelte';

  let { version }: { version: VersionView } = $props();

  const core = getContext<CoreState>('core');

  let card = $state<HTMLElement>();
  onMount(() => card?.focus());
  const name = $derived(versionName(version));
  const rows = $derived(comparedRows(core));
  const broken = $derived(brokenParts(core));
</script>

<section class="compare card" bind:this={card} tabindex="-1" aria-label={t('versions.card')}>
  <header>
    <h3>{t('versions.cardTitle', { name })}</h3>
    <ActionButton id="version.back"><Icon name="close" /></ActionButton>
  </header>
  <p class="about">{t('versions.cardText', { when: keptAt(version) })}</p>
  {#if broken.length > 0}<p class="about warn" role="status">{t('versions.broken', { parts: broken.join(', ') })}</p>{/if}
  <PreviewList {rows} title={t('versions.nowThen', { name })} empty={t('versions.nothing')} />
  <div class="foot">
    <ActionButton id="version.back" variant="text" tone="secondary" />
    <ActionButton id="version.accept" variant="text" tone="primary" />
  </div>
</section>

<style>
  /* It floats over the model as a fix's card does. */
  .compare {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden auto;
    box-shadow: var(--elev-2);
  }
  .compare:focus {
    outline: none;
  }
  .compare:focus-visible {
    outline: 2px solid var(--accent);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
  }
  h3 {
    margin: 0;
    flex: 1;
    min-width: 0;
    font-size: inherit;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .about {
    margin: 0;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .warn {
    padding-top: 0;
    color: var(--warn);
  }
  /* The decision stays in sight below a long list. */
  .foot {
    position: sticky;
    bottom: 0;
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
</style>
