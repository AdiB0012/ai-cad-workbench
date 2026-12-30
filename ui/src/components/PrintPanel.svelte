<script lang="ts">
  // Print prep's part of the project panel, above the project tree (spec
  // section 7, "Modes"): every part once, by what it needs, and between them
  // the build plates with what lies on each (F-511). The parts to
  // reprint name the edit that made their print outdated (F-905). The core
  // derives all of it (AD-14), so an undo takes a part off a list by
  // itself. A click puts a part on the plate; the lines below that part, or
  // below a plate's name, say how its last export went (F-509).
  import { getContext } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { lifecycleTitle } from '../lib/lifecycle';
  import { partsOn } from '../lib/plates';
  import { groupsBesidePlates, partOnPlate, piecesNote, plateRowStatus, plateShown, rowNote, rowStatus, type PrintGroup, type PrintNeed } from '../lib/print-prep';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import Icon from './Icon.svelte';
  import PlateRecord from './PlateRecord.svelte';
  import SplitAnswer from './SplitAnswer.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const groups = $derived(groupsBesidePlates(core));
  /** What was printed comes first, then the plates, as the mockup lists them. */
  const printed = $derived(groups.filter(({ need }) => need === 'report'));
  const others = $derived(groups.filter(({ need }) => need !== 'report'));
  const { plates } = $derived(core.buildPlates);
  const shown = $derived(plateShown(core, view));
  /** The part that lies on its plate alone. */
  const plated = $derived(shown ? undefined : partOnPlate(core, view)?.id);
  /** The groups and plates the user folded away. */
  const folded = new SvelteSet<PrintNeed | number>();
  const partOf = (id: string) => core.parts.find((part) => part.id === id);
</script>

{#snippet fold(of: PrintNeed | number, name: string)}
  {@const open = !folded.has(of)}
  <button type="button" class="fold" aria-expanded={open} aria-controls={`prep-${of}`} aria-label={name} onclick={() => (open ? folded.add(of) : folded.delete(of))}>
    <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
  </button>
{/snippet}

{#snippet group({ need, title, parts }: PrintGroup)}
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
          {@const notes = [rowNote(part), piecesNote(core, part)].filter((note) => note !== null)}
          <li data-prep-part={part.id}>
            <ActionButton id={`prep.part.${part.id}`} variant="text">
              <span class="name">{partName(part.id)}</span>
              <span class="status" title={lifecycleTitle(part.lifecycle, t)}>{rowStatus(part)}</span>
              {#each notes as note (note)}<span class="note">{note}</span>{/each}
            </ActionButton>
            {#if part.id === plated}
              <SplitAnswer part={part.id} />
              <ExportAnswer part={part.id} />
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/snippet}

{#if core.project}
  <div class="needs">
    {#if core.parts.length === 0}<p class="empty">{t('project.noParts')}</p>{/if}
    {#each printed as one (one.need)}{@render group(one)}{/each}
    {#each plates as plate (plate.number)}
      {@const { number } = plate}
      {@const name = t('plates.name', { plate: number })}
      <section aria-label={name} data-plate-list={number}>
        <h3 class="plate">
          {@render fold(number, t('plates.list', { plate: number }))}
          <ActionButton id={`plate.show.${number}`} variant="text">
            <span class="title">{name}</span>
            {#if plate.locked}<span class="locked" title={t('plates.locked')}><Icon name="lock" size={12} /></span>{/if}
            {#if plate.printable === false}<span class="blocked" title={t('plates.whyBlocked')}>!</span>{/if}
            <span class="count">{plate.pieces.length}</span>
          </ActionButton>
        </h3>
        {#if !folded.has(number)}
          <ul id={`prep-${number}`}>
            {#each partsOn(plate) as { part: id, count } (id)}
              {@const part = partOf(id)}
              {#if part}
                {@const note = rowNote(part)}
                <li data-plate-part={id}>
                  <ActionButton id={`plate.part.${number}.${id}`} variant="text">
                    <span class="name">{partName(id)}{#if count > 1}<span class="times">{t('plates.times', { count })}</span>{/if}</span>
                    <span class="status" title={lifecycleTitle(part.lifecycle, t)}>{plateRowStatus(core, part)}</span>
                    {#if note}<span class="note">{note}</span>{/if}
                  </ActionButton>
                </li>
              {/if}
            {/each}
          </ul>
        {/if}
        {#if view.platePrint?.plate === number}<PlateRecord {plate} />{/if}
        {#if shown?.number === number}<ExportAnswer {plate} />{/if}
      </section>
    {/each}
    {#each others as one (one.need)}{@render group(one)}{/each}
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
  /* A plate's name is a button of its own, which shows it; the arrow beside it folds its list. */
  h3.plate {
    display: flex;
    align-items: center;
  }
  h3 .fold {
    flex: none;
    width: 17px;
  }
  h3.plate > :global(.tb) {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    min-height: 24px;
    margin-right: -6px;
    padding: 2px 6px 2px 0;
    font: inherit;
    font-weight: 600;
    color: inherit;
    text-align: left;
  }
  .blocked {
    color: var(--bad);
    font-weight: 600;
  }
  h3.plate > :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
    color: var(--text);
  }
  .locked {
    display: inline-flex;
  }
  .times {
    margin-left: 5px;
    font-weight: 400;
    color: var(--muted);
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
  li > :global(.tb:is([data-action^='prep.part.'], [data-action^='plate.part.'])) {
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
  :is(li, section) > :global(.said),
  :is(li, section) > :global(.acts) {
    padding-left: 11px;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
</style>
