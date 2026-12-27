<script lang="ts">
  // Print prep's tool bar above the plate, as the mockup draws it (spec
  // section 7, "Modes"): the steps of the part on the plate, from how it
  // prints best (F-505, F-506) to how its print fits (F-904). Plate arranges the parts that
  // are ready on plates (F-511). Split is to come and says so. "Open in Bambu
  // Studio" and "Mark as printed…" are not in the mockup: with them no step
  // needs another mode. While a build plate shows, its own bar has them for
  // all that lies on it.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partOnPlate, plateShown } from '../lib/print-prep';
  import { openInSlicerText } from '../lib/project-actions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const part = $derived(plateShown(core, view) ? null : partOnPlate(core, view));
</script>

<div class="row">
  <div class="bar" role="toolbar" aria-label={t('prep.tools')}>
    <ActionButton id="prep.optimize" variant="text" />
    <ActionButton id="prep.orient" variant="text" />
    <ActionButton id="prep.split" variant="text" />
    <ActionButton id="prep.plate" variant="text" />
    {#if part}
      <ActionButton id={`export.slicer.${part.id}`} variant="text">{t('prep.export')}</ActionButton>
      <ActionButton id={`slicer.open.${part.id}`} variant="text">{openInSlicerText(core)}</ActionButton>
      <ActionButton id={`print.record.${part.id}`} variant="text" />
    {/if}
    <ActionButton id="prep.report" variant="text" />
  </div>
</div>

<style>
  /* As the Design tool bar: in the middle where there is room, and never under the view menu. */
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
</style>
