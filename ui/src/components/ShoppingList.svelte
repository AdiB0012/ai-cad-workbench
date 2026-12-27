<script lang="ts">
  // The tab below the model with what the project takes (F-706): the parts
  // to print with their material, grams and print time, the components to buy, and the
  // screws, inserts, nuts and bearings, each with a price, a pack and a
  // supplier the user types in (F-409). The core counts and adds up. A click
  // on a name shows it in the view. The app buys nothing.
  import { getContext } from 'svelte';
  import type { PrintedRow, ShoppingRow } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { boughtWhere } from '../lib/gist';
  import { Gradual } from '../lib/gradual.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { MAX_SUPPLIER_CHARS, SHOPPING_LIST, currencies, money, notedOf, sum, typedPack, typedPrice, typedSupplier, type Noted } from '../lib/prices';
  import { grams, groupsOf, notesOf, rowName, timing, unpricedText, untimedText } from '../lib/shopping';
  import { printTime } from '../lib/slicing';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import PriceField from './PriceField.svelte';

  const core = getContext<CoreState>('core');

  const list = $derived(core.shopping);
  const printed = new Gradual(() => list.printed.length);
  const groups = $derived(groupsOf(list));
  const unpriced = $derived(unpricedText(list));
  const notes = $derived(notesOf(list, core.slicing.parts));
  const known = $derived(currencies(list.currency));
  /** A price the core did not take. */
  const refused = $derived(core.answer?.tool === 'set_prices' && !core.answer.result.ok ? core.answer.result : null);

  /** Sends a field of `row`. A value that is noted already is done with, too. */
  async function note(row: ShoppingRow, change: Partial<Noted>): Promise<boolean> {
    const before = core.answer;
    const result = await core.notePrice(row.key, change, t('edit.setPrice', { name: rowName(row) }));
    return result?.ok ?? (core.failure === null && core.answer === before);
  }

  function missing({ missing }: PrintedRow): string {
    return missing === null ? '' : t(`shopping.missing.${missing}`);
  }

  /** What the component library says a piece costs, in a sentence. */
  function fromLibrary({ library }: ShoppingRow): string | undefined {
    if (!library) return undefined;
    const price = money(library.amount, library.currency);
    return t(library.counts ? 'shopping.fromLibrary' : 'shopping.libraryPrice', { price });
  }
</script>

{#if list.printed.length === 0 && list.bought.length === 0}
  <p class="empty">{t('shopping.empty')}</p>
{:else}
  <div class="head">
    {#if list.bought.length > 0}
      <p class="total">{t('shopping.total', { sum: money(list.total, list.currency) })}</p>
      <label title={t('shopping.currencyTitle')}>
        <span>{t('shopping.currency')}</span>
        <select value={list.currency} onchange={(event) => void core.edit('set_prices', { currency: event.currentTarget.value }, t('edit.setCurrency', { currency: event.currentTarget.value }))}>
          {#each known as code (code)}<option value={code}>{code}</option>{/each}
        </select>
      </label>
    {/if}
    <span class="fill"></span>
    <ActionButton id="shopping.export.csv" variant="text" tone="secondary">{t('shopping.exportShort', { format: t('shopping.csv') })}</ActionButton>
    <ActionButton id="shopping.export.xlsx" variant="text" tone="secondary">{t('shopping.exportShort', { format: t('shopping.xlsx') })}</ActionButton>
  </div>
  <div class="answers">
    <ExportAnswer part={SHOPPING_LIST} />
    {#if refused}<EditResultLine result={refused} />{/if}
  </div>
  {#if unpriced}<p class="note" data-note="unpriced">{unpriced}</p>{/if}
  {#each notes as note, i (i)}<p class="note">{note}</p>{/each}

  {#if list.printed.length > 0}
    <table aria-label={t('shopping.group.printed')}>
      <thead>
        <tr>
          <th scope="col" class="group">{t('shopping.group.printed')}</th>
          <th scope="col" class="num">{t('shopping.count')}</th>
          <th scope="col">{t('shopping.material')}</th>
          <th scope="col" class="num">{t('shopping.gramsEach')}</th>
          <th scope="col" class="num">{t('shopping.gramsAll')}</th>
          <th scope="col" class="num" title={t('shopping.timeTitle')}>{t('shopping.timeEach')}</th>
          <th scope="col" class="num" title={t('shopping.timeTitle')}>{t('shopping.timeAll')}</th>
        </tr>
      </thead>
      <tbody>
        {#each list.printed.slice(0, printed.drawn) as row (row.part)}
          <tr data-part={row.part}>
            <th scope="row"><ActionButton id={`shopping.part.${row.part}`} variant="text">{partName(row.part)}</ActionButton></th>
            <td class="num">{row.count}</td>
            <td>{row.material ?? ''}</td>
            {#if row.mass_g === null || row.total_g === null}
              <td colspan="2" class="muted num">{missing(row)}</td>
            {:else}
              <td class="num">{grams(row.mass_g)}</td>
              <td class="num">{grams(row.total_g)}</td>
            {/if}
            {#if row.time_s !== null && row.total_time_s !== null}
              <td class="num">{printTime(row.time_s)}</td>
              <td class="num">{printTime(row.total_time_s)}</td>
            {:else if row.missing === 'empty'}
              <td colspan="2"></td>
            {:else}
              {@const { text, why } = untimedText(row, core.slicing.parts)}
              <td colspan="2" class="muted num" title={why}>{text}</td>
            {/if}
          </tr>
        {/each}
      </tbody>
      <tfoot>
        {#each list.filament.filter((f) => f.mass_g > 0) as filament (filament.material)}
          <tr data-filament={filament.material}>
            <th scope="row" colspan="4">{t('shopping.filament', { material: filament.material })}</th>
            <td class="num">{grams(filament.mass_g)}</td>
            <td colspan="2"></td>
          </tr>
        {/each}
        {#if list.time_s !== null}
          <tr data-sum="time">
            <th scope="row" colspan="6">{t('shopping.timeSum')}</th>
            <td class="num">{timing(core.slicing.parts) ? t('shopping.timeWaits') : printTime(list.time_s)}</td>
          </tr>
        {/if}
      </tfoot>
    </table>
  {/if}

  {#each groups as { title, rows } (title)}
    <table aria-label={t(title)}>
      <thead>
        <tr>
          <th scope="col" class="group">{t(title)}</th>
          <th scope="col" class="num">{t('shopping.count')}</th>
          <th scope="col">{t('shopping.usedIn')}</th>
          <th scope="col">{t('shopping.supplier')}</th>
          <th scope="col" class="num">{t('shopping.price')}</th>
          <th scope="col" class="num">{t('shopping.pack')}</th>
          <th scope="col" class="num">{t('shopping.cost')}</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.key)}
          {@const noted = notedOf(row)}
          {@const name = rowName(row)}
          <tr data-item={row.key}>
            <th scope="row">
              <ActionButton id={`shopping.select.${row.key}`} variant="text">{name}</ActionButton>
              {#if row.standard}<span class="standard">{row.standard}</span>{/if}
            </th>
            <td class="num">{row.count}</td>
            <td title={boughtWhere(row)}><div class="where">{boughtWhere(row)}</div></td>
            <td>
              <PriceField
                label={t('shopping.supplierOf', { name })}
                align="left"
                held={noted.supplier ?? ''}
                read={typedSupplier}
                limit={MAX_SUPPLIER_CHARS}
                title={noted.supplier ?? undefined}
                send={(supplier) => note(row, { supplier })}
              />
            </td>
            <td class="num">
              <PriceField
                label={t('shopping.priceOf', { name })}
                held={noted.price === null ? '' : sum(noted.price)}
                hint={row.library?.counts && row.price !== null ? sum(row.price) : ''}
                title={fromLibrary(row)}
                read={typedPrice}
                wrong="shopping.priceWrong"
                send={(price) => note(row, { price })}
              />
            </td>
            <td class="num">
              <PriceField
                label={t('shopping.packOf', { name })}
                held={String(noted.pack)}
                read={typedPack}
                wrong="shopping.packWrong"
                send={(pack) => note(row, { pack })}
              />
            </td>
            <td class="num" title={row.packs === row.count ? undefined : t('shopping.packs', { count: row.packs })}>{row.cost === null ? '–' : sum(row.cost)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/each}
{/if}

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    padding: 6px 4px 4px;
    /* The sum stays in sight while the user types prices further down. */
    position: sticky;
    top: -2px;
    z-index: 1;
    background: var(--panel);
  }
  .total {
    margin: 0;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .fill {
    flex: 1;
  }
  label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  select {
    padding: 3px 4px;
    font: inherit;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .answers {
    padding: 0 4px;
  }
  .note,
  .empty {
    margin: 2px 4px;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .empty {
    margin: 10px 4px;
    font-size: inherit;
  }
  /* The tables share their columns, so the counts of all three stand below each other. */
  table {
    width: 100%;
    min-width: 620px;
    margin-top: 8px;
    border-collapse: collapse;
    table-layout: fixed;
  }
  th,
  td {
    width: 15%;
    padding: 4px 6px 4px 4px;
    border-bottom: 1px solid var(--divider);
    text-align: left;
    font-weight: 400;
    overflow-wrap: anywhere;
  }
  th:first-child {
    width: 26%;
  }
  th:nth-child(2) {
    width: 9%;
  }
  thead th {
    font-size: 12px;
    color: var(--muted);
  }
  thead .group {
    font-weight: 600;
    color: var(--text);
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  tfoot th,
  tfoot td {
    font-weight: 500;
  }
  tbody th :global(.tb) {
    padding: 1px 3px;
    margin: 0 -3px;
    color: var(--text);
    text-align: left;
    white-space: normal;
  }
  /* What the keyboard reaches is not hidden below the line that stays. */
  tbody :global(:is(input, button)) {
    scroll-margin-top: 88px;
  }
  .standard {
    display: inline-block;
    font-size: 12px;
    color: var(--muted);
  }
  .muted {
    color: var(--muted);
  }
  .where {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
</style>
