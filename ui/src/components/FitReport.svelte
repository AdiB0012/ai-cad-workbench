<script lang="ts">
  // "Did it fit?" for one print (F-904, UI interaction 7): each hole, seat
  // and joint the print still shows, with Fits, Too tight and Too loose, and
  // the measured size if the user knows it. Every answer is one hand edit
  // with report_fit, so one undo step (F-107). No model may call that tool,
  // and the right-click menu offers none a model may not (AC-23), so the
  // form lives with the print. A click on a hole in the view finds its row
  // here, and the row's name shows the hole in the view. The core decides
  // what is confirmed and what a correction would be (AD-04).
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { showFaces } from '../lib/checks';
  import type { EditResult, FitRow, FitVerdict, PrintView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { quantityValue } from '../lib/edit/fields';
  import { dimension, featureOfFace, fitKind, mm } from '../lib/fits';
  import { t } from '../lib/i18n/index.svelte';
  import { featureName, partName } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { part, print }: { part: string; print: PrintView } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const VERDICTS: FitVerdict[] = ['fits', 'too_tight', 'too_loose'];

  /** The holes by kind and the joints not reported yet: what "Everything fits" speaks for. */
  const open = $derived(print.fits.filter((row) => row.sized && row.fit === null));
  /** Whether one click can report the rest: the open fits, or the whole part while nothing was said against it. */
  const canAll = $derived(
    print.whole ? !print.confirmed && !print.fits.some((row) => row.fit !== null && row.fit !== 'fits') : open.length > 0,
  );
  /** The feature whose face is selected in the view, when this print shows it. */
  const picked = $derived.by(() => {
    const last = core.selectedRefs.at(-1);
    if (!last || last.part !== part || !last.reference || !('face' in last.reference)) return null;
    const feature = featureOfFace(last.reference.face);
    return print.fits.some((row) => row.feature === feature) ? feature : null;
  });

  let sending = $state(false);
  /** The core's refusal of the last answer, and the row it was for (`null`: the whole part). */
  let refused = $state<{ feature: string | null; result: EditResult } | null>(null);
  /** The row whose measured size does not read as a number. */
  let unread = $state<string | null>(null);
  let list = $state<HTMLElement>();

  // A click on a hole in the view brings its row into sight. The focus
  // stays in the view, where the next click goes.
  $effect(() => {
    const feature = picked;
    if (feature === null) return;
    untrack(() => {
      const row = [...(list?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.feature === feature);
      row?.scrollIntoView({ block: 'nearest' });
    });
  });

  async function report(fits: { feature: string; fit: FitVerdict; measured_mm?: number }[], label: string): Promise<void> {
    if (sending) return;
    sending = true;
    const result = await core.edit('report_fit', { record: print.id, fits }, label);
    sending = false;
    refused = result && !result.ok ? { feature: fits.length === 1 ? (fits[0]?.feature ?? null) : null, result } : null;
  }

  function say(row: FitRow, fit: FitVerdict, measured: number | null = row.measured_mm): void {
    const label = t('fitReport.label', { feature: featureName(part, row.feature), part: partName(part), fit: t(`fitReport.${fit}`) });
    void report([{ feature: row.feature, fit, ...(measured === null ? {} : { measured_mm: measured }) }], label);
  }

  /** Sends a measured size once it is typed. Text that is no number stays, for the user to correct. */
  function measure(row: FitRow, input: HTMLInputElement): void {
    if (row.fit === null) return;
    const value = input.value.trim() === '' ? null : quantityValue(input.value);
    const wrong = value !== null && typeof value !== 'number';
    unread = wrong ? row.feature : null;
    if (!wrong && value !== row.measured_mm) say(row, row.fit, value);
  }

  function facesOf(feature: string): string[] {
    const bodies = core.meshes.find((m) => m.part === part)?.bodies ?? [];
    return [...new Set(bodies.flatMap((b) => b.faces.flat()))].filter((face) => featureOfFace(face) === feature);
  }

  // The print's own ids: when a new print takes over the form, it registers
  // before the old one is gone.
  $effect.pre(() => {
    const features = print.fits.map((row) => row.feature);
    const { id, whole } = print;
    const removes = [
      actions.register({
        id: `fit.all.${id}`,
        label: () => (whole ? 'fitReport.whole' : 'fitReport.all'),
        title: () => (whole ? 'fitReport.wholeTitle' : 'fitReport.allTitle'),
        params: () => ({ part: partName(part) }),
        enabled: () => !sending && canAll,
        run: () => void report(open.map((row) => ({ feature: row.feature, fit: 'fits' })), t('fitReport.labelAll', { part: partName(part) })),
      }),
      ...features.map((feature) =>
        actions.register({
          id: `fit.show.${id}.${feature}`,
          label: () => 'fitReport.name',
          title: () => 'fitReport.show',
          params: () => ({ feature: featureName(part, feature), part: partName(part) }),
          palette: false,
          run: () => void showFaces(core, view, part, facesOf(feature)),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if print.fits.length > 0 || print.whole}
  <div class="report" role="group" aria-label={t('fitReport.of', { part: partName(part) })}>
    <p class="title">
      <span>{t('fitReport.title')}</span>
      {#if print.confirmed}<span class="confirmed" role="status">{t('fitReport.confirmed')}</span>{/if}
    </p>
    {#if print.fits.length > 0}
      <ul bind:this={list}>
        {#each print.fits as row (row.feature)}
          <li data-feature={row.feature} data-fit={row.fit ?? 'open'} class:picked={picked === row.feature} aria-current={picked === row.feature}>
            <p class="what">
              <ActionButton id={`fit.show.${print.id}.${row.feature}`} variant="text" />
              <span class="kind">{fitKind(row.kind)}{row.size ? ` ${row.size}` : ''} · <span class="size">{t(dimension(row.kind))} {mm(row.drawn_mm)} mm</span></span>
            </p>
            <div class="answers" role="radiogroup" aria-label={t('fitReport.how', { feature: featureName(part, row.feature) })}>
              {#each VERDICTS as fit (fit)}
                <label class={[fit, row.fit === fit && 'on']}>
                  <input
                    type="radio"
                    name={`fit-${print.id}-${row.feature}`}
                    value={fit}
                    checked={row.fit === fit}
                    disabled={sending}
                    onchange={() => say(row, fit)}
                  />
                  {t(`fitReport.${fit}`)}
                </label>
              {/each}
            </div>
            {#if row.measurable && row.fit !== null && row.fit !== 'fits'}
              <label class="measured">
                {t('fitReport.measured')} <span class="optional">{t('form.optional')}</span>
                <input
                  type="text"
                  inputmode="decimal"
                  size="7"
                  aria-label={t('fitReport.measuredOf', { feature: featureName(part, row.feature) })}
                  aria-invalid={unread === row.feature}
                  value={row.measured_mm === null ? '' : mm(row.measured_mm)}
                  onchange={(e) => measure(row, e.currentTarget)}
                />
                mm
              </label>
            {/if}
            {#if refused?.feature === row.feature}<EditResultLine result={refused.result} />{/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if refused?.feature === null}<EditResultLine result={refused.result} />{/if}
    <!-- A test piece mostly shows one hole or joint: one word on it is all there is. -->
    {#if canAll && (print.test_piece === null || open.length > 1)}
      <div class="buttons"><ActionButton id={`fit.all.${print.id}`} variant="text" tone="secondary" /></div>
    {/if}
  </div>
{/if}

<style>
  .report {
    margin-top: 6px;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .title {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 6px;
    font-weight: 600;
  }
  .confirmed {
    padding: 0 6px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: var(--ok-soft);
    color: var(--ok);
  }
  ul {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  li {
    padding: 4px 6px;
    margin: 0 -6px;
    border-radius: 6px;
  }
  .picked {
    background: var(--accent-soft);
  }
  .what :global(.tb) {
    padding: 0;
    font-weight: 500;
    color: var(--text);
    text-align: left;
  }
  .what :global(.tb:hover:not(:disabled)) {
    background: none;
    text-decoration: underline;
  }
  .kind,
  .measured {
    color: var(--muted);
  }
  .size {
    white-space: nowrap;
  }
  .answers {
    display: flex;
    margin-top: 4px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    overflow: hidden;
  }
  .answers label {
    /* Holds the hidden radio, so its focus does not scroll the window to where it would lie. */
    position: relative;
    flex: 1;
    padding: 3px 4px;
    text-align: center;
    white-space: nowrap;
    cursor: pointer;
  }
  .answers label + label {
    border-left: 1px solid var(--input-border);
  }
  .answers label:hover {
    background: var(--hover);
  }
  .answers .on.fits {
    background: var(--ok-soft);
    color: var(--ok);
    font-weight: 600;
  }
  .answers .on.too_tight,
  .answers .on.too_loose {
    background: var(--warn-soft);
    color: var(--warn);
    font-weight: 600;
  }
  /* The radio stays for the keyboard and a screen reader; its label is the button. */
  .answers input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .answers label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .measured {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-top: 4px;
  }
  .measured input {
    flex: 1;
    min-width: 0;
    font: inherit;
    padding: 2px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .measured input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .optional {
    font-size: 11px;
  }
  .buttons {
    margin-top: 8px;
  }
</style>
