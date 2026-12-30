<script lang="ts">
  // What the card of the fixes says of a print that went wrong (F-907): what
  // the user recorded, and, below the changes the core tried, what may be
  // wrong outside the design and where to look. A click asks the assistant,
  // and only the button that names the photo sends it.
  import { getContext } from 'svelte';
  import type { FailedPrintView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { writtenAt } from '../lib/intent';
  import { leftText } from '../lib/optimize';
  import { loadText, outsideText, photoGoes, sourceLine } from '../lib/print-failure';
  import ActionButton from './ActionButton.svelte';
  import PrintPhoto from './PrintPhoto.svelte';

  let { print, part }: {
    print: FailedPrintView;
    /** Above the changes: what was printed. Below them: the rest. */
    part: 'above' | 'below';
  } = $props();

  const core = getContext<CoreState>('core');

  const load = $derived(loadText(print));
  const chat = $derived(core.chat);
  /** The photo can go to the assistant. A program from outside that works in the conversation is another reader (F-310). */
  const sendable = $derived(print.photo !== null && !print.photo.missing && chat.model !== null && chat.program === null);
</script>

{#if part === 'above'}
  <div class="body">
    <p class="muted">{t('printFailure.printed', { when: writtenAt(print.at) })}</p>
    {#if print.note}<p class="note">{print.note}</p>{/if}
    {#if print.photo}<PrintPhoto photo={print.photo} />{/if}
    {#if print.changed}<p>{t('printFailure.changed')}</p>{/if}
    {#if load}<p>{load}</p>{/if}
  </div>
{:else}
  {#if print.left.length > 0}
    <div class="body">
      <h4 id="failed-print-left">{t('optimize.leftAlone')}</h4>
      <ul class="left" aria-labelledby="failed-print-left">
        {#each print.left as left, i (i)}<li>{leftText(print.part, left)}</li>{/each}
      </ul>
    </div>
  {/if}
  <div class="body">
    <h4 id="failed-print-outside">{t(print.may_be_the_design ? 'printFailure.outsideToo' : 'printFailure.outsideOnly')}</h4>
    <ul class="outside" aria-labelledby="failed-print-outside">
      {#each print.outside as { what, at, sources } (what)}
        <li title={sourceLine(sources)}><span class="at">{t(`printFailure.at.${at}`)}</span> <span>{outsideText(what)}</span></li>
      {/each}
    </ul>
  </div>
  <div class="body ask">
    <!-- Where the photo goes stands above the button that sends it. -->
    {#if chat.model === null}
      <p class="muted">{t('printFailure.whyNoModel')}</p>
    {:else if chat.program !== null}
      <p class="muted">{t('printFailure.whyProgram')}</p>
    {:else if sendable}
      <p class="muted">{chat.abilities.images ? photoGoes(core.models) : t('printFailure.noImages')}</p>
    {/if}
    <div class="buttons">
      <ActionButton id="fix.ask" variant="text" tone="secondary" />
      {#if sendable && chat.abilities.images}<ActionButton id="fix.askPhoto" variant="text" tone="secondary" />{/if}
    </div>
  </div>
{/if}

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 12px;
    font-size: 12px;
  }
  .body + .body {
    padding-top: 0;
  }
  p,
  h4 {
    margin: 0;
    overflow-wrap: anywhere;
  }
  h4 {
    font-size: 12px;
    font-weight: 600;
  }
  .muted,
  .left {
    color: var(--muted);
  }
  .note {
    font-style: italic;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .outside li {
    display: grid;
    grid-template-columns: 58px 1fr;
    gap: 8px;
    align-items: baseline;
  }
  .at {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--chip, var(--card-head));
    border: 1px solid var(--card-line);
    color: var(--muted);
    font-size: 11px;
    text-align: center;
  }
  .ask {
    gap: 6px;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
