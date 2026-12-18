<script lang="ts">
  import { getContext } from 'svelte';
  import type { AppInfo } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';

  let { info }: { info: AppInfo | null } = $props();
  const core = getContext<CoreState>('core');
</script>

<footer class="status" aria-label={t('status.label')}>
  {#if core.project}
    <span>{core.project.name}</span>
    <span>{core.project.saved ? t('status.saved') : t('status.unsaved')}</span>
  {:else}
    <span>{t('status.noProject')}</span>
  {/if}
  {#if core.pending > 0}<span role="status">{t('status.working')}</span>{/if}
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
