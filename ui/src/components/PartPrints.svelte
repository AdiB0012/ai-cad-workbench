<script lang="ts">
  // The prints of the part in view (F-903): each record the user made,
  // newest first, with the version it was printed from and what it was
  // printed with. A record of a version the part no longer has is marked
  // outdated; the core derives that, never stores it (AD-14). "Mark as
  // printed…" opens a short form whose Record button sends record_print as
  // one hand edit, so it is one undo step (F-107). No model may call that
  // tool, and the right-click menu offers none a model may not (AC-23), so
  // the form lives here. The part in view is the one the viewport's line
  // names: the last thing selected, else the picked feature's part. The
  // print the core names asks how each hole, seat and joint fits
  // (FitReport), and where one does not, the app proposes the correction
  // (FitCorrection, F-904).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, PrintView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { writtenAt } from '../lib/intent';
  import { jumpTo } from '../lib/reveal';
  import { targetLine } from '../lib/target';
  import { saidLine } from '../lib/fits';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import FitCorrection from './FitCorrection.svelte';
  import FitReport from './FitReport.svelte';

  /** The longest note `record_print` takes (Appendix A, 2.16). */
  const NOTE_MAX = 300;

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const shown = $derived(core.partInView);
  /** The part has a print of its version now that the user can report on. */
  const asked = $derived(shown?.prints.some((p) => p.asks && !p.outdated) ?? false);

  /** What was said of a print, for a line below it: of the one the user reports on what has changed since, of any other all. */
  function said(print: PrintView): string[] {
    const rows = print.asks ? [] : print.fits.flatMap(({ fit, ...row }) => (fit ? [{ ...row, fit }] : []));
    return [...rows, ...print.past].map(saidLine);
  }

  /** The part the form is open for, or `null`, and the project it is in. */
  let formFor = $state<string | null>(null);
  let formIn = $state('');
  let result = $state<'ok' | 'failed'>('ok');
  let note = $state('');
  let sending = $state(false);
  /** The core's refusal of the last Record, until the form closes. */
  let answer = $state<EditResult | null>(null);
  let form = $state<HTMLElement>();

  const open = $derived(formFor !== null && formFor === shown?.id);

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

  // The form is for one part of one project: another part in view, or
  // another project, closes it, so its note never reaches another part.
  $effect(() => {
    const id = shown?.id;
    const folder = core.project?.folder ?? '';
    if (formFor !== null && (id !== formFor || folder !== formIn)) untrack(close);
  });

  async function start(part: string): Promise<void> {
    if (shown?.id !== part) {
      await core.selectTarget({ part: { part } }, false);
    }
    formFor = part;
    formIn = core.project?.folder ?? '';
    result = 'ok';
    note = '';
    answer = null;
    await tick();
    form?.querySelector<HTMLInputElement>('input[type="radio"]:checked')?.focus();
  }

  function close(): void {
    formFor = null;
    answer = null;
  }

  async function record(): Promise<void> {
    const part = formFor;
    const folder = formIn;
    if (part === null || sending) return;
    sending = true;
    const text = note.trim();
    const label = t(result === 'ok' ? 'prints.labelOk' : 'prints.labelFailed', { part });
    const done = await core.edit('record_print', { part, result, ...(text ? { note: text } : {}) }, label);
    sending = false;
    // The answer is for the form that sent it, not one opened since.
    if (formFor !== part || formIn !== folder) return;
    if (done?.ok) {
      close();
    } else {
      answer = done;
    }
  }

  // Each part's "Mark as printed…" is an action, so the palette lists it
  // (NF-20); the form's buttons are actions too.
  $effect.pre(() => {
    const ids = core.parts.map((part) => part.id);
    const removes = [
      ...ids.map((id) =>
        actions.register({
          id: `print.record.${id}`,
          label: () => 'prints.mark',
          title: () => 'prints.markOf',
          params: () => ({ part: id }),
          run: () => void start(id),
        }),
      ),
      actions.register({
        id: 'print.record.submit',
        label: () => 'prints.record',
        palette: false,
        enabled: () => open && !sending,
        run: () => void record(),
      }),
      actions.register({
        id: 'print.record.cancel',
        label: () => 'prints.cancel',
        palette: false,
        enabled: () => open,
        run: close,
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function made(print: PrintView): string {
    return print.printed_with ? targetLine(print.printed_with, t) : t('target.unreadable', { name: print.target });
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      close();
    }
  }
</script>

{#if core.parts.length > 0}
  <section class="prints" aria-labelledby="part-prints">
    <h3 id="part-prints">{t('prints.title')}</h3>
    {#if !shown}
      <p class="empty">{t('prints.pickPart')}</p>
    {:else}
      {#if shown.prints.length === 0}
        <p class="empty">{t('prints.none', { part: shown.id })}</p>
      {:else}
        <ul aria-label={t('prints.listOf', { part: shown.id })} bind:this={list}>
          {#each shown.prints as print (print.id)}
            <li
              data-print={print.id}
              data-result={print.result}
              class:outdated={print.outdated}
              tabindex="-1"
            >
              <p class="head">
                <span class="dot" aria-hidden="true"></span>
                <span class="result">{t(print.result === 'ok' ? 'prints.ok' : 'prints.failed')}</span>
                <span class="when">{writtenAt(print.at)}</span>
                {#if print.outdated}
                  <span class="mark" title={t('prints.outdatedTitle')}>{t('prints.outdated')}</span>
                {/if}
              </p>
              <p class="what">{t('prints.version', { version: print.version })} · {made(print)}</p>
              {#if print.note}<p class="note">{print.note}</p>{/if}
              {#each said(print) as line, i (i)}<p class="what">{line}</p>{/each}
              {#if print.asks}
                <FitReport part={shown.id} {print} />
              {:else if print.result === 'ok' && print.other_target && !print.outdated && !asked}
                <!-- The part is printed, but the next step cannot be done on this print (F-906). -->
                <p class="what">{t('fitReport.otherTarget', { part: shown.id })}</p>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      <FitCorrection part={shown} />
      {#if open}
        <!-- Escape closes the form from any field inside it. -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div class="form" role="group" aria-label={t('prints.formOf', { part: shown.id })} bind:this={form} {onkeydown}>
          <fieldset>
            <legend>{t('prints.result')}</legend>
            <label><input type="radio" name="print-result" value="ok" bind:group={result} /> {t('prints.ok')}</label>
            <label><input type="radio" name="print-result" value="failed" bind:group={result} /> {t('prints.failed')}</label>
          </fieldset>
          <p class="hint">{t('prints.formHint')}</p>
          <label class="field" for="print-note">{t('prints.note')} <span class="optional">{t('form.optional')}</span></label>
          <textarea id="print-note" rows="2" maxlength={NOTE_MAX} placeholder={t('prints.notePlaceholder')} bind:value={note}></textarea>
          {#if answer}<EditResultLine result={answer} />{/if}
          <div class="buttons">
            <ActionButton id="print.record.cancel" variant="text" tone="secondary" />
            <ActionButton id="print.record.submit" variant="text" tone="primary" />
          </div>
        </div>
      {:else}
        <div class="buttons start"><ActionButton id={`print.record.${shown.id}`} variant="text" tone="secondary" /></div>
      {/if}
    {/if}
  </section>
{/if}

<style>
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
    justify-content: flex-start;
    margin-bottom: 8px;
  }
</style>
