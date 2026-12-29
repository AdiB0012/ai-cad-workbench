<script lang="ts">
  // The card that explains a button: its name, what it does, and what stands
  // against it now (`lib/hover-cards.svelte.ts`). It stands above everything
  // else in the window, so nothing of a panel or the view cuts it off: below
  // its row, or above it where the row is low in the window.
  import type { Snippet } from 'svelte';
  import type { CardPlace } from '../lib/hover-cards.svelte';

  let {
    id,
    of,
    name,
    text,
    why,
    at,
    onpointerenter,
    onpointerleave,
    children,
  }: {
    id: string;
    /** Whose card it is. */
    of: string;
    name: string;
    text: string;
    /** Why the button cannot be used now, or `null` when it can. */
    why: string | null;
    at: CardPlace;
    onpointerenter: () => void;
    onpointerleave: () => void;
    /** A picture above the name. */
    children?: Snippet;
  } = $props();

  const WIDTH = 276;
  /** The gap to the row and to the window's edges. */
  const GAP = 8;

  const left = $derived(Math.max(GAP, Math.min(at.middle - WIDTH / 2, window.innerWidth - GAP - WIDTH)));
  const above = $derived(at.top > window.innerHeight / 2);

  // What holds the row clips its content and is the frame of all that is fixed in it.
  function toWindow(card: HTMLElement): () => void {
    document.body.append(card);
    return () => card.remove();
  }
</script>

<div
  class="tool-card"
  role="tooltip"
  {id}
  data-tool={of}
  style:left={`${left}px`}
  style:top={above ? null : `${at.bottom + GAP}px`}
  style:bottom={above ? `${window.innerHeight - at.top + GAP}px` : null}
  style:width={`${WIDTH}px`}
  {onpointerenter}
  {onpointerleave}
  {@attach toWindow}
>
  {@render children?.()}
  <!-- The button says its name itself. -->
  <strong aria-hidden="true">{name}</strong>
  <p>{text}</p>
  {#if why}<p class="why">{why}</p>{/if}
</div>

<style>
  .tool-card {
    position: fixed;
    z-index: 40;
    box-sizing: border-box;
    padding: 10px 12px 11px;
    background: var(--card);
    color: var(--text);
    border: 1px solid var(--card-line);
    border-radius: 10px;
    box-shadow: var(--elev-2);
    font-size: 12px;
    line-height: 1.45;
  }
  strong {
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 2px 0 0;
  }
  .why {
    margin-top: 8px;
    padding: 6px 8px;
    background: var(--warn-soft);
    border-radius: 6px;
  }
</style>
