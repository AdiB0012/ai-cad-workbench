<script lang="ts">
  // A mode's tool bar above the model, as the mockups draw it: the icon of
  // each tool with its name below (spec section 7, "Modes";
  // docs/architecture.md, "Tool bars"). Resting on a tool, or reaching it by
  // keyboard, shows the card that says what it does. A grey tool can be
  // reached too, since its card says what it needs first.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { BarButton, BarTool } from '../lib/bar-tools';
  import { HoverCards } from '../lib/hover-cards.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import ToolCard from './ToolCard.svelte';
  import ToolIcon from './ToolIcon.svelte';

  let { label, buttons }: { label: string; buttons: BarButton[] } = $props();

  const actions = getContext<Actions>('actions');

  const CARD = 'tool-card';

  let bar = $state<HTMLElement>();
  const cards = new HoverCards<BarTool>(() => bar);

  const tools = $derived(
    buttons.map(({ tool, action: id, name }) => {
      const action = actions.get(id);
      const enabled = action.enabled?.() ?? true;
      const why = enabled ? null : (action.why?.() ?? null);
      return { tool, id, enabled, name: name ?? t(action.label(), action.params?.()), why: why && t(why, action.params?.()), pressed: action.pressed?.() };
    }),
  );
  /** Its tool may have left the bar meanwhile. */
  const card = $derived(cards.shown && tools.find(({ tool }) => tool === cards.shown?.key));

  function click(tool: BarTool, id: string, event: MouseEvent & { currentTarget: HTMLElement }): void {
    if (!actions.isEnabled(id)) return cards.refuse(tool, event);
    // The card stays away until the pointer comes back to the tool.
    cards.hide();
    actions.run(id);
  }
</script>

<div class="row">
  <div class="bar" role="toolbar" aria-label={label} bind:this={bar} {@attach cards.attach}>
    {#each tools as { tool, id, enabled, name, pressed } (tool)}
      <button
        type="button"
        data-action={id}
        aria-disabled={enabled ? undefined : 'true'}
        aria-pressed={pressed}
        aria-describedby={card?.tool === tool ? CARD : undefined}
        onpointerenter={(event) => cards.enter(tool, event)}
        onpointerleave={cards.leave}
        onfocus={(event) => cards.focus(tool, event)}
        onblur={cards.hide}
        onclick={(event) => click(tool, id, event)}
      >
        <ToolIcon {tool} />{name}
      </button>
    {/each}
  </div>
</div>
{#if cards.shown && card}
  <ToolCard id={CARD} tool={card.tool} name={card.name} why={card.why} at={cards.shown.at} onpointerenter={cards.stay} onpointerleave={cards.leave} />
{/if}

<style>
  /* In the middle of the view where there is room, and never under the view
     menu, which has the last column's least width: its longest name is
     "Ansicht: Rechts", and in a narrow view it is a cube. */
  .row {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(144px, 1fr);
  }
  /* More than one row can reach down to the view's own bar, so it stays beside that. */
  @container (max-width: 720px) {
    .row {
      grid-template-columns: minmax(46px, 1fr) auto minmax(144px, 1fr);
    }
  }
  @container (max-width: 560px) {
    .row {
      grid-template-columns: minmax(46px, 1fr) auto minmax(42px, 1fr);
    }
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
