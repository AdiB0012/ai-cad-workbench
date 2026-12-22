<script lang="ts">
  // Says beside a dialog's buttons that the core still works on the call: a
  // rebuild can take seconds, and the buttons are off meanwhile. A quick
  // answer shows nothing.
  import { t } from '../lib/i18n/index.svelte';

  let { busy }: { busy: boolean } = $props();
</script>

{#if busy}<span class="working" role="status">{t('form.working')}</span>{/if}

<style>
  .working {
    margin-right: auto;
    align-self: center;
    font-size: 12px;
    color: var(--muted);
    animation: appear 0s 300ms both;
  }
  @keyframes appear {
    from {
      visibility: hidden;
    }
  }
</style>
