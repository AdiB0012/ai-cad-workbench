<script lang="ts">
  // The text of a reply in the chat (F-200): paragraphs, headings, lists and
  // code, with bold and italic text and names in code type, and none of the
  // signs the model wrote them with. Each is an element of the app's own, and
  // what the model wrote goes into text nodes alone: no HTML, no link and no
  // picture of a reply reaches the page (F-810).
  // NF-05: a piece that streams in changes the last block alone, and the
  // blocks stay as they are when the reply ends or stops.
  import type { Snippet } from 'svelte';
  import { ReplyReader, type List, type Span } from '../lib/reply-text';

  let {
    text,
    open,
    end,
  }: {
    text: string;
    /** The reply is not at its end, or broke off: a sign may still wait for the one that closes it. */
    open: boolean;
    /** What stands right behind the last word, such as the caret. */
    end?: Snippet;
  } = $props();

  const reader = new ReplyReader();
  const blocks = $derived(reader.blocks(text, open));
</script>

<!-- The blanks and line breaks inside a `line` are the model's, so the tags around it stand close together. -->
{#snippet line(spans: Span[])}
  {#if spans.length > 0}<span class="line"
      >{#each spans as span, i (i)}{#if span.code}<code class:bold={span.bold} class:italic={span.italic}>{span.text}</code
          >{:else if span.bold}<strong class:italic={span.italic}>{span.text}</strong>{:else if span.italic}<em>{span.text}</em
          >{:else}{span.text}{/if}{/each}</span
    >{/if}
{/snippet}

{#snippet items(list: List, last: boolean)}
  {#each list.items as item, i (i)}
    {@const ends = last && i === list.items.length - 1}
    <!-- The number is the model's own: a list that goes on after a block of code does not start again at 1. -->
    <li value={item.number}>
      {@render line(item.spans)}{#if ends && item.lists.length === 0}{@render end?.()}{/if}{#each item.lists as inner, n (n)}{@render entries(
          inner,
          ends && n === item.lists.length - 1,
          false,
        )}{/each}
    </li>
  {/each}
{/snippet}

{#snippet entries(list: List, last: boolean, outer: boolean)}
  {#if list.ordered}<ol class:block={outer}>{@render items(list, last)}</ol>{:else}<ul class:block={outer}>{@render items(list, last)}</ul>{/if}
{/snippet}

{#each blocks as block, i (i)}
  {@const last = i === blocks.length - 1}
  {#if block.kind === 'text'}
    <p class="block" class:joined={block.joined}>{@render line(block.spans)}{#if last}{@render end?.()}{/if}</p>
  {:else if block.kind === 'heading'}
    <svelte:element this={block.level <= 2 ? 'h4' : 'h5'} class="block">{@render line(block.spans)}{#if last}{@render end?.()}{/if}</svelte:element>
  {:else if block.kind === 'list'}
    {@render entries(block.list, last, true)}
  {:else if block.kind === 'code'}
    <pre class="block"><code>{#each block.pieces as piece, n (n)}<span class="piece">{piece}{#if last && n === block.pieces.length - 1}{@render end?.()}{/if}</span>{/each}</code></pre>
  {:else}
    <hr class="block" />
    {#if last}{@render end?.()}{/if}
  {/if}
{/each}

<style>
  .block {
    margin: 0;
  }
  .block:not(:first-child) {
    margin-top: 8px;
  }
  .block.joined {
    margin-top: 0;
  }
  .line {
    white-space: pre-wrap;
  }
  strong,
  .bold {
    font-weight: 600;
  }
  .italic {
    font-style: italic;
  }
  h4,
  h5 {
    font-size: 13px;
    font-weight: 600;
  }
  h4 {
    font-size: 14px;
  }
  h4:not(:first-child),
  h5:not(:first-child) {
    margin-top: 12px;
  }
  ul,
  ol {
    margin: 0;
    padding-left: 20px;
  }
  /* The conversation is a list itself, so the browser would start with the second kind of bullet. */
  ul {
    list-style-type: disc;
  }
  li > ul {
    list-style-type: circle;
  }
  li:not(:first-child),
  li > ul,
  li > ol {
    margin-top: 3px;
  }
  li::marker {
    color: var(--muted);
  }
  code {
    font-family: var(--mono, monospace);
    font-size: 12px;
  }
  .line code {
    padding: 1px 4px;
    background: var(--card-head);
    border-radius: 4px;
    box-decoration-break: clone;
    -webkit-box-decoration-break: clone;
  }
  pre {
    padding: 6px 8px;
    background: var(--card-head);
    border-radius: 6px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .piece {
    display: block;
  }
  hr {
    border: 0;
    border-top: 1px solid var(--divider);
  }
</style>
