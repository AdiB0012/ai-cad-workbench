<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { MessageKey } from '../lib/i18n/index.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { PanelState } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let {
    panel,
    side,
    state,
    title,
    minimizedLabel,
    icon,
    flush = false,
    children,
  }: {
    panel: 'project' | 'assistant';
    side: 'left' | 'right';
    state: PanelState;
    title: MessageKey;
    minimizedLabel: MessageKey;
    /** The icon on the minimized rail. */
    icon: 'cube' | 'chat';
    /** Whether the content fills the panel and scrolls its own parts, as the assistant does. */
    flush?: boolean;
    children: Snippet;
  } = $props();

  const toward = $derived(side === 'left' ? 'chevronLeft' : 'chevronRight');
  const away = $derived(side === 'left' ? 'chevronRight' : 'chevronLeft');
</script>

{#if state === 'open'}
  <aside class="panel {side}" aria-label={t(title)}>
    <div class="head">
      <h2>{t(title)}</h2>
      <ActionButton id={`panel.${panel}.minimize`}><Icon name={toward} /></ActionButton>
    </div>
    <div class="content" class:flush>{@render children()}</div>
  </aside>
{:else if state === 'minimized'}
  <aside class="rail {side}" aria-label={t(minimizedLabel)}>
    <ActionButton id={`panel.${panel}.expand`}><Icon name={away} /></ActionButton>
    <span class="rule"></span>
    <span class="rail-icon" aria-hidden="true"><Icon name={icon} /></span>
  </aside>
{/if}

<style>
  .panel {
    box-sizing: border-box;
    background: var(--panel);
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .panel.left {
    flex: 0 1 260px;
    border-right: 1px solid var(--border);
  }
  .panel.right {
    flex: 0 1 340px;
    border-left: 1px solid var(--border);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 6px 6px 14px;
    border-bottom: 1px solid var(--divider);
  }
  h2 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }
  .content {
    flex: 1;
    overflow: auto;
    padding: 12px 14px;
  }
  .content.flush {
    min-height: 0;
    overflow: hidden;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  .rail {
    flex: 0 0 44px;
    box-sizing: border-box;
    background: var(--panel);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 4px 0;
  }
  .rail.left {
    border-right: 1px solid var(--border);
  }
  .rail.right {
    border-left: 1px solid var(--border);
  }
  .rule {
    width: 20px;
    height: 1px;
    background: var(--divider);
    margin: 4px 0;
  }
  .rail-icon {
    width: 32px;
    height: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
</style>
