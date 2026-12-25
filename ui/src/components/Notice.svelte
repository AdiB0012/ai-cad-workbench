<script lang="ts">
  // Why the last command did not work, in the UI's language, with the
  // core's own detail (such as a path) below it, and the way to a problem
  // report where something broke (NF-16).
  import type { Failure } from '../lib/core';
  import { broke } from '../lib/failure';
  import { failureMessage } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ReportLink from './ReportLink.svelte';

  let {
    failure,
    dismiss = true,
    report = true,
  }: {
    failure: Failure;
    dismiss?: boolean;
    /** Whether it may offer the problem report; the report's own dialog does not. */
    report?: boolean;
  } = $props();
</script>

<div class="notice" role="alert">
  <span class="dot" aria-hidden="true"></span>
  <div class="text">
    <strong>{failureMessage(failure.code)}</strong>
    {#if failure.detail}<span class="detail">{failure.detail}</span>{/if}
    {#if report && broke(failure.code)}<ReportLink />{/if}
  </div>
  {#if dismiss}<ActionButton id="notice.dismiss"><Icon name="close" /></ActionButton>{/if}
</div>

<style>
  /* A card that floats over the model: a red dot marks it as a failure. */
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 8px 10px 14px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-2);
  }
  .dot {
    width: 7px;
    height: 7px;
    margin-top: 6px;
    border-radius: 50%;
    background: var(--bad);
    flex: none;
  }
  .text {
    flex: 1;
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
