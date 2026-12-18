<script lang="ts">
  // Why the last command did not work, in the UI's language, with the
  // core's own detail (such as a path) below it.
  import type { Failure } from '../lib/core';
  import { failureMessage } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { failure, dismiss = true }: { failure: Failure; dismiss?: boolean } = $props();
</script>

<div class="notice" role="alert">
  <div class="text">
    <strong>{failureMessage(failure.code)}</strong>
    {#if failure.detail}<span class="detail">{failure.detail}</span>{/if}
  </div>
  {#if dismiss}<ActionButton id="notice.dismiss"><Icon name="close" /></ActionButton>{/if}
</div>

<style>
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 8px 10px 14px;
    border: 1px solid var(--border);
    border-left: 3px solid var(--bad);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: 0 6px 20px var(--shadow);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .detail {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
