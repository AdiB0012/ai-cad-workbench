<script lang="ts">
  // The prints of the part in view (F-903): each record the user made,
  // newest first, with the version it was printed from and what it was
  // printed with. A record of a version the part no longer has is marked
  // outdated, with the edit since; the core derives that, never stores it
  // (AD-14, F-905). "Mark as printed…" opens a short form whose Record
  // button sends record_print as one hand edit, so it is one undo step
  // (F-107). No model may call that tool, and the right-click menu offers
  // none a model may not (AC-23), so the form lives here. The part in view
  // is the one that is open in the project tree, and in Print prep the one on
  // the plate. There the prints stand beside the assistant, elsewhere in a
  // section of the tree. The print the core names asks how each hole, seat
  // and joint fits (FitReport), and where one does not, the app proposes the
  // correction (FitCorrection, F-904). Of the newest print the user can say
  // what went wrong, and look for what to change (F-907).
  import { getContext, tick, untrack } from 'svelte';
  import type { PrintView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { writtenAt } from '../lib/intent';
  import { piecesOf } from '../lib/plates';
  import { typedPieces } from '../lib/print-actions';
  import { answersText, causeName, isLastGo } from '../lib/print-failure';
  import { outdatedText, partOnPlate, triedOn } from '../lib/print-prep';
  import { openedPart } from '../lib/project-tree';
  import { isMade, notMadeTitle } from '../lib/references';
  import { jumpTo } from '../lib/reveal';
  import { targetLine } from '../lib/target';
  import { saidLine } from '../lib/fits';
  import type { PrintForm, View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import FailureFields from './FailureFields.svelte';
  import FitCorrection from './FitCorrection.svelte';
  import FitReport from './FitReport.svelte';
  import PrintPhoto from './PrintPhoto.svelte';
  import TreeSection from './TreeSection.svelte';

  let { section = false }: {
    /** Whether they are a section of the project tree, which has the title and folds. */
    section?: boolean;
  } = $props();

  /** The longest note `record_print` takes (Appendix A, 2.16). */
  const NOTE_MAX = 300;

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const shown = $derived(section ? openedPart(core, view) : partOnPlate(core, view));
  /** The part itself has a print of its version now that the user can report on. */
  const asked = $derived(shown?.prints.some((p) => p.asks && p.test_piece === null && !p.outdated) ?? false);

  /** What was said of a print, for a line below it: of the one the user reports on what has changed since, of any other all. */
  function said(print: PrintView): string[] {
    const rows = print.asks ? [] : print.fits.flatMap(({ fit, ...row }) => (fit ? [{ ...row, fit }] : []));
    return [...rows, ...print.past].map((row) => saidLine(shown?.id ?? '', row));
  }

  /** The form that records a print, open for the part shown. The window keeps it (F-903). */
  const recording = $derived(view.recording?.part === shown?.id ? view.recording : null);
  /** How many pieces of the part the project needs: with more than one, the form asks how many were printed (F-511). */
  const needed = $derived(shown ? (piecesOf(core, shown.id)?.needed ?? 1) : 1);
  const miscounted = $derived(recording !== null && Number.isNaN(typedPieces(core, recording)));
  let form = $state<HTMLElement>();

  let list = $state<HTMLElement>();

  // The record a click on a blocker asked to see, such as the print whose
  // fit is not confirmed yet (F-906).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || !('print' in want)) return;
    untrack(() => {
      view.reveal = null;
      // The request is for the part in view: the blocker was its.
      if (want.part !== shown?.id) return;
      void tick().then(() => {
        const row = [...(list?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.print === String(want.print));
        if (row) jumpTo(row);
      });
    });
  });

  // The form is for one part of one project, or for one print of it: another
  // part in view, or another project, closes it, so its note never reaches
  // another part. So does an undo that takes the print away.
  $effect(() => {
    const id = shown?.id;
    const folder = core.project?.folder ?? '';
    const open = view.recording;
    if (!open) return;
    const gone = open.record !== null && !shown?.prints.some((print) => print.id === open.record);
    if (id !== open.part || folder !== open.folder || gone) untrack(() => (view.recording = null));
  });

  // A form just opened takes the focus, once the palette or the menu that
  // opened it has given its own back.
  $effect(() => {
    const fields = form;
    if (!fields || !recording?.opened) return;
    untrack(() => (recording.opened = false));
    void tick().then(() => {
      const radios = [...fields.querySelectorAll<HTMLInputElement>('input[type="radio"]')];
      (radios.find((radio) => radio.checked) ?? radios[0])?.focus();
    });
  });

  function made(print: PrintView): string {
    return print.printed_with ? targetLine(print.printed_with, t) : t('target.unreadable', { name: print.target });
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      view.recording = null;
    }
  }
</script>

{#snippet end(recording: PrintForm)}
  <label class="field" for="print-note">{t('prints.note')} <span class="optional">{t('form.optional')}</span></label>
  <textarea id="print-note" rows="2" maxlength={NOTE_MAX} placeholder={t('prints.notePlaceholder')} bind:value={recording.note}></textarea>
  {#if recording.answer}<EditResultLine result={recording.answer} />{/if}
  <div class="buttons">
    <ActionButton id="print.record.cancel" variant="text" tone="secondary" />
    <ActionButton id="print.record.submit" variant="text" tone="primary" />
  </div>
{/snippet}

{#snippet prints()}
  {#if shown}
    {#if shown.prints.length === 0}
      <p class="empty">{!isMade(shown) ? t(notMadeTitle(shown)) : t('prints.none', { part: partName(shown.id) })}</p>
    {:else}
      <ul aria-label={t('prints.listOf', { part: partName(shown.id) })} bind:this={list}>
        {#each shown.prints as print (print.id)}
          <li
            data-print={print.id}
            data-result={print.result}
            class:outdated={print.outdated}
            tabindex="-1"
          >
            <p class="head">
              <span class="dot" aria-hidden="true"></span>
              <span class="result">{print.test_piece ? t('prints.testPiece', { features: triedOn(shown.id, print.test_piece) }) : t(print.result === 'ok' ? 'prints.ok' : 'prints.failed')}{#if (print.pieces ?? 1) > 1}&nbsp;{t('plates.times', { count: print.pieces ?? 1 })}{/if}</span>
              <span class="when">{writtenAt(print.at)}</span>
              {#if print.outdated}
                <span class="mark" title={t('prints.outdatedTitle')}>{t('prints.outdated')}</span>
              {/if}
            </p>
            <p class="what">{t('prints.version', { version: print.version })} · {made(print)}</p>
            {#if print.name !== partName(shown.id)}<p class="what">{t('prints.calledThen', { name: print.name })}</p>{/if}
            {#if print.outdated}<p class="what">{outdatedText(print)}</p>{/if}
            {#if print.failure}<p class="cause">{causeName(print.failure.cause)}</p>{/if}
            {#if print.note}<p class="note">{print.note}</p>{/if}
            {#if print.failure?.photo && recording?.record !== print.id}<PrintPhoto photo={print.failure.photo} />{/if}
            {#if print.answers}<p class="what">{answersText(print.answers)}</p>{/if}
            {#each said(print) as line, i (i)}<p class="what">{line}</p>{/each}
            {#if print.asks}
              <FitReport part={shown.id} {print} />
            {:else if print.result === 'ok' && print.test_piece === null && print.other_target && !print.outdated && !asked}
              <!-- The part is printed, but the next step cannot be done on this print (F-906). -->
              <p class="what">{t('fitReport.otherTarget', { part: partName(shown.id) })}</p>
            {/if}
            {#if recording?.record === print.id}
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <div class="form" role="group" aria-label={t('printFailure.formOf', { part: partName(shown.id) })} bind:this={form} {onkeydown}>
                <FailureFields form={recording} />
                {@render end(recording)}
              </div>
            {:else if isLastGo(shown, print)}
              <div class="buttons start">
                {#if print.failure}<ActionButton id={`print.answer.${print.id}`} variant="text" tone="secondary" />{/if}
                <ActionButton id={`print.wrong.${print.id}`} variant="text" tone={print.result === 'failed' && !print.failure ? 'secondary' : undefined} />
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    <FitCorrection part={shown} />
    {#if recording && recording.record === null}
      <!-- Escape closes the form from any field inside it. -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div class="form" role="group" aria-label={t('prints.formOf', { part: partName(shown.id) })} bind:this={form} {onkeydown}>
        <fieldset>
          <legend>{t('prints.result')}</legend>
          <label><input type="radio" name="print-result" value="ok" bind:group={recording.result} /> {t('prints.ok')}</label>
          <label><input type="radio" name="print-result" value="failed" bind:group={recording.result} /> {t('prints.failed')}</label>
        </fieldset>
        {#if needed > 1}
          <label class="field" for="print-pieces">{t('plates.count')}</label>
          <input
            id="print-pieces"
            class="count"
            type="text"
            inputmode="numeric"
            autocomplete="off"
            bind:value={recording.pieces}
            aria-invalid={miscounted}
            aria-describedby="print-pieces-hint"
          />
          <p class="hint" id="print-pieces-hint" class:wrong={miscounted}>
            {miscounted ? t('plates.countWrong') : t('plates.countHint', { part: partName(shown.id), needed })}
          </p>
        {/if}
        {#if recording.result === 'failed'}<FailureFields form={recording} />{/if}
        <p class="hint">{t('prints.formHint')}</p>
        {@render end(recording)}
      </div>
    {:else if isMade(shown) && !recording}
      <div class="buttons start">
        <ActionButton id={`print.record.${shown.id}`} variant="text" tone="secondary" />
        <!-- A small print of one hole or joint, before the whole part (F-513). -->
        <ActionButton id={`testPiece.of.${shown.id}`} variant="text" tone="secondary" />
      </div>
    {/if}
  {/if}
{/snippet}

{#if core.parts.length > 0}
  {#if section}
    <TreeSection section="prints" of={view.closed.has('parts') ? shown?.name : undefined} count={shown?.prints.length ?? 0}>
      <div class="rows">{@render prints()}</div>
    </TreeSection>
  {:else}
    <section aria-labelledby="part-prints">
      <h3 id="part-prints">{t('prints.title')}</h3>
      {@render prints()}
    </section>
  {/if}
{/if}

<style>
  .rows {
    padding: 4px 8px 0 22px;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .empty {
    color: var(--muted);
    margin: 0 0 6px;
    font-size: 12px;
  }
  ul {
    list-style: none;
    margin: 0 0 8px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
    flex: none;
  }
  [data-result='failed'] .dot {
    background: var(--bad);
  }
  .outdated .dot {
    background: var(--muted);
  }
  .result {
    font-weight: 500;
  }
  .when,
  .what {
    color: var(--muted);
  }
  .mark {
    padding: 0 6px;
    border-radius: 999px;
    font-size: 11px;
    background: var(--warn-soft);
    color: var(--warn);
  }
  .note {
    font-style: italic;
  }
  .cause {
    color: var(--bad);
  }
  li:focus {
    outline: none;
  }
  li:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 8px;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
    font-size: 12px;
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
  }
  legend {
    padding: 0;
    margin-bottom: 4px;
    color: var(--muted);
  }
  fieldset label {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  fieldset input {
    margin: 0;
    accent-color: var(--accent);
  }
  .field,
  .hint {
    color: var(--muted);
  }
  .optional {
    font-size: 11px;
  }
  .hint.wrong {
    color: var(--bad);
  }
  .count {
    width: 60px;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .count[aria-invalid='true'] {
    border-color: var(--bad);
  }
  textarea {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    resize: vertical;
  }
  textarea:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .buttons.start {
    flex-wrap: wrap;
    justify-content: flex-start;
    margin-bottom: 8px;
  }
</style>
