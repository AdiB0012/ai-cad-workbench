<script lang="ts">
  // What is picked in Assemble mode, beside the assistant, as the mockup
  // draws it (spec section 7, "Modes"): its inputs with the way to change
  // them, what the core worked out, and what else hangs on it. Names and
  // reasons come from the project's files and show as text (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { inspected } from '../lib/inspector';
  import { swapAction } from '../lib/swap-actions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const shown = $derived(inspected(core, view));
  /** The action that puts another component in the place of the one that is selected (F-405). */
  const swaps = $derived.by(() => {
    const id = shown?.swap ? swapAction(shown.swap) : '';
    return actions.has(id) ? id : null;
  });

  $effect.pre(() =>
    actions.register({
      id: 'inspector.library',
      label: () => 'inspector.library',
      palette: false,
      run: () => {
        if (shown?.component) view.openLibrary(shown.component);
      },
    }),
  );
</script>

{#if !shown}
  <p class="empty">{t(core.parts.length === 0 ? 'layout.noParts' : 'inspector.empty')}</p>
{:else}
  <div class="inspector" data-inspected={shown.key}>
    <div class="head">
      <div class="what">
        <h2>{shown.title}</h2>
        <p>{shown.subtitle}</p>
      </div>
      {#if shown.part}
        {#if core.parts.length > 1}<ActionButton id={`part.only.${shown.part}`}><Icon name="only" /></ActionButton>{/if}
        <ActionButton id={`part.eye.${shown.part}`}><Icon name={view.hidden.has(shown.part) ? 'eyeOff' : 'eye'} /></ActionButton>
      {/if}
    </div>
    {#if shown.inputs}
      <section class="card" aria-label={t('inspector.inputs')}>
        <div class="title"><h3>{t('inspector.inputs')}</h3><ActionButton id={shown.inputs.edit} variant="text">{t('inspector.edit')}</ActionButton></div>
        <dl>
          {#each shown.inputs.lines as [label, value] (label)}<div><dt>{label}</dt><dd>{value}</dd></div>{/each}
        </dl>
      </section>
    {/if}
    {#if shown.result.main || shown.result.error || shown.result.lines.length > 0}
      <section class="card" aria-label={t('inspector.result')}>
        <div class="title"><h3>{t('inspector.result')}</h3></div>
        {#if shown.result.main}<p class="main"><span>{shown.result.main[0]}</span> <strong class="num">{shown.result.main[1]}</strong></p>{/if}
        {#if shown.result.error}<p class="error">{shown.result.error}</p>{/if}
        <dl>
          {#each shown.result.lines as [label, value] (label)}<div><dt>{label}</dt><dd>{value}</dd></div>{/each}
        </dl>
        {#if shown.component || swaps}
          <div class="library">
            {#if shown.component}<ActionButton id="inspector.library" variant="text" />{/if}
            {#if swaps}<ActionButton id={swaps} variant="text" />{/if}
          </div>
        {/if}
      </section>
    {/if}
    {#if shown.table}
      <section class="card" aria-label={shown.table.title}>
        <div class="title"><h3>{shown.table.title}</h3></div>
        <table>
          <thead><tr>{#each shown.table.columns as column (column)}<th scope="col">{column}</th>{/each}</tr></thead>
          <tbody>
            {#each shown.table.rows as row, i (i)}<tr>{#each row as cell, k (k)}<td>{cell}</td>{/each}</tr>{/each}
          </tbody>
        </table>
      </section>
    {/if}
    {#if shown.reason}
      <section class="card" aria-label={t('layout.why')}>
        <div class="title"><h3>{t('layout.why')}</h3></div>
        <p class="reason">{shown.reason}</p>
      </section>
    {/if}
    {#if shown.note}<p class="note">{shown.note}</p>{/if}
  </div>
{/if}

<style>
  .inspector {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
  .head {
    display: flex;
    align-items: flex-start;
    gap: 4px;
  }
  .what {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .what p {
    margin: 3px 0 0;
    color: var(--muted);
  }
  .card {
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
    padding: 8px 12px 10px;
    overflow: hidden;
  }
  .title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 28px;
  }
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .title :global(.tb),
  .library :global(.tb) {
    margin-right: -6px;
    padding: 3px 6px;
    font-weight: 500;
    color: var(--accent);
  }
  .library :global(.tb) {
    margin-left: -6px;
  }
  dl {
    margin: 0;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
    padding: 4px 0;
  }
  dt {
    flex: none;
    max-width: 50%;
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-width: 0;
    text-align: right;
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
  .main {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px 12px;
    margin: 0;
    padding: 2px 0 6px;
  }
  .main strong {
    margin-left: auto;
    font-size: 16px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .error {
    margin: 0;
    padding: 2px 0 6px;
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .reason {
    margin: 0;
    overflow-wrap: anywhere;
  }
  /* From edge to edge of the card, as the mockup draws a table. */
  table {
    width: calc(100% + 24px);
    margin: 2px -12px -10px;
    border-collapse: collapse;
  }
  th {
    font-size: 12px;
    font-weight: 500;
    color: var(--muted);
    background: var(--card-head);
  }
  th,
  td {
    padding: 7px 12px;
    text-align: left;
    vertical-align: top;
    overflow-wrap: anywhere;
  }
  th:last-child:not(:first-child),
  td:last-child:not(:first-child) {
    text-align: right;
  }
  tbody tr + tr td {
    border-top: 1px solid var(--divider);
  }
  .note {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--accent-soft);
    font-size: 12px;
    color: var(--muted);
  }
</style>
