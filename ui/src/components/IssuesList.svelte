<script lang="ts">
  // The issues panel's checks (F-504, F-802): each part's results against
  // its target, with green, yellow and red badges. A finding that names
  // faces has a Show button, which selects them and frames them in the
  // viewport. A note, such as a sharp corner, shows one too, but leaves the
  // part green. The checks that found nothing of their kind, such as no
  // bridge, share one line. A check that could not run shows an empty badge
  // and why.
  // A part whose holes take their size from a default fit table, or from
  // another calibration than the one in Settings, shows a note with the one
  // click that moves what is made for that printer and material to the
  // user's calibration (F-501). The first row says how the part lies on the
  // plate, which every check goes by, and which way prints better (F-506).
  // What a new target did to the parts is listed above them (F-805).
  // The core checks; the panel only shows its checks slice.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import {
    checkName,
    checksError,
    foundNothing,
    notCheckedDetail,
    resultDetail,
    resultLabel,
    showFaces,
    statusName,
  } from '../lib/checks';
  import type { CheckResult, FitFlag, PartChecks } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { fitsDetail, fitsLabel, fitsStep } from '../lib/fits';
  import { t } from '../lib/i18n/index.svelte';
  import { showsOrientation } from '../lib/orientation';
  import { jumpTo } from '../lib/reveal';
  import { madeForLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import PartOrientation from './PartOrientation.svelte';
  import TargetChange from './TargetChange.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const showId = (part: string, result: CheckResult) => `checks.show.${part}.${result.check}`;
  /**
   * The part's badge: a warning or a failure shows whatever else ran; a
   * check that could not run keeps a pass from showing green, and a note
   * does not.
   */
  const partBadge = ({ worst, not_checked }: PartChecks) => {
    if (worst === 'warn' || worst === 'fail') return worst;
    return worst !== null && not_checked.length === 0 ? 'pass' : 'none';
  };
  const shows = (result: CheckResult) => result.status !== 'pass' && (result.faces?.length ?? 0) > 0;

  let root = $state<HTMLElement>();
  /** The parts whose ways to lie on the plate show side by side. */
  const compared = $state<Record<string, boolean | undefined>>({});

  // The part's checks, or one check's row, that a click on a blocker asked
  // to see (F-906).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || 'print' in want || !root) return;
    untrack(() => (view.reveal = null));
    void tick().then(async () => {
      if (want.check === 'orientation') {
        // The ways to lie show side by side for who asks to turn the part (F-506).
        compared[want.part] = true;
        await tick();
      }
      const section = [...(root?.querySelectorAll<HTMLElement>('section.part') ?? [])].find((s) => s.dataset.part === want.part);
      const row = want.check ? [...(section?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.check === want.check) : undefined;
      if (row) jumpTo(row);
      else if (section) jumpTo(section, section.querySelector<HTMLElement>('.head') ?? section);
    });
  });

  /** Why the last move to a calibration was refused, until the model changes. */
  const refused = $derived(core.answer?.tool === 'apply_calibration' && !core.answer.result.ok ? core.answer.result : null);
  let change = $state<TargetChange>();

  /**
   * Moves these targets, or every one without, to the user's calibration.
   * The click is the user's on a `confirm` tool (F-209), as the target
   * picker's Change is; undo takes the move back. The clicked button goes
   * with its row, so the list of what changed takes its focus.
   */
  async function apply(targets?: string[], label = t('edit.applyCalibration')): Promise<void> {
    const button = document.activeElement?.closest('li[data-check="fits"]') ? document.activeElement : null;
    const result = await core.edit('apply_calibration', targets ? { targets } : {}, label, true);
    await tick();
    const lost = document.activeElement === button || document.activeElement === document.body;
    if (button && result?.ok && lost) change?.focus();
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
    <TargetChange bind:this={change} />
    {#if refused}
      <div class="refused"><EditResultLine result={refused} /></div>
    {/if}
    {#each core.checks as part (part.part)}
      {@const nothing = part.results.filter(foundNothing)}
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
        {#if part.results.length > 0 || part.not_checked.length > 0 || part.fits || showsOrientation(part)}
          <ul>
            <PartOrientation checks={part} bind:open={compared[part.part]} />
            {#each part.results.filter((result) => !foundNothing(result)) as result (result.check)}
              <li data-check={result.check} data-status={result.status} tabindex="-1">
                <span class={['badge', result.status]} aria-hidden="true"></span>
                <span class="label">{resultLabel(result)}</span>
                <span class="detail">{resultDetail(result)}</span>
                {#if shows(result)}<ActionButton id={showId(part.part, result)} variant="text" />{/if}
                <span class="status">{statusName(result.status)}</span>
              </li>
            {/each}
            {#if nothing.length > 0}
              <li data-check="nothing" data-status="pass" tabindex="-1">
                <span class="badge pass" aria-hidden="true"></span>
                <span class="label">{t('checks.nothing')}</span>
                <span class="detail">{t('checks.detail.nothing', { checks: nothing.map((r) => checkName(r.check)).join(', ') })}</span>
                <span class="status">{statusName('pass')}</span>
              </li>
            {/if}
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
  .refused {
    padding: 6px 8px 6px 28px;
    font-size: 12px;
    color: var(--muted);
    border-bottom: 1px solid var(--divider);
    overflow-wrap: anywhere;
  }
  .part + .part {
    border-top: 1px solid var(--divider);
  }
  .part:focus,
  .part :global(li:focus) {
    outline: none;
  }
  .part:focus-visible,
  .part :global(li:focus-visible) {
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
  /*
   * One row per check, as the mockup draws it: badge, label, detail, Show,
   * status. PartOrientation draws its row the same way.
   */
  .part :global(li) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 12px;
    min-height: 34px;
    padding: 2px 8px;
  }
  .part :global(.badge) {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
    box-sizing: border-box;
  }
  .part :global(.badge.pass) {
    background: var(--ok);
  }
  .part :global(.badge.warn) {
    background: var(--warn);
  }
  .part :global(.badge.fail) {
    background: var(--bad);
  }
  .part :global(.badge.note),
  .part :global(.badge.none) {
    border: 1.5px solid var(--muted);
  }
  .part :global(.label) {
    width: 170px;
    font-weight: 500;
  }
  .part :global(.detail) {
    flex: 1 1 260px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .part :global(li .tb) {
    padding: 4px 8px;
    color: var(--accent);
    font-weight: 500;
  }
  .part :global(.status) {
    width: 72px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
</style>
