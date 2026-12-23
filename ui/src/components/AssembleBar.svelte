<script lang="ts">
  // The tool bar of Assemble mode, over the top of the view as the mockups
  // place it (F-111, F-117). Each button opens its form in the project panel.
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
</script>

<div class="bar" role="toolbar" aria-label={t('layout.bar')}>
  <ActionButton id="layout.addPlace" variant="text" />
  <ActionButton id="layout.addElement" variant="text" />
</div>

<style>
  .bar {
    position: absolute;
    top: 12px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--elev-2);
    white-space: nowrap;
  }
  .bar :global(.tb[aria-pressed='true']) {
    background: var(--sunken);
  }
</style>
