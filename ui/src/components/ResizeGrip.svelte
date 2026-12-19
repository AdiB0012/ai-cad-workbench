<script lang="ts">
  // The edge of a panel toward the viewport, which resizes the panel: drag
  // it, or focus it and use the arrow keys (Shift for bigger steps, Home and
  // End for the limits). A double-click puts the panel back to its first
  // size. The size is view state, never model data (AD-01).
  import { getContext } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { MessageKey } from '../lib/i18n/index.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { PanelId, View } from '../lib/view.svelte';
  import { PANEL_SIZES, RESIZE_STEP, panelRoom } from '../lib/view.svelte';

  let {
    panel,
    edge,
    label,
  }: {
    panel: PanelId;
    /** The panel's edge the grip sits on: the one toward the viewport. */
    edge: 'left' | 'right' | 'top';
    label: MessageKey;
  } = $props();

  const view = getContext<View>('view');
  const limits = $derived(PANEL_SIZES[panel]);
  // The most the window leaves the panel; the size shown never exceeds it,
  // so the separator reports the width or height the panel has.
  const room = $derived(panelRoom(panel, innerWidth.current ?? Infinity, innerHeight.current ?? Infinity));
  const size = $derived(view.shown(panel, room));
  const vertical = $derived(edge !== 'top');
  // Moving a right edge to the right grows the panel; moving a left edge to
  // the left, or a top edge up, grows it too.
  const grows = $derived(edge === 'right' ? 1 : -1);

  let drag: { from: number; size: number } | null = null;

  const along = (event: PointerEvent) => (vertical ? event.clientX : event.clientY);

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { from: along(event), size };
  }

  function onpointermove(event: PointerEvent): void {
    if (drag) view.resize(panel, drag.size + grows * (along(event) - drag.from), room);
  }

  function onpointerup(event: PointerEvent): void {
    drag = null;
    (event.currentTarget as HTMLElement).releasePointerCapture?.(event.pointerId);
  }

  function onkeydown(event: KeyboardEvent): void {
    // Keys with Alt, Ctrl or Meta belong to the app's shortcuts.
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const step = event.shiftKey ? RESIZE_STEP * 4 : RESIZE_STEP;
    // The key that moves the edge toward larger coordinates.
    const forward = vertical ? 'ArrowRight' : 'ArrowDown';
    const back = vertical ? 'ArrowLeft' : 'ArrowUp';
    const moves: Record<string, number | undefined> = {
      [forward]: size + grows * step,
      [back]: size - grows * step,
      Home: limits.min,
      End: room,
    };
    const next = moves[event.key];
    if (next === undefined) return;
    event.preventDefault();
    view.resize(panel, next, room);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions: a focusable separator is the ARIA pattern for a resizable pane -->
<div
  class="grip {edge}"
  role="separator"
  aria-orientation={vertical ? 'vertical' : 'horizontal'}
  aria-label={t(label)}
  title={t('panel.resizeHint')}
  aria-valuenow={size}
  aria-valuemin={limits.min}
  aria-valuemax={room}
  tabindex="0"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  {onkeydown}
  ondblclick={() => view.resize(panel, limits.initial, room)}
></div>

<style>
  /* A strip on the edge, wider than the border so it is easy to hit. */
  .grip {
    position: absolute;
    z-index: 1;
    touch-action: none;
  }
  .grip.left,
  .grip.right {
    top: 0;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
  }
  .grip.right {
    right: -5px;
  }
  .grip.left {
    left: -5px;
  }
  .grip.top {
    left: 0;
    right: 0;
    top: -5px;
    height: 8px;
    cursor: row-resize;
  }
  .grip:hover,
  .grip:focus-visible {
    background: var(--accent);
    opacity: 0.5;
    outline: none;
  }
</style>
