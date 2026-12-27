<script lang="ts">
  // Print prep's tab below the model: every print of the project, newest
  // first, and what it says of its part now (F-903, F-904). A record of a
  // version the part no longer has names the edit since (F-905). A click on
  // a row puts its part on the plate and shows the record beside it.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { partOnPlate, printRecords, printedOn, standingOf, standingText, triedOn } from '../lib/print-prep';
  import { targetLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const records = $derived(printRecords(core.parts));
  const plated = $derived(partOnPlate(core, view)?.id);
</script>

{#if records.length === 0}
  <p class="empty">{t('records.empty')}</p>
{:else}
  <table aria-label={t('records.tab')}>
    <thead>
      <tr>
        <th scope="col">{t('records.part')}</th>
        <th scope="col">{t('records.version')}</th>
        <th scope="col">{t('records.printed')}</th>
        <th scope="col">{t('records.material')}</th>
        <th scope="col">{t('records.fit')}</th>
      </tr>
    </thead>
    <tbody>
      {#each records as { part, print } (print.id)}
        {@const made = print.printed_with}
        <tr data-record={print.id} data-standing={standingOf(print)} class:plated={part === plated}>
          <th scope="row"><ActionButton id={`prep.record.${print.id}`} variant="text">{print.name}</ActionButton>{#if print.name !== partName(part)}<span class="now">{t('records.calledNow', { name: partName(part) })}</span>{/if}{#if print.test_piece}<span class="now">{t('records.testPiece', { features: triedOn(part, print.test_piece) })}</span>{/if}</th>
          <td class="version">{print.version}</td>
          <td>{printedOn(print)}</td>
          <td title={made ? targetLine(made, t) : undefined}>{made?.material.name ?? t('target.unreadable', { name: print.target })}</td>
          <td class="fit"><span class="dot" aria-hidden="true"></span>{standingText(part, print)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 5px 14px 5px 4px;
    border-bottom: 1px solid var(--divider);
    text-align: left;
    font-weight: 400;
    white-space: nowrap;
  }
  thead th {
    font-size: 12px;
    color: var(--muted);
  }
  tbody th :global(.tb) {
    padding: 1px 3px;
    margin: 0 -3px;
    color: var(--text);
  }
  .plated th :global(.tb) {
    font-weight: 600;
  }
  .version {
    font-variant-numeric: tabular-nums;
  }
  /* The last column takes the room that is left, for the name of an edit. */
  .fit {
    width: 60%;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--muted);
  }
  [data-standing='pending'] .dot,
  [data-standing='off'] .dot {
    background: var(--warn);
  }
  [data-standing='confirmed'] .dot,
  [data-standing='ok'] .dot {
    background: var(--ok);
  }
  [data-standing='failed'] .dot {
    background: var(--bad);
  }
  .now {
    margin-left: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
</style>
