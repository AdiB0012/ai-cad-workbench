<script lang="ts">
  // Every part of a project by its status, in a column for each step of the
  // lifecycle (F-900, F-901): the parts of the plan in its order, then the
  // ones it does not name. A click shows a part in the workspace, and opens
  // one that does not exist yet in the plan.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { cardNote, STATUSES, type PagePart } from '../lib/plan-page';
  import ActionButton from './ActionButton.svelte';

  let { parts }: { parts: PagePart[] } = $props();

  const core = getContext<CoreState>('core');

  const columns = $derived(STATUSES.map((status) => ({ status, parts: parts.filter((part) => part.status === status) })));
</script>

<section class="board" aria-labelledby="plan-page-parts">
  <div class="head">
    <h2 id="plan-page-parts">{t('planPage.allParts')}</h2>
    <span class="edit"><ActionButton id="project.plan.edit" variant="text" /></span>
  </div>
  <div class="columns">
    {#each columns as { status, parts } (status)}
      <section class="column" data-column={status} aria-labelledby={`plan-page-${status}`}>
        <h3 id={`plan-page-${status}`} title={t(`lifecycle.${status}.title` as MessageKey)}>
          {t(`lifecycle.${status}`)} <span class="count num">{parts.length}</span>
        </h3>
        <ul>
          {#each parts as part (part.id)}
            {@const note = cardNote(part, core)}
            <li data-part={part.id}>
              <ActionButton id={`project.plan.show.${part.id}`} variant="text">
                <span class="name">{part.name}</span>
                {#if note}<span class="note" class:due={note.due}>{note.text}</span>{/if}
              </ActionButton>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
</section>

<style>
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .edit :global(.tb) {
    padding: 3px 8px;
    font-weight: 500;
    color: var(--accent);
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 12px;
    align-items: stretch;
  }
  /* The page is the container: it is narrower with the assistant beside it. */
  @container plan-page (max-width: 940px) {
    .columns {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  @container plan-page (max-width: 520px) {
    .columns {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  .column {
    min-width: 0;
    padding: 9px 8px 8px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--well);
  }
  h3 {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
    margin: 0 2px;
    font-size: 13px;
    font-weight: 600;
  }
  .count {
    font-weight: 400;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 10px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  ul:empty {
    margin: 0;
  }
  li :global(.tb) {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 9px 12px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
    box-shadow: var(--elev-1);
    text-align: left;
  }
  li :global(.tb:hover) {
    border-color: var(--input-border);
    background: var(--card);
    box-shadow: var(--elev-2);
  }
  .name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .note {
    font-size: 12px;
    line-height: 1.35;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* It waits for the user. */
  .due {
    position: relative;
    padding-left: 12px;
  }
  .due::before {
    content: '';
    position: absolute;
    left: 0;
    top: 0.45em;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
</style>
