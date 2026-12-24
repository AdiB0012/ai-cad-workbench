<script lang="ts">
  import { getContext } from 'svelte';
  import type { AppInfo } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';

  let { info }: { info: AppInfo | null } = $props();
  const core = getContext<CoreState>('core');
</script>

<footer class="status" aria-label={t('status.label')}>
  {#if core.project}
    <span>{core.project.name}</span>
    {#if core.project.save_error}
      <span class="bad" title={core.project.save_error.detail}>
        {t('status.saveFailed', { reason: failureMessage(core.project.save_error.code) })}
      </span>
      <span class="report"><ActionButton id="problem.open" variant="text" /></span>
    {:else}
      <span>{core.project.saved ? t('status.saved') : t('status.unsaved')}</span>
    {/if}
  {:else}
    <span>{t('status.noProject')}</span>
  {/if}
  <!-- The live region stays in the page, so a screen reader announces the text when it appears. -->
  <span class="live" role="status">{core.pending > 0 ? t('status.working') : ''}</span>
  <span class="fill"></span>
  <!-- F-304: always in view while the mode is on; it opens the privacy settings. -->
  {#if core.privacy.local_only}
    <span class="local-only"><ActionButton id="settings.section.privacy" variant="text">{t('status.localOnly')}</ActionButton></span>
  {/if}
  <span>{t('status.units')}</span>
  <span class="language"><ActionButton id="language.toggle" variant="text" /></span>
  {#if info}<span class="num">{t('status.version', { version: info.version })}</span>{/if}
</footer>

<style>
  .status {
    min-height: 28px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 18px;
    padding: 4px 14px;
    box-sizing: border-box;
    background: var(--panel);
    border-top: 1px solid var(--border);
    font-size: 12px;
    color: var(--muted);
  }
  .fill {
    flex: 1;
  }
  .bad {
    color: var(--bad);
  }
  .local-only :global(.tb) {
    padding: 0 6px;
    line-height: 18px;
    font-size: 12px;
    color: var(--accent);
    border: 1px solid currentColor;
    border-radius: 9px;
  }
  .report :global(.tb),
  .language :global(.tb) {
    /* 18 px high, so the 28 px bar keeps its height. */
    padding: 0 6px;
    line-height: 18px;
    font-size: 12px;
    color: var(--muted);
  }
  /* An empty live region takes no gap in the row. */
  .live:empty {
    margin-inline-start: -18px;
  }
</style>
