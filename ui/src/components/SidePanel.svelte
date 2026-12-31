<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getContext } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { MessageKey } from '../lib/i18n/index.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { PanelState, View } from '../lib/view.svelte';
  import { panelRoom } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ResizeGrip from './ResizeGrip.svelte';

  let {
    panel,
    side,
    state,
    title,
    minimizedLabel,
    icon,
    flush = false,
    tabs,
    extra,
    foot,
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
    /** What the open panel's head shows in the title's place, such as tabs. */
    tabs?: Snippet;
    /** What the open panel's head shows before the minimize button. */
    extra?: Snippet;
    /** What stands below the content and stays there while it scrolls. */
    foot?: Snippet;
    children: Snippet;
  } = $props();

  const toward = $derived(side === 'left' ? 'chevronLeft' : 'chevronRight');
  const away = $derived(side === 'left' ? 'chevronRight' : 'chevronLeft');

  const view = getContext<View>('view');
  // Never more than the window leaves the panel (see panelRoom).
  const width = $derived(view.shown(panel, panelRoom(panel, innerWidth.current ?? Infinity, innerHeight.current ?? Infinity)));
</script>

{#if state === 'open'}
  <aside class="panel {side}" aria-label={t(title)} style:width={`${width}px`}>
    <div class="head">
      {#if tabs}{@render tabs()}{:else}<h2>{t(title)}</h2>{/if}
      {@render extra?.()}
      <ActionButton id={`panel.${panel}.minimize`}><Icon name={toward} /></ActionButton>
    </div>
    <div class="content" class:flush>{@render children()}</div>
    {#if foot}<div class="foot">{@render foot()}</div>{/if}
    <ResizeGrip {panel} edge={side === 'left' ? 'right' : 'left'} label={`panel.${panel}.resize`} />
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
    position: relative;
    box-sizing: border-box;
    background: var(--panel);
    display: flex;
    flex-direction: column;
    flex: 0 0 auto;
    min-width: 0;
    min-height: 0;
  }
  .panel.left {
    border-right: 1px solid var(--input-border);
  }
  .panel.right {
    border-left: 1px solid var(--input-border);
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
  /* Panel content sits in a well, a step behind the panel's own chrome. */
  .content {
    flex: 1;
    min-height: 0;
    /* A row that is a hair too wide brings no second scroll bar. */
    overflow: hidden auto;
    padding: 12px 14px;
    background: var(--well);
  }
  .foot {
    flex: none;
    padding: 10px 14px 12px;
    border-top: 1px solid var(--divider);
    background: var(--well);
  }
  .content.flush {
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
    border-right: 1px solid var(--input-border);
  }
  .rail.right {
    border-left: 1px solid var(--input-border);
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
