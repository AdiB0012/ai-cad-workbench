<script lang="ts">
  import type { AppInfo } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';

  let { info }: { info: AppInfo | null } = $props();
</script>

<footer class="status" aria-label={t('status.label')}>
  <span>{t('status.noProject')}</span>
  <span class="fill"></span>
  <span>{t('status.units')}</span>
  <span>{t('status.language')}</span>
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
</style>
