<script lang="ts">
  // Every part of a project by its status, in a column for each step of the
  // lifecycle (F-900, F-901): the parts of the plan in its order, then the
  // ones it does not name. A click shows a part in the workspace, and opens
  // one that does not exist yet in the plan. Planned parts have a tick, to
  // have several of them built together (F-215).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { cardNote, STATUSES, type PagePart } from '../lib/plan-page';
  import { allToBuild, ticksWith } from '../lib/project-plan';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  let { parts }: { parts: PagePart[] } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  /** What can be built together: of a single part, its own buttons say it all. */
  const toBuild = $derived(allToBuild(core.plan.items, core.parts));
  const several = $derived(toBuild.length > 1);
  const columns = $derived(STATUSES.map((status) => ({ status, parts: parts.filter((part) => part.status === status) })));
</script>

<section class="board" aria-labelledby="plan-page-parts">
  <div class="head">
    <h2 id="plan-page-parts">{t('planPage.allParts')}</h2>
    <span class="buttons">
      {#if several}<ActionButton id="project.plan.together" variant="text" tone="secondary" />{/if}
      <span class="edit"><ActionButton id="project.plan.edit" variant="text" /></span>
    </span>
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
            {@const tick = several && toBuild.some((item) => item.id === part.id)}
            <li data-part={part.id} class:tickable={tick}>
              <ActionButton id={`project.plan.show.${part.id}`} variant="text">
                <span class="name">{part.name}</span>
                {#if note}<span class="note" class:due={note.due}>{note.text}</span>{/if}
              </ActionButton>
              {#if tick}
                <label class="tick" title={t('planPage.tick', { name: part.name })}>
                  <input
                    type="checkbox"
                    aria-label={t('planPage.tick', { name: part.name })}
                    checked={view.planTicks.has(part.id)}
                    onchange={(event) => (view.planTicks = ticksWith(core.plan.items, core.parts, view.planTicks, part.id, event.currentTarget.checked))}
                  />
                </label>
              {/if}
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
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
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
  /* The tick stands on the part's card, beside its name. */
  .tickable {
    position: relative;
  }
  .tickable .name {
    padding-right: 20px;
  }
  .tick {
    position: absolute;
    top: 0;
    right: 0;
    display: flex;
    padding: 12px 9px 9px;
  }
  .tick input {
    margin: 0;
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
