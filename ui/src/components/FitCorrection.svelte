<script lang="ts">
  // What the app proposes for a print that does not fit (F-904, AC-17): a
  // change to this part alone, or to the fit table, with every size and part
  // it would change. The core works both out from the user's report, with
  // the rules engine (AD-04); a click makes one of them, as one undo step.
  // After it, the card says which parts to print again.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CalibrationMeasure, CorrectionMeasure, EditResult, PartView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { featureLine, listed, sizeLine } from '../lib/fits';
  import { t } from '../lib/i18n/index.svelte';
  import { featureName, partName, partNames } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { part }: { part: PartView } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  let proposal = $state<EditResult | null>(null);
  let sending = $state(false);
  let refused = $state<EditResult | null>(null);

  // The proposal is for the model as it is: another revision, another part
  // or a waiting change asks again, and drops an answer still on its way.
  const about = $derived(
    part.fits_off.length > 0 && core.pendingChange === null
      ? JSON.stringify([core.project?.folder, core.project?.revision, part.id, part.fits_off])
      : null,
  );
  $effect(() => {
    if (about === null) return;
    let dropped = false;
    // Sending a command reads the state it changes, so asking stays out of
    // what this effect follows.
    untrack(() => {
      proposal = null;
      refused = null;
      void core.preview('propose_fit_correction', { part: part.id }).then((answer) => {
        if (!dropped) proposal = answer;
      });
    });
    return () => {
      dropped = true;
    };
  });

  const measure = $derived(proposal?.ok ? (proposal.measure as unknown as CorrectionMeasure) : null);
  const table = $derived(measure?.fit_table ?? null);
  const others = $derived(table?.parts.filter((id) => id !== part.id) ?? []);
  const target = $derived(part.made_for?.target ?? null);
  const kindOf = (feature: string) => part.prints.flatMap((p) => p.fits).find((row) => row.feature === feature)?.kind ?? 'plain';

  /** The parts the last correction made here changed, for the user to print again, while the core's answer to it holds. */
  const again = $derived.by(() => {
    const answer = core.answer;
    if (!answer?.result.ok) return null;
    // Another part shows its own prints, and may have a correction to make.
    if ((answer.input as { part?: string }).part !== part.id) return null;
    if (answer.tool === 'propose_fit_correction') return { parts: [part.id], sizes: [] };
    if (answer.tool !== 'fit_table_correct') return null;
    const { parts, sizes } = answer.result.measure as unknown as CalibrationMeasure;
    return { parts, sizes };
  });

  async function correct(send: () => Promise<EditResult | null>): Promise<void> {
    if (sending) return;
    sending = true;
    const result = await send();
    sending = false;
    refused = result && !result.ok ? result : null;
  }

  $effect.pre(() => {
    const id = part.id;
    const removes = [
      actions.register({
        id: 'fit.correctPart',
        label: () => 'fitCorrect.part',
        title: () => 'fitCorrect.partTitle',
        params: () => ({ part: partName(id) }),
        enabled: () => !sending && measure !== null,
        run: () => void correct(() => core.edit('propose_fit_correction', { part: id }, t('fitCorrect.partTitle', { part: partName(id) }))),
      }),
      actions.register({
        id: 'fit.correctTable',
        label: () => 'fitCorrect.table',
        title: () => 'fitCorrect.tableTitle',
        params: () => ({ printer: target?.printer.name ?? '', material: target?.material.name ?? '' }),
        enabled: () => !sending && table !== null,
        run: () => void correct(() => core.correctFitTable(id, t('fitCorrect.table'))),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

{#snippet option(place: 'this_part' | 'fit_table')}
  {@const recommended = measure?.recommended === place}
  <section class="option" data-place={place} aria-labelledby={`fit-${place}`}>
    <p class="head">
      <span id={`fit-${place}`} class="name">
        {place === 'this_part'
          ? t('fitCorrect.onlyPart', { part: partName(part.id) })
          : t('fitCorrect.wholeTable', { printer: target?.printer.name ?? '', material: target?.material.name ?? '' })}
      </span>
      {#if recommended}<span class="mark">{t('fitCorrect.recommended')}</span>{/if}
    </p>
    {#if place === 'this_part'}
      <ul>
        {#each measure?.this_part ?? [] as change (change.feature)}
          <li>{featureLine(part.id, change, kindOf(change.feature))}</li>
        {/each}
      </ul>
    {:else if table}
      <p class="muted">
        {others.length > 0 ? t('fitCorrect.others', { parts: listed(partNames(others)) }) : t('fitCorrect.noOthers')}
      </p>
      <ul>
        {#each table.sizes as size (`${size.part} ${size.feature} ${size.size}`)}
          <li>{sizeLine(size)}</li>
        {/each}
        {#each table.leaves as left (left.feature)}
          <li class="muted">{t('fitCorrect.leaves', { feature: featureName(part.id, left.feature), why: left.why })}</li>
        {/each}
      </ul>
    {:else}
      <p class="muted">{t('fitCorrect.noTable', { why: measure?.no_fit_table ?? '' })}</p>
    {/if}
    {#if place === 'this_part' || table}
      <div><ActionButton id={place === 'this_part' ? 'fit.correctPart' : 'fit.correctTable'} variant="text" tone={recommended ? 'primary' : 'secondary'} /></div>
    {/if}
  </section>
{/snippet}

{#if again}
  <div class="card done" role="status" data-testid="fit-corrected">
    <p>{t(part.prints[0]?.test_piece ? 'fitCorrect.againTestPiece' : 'fitCorrect.again', { parts: listed(partNames(again.parts)) })}</p>
    {#if again.sizes.length > 0}
      <ul>
        {#each again.sizes as size (`${size.part} ${size.feature} ${size.size}`)}
          <li>{sizeLine(size)}</li>
        {/each}
      </ul>
    {/if}
  </div>
{:else if about !== null}
  <section class="card" aria-labelledby="fit-correct">
    <h4 id="fit-correct">{t('fitCorrect.title')}</h4>
    {#if measure}
      <!-- The better place comes first (F-904). -->
      {@render option(measure.recommended)}
      {@render option(measure.recommended === 'this_part' ? 'fit_table' : 'this_part')}
    {:else if proposal}
      <EditResultLine result={proposal} />
    {/if}
    {#if refused}<EditResultLine result={refused} />{/if}
  </section>
{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 8px;
    padding: 8px;
    font-size: 12px;
  }
  h4,
  p,
  ul {
    margin: 0;
    overflow-wrap: anywhere;
  }
  h4 {
    font-size: 12px;
    font-weight: 600;
  }
  ul {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .option {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .option + .option {
    padding-top: 8px;
    border-top: 1px solid var(--card-line);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .name {
    font-weight: 500;
  }
  .mark {
    padding: 0 6px;
    border-radius: 999px;
    font-size: 11px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .muted {
    color: var(--muted);
  }
</style>
