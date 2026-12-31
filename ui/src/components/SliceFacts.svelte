<script lang="ts">
  // What a part takes to print, as the user's slicer works it out in the
  // background (F-510): in the project panel one line below its mass, in
  // Print prep a list on the printer's card, as the mockups draw it. It
  // names the slicer and the preset, since the user can pick others there.
  // Without a slicer it says so, and the app's own estimate of the mass
  // stays. A slicer that fails is a note, never a warning: it blocks nothing.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { filament, isBare, mayWork, money, printTime, slicedBy, sliceLine, slicerName, sliceState, sliceTitle, supportText, whyNotSliced } from '../lib/slicing';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  let { part, place }: { part: string; place: 'tree' | 'prep' } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const row = $derived(core.slicing.parts.find((s) => s.part === part));
  const sliced = $derived(row?.sliced ?? null);
  /** What hangs over has no supports. In Print prep both places are on show, so the printer's card alone says it there. */
  const bare = $derived(row !== undefined && isBare(row.supports, sliced) && (place === 'prep' || view.mode !== 'print'));
  const made = $derived(core.parts.find((p) => p.id === part));
  /** A part that prints, on a computer without a slicer. */
  const noSlicer = $derived(core.slicing.on && core.slicer.looked && core.slicer.in_use === null && core.slicer.found.length === 0 && made?.weight != null);
</script>

{#if row}
  <div class={['slice', place]} data-slicing={part} data-slice-state={sliceState(row)}>
    {#if sliced && place === 'tree'}
      <p title={sliceTitle(sliced)}>{sliceLine(sliced)}</p>
      <p class="by" title={sliceTitle(sliced)}>{slicerName(sliced.profile.slicer)} · {sliced.profile.process}</p>
    {:else if sliced}
      <p class="by" title={sliceTitle(sliced)}>{slicedBy(sliced)}</p>
      <dl title={sliceTitle(sliced)}>
        <div><dt>{t('slicing.time')}</dt><dd>{printTime(sliced.time_s)}</dd></div>
        <div><dt>{t('slicing.filament')}</dt><dd>{filament(sliced.grams)}</dd></div>
        <div><dt>{t('slicing.supports')}</dt><dd>{supportText(sliced)}</dd></div>
        <div>
          <dt>{t('slicing.cost')}</dt>
          <dd>{#if sliced.cost}{money(sliced.cost)}{:else}<ActionButton id="prep.price" variant="text" />{/if}</dd>
        </div>
      </dl>
    {:else if row.not_sliced}
      <p title={row.not_sliced.detail}>{whyNotSliced(row.not_sliced)}</p>
      {#if mayWork(row.not_sliced)}<ActionButton id="slicing.again" variant="text" />{/if}
    {:else}
      <p>{t('slicing.waiting')}</p>
    {/if}{#if bare}<p class="warns" data-bare>{t('slicing.bare')}</p>{/if}
  </div>
{:else if noSlicer}
  <div class={['slice', place]} data-slicing={part} data-slice-state="none">
    <p title={t('slicing.noSlicerTitle')}>{t('slicing.noSlicer')}</p>
    <ActionButton id="slicing.settings" variant="text" />
  </div>
{/if}

<style>
  .slice {
    font-size: 12px;
    color: var(--muted);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .warns {
    margin-top: 3px;
    color: var(--warn);
  }
  .slice :global(.tb) {
    padding: 1px 3px;
    margin: 0 -3px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
  .prep {
    margin-top: 8px;
    padding-top: 7px;
    border-top: 1px solid var(--card-line);
  }
  dl {
    margin: 3px 0 0;
    font-variant-numeric: tabular-nums;
  }
  dl div {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0 10px;
  }
  dt,
  dd {
    margin: 0;
  }
  dd {
    margin-left: auto;
    text-align: right;
    color: var(--text);
  }
</style>
