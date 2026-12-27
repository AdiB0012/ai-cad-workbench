<script lang="ts">
  // A section of the project panel that opens and closes, as the mockups
  // draw it (spec section 7, "Layout"): a line with its name and how much it
  // holds, and the rows below. What it holds stays while it is folded, only
  // out of sight, so what its buttons do stays registered (NF-20).
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  let {
    id,
    title,
    of,
    count,
    open,
    hint,
    action,
    ontoggle,
    extra,
    children,
  }: {
    /** Names the element that holds the rows. */
    id: string;
    title: string;
    /** What the section is about where its title does not say it, such as a part. */
    of?: string;
    count: number;
    open: boolean;
    /** The tooltip of the line. */
    hint?: string;
    /** The registered action that folds the section, if there is one. */
    action?: string;
    ontoggle: () => void;
    /** The buttons at the end of the line, such as the one that adds a row. */
    extra?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section aria-label={title}>
  <div class="head" class:extra={extra !== undefined}>
    <h3>
      <button type="button" aria-expanded={open} aria-controls={id} data-action={action} title={hint} onclick={ontoggle}>
        <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
        <span class="title">{title}</span>
        {#if of}<span class="of">{of}</span>{/if}
        <span class="count num">{count}</span>
      </button>
    </h3>
    {#if extra}<span class="buttons">{@render extra()}</span>{/if}
  </div>
  <div {id} class="body" hidden={!open}>{@render children()}</div>
</section>

<style>
  .head {
    position: relative;
  }
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  h3 button {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    min-height: 24px;
    padding: 4px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  h3 button:hover {
    background: var(--hover);
  }
  h3 button:focus-visible {
    outline-offset: -2px;
  }
  .title {
    flex: none;
  }
  /* The part's name gives way to the count. */
  .of {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 400;
  }
  .of::before {
    content: '· ';
  }
  .count {
    margin-left: auto;
    font-weight: 400;
  }
  /* The counts stand below one another, so the buttons go before them. */
  .buttons {
    position: absolute;
    display: flex;
    top: 0;
    right: 30px;
  }
  .buttons :global(.ib) {
    width: 24px;
    height: 24px;
  }
</style>
