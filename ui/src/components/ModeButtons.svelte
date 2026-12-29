<script lang="ts">
  // The ways the assistant works, side by side (F-215): the switch above the
  // message box, and the choice on a plan card. Resting on one, or reaching
  // it with Tab, shows the card that explains it, as the tools of a bar do.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { WorkMode } from '../lib/core';
  import { HoverCards } from '../lib/hover-cards.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import HoverCard from './HoverCard.svelte';

  let { label, buttons }: { label: string; buttons: { mode: WorkMode; action: string }[] } = $props();

  const actions = getContext<Actions>('actions');

  const CARD = $props.id();

  let row = $state<HTMLElement>();
  const cards = new HoverCards<WorkMode>(() => row);

  const ways = $derived(
    buttons.map(({ mode, action: id }) => {
      const action = actions.get(id);
      const enabled = action.enabled?.() ?? true;
      const why = enabled ? null : (action.why?.() ?? null);
      return { mode, id, enabled, name: t(`work.${mode}`), why: why && t(why), pressed: action.pressed?.() };
    }),
  );
  const card = $derived(cards.shown && ways.find(({ mode }) => mode === cards.shown?.key));

  function click(mode: WorkMode, id: string, event: MouseEvent & { currentTarget: HTMLElement }): void {
    if (!actions.isEnabled(id)) return cards.refuse(mode, event);
    cards.hide();
    actions.run(id);
  }
</script>

<div class="modes" role="group" aria-label={label} bind:this={row} {@attach cards.attach}>
  {#each ways as { mode, id, enabled, name, pressed } (mode)}
    <button
      type="button"
      data-action={id}
      aria-disabled={enabled ? undefined : 'true'}
      aria-pressed={pressed}
      aria-describedby={card?.mode === mode ? CARD : undefined}
      onpointerenter={(event) => cards.enter(mode, event)}
      onpointerleave={cards.leave}
      onfocus={(event) => cards.focus(mode, event)}
      onblur={cards.hide}
      onclick={(event) => click(mode, id, event)}
    >
      {name}
    </button>
  {/each}
</div>
{#if cards.shown && card}
  <HoverCard
    id={CARD}
    of={card.mode}
    name={card.name}
    text={t(`work.${card.mode}.text`)}
    why={card.why}
    at={cards.shown.at}
    onpointerenter={cards.stay}
    onpointerleave={cards.leave}
  />
{/if}

<style>
  .modes {
    align-self: flex-start;
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border: 1px solid var(--card-line);
    border-radius: 8px;
  }
  button {
    padding: 3px 10px;
    border: 0;
    border-radius: 6px;
    background: none;
    font-size: 12px;
    line-height: 1.35;
    color: var(--muted);
    white-space: nowrap;
  }
  button:hover {
    color: var(--text);
  }
  button[aria-pressed='true'] {
    background: var(--card);
    color: var(--text);
    font-weight: 600;
    box-shadow: var(--elev-1);
  }
  button[aria-disabled='true'] {
    opacity: 0.5;
    cursor: default;
  }
</style>
