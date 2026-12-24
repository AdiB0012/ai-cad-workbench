<script lang="ts">
  // Print prep's part of the project panel, above the project tree (spec
  // section 7, "Modes"): every part once, by what it needs. The parts to
  // reprint name the edit that made their print outdated (F-905). The core
  // derives all of it (AD-14), so an undo takes a part off a list by
  // itself. A click puts a part on the plate; the lines below that part
  // say how its last export went (F-509).
  import { getContext } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { lifecycleTitle } from '../lib/lifecycle';
  import { partOnPlate, printGroups, rowNote, rowStatus, type PrintNeed } from '../lib/print-prep';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const groups = $derived(printGroups(core.parts));
  const plated = $derived(partOnPlate(core, view)?.id);
  /** The groups the user folded away. */
  const folded = new SvelteSet<PrintNeed>();
</script>

{#if core.project}
  <div class="needs">
    {#if groups.length === 0}<p class="empty">{t('project.noParts')}</p>{/if}
    {#each groups as { need, title, parts } (need)}
      {@const open = !folded.has(need)}
      <section aria-label={t(title)} data-need={need}>
        <h3>
          <button
            type="button"
            aria-expanded={open}
            aria-controls={`prep-${need}`}
            onclick={() => (open ? folded.add(need) : folded.delete(need))}
          >
            <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
            <span class="title">{t(title)}</span>
            <span class="count">{parts.length}</span>
          </button>
        </h3>
        {#if open}
          <ul id={`prep-${need}`}>
            {#each parts as part (part.id)}
              {@const note = rowNote(part)}
              <li data-prep-part={part.id}>
                <ActionButton id={`prep.part.${part.id}`} variant="text">
                  <span class="name">{partName(part.id)}</span>
                  <span class="status" title={lifecycleTitle(part.lifecycle, t)}>{rowStatus(part)}</span>
                  {#if note}<span class="note">{note}</span>{/if}
                </ActionButton>
                {#if part.id === plated}<ExportAnswer part={part.id} />{/if}
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  </div>
{/if}

<style>
  .needs {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  h3 {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  h3 button {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 2px 0;
    border: 0;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .title {
    flex: 1;
  }
  .count {
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* As the mockup draws a row: the part, and its status at the end. */
  li > :global(.tb[data-action^='prep.part.']) {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 0 8px;
    width: calc(100% + 12px);
    min-height: 28px;
    margin: 0 -6px;
    padding: 4px 6px 4px 17px;
    text-align: left;
  }
  li > :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  .name {
    min-width: 0;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .status,
  .note {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note {
    flex-basis: 100%;
  }
  [data-need='reprint'] .note {
    color: var(--warn);
  }
  li > :global(.said),
  li > :global(.acts) {
    padding-left: 11px;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
</style>
