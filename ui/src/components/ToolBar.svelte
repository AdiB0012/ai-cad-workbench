<script lang="ts">
  // A mode's tool bar above the model, as the mockups draw it: the icon of
  // each tool with its name below (spec section 7, "Modes";
  // docs/architecture.md, "Tool bars"). Resting on a tool, or reaching it by
  // keyboard, shows the card that says what it does. A grey tool can be
  // reached too, since its card says what it needs first.
  import { getContext, onDestroy } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { BarButton, BarTool } from '../lib/bar-tools';
  import { t } from '../lib/i18n/index.svelte';
  import ToolCard from './ToolCard.svelte';
  import ToolIcon from './ToolIcon.svelte';

  let { label, buttons }: { label: string; buttons: BarButton[] } = $props();

  const actions = getContext<Actions>('actions');

  /** How long the pointer rests on a tool before its card shows. */
  const REST = 400;
  /** How long a card stays once the pointer left, so that it can go on to the card or to the next tool. */
  const LINGER = 150;

  const CARD = 'tool-card';

  /** The card that shows: whose, where, and what brought it. */
  let shown = $state.raw<{ tool: BarTool; at: { middle: number; bottom: number }; by: 'pointer' | 'keyboard' } | null>(null);
  let bar = $state<HTMLElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Whether Tab moves the focus now. A dialog that closes gives it back to a tool too, which asks for no card. */
  let tabbing = false;

  const tools = $derived(
    buttons.map(({ tool, action: id, name }) => {
      const action = actions.get(id);
      const enabled = action.enabled?.() ?? true;
      const why = enabled ? null : (action.why?.() ?? null);
      return { tool, id, enabled, name: name ?? t(action.label(), action.params?.()), why: why && t(why, action.params?.()), pressed: action.pressed?.() };
    }),
  );
  /** Its tool may have left the bar meanwhile. */
  const card = $derived(shown && tools.find(({ tool }) => tool === shown?.tool));

  function show(tool: BarTool, button: HTMLElement, by: 'pointer' | 'keyboard'): void {
    clearTimeout(timer);
    const { left, width } = button.getBoundingClientRect();
    // Below the whole bar, so that in a narrow view it hides none of the other rows.
    shown = { tool, at: { middle: left + width / 2, bottom: (bar ?? button).getBoundingClientRect().bottom }, by };
  }

  function hide(): void {
    clearTimeout(timer);
    shown = null;
  }

  function leave(): void {
    clearTimeout(timer);
    if (shown?.by === 'pointer') timer = setTimeout(hide, LINGER);
  }

  function enter(tool: BarTool, event: PointerEvent & { currentTarget: HTMLElement }): void {
    if (event.pointerType === 'touch') return;
    const button = event.currentTarget;
    clearTimeout(timer);
    // From one tool to the next there is nothing to wait for.
    if (shown) show(tool, button, 'pointer');
    else timer = setTimeout(() => show(tool, button, 'pointer'), REST);
  }

  function click(tool: BarTool, id: string, event: MouseEvent & { currentTarget: HTMLElement }): void {
    if (!actions.isEnabled(id)) {
      // Enter and Space click too, without a pointer to count the clicks of.
      if (shown?.tool !== tool) show(tool, event.currentTarget, event.detail === 0 ? 'keyboard' : 'pointer');
      return;
    }
    // The card stays away until the pointer comes back to the tool.
    hide();
    actions.run(id);
  }

  // Escape takes the card away. When the keyboard brought it, the key is for
  // the card alone; else it also does what it does without one.
  function onkeydowncapture(event: KeyboardEvent): void {
    tabbing = event.key === 'Tab';
    if (event.key !== 'Escape' || !shown) return;
    if (shown.by === 'keyboard') {
      event.preventDefault();
      event.stopPropagation();
    }
    hide();
  }

  onDestroy(() => clearTimeout(timer));
</script>

<svelte:document {onkeydowncapture} onkeyupcapture={() => (tabbing = false)} />
<svelte:window onresize={hide} />

<div class="row">
  <div class="bar" role="toolbar" aria-label={label} bind:this={bar}>
    {#each tools as { tool, id, enabled, name, pressed } (tool)}
      <button
        type="button"
        data-action={id}
        aria-disabled={enabled ? undefined : 'true'}
        aria-pressed={pressed}
        aria-describedby={card?.tool === tool ? CARD : undefined}
        onpointerenter={(event) => enter(tool, event)}
        onpointerleave={leave}
        onfocus={({ currentTarget }) => tabbing && show(tool, currentTarget, 'keyboard')}
        onblur={hide}
        onclick={(event) => click(tool, id, event)}
      >
        <ToolIcon {tool} />{name}
      </button>
    {/each}
  </div>
</div>
{#if shown && card}
  <ToolCard id={CARD} tool={card.tool} name={card.name} why={card.why} at={shown.at} onpointerenter={() => clearTimeout(timer)} onpointerleave={leave} />
{/if}

<style>
  /* In the middle of the view where there is room, and never under the view
     menu, which has the last column's least width: its longest name is
     "Ansicht: Rechts". */
  .row {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(144px, 1fr);
  }
  .bar {
    grid-column: 2;
    pointer-events: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--elev-2);
  }
  button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    min-width: 52px;
    padding: 5px 6px 4px;
    border: 0;
    border-radius: 6px;
    background: none;
    font-size: 11px;
    line-height: 1.2;
    white-space: nowrap;
  }
  button:hover {
    background: var(--hover);
  }
  button[aria-pressed='true'] {
    background: var(--accent-soft);
    color: var(--accent);
  }
  button[aria-disabled='true'] {
    opacity: 0.4;
    cursor: default;
  }
  /* One whose form is open stays marked while it is grey. */
  button[aria-disabled='true']:not([aria-pressed='true']) {
    background: none;
  }
  /* A narrow view takes the room between the tools first, and then puts them
     in two rows. The icons and the names always stay. */
  @container (max-width: 900px) {
    .bar {
      gap: 0;
    }
    button {
      min-width: 44px;
      padding-inline: 4px;
    }
  }
  /* A low window needs the height of two or three rows for the form below them. */
  @media (max-height: 720px) {
    button {
      gap: 1px;
      padding-block: 3px 1px;
    }
  }
</style>
