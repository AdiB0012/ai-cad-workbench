<script lang="ts">
  // The form that records the print of a whole plate (F-511, F-903), below
  // the plate's name in Print prep's list. Each piece came out unless the
  // user says otherwise, so a good print is two clicks. What failed stays on
  // its plate for the next print. The pointer on a piece marks it in the
  // view, since four wheels have one name. Record sends `record_plate` as
  // one hand edit, so it is one undo step (F-107). No model may call it.
  import { getContext, tick, untrack } from 'svelte';
  import type { BuildPlateView, PieceId } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { hasFailed, noteCameOut } from '../lib/plate-actions';
  import { pieceKey, pieceName } from '../lib/plates';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { plate }: { plate: BuildPlateView } = $props();

  /** The longest note `record_plate` takes (Appendix A, 2.16). */
  const NOTE_MAX = 300;

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const form = $derived(view.platePrint);
  let fields = $state<HTMLElement>();

  $effect(() => {
    if (!fields || !form?.opened) return;
    const now = form;
    const at = fields;
    untrack(() => (now.opened = false));
    void tick().then(() => {
      at.scrollIntoView({ block: 'nearest' });
      at.querySelector<HTMLInputElement>('input')?.focus();
    });
  });
  $effect(() => () => (view.pointed = null));

  const point = (piece: PieceId | null) => () => (view.pointed = piece);

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      view.platePrint = null;
    }
  }
</script>

{#if form}
  <!-- Escape closes the form from any field inside it. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="form" role="group" aria-label={t('plates.formOf', { plate: plate.number })} bind:this={fields} {onkeydown}>
    <!-- Not a fieldset: WebKitGTK counts the height of its legend twice until something in it changes. -->
    <div class="came" role="group" aria-labelledby="plate-came" onpointerleave={point(null)}>
      <p id="plate-came">{t('plates.came')}</p>
      {#each plate.pieces as piece (pieceKey(piece))}
        <label onpointerenter={point(piece)}>
          <input
            type="checkbox"
            checked={!hasFailed(view, piece)}
            onfocus={point(piece)}
            onblur={point(null)}
            onchange={(event) => noteCameOut(view, piece, event.currentTarget.checked)}
          />
          {pieceName(piece, core)}
        </label>
      {/each}
    </div>
    <p class="hint">{t('plates.cameHint')}</p>
    <label class="field" for="plate-note">{t('prints.note')} <span class="optional">{t('form.optional')}</span></label>
    <textarea id="plate-note" rows="2" maxlength={NOTE_MAX} placeholder={t('prints.notePlaceholder')} bind:value={form.note}></textarea>
    {#if form.answer}<EditResultLine result={form.answer} />{/if}
    <div class="buttons">
      <ActionButton id="plate.record.cancel" variant="text" tone="secondary" />
      <ActionButton id="plate.record.submit" variant="text" tone="primary" />
    </div>
  </div>
{/if}

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 4px 0 6px;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
    font-size: 12px;
  }
  .came {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .came p {
    margin: 0 0 2px;
    font-weight: 500;
  }
  .came label {
    display: flex;
    align-items: baseline;
    gap: 6px;
    overflow-wrap: anywhere;
  }
  .came input {
    flex: none;
    margin: 0;
    accent-color: var(--accent);
  }
  .hint,
  .field {
    margin: 0;
    color: var(--muted);
  }
  .optional {
    font-size: 11px;
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    padding: 5px 7px;
    font: inherit;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
    resize: vertical;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
</style>
