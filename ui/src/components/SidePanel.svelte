<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getContext } from 'svelte';
  import type { MessageKey } from '../lib/i18n/index.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { PanelState, View } from '../lib/view.svelte';
  import { PANEL_WIDTHS, RESIZE_STEP } from '../lib/view.svelte';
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

  const view = getContext<View>('view');
  const limits = $derived(PANEL_WIDTHS[panel]);
  const width = $derived(view.widths[panel]);

  // The edge toward the viewport resizes the panel: drag it, or focus it
  // and use the arrow keys. A drag to the right widens the left panel and
  // narrows the right one.
  let drag: { x: number; width: number } | null = null;
  const grows = $derived(side === 'left' ? 1 : -1);

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { x: event.clientX, width };
  }

  function onpointermove(event: PointerEvent): void {
    if (drag) view.resize(panel, drag.width + grows * (event.clientX - drag.x));
  }

  function onpointerup(event: PointerEvent): void {
    drag = null;
    (event.currentTarget as HTMLElement).releasePointerCapture?.(event.pointerId);
  }

  function onkeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? RESIZE_STEP * 4 : RESIZE_STEP;
    const moves: Record<string, number | undefined> = {
      ArrowRight: width + grows * step,
      ArrowLeft: width - grows * step,
      Home: limits.min,
      End: limits.max,
    };
    const next = moves[event.key];
    if (next === undefined) return;
    event.preventDefault();
    view.resize(panel, next);
  }
</script>

{#if state === 'open'}
  <aside class="panel {side}" aria-label={t(title)} style:width={`${width}px`}>
    <div class="head">
      <h2>{t(title)}</h2>
      <ActionButton id={`panel.${panel}.minimize`}><Icon name={toward} /></ActionButton>
    </div>
    <div class="content" class:flush>{@render children()}</div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions: a focusable separator is the ARIA pattern for a resizable pane -->
    <div
      class="grip"
      role="separator"
      aria-orientation="vertical"
      aria-label={t(`panel.${panel}.resize`)}
      title={t('panel.resizeHint')}
      aria-valuenow={width}
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      tabindex="0"
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointercancel={onpointerup}
      {onkeydown}
      ondblclick={() => view.resize(panel, limits.initial)}
    ></div>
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
    /* The viewport keeps at least a third of a narrow window. */
    max-width: 33vw;
    min-width: 0;
    min-height: 0;
  }
  .panel.left {
    border-right: 1px solid var(--border);
  }
  .panel.right {
    border-left: 1px solid var(--border);
  }
  /* A strip on the edge toward the viewport, wider than the border so it
     is easy to hit. */
  .grip {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
    touch-action: none;
    z-index: 1;
  }
  .panel.left .grip {
    right: -5px;
  }
  .panel.right .grip {
    left: -5px;
  }
  .grip:hover,
  .grip:focus-visible {
    background: var(--accent);
    opacity: 0.5;
    outline: none;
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
