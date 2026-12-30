<script lang="ts">
  // Guided recovery (F-214, UC-11): a change that failed, in plain words,
  // the fixes the core tried and found to rebuild, and the way back to the
  // last good state. The model stays as it was until the user applies a
  // fix; a fix shows first as a preview in the viewport.
  // The same card shows what a print check found and its fixes (F-505). The
  // core previews the first of them by itself, so one more click applies it.
  // And it shows what answers a print that went wrong (F-907). Those changes
  // are different things to do, so none of them previews by itself.
  // Names come from the model and show as text, never as HTML (F-810).
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { FixesView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { resultDetail, resultLabel } from '../lib/checks';
  import { failureText, fateText, fixedPart, fixText, stepText, touchingFaces } from '../lib/fixes';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { causeName, question, reasons, sourceLine } from '../lib/print-failure';
  import { plainMessage, reasonText } from '../lib/refusal';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import FailedPrint from './FailedPrint.svelte';
  import Icon from './Icon.svelte';
  import PreviewList from './PreviewList.svelte';

  let { view }: { view: FixesView } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const window = getContext<View>('view');

  /** The part is as it is: it was broken when its project opened, or a check found something at it. There is no change to take back. */
  const broken = $derived(view.change === null);
  const finding = $derived(view.finding);
  const print = $derived(view.print);
  // Who asked for the fixes of a finding goes on in the card. A failure
  // comes up while the user types a value, which keeps the focus.
  let card = $state<HTMLElement>();
  onMount(() => {
    if (finding || print) card?.focus();
  });
  const shown = $derived(view.previewing === null ? null : (view.fixes[view.previewing] ?? null));
  const count = $derived(view.fixes.length);

  /** Why the assistant cannot be asked about the print now (F-907). */
  function cannotAsk(): MessageKey | null {
    if (core.chat.model === null) return 'printFailure.whyNoModel';
    // F-310: what the user says now goes to the program, and the photo with it.
    if (core.chat.program !== null) return 'printFailure.whyProgram';
    if (view.searching) return 'printFailure.whySearching';
    return core.pending === 0 && core.pendingChange === null && core.chat.turn === null ? null : 'printFailure.whyBusy';
  }

  /** Sends what the card says to the assistant, and the photo only with `photo`. */
  function ask(photo: boolean): void {
    if (!print) return;
    window.showAssistant();
    void core.askAboutPrint(question(print), photo);
  }

  $effect.pre(() => {
    const removes = [
      ...Array.from({ length: count }, (_, i) =>
        actions.register({
          id: `fix.preview.${i}`,
          label: () => 'fix.preview',
          title: () => 'fix.previewTitle',
          params: () => ({ fix: view.fixes[i] ? fixText(fixedPart(view), view.fixes[i], t) : '' }),
          enabled: () => view.previewing !== i && core.pending === 0,
          run: () => void core.previewFix(i),
        }),
      ),
      actions.register({
        id: 'fix.back',
        label: () => (broken ? 'fix.backBroken' : 'fix.back'),
        title: () => 'fix.backTitle',
        enabled: () => shown !== null,
        run: () => void core.leaveFix(),
      }),
      actions.register({
        id: 'fix.accept',
        label: () => 'fix.accept',
        title: () => 'fix.acceptTitle',
        enabled: () => shown !== null,
        run: () => {
          if (shown) void core.acceptFix(stepText(view, shown, t));
        },
      }),
      actions.register({
        id: 'fix.dismiss',
        label: () => (broken ? 'fix.dismissBroken' : 'fix.dismiss'),
        title: () => (broken ? 'fix.dismissBrokenTitle' : 'fix.dismissTitle'),
        run: () => void core.dismissFixes(),
      }),
      ...(print
        ? [
            actions.register({
              id: 'fix.ask',
              label: () => 'printFailure.ask',
              title: () => 'printFailure.askTitle',
              enabled: () => cannotAsk() === null,
              why: cannotAsk,
              run: () => ask(false),
            }),
            actions.register({
              id: 'fix.askPhoto',
              label: () => 'printFailure.askPhoto',
              title: () => 'printFailure.askPhotoTitle',
              // The palette would send the photo without the line that says where it goes.
              palette: false,
              enabled: () => cannotAsk() === null,
              why: cannotAsk,
              run: () => ask(true),
            }),
          ]
        : []),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<section class="fixes card" bind:this={card} tabindex="-1" aria-label={t(print ? 'printFailure.card' : finding ? 'fix.cardFinding' : 'fix.card')}>
  <header>
    <span class={['dot', finding?.result.status]} aria-hidden="true"></span>
    <h3>
      {#if print}
        {t('fix.titleFinding', { part: partName(print.part), finding: causeName(print.cause) })}
      {:else if finding}
        {t('fix.titleFinding', { part: partName(finding.part), finding: resultLabel(finding.result) })}
      {:else}
        {broken ? t('fix.titleBroken', { part: partName(fixedPart(view)) }) : t('fix.title')}
      {/if}
    </h3>
    <ActionButton id="fix.dismiss"><Icon name="close" /></ActionButton>
  </header>
  {#if print}
    <FailedPrint {print} part="above" />
  {:else}
    <div class="body">
      {#if finding}<p class="what">{resultDetail(finding.result)}</p>{/if}
      {#if view.error}
        <p class="what" role="alert">{failureText(view.error, t)}</p>
        <p class="detail" title={view.error.message}>{reasonText(view.error)}</p>
      {/if}
      {#if view.change !== null}<p class="detail">{t('fix.notMade', { change: view.change })}</p>{/if}
    </div>
  {/if}
  {#if count > 0}
    <ol class="list" aria-label={t('fix.list')}>
      {#each view.fixes as fix, i (i)}
        {@const fate = fateText(fix, t)}
        <li data-shown={view.previewing === i} aria-current={view.previewing === i ? 'true' : undefined} title={fix.sources ? sourceLine(fix.sources) : undefined}>
          <span class="text">
            <span>{fixText(fixedPart(view), fix, t)}</span>
            {#if fate}<span class="fate">{fate}</span>{/if}
            {#each reasons(fix) as reason, n (n)}<span class="fate">{reason}</span>{/each}
          </span>
          {#if view.previewing === i}
            <span class="now"><Icon name="check" size={12} />{t('fix.previewing')}</span>
          {:else}
            <ActionButton id={`fix.preview.${i}`} variant="text" tone="secondary" />
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
  <p class="state" role="status">
    {#if print && !print.may_be_the_design}
      {t('printFailure.notDesign')}
    {:else if view.searching}
      {t(print ? 'printFailure.searching' : 'fix.searching')}
    {:else if view.stopped}
      {t(count === 0 ? 'fix.stoppedNone' : 'fix.stoppedFinding')}
      <!-- The core's words, without the code in front, which is the tooltip's. -->
      <span class="reason" title={view.stopped}>{plainMessage(view.stopped.replace(/^[A-Z_]+: /, ''), fixedPart(view))}</span>
    {:else if print}
      {t(count === 0 ? 'printFailure.none' : 'printFailure.tried')}
    {:else if count === 0}
      {t(finding ? 'fix.noneFinding' : broken ? 'fix.noneBroken' : 'fix.none')}
    {:else}
      {t(finding ? 'fix.triedFinding' : broken ? 'fix.triedBroken' : 'fix.tried')}
    {/if}
  </p>
  {#if print}<FailedPrint {print} part="below" />{/if}
  {#if shown}
    <PreviewList />
    <div class="foot decide">
      <ActionButton id="fix.back" variant="text" tone="secondary" />
      <ActionButton id="fix.accept" variant="text" tone="primary" />
    </div>
  {:else}
    <div class="foot">
      <!-- A finding is no fault of the app, and neither are two sides that meet only along an edge. So there is nothing to report but a search that broke off. -->
      {#if view.stopped || (view.error && touchingFaces(view.error).length === 0)}<ActionButton id="problem.open" variant="text" />{/if}
      <ActionButton id="fix.dismiss" variant="text" tone="secondary" />
    </div>
  {/if}
</section>

<style>
  /* It floats over the model, like the notice above it: a red dot marks the
     failure, a yellow one a warning, and a soft ring the preview that waits
     for a decision. */
  .fixes {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden auto;
    box-shadow: var(--elev-2);
  }
  .fixes:focus {
    outline: none;
  }
  .fixes:focus-visible {
    outline: 2px solid var(--accent);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
    position: sticky;
    top: 0;
    z-index: 1;
  }
  h3 {
    margin: 0;
    flex: 1;
    min-width: 0;
    font-size: inherit;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--bad);
    flex: none;
  }
  .dot.warn {
    background: var(--warn);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 12px;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .detail,
  .fate,
  .state {
    font-size: 12px;
    color: var(--muted);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--divider);
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 34px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--divider);
  }
  .list li[data-shown='true'] {
    background: var(--accent-soft);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
  .list :global(.btn) {
    flex: none;
  }
  .now {
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
  .state {
    padding: 8px 12px;
  }
  .reason {
    display: block;
  }
  .foot {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  /* A long card scrolls, and what decides on the preview stays in sight. */
  .decide {
    position: sticky;
    bottom: 0;
    z-index: 1;
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
</style>
