<script lang="ts">
  // The tool bar of Assemble mode, over the top of the view, with the six
  // buttons of the mockup (F-111, F-117). Place and Skeleton open their form
  // in the project panel, Interference shows which parts run into each other
  // (F-112), and Explode moves the parts apart in the view (F-109). Joint and
  // Interface are to come and say so.
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
</script>

<div class="row">
  <div class="bar" role="toolbar" aria-label={t('layout.bar')}>
    <ActionButton id="layout.addPlace" variant="text" />
    <ActionButton id="layout.joint" variant="text" />
    <ActionButton id="layout.interface" variant="text" />
    <ActionButton id="layout.addElement" variant="text" />
    <ActionButton id="layout.interference" variant="text" />
    <ActionButton id="layout.explode" variant="text" />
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
