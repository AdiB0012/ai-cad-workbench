<script lang="ts">
  // How one part lies on the plate, as a row of its checks (F-506): what the
  // core says of it, one click to lay it the way that prints better, and the
  // best few ways side by side with their points. A pick is one hand edit,
  // so undo takes it back. The core measures and scores; this only shows it.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { showFaces } from '../lib/checks';
  import type { EditResult, InputValue, OrientationWay, PartChecks } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import {
    AXES,
    COLUMNS,
    betterWay,
    loadText,
    orientationDetail,
    points,
    showsOrientation,
    wayInput,
    wayKey,
    wayNote,
    wayText,
  } from '../lib/orientation';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let {
    checks,
    open = $bindable(),
  }: {
    checks: PartChecks;
    /** Whether the ways show side by side. The list keeps it, since the row goes while the part rebuilds. */
    open?: boolean;
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const part = $derived(checks.part);
  const lies = $derived(checks.orientation);
  const shown = $derived(showsOrientation(checks));
  const better = $derived(betterWay(lies));

  let row = $state<HTMLElement>();
  /** Why the core refused the last pick, until the next one or another change of the model. */
  let refused = $state.raw<{ result: EditResult; revision: number | undefined } | null>(null);
  const refusal = $derived(refused && refused.revision === core.project?.revision ? refused.result : null);

  const bestId = $derived(`orientation.best.${part}`);
  const compareId = $derived(`orientation.compare.${part}`);
  const pickId = (way: OrientationWay) => `orientation.pick.${part}.${wayKey(way)}`;
  const showId = (way: OrientationWay) => `orientation.show.${part}.${wayKey(way)}`;

  async function change(input: Record<string, InputValue>, label: string): Promise<void> {
    const button = row?.contains(document.activeElement) ? document.activeElement : null;
    const result = await core.edit('set_orientation', input, label);
    refused = result && !result.ok ? { result, revision: core.project?.revision } : null;
    await tick();
    // The clicked button goes with the pick, so its row takes the focus.
    if (button && !button.isConnected && document.activeElement === document.body) row?.focus();
  }

  const lay = (way: OrientationWay) => void change(wayInput(part, way), t('edit.lay', { part: partName(part), way: wayText(way) }));

  function setLoad(load: string): void {
    void change({ part, load }, t('edit.load', { part: partName(part), load: loadText(load) }));
  }

  // Each button is an action, so the palette lists it (NF-20). They are
  // registered before the row draws the buttons, which look them up.
  $effect.pre(() => {
    if (!shown || lies.ways.length === 0) return;
    const removes = [
      actions.register({
        id: compareId,
        label: () => 'orientation.compare',
        title: () => 'orientation.compareTitle',
        params: () => ({ part: partName(part) }),
        pressed: () => open ?? false,
        run: () => void (open = !open),
      }),
    ];
    const best = better;
    if (best) {
      removes.push(
        actions.register({
          id: bestId,
          label: () => 'orientation.lay',
          title: () => 'orientation.layTitle',
          params: () => ({ part: partName(part), way: wayText(best) }),
          run: () => lay(best),
        }),
      );
    }
    for (const way of open ? lies.ways : []) {
      if (!way.chosen) {
        removes.push(
          actions.register({
            id: pickId(way),
            label: () => 'orientation.use',
            title: () => 'orientation.layTitle',
            params: () => ({ part: partName(part), way: wayText(way) }),
            // The better way has its own button above.
            palette: way !== best,
            run: () => lay(way),
          }),
        );
      }
      const { face } = way;
      if (face) {
        removes.push(
          actions.register({
            id: showId(way),
            label: () => 'checks.showFaces',
            title: () => 'orientation.showTitle',
            params: () => ({ part: partName(part), face }),
            run: () => void showFaces(core, view, part, [face]),
          }),
        );
      }
    }
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if shown}
  <li data-check="orientation" data-status={lies.lost === null ? 'note' : 'lost'} tabindex="-1" bind:this={row}>
    <span class={['badge', lies.lost === null ? 'none' : 'warn']} aria-hidden="true"></span>
    <span class="label">{t('orientation.label')}</span>
    <span class="detail">{orientationDetail(lies)}</span>
    {#if better}<ActionButton id={bestId} variant="text" />{/if}
    {#if lies.ways.length > 0}<ActionButton id={compareId} variant="text" />{/if}
    <span class="status">{t('fits.status')}</span>
    {#if refusal}<div class="more"><EditResultLine result={refusal} /></div>{/if}
    {#if open && lies.ways.length > 0}
      <div class="more">
        <table aria-label={t('orientation.table', { part: partName(part) })}>
          <thead>
            <tr>
              <th scope="col">{t('orientation.column.way')}</th>
              {#each COLUMNS as column (column.label)}
                <th scope="col" class="number" title={t(column.title)}>{t(column.label)}</th>
              {/each}
              <th scope="col">{t('orientation.column.note')}</th>
              <td colspan="2"></td>
            </tr>
          </thead>
          <tbody>
            {#each lies.ways as way (wayKey(way))}
              <tr data-way={wayKey(way)} class={{ chosen: way.chosen }}>
                <th scope="row"><span class="way">{wayText(way)}</span></th>
                {#each COLUMNS as column (column.label)}
                  <td class="number">{points(column.score(way))}</td>
                {/each}
                <td>{wayNote(way)}</td>
                <td class="button">{#if way.face}<ActionButton id={showId(way)} variant="text" />{/if}</td>
                <td class="button">
                  {#if way.chosen}<span class="inUse">{t('orientation.chosen')}</span>{:else}<ActionButton id={pickId(way)} variant="text" />{/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        <div class="load">
          <label for={`orientation-load-${part}`}>{t('orientation.load', { part: partName(part) })}</label>
          <select id={`orientation-load-${part}`} value={lies.load ?? 'auto'} onchange={(event) => setLoad(event.currentTarget.value)}>
            {#each ['auto', ...AXES] as load (load)}
              <option value={load}>{loadText(load)}</option>
            {/each}
          </select>
          <span class="hint">{t('orientation.hint')}</span>
        </div>
      </div>
    {/if}
  </li>
{/if}

<style>
  /* Under the row, from where its label starts. */
  .more {
    flex-basis: 100%;
    box-sizing: border-box;
    padding: 0 0 6px 20px;
    font-size: 12px;
    color: var(--muted);
    overflow-x: auto;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    padding: 3px 14px 3px 0;
    text-align: left;
    font-weight: 400;
    white-space: nowrap;
  }
  thead th {
    border-bottom: 1px solid var(--divider);
  }
  thead td {
    padding: 0;
  }
  .number {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  /* The points together, the row's sum. */
  tbody .number:nth-child(2),
  tbody th {
    color: var(--text);
    font-weight: 500;
  }
  .way {
    display: inline-block;
  }
  .way::first-letter {
    text-transform: uppercase;
  }
  /* As high as a row with a button, so that the rows keep their places as the pick moves. */
  tbody tr {
    height: 31px;
  }
  .button {
    padding: 0;
  }
  .inUse {
    padding: 4px 8px;
  }
  .load {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    padding-top: 6px;
  }
  select {
    padding: 3px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    font: inherit;
  }
  select:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
</style>
