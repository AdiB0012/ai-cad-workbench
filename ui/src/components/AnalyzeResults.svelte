<script lang="ts">
  // What Analyze mode found, beside the assistant (F-600, F-608): the values,
  // what they rest on and how exact they are. Names of parts and materials
  // come from the project's files and show as text (F-810).
  import { getContext } from 'svelte';
  import { comparedNow, reviewable, reviews, subjectOf, toolNow } from '../lib/analyze';
  import { comparedOf, resultsOf } from '../lib/analyze-results';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import BalanceResults from './BalanceResults.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const tool = $derived(toolNow(core, view));
  const subject = $derived(subjectOf(core, view));
  const results = $derived(resultsOf(core, view));
  const compared = $derived(tool === 'compare' ? comparedOf(core, view) : null);
  const changes = $derived(reviewable(core));
  const reviewing = $derived(reviews(core, view));

  /** The part each side of Compare shows, '' for none. */
  const side = (i: 0 | 1) => comparedNow(core, view)[i] ?? '';

  /** Puts `part` on the side `i`; a part that stands on the other side changes places with it. */
  function pick(i: 0 | 1, part: string): void {
    const now = comparedNow(core, view);
    const other = i === 0 ? 1 : 0;
    if (now[other] === part) now[other] = now[i];
    now[i] = part;
    view.compared = now;
  }
</script>

{#snippet lines(of: [string, string][])}
  <dl>
    {#each of as [label, value] (label)}<div><dt>{label}</dt><dd>{value}</dd></div>{/each}
  </dl>
{/snippet}

{#snippet grounds(assumes: [string, string][], exact: string)}
  {#if assumes.length > 0}
    <section class="card" aria-label={t('analyze.assumes')}>
      <h3>{t('analyze.assumes')}</h3>
      {@render lines(assumes)}
    </section>
  {/if}
  {#if exact !== ''}<p class="exact"><strong>{t('analyze.exactness')}</strong>{exact}</p>{/if}
{/snippet}

{#if !subject}
  <p class="empty">{t(core.parts.length === 0 ? 'analyze.whyNoPart' : 'analyze.pickTwo')}</p>
{:else if tool === 'balance'}
  <BalanceResults />
{:else if tool === 'compare'}
  <div class="results" data-results="compare">
    <h2>{t('analyze.compare')}</h2>
    {#if changes.length > 0}
      <div class="which" role="group" aria-label={t('analyze.compareWhat')}>
        <ActionButton id="analyze.review" variant="text" />
        <ActionButton id="analyze.twoParts" variant="text" />
      </div>
    {/if}
    {#if reviewing}
      {#if changes.length > 1}
        <label class="pick">
          <span>{t('analyze.changedPart')}</span>
          <select value={subject.kind === 'change' ? subject.part : ''} onchange={(event) => (view.reviewed = event.currentTarget.value)}>
            {#each changes as { part } (part)}<option value={part}>{partName(part)}</option>{/each}
          </select>
        </label>
      {:else}
        <p class="of">{subject.kind === 'change' ? partName(subject.part) : ''}</p>
      {/if}
    {:else}
      {#each [0, 1] as const as i (i)}
        <label class="pick">
          <span>{t(i === 0 ? 'analyze.first' : 'analyze.second')}</span>
          <select value={side(i)} data-side={i} onchange={(event) => pick(i, event.currentTarget.value)}>
            {#if side(i) === ''}<option value="">{t('analyze.pickPart')}</option>{/if}
            {#each core.parts as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
          </select>
        </label>
      {/each}
    {/if}
    {#if compared}
      <section class="card" aria-label={t('analyze.compare')}>
        <table>
          <thead>
            <tr><td></td>{#each compared.names as name, i (i)}<th scope="col">{name}</th>{/each}</tr>
          </thead>
          <tbody>
            {#each compared.rows as { label, values, statuses, differs } (label)}
              <tr class:differs data-differs={differs}>
                <th scope="row">{label}</th>
                {#each values as value, i (i)}
                  <td data-status={statuses?.[i] ?? undefined}>{#if statuses?.[i]}<span class="dot {statuses[i]}" aria-hidden="true"></span>{/if}{value}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </section>
      {@render grounds(compared.assumes, compared.exact)}
    {:else}
      <p class="empty">{t(core.parts.length < 2 ? 'analyze.whyOnePart' : side(0) === '' && side(1) === '' ? 'analyze.pickTwo' : 'analyze.pickSecond')}</p>
    {/if}
  </div>
{:else if results}
  <div class="results" data-results={tool}>
    <div class="head">
      <h2>{results.title}</h2>
      <p>{results.subtitle}</p>
    </div>
    <section class="card" aria-label={t('inspector.result')}>
      {#if results.main}<p class="main"><span>{results.main[0]}</span> <strong>{results.main[1]}</strong></p>{/if}
      {#if results.why}<p class="why">{results.why}</p>{/if}
      {@render lines(results.lines)}
      {#if tool === 'overhang' && subject.kind === 'part'}<div class="open"><ActionButton id="analyze.openCheck" variant="text" /></div>{/if}
    </section>
    {@render grounds(results.assumes, results.exact)}
    {#each results.notes as note (note)}<p class="note">{note}</p>{/each}
  </div>
{/if}

<style>
  .results {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .head p,
  .of {
    margin: 3px 0 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .of {
    margin: 0;
  }
  .card {
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
    padding: 8px 12px 10px;
    overflow: hidden;
  }
  h3 {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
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
    font-size: 18px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .why {
    margin: 0;
    padding: 2px 0 6px;
    overflow-wrap: anywhere;
  }
  .open :global(.tb) {
    margin: 2px 0 -4px -6px;
    padding: 3px 6px;
    font-weight: 500;
    color: var(--accent);
  }
  /* How exact a value is stands out as much as what it rests on (F-608). */
  .exact,
  .note {
    margin: 0;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .exact {
    background: var(--accent-soft);
  }
  .exact strong {
    display: block;
  }
  .note {
    color: var(--muted);
  }
  .which {
    display: flex;
    align-self: flex-start;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .which :global(.tb) {
    padding: 4px 10px;
    color: var(--muted);
  }
  .which :global(.tb[aria-pressed='true']) {
    background: var(--raised);
    box-shadow: var(--elev-1);
    color: var(--text);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .pick + .pick {
    margin-top: -4px;
  }
  .pick span {
    flex: none;
    width: 70px;
    color: var(--muted);
  }
  .pick select {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  /* From edge to edge of the card, as the inspector draws a table. */
  table {
    width: calc(100% + 24px);
    margin: -8px -12px -10px;
    border-collapse: collapse;
    table-layout: fixed;
  }
  thead {
    background: var(--card-head);
  }
  thead th {
    font-weight: 600;
  }
  tbody th {
    font-weight: 400;
    color: var(--muted);
  }
  th,
  td {
    padding: 6px 8px;
    text-align: left;
    vertical-align: top;
    overflow-wrap: anywhere;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  tr > :first-child {
    width: 32%;
    padding-left: 12px;
  }
  tbody tr + tr > * {
    border-top: 1px solid var(--divider);
  }
  .differs td {
    font-weight: 600;
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 5px;
    border-radius: 50%;
    background: var(--ok);
    vertical-align: 1px;
  }
  .dot.note {
    padding: 0;
    border: 0;
    background: var(--accent);
  }
  .dot.warn {
    background: var(--warn);
  }
  .dot.fail {
    background: var(--bad);
  }
</style>
