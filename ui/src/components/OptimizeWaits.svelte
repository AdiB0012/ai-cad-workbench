<script lang="ts">
  // An optimization in the preview while its tab is not in sight, as in
  // another mode: what the ghost in the view is, and the way to its list
  // (F-505, F-506).
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';

  let { part }: { part: string } = $props();
</script>

<section class="waits card" aria-label={t('optimize.tabTitle')}>
  <p role="status">{t('optimize.waits', { part: partName(part) })}</p>
  <div class="foot">
    <ActionButton id="optimize.discard" variant="text" tone="secondary" />
    <ActionButton id="optimize.show" variant="text" tone="primary" />
  </div>
</section>

<style>
  .waits {
    box-shadow: var(--elev-2);
  }
  p {
    margin: 0;
    padding: 10px 12px;
    overflow-wrap: anywhere;
  }
  .foot {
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
