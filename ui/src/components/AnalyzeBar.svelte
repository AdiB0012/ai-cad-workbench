<script lang="ts">
  // The tool bar of Analyze mode, over the top of the view, with the buttons
  // of the mockup (F-600; spec section 7, "Modes"). Strength is to come and
  // says so.
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
</script>

<div class="row">
  <div class="bar" role="toolbar" aria-label={t('analyze.bar')}>
    <ActionButton id="analyze.mass" variant="text" />
    <ActionButton id="analyze.centre" variant="text" />
    <ActionButton id="analyze.strength" variant="text" />
    <ActionButton id="analyze.overhang" variant="text" />
    <ActionButton id="analyze.compare" variant="text" />
  </div>
</div>

<style>
  /* As the other modes' tool bars: in the middle where there is room, and never under the view menu. */
  .row {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(118px, 1fr);
  }
  .bar {
    grid-column: 2;
    pointer-events: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--elev-2);
  }
  .bar :global(.tb) {
    padding: 5px 9px;
    white-space: nowrap;
  }
  .bar :global(.tb[aria-pressed='true']) {
    background: var(--sunken);
  }
</style>
