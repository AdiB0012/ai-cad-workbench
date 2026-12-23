<script lang="ts">
  // The issues panel's checks (F-504, F-802): each part's results against
  // its target, with green, yellow and red badges. A finding that names
  // faces has a Show button, which selects them and frames them in the
  // viewport. A check that could not run shows an empty badge and why.
  // A part whose holes take their size from a default fit table, or from
  // another calibration than the one in Settings, shows a note with the one
  // click that moves what is made for that printer and material to the
  // user's calibration (F-501).
  // The core checks; the panel only shows its checks slice.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import {
    checkName,
    checksError,
    notCheckedDetail,
    resultDetail,
    resultLabel,
    showFaces,
    statusName,
  } from '../lib/checks';
  import type { CalibrationMeasure, CheckResult, FitFlag, PartChecks } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { appliedLines, fitsDetail, fitsLabel, fitsStep } from '../lib/fits';
  import { t } from '../lib/i18n/index.svelte';
  import { jumpTo } from '../lib/reveal';
  import { madeForLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const showId = (part: string, result: CheckResult) => `checks.show.${part}.${result.check}`;
  /**
   * The part's badge: a warning or a failure shows whatever else ran; a
   * check that could not run keeps a pass from showing green.
   */
  const partBadge = (part: PartChecks) =>
    part.worst === 'warn' || part.worst === 'fail' || part.not_checked.length === 0 ? (part.worst ?? 'none') : 'none';
  const shows = (result: CheckResult) => result.status !== 'pass' && (result.faces?.length ?? 0) > 0;

  let root = $state<HTMLElement>();

  // The part's checks, or one check's row, that a click on a blocker asked
  // to see (F-906).
  $effect(() => {
    const want = view.reveal;
    if (want === null || 'print' in want || !root) return;
    untrack(() => (view.reveal = null));
    void tick().then(() => {
      const section = [...(root?.querySelectorAll<HTMLElement>('section.part') ?? [])].find((s) => s.dataset.part === want.part);
      const row = want.check ? [...(section?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.check === want.check) : undefined;
      if (row) jumpTo(row);
      else if (section) jumpTo(section, section.querySelector<HTMLElement>('.head') ?? section);
    });
  });

  /** The core's answer to the last move to a calibration, until the model changes. */
  const calibration = $derived(core.answer?.tool === 'apply_calibration' ? core.answer.result : null);
  const known = $derived([core.project?.made_for ?? null, ...core.parts.map((part) => part.made_for)]);
  let answer = $state<HTMLElement>();

  /**
   * Moves these targets, or every one without, to the user's calibration.
   * The click is the user's on a `confirm` tool (F-209), as the target
   * picker's Change is; undo takes the move back. The clicked button goes
   * with its row, so the answer takes its focus.
   */
  async function apply(targets?: string[], label = t('edit.applyCalibration')): Promise<void> {
    const button = document.activeElement?.closest('li[data-check="fits"]') ? document.activeElement : null;
    const result = await core.edit('apply_calibration', targets ? { targets } : {}, label, true);
    await tick();
    const lost = document.activeElement === button || document.activeElement === document.body;
    if (button && result?.ok && lost) answer?.focus();
  }

  // The move of one calibration's targets: every row on that calibration
  // shares it, named by the first target.
  const applyId = (flag: FitFlag) => `fits.apply.${flag.ready[0]}`;
  $effect.pre(() => {
    const moves = new Map(core.checks.flatMap(({ fits }) => (fits && fits.ready.length > 0 ? [[applyId(fits), fits] as const] : [])));
    const removes = [...moves].map(([id, { ready, ready_corrected, material }]) => {
      const targets = [...ready];
      return actions.register({
        id,
        label: () => (ready_corrected ? 'fits.applyCorrected' : 'fits.apply'),
        title: () => (ready_corrected ? 'fits.applyCorrectedTitle' : 'fits.applyTheseTitle'),
        params: () => ({ material }),
        run: () => void apply(targets, ready_corrected ? t('fits.applyCorrected') : undefined),
      });
    });
    return () => removes.forEach((remove) => remove());
  });

  // The move of the whole project and the way to a calibration are actions
  // too (NF-20).
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'fits.apply',
        label: () => 'fits.apply',
        title: () => 'fits.applyTitle',
        run: () => void apply(),
        enabled: () => core.checks.some((part) => (part.fits?.ready.length ?? 0) > 0),
      }),
      actions.register({
        id: 'fits.coupon',
        label: () => 'fits.coupon',
        title: () => 'fits.couponTitle',
        run: () => view.openSettings('printers'),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each Show button is an action, so the palette lists it (NF-20). It is
  // registered before the list draws the button, which looks it up.
  $effect.pre(() => {
    const removes = core.checks.flatMap((part) =>
      part.results.filter(shows).map((result) => {
        const faces = [...(result.faces ?? [])];
        return actions.register({
          id: showId(part.part, result),
          label: () => 'checks.showFaces',
          title: () => 'checks.showFacesTitle',
          params: () => ({ part: part.part, check: checkName(result.check) }),
          run: () => void showFaces(core, view, part.part, faces),
        });
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
</script>

<div class="issues" bind:this={root}>
  {#if core.checks.length === 0}
    <p class="empty">{t('checks.empty')}</p>
  {:else}
    <!-- Always there, so a screen reader announces the answer when it comes. -->
    <div class={{ applied: calibration?.ok }} role="status" tabindex="-1" data-testid="calibration-applied" bind:this={answer}>
      {#if calibration?.ok}
        <ul>
          {#each appliedLines(calibration.measure as unknown as CalibrationMeasure, known) as line, i (i)}
            <li>{line}</li>
          {/each}
        </ul>
      {/if}
    </div>
    {#if calibration && !calibration.ok}
      <div class="applied"><EditResultLine result={calibration} /></div>
    {/if}
    {#each core.checks as part (part.part)}
      <section class="part" aria-label={part.part} data-part={part.part} data-state={part.state} tabindex="-1">
        <div class="head">
          <span class={['badge', partBadge(part)]} aria-hidden="true"></span>
          <span class="name">{part.part}</span>
          {#if part.made_for}
            <span class="against">{t('checks.against', { target: madeForLine(part.made_for, t) })}</span>
          {/if}
          {#if part.state === 'checking'}<span class="note" role="status">{t('checks.checking')}</span>{/if}
        </div>
        {#if part.error}<p class="error">{checksError(part.error)}</p>{/if}
        {#if part.results.length > 0 || part.not_checked.length > 0 || part.fits}
          <ul>
            {#each part.results as result (result.check)}
              <li data-check={result.check} data-status={result.status} tabindex="-1">
                <span class={['badge', result.status]} aria-hidden="true"></span>
                <span class="label">{resultLabel(result)}</span>
                <span class="detail">{resultDetail(result)}</span>
                {#if shows(result)}<ActionButton id={showId(part.part, result)} variant="text" />{/if}
                <span class="status">{statusName(result.status)}</span>
              </li>
            {/each}
            {#each part.not_checked as skipped (skipped.check)}
              <li data-check={skipped.check} data-status="not_checked" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{checkName(skipped.check)}</span>
                <span class="detail">{notCheckedDetail(skipped.reason)}</span>
                <span class="status">{t('checks.status.notChecked')}</span>
              </li>
            {/each}
            {#if part.fits}
              {@const step = fitsStep(part.fits, part.made_for)}
              <li data-check="fits" data-status="note" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{fitsLabel(part.fits)}</span>
                <span class="detail">{fitsDetail(part.fits, core.parts.find((p) => p.id === part.part), part.made_for)}</span>
                {#if step === 'apply'}
                  <ActionButton id={applyId(part.fits)} variant="text" />
                {:else if step === 'coupon'}
                  <ActionButton id="fits.coupon" variant="text" />
                {/if}
                <span class="status">{t('fits.status')}</span>
              </li>
            {/if}
          </ul>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
  .applied {
    padding: 6px 8px 6px 28px;
    font-size: 12px;
    color: var(--muted);
    border-bottom: 1px solid var(--divider);
    overflow-wrap: anywhere;
  }
  .applied ul {
    padding: 0;
  }
  .applied li {
    padding: 1px 0;
  }
  .applied li:first-child {
    color: var(--text);
  }
  .part + .part {
    border-top: 1px solid var(--divider);
  }
  .part:focus,
  li:focus {
    outline: none;
  }
  .part:focus-visible,
  li:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    min-height: 30px;
    padding: 2px 8px 0;
  }
  .name {
    font-weight: 600;
  }
  .against,
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .error {
    margin: 0;
    padding: 0 8px 6px 25px;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 4px;
  }
  /* One row per check, as the mockup draws it: badge, label, detail, Show, status. */
  .part li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 12px;
    min-height: 34px;
    padding: 2px 8px;
  }
  .badge {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
    box-sizing: border-box;
  }
  .badge.pass {
    background: var(--ok);
  }
  .badge.warn {
    background: var(--warn);
  }
  .badge.fail {
    background: var(--bad);
  }
  .badge.none {
    border: 1.5px solid var(--muted);
  }
  .label {
    width: 170px;
    font-weight: 500;
  }
  .detail {
    flex: 1 1 260px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .part li :global(.tb) {
    padding: 4px 8px;
    color: var(--accent);
    font-weight: 500;
  }
  .status {
    width: 72px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
</style>
