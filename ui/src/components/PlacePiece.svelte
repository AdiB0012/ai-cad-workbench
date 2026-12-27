<script lang="ts">
  // Where a piece lies on its plate, in numbers (F-511): the middle of its
  // box from the plate's front-left corner, as a slicer gives it. It is the
  // keyboard's way to what a drag does. Enter or leaving a field moves the
  // piece there, or to the nearest free place, which the field then shows.
  import { getContext } from 'svelte';
  import type { PieceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { movePiece } from '../lib/plate-actions';
  import { pieceName } from '../lib/plates';
  import { typedNumber } from '../lib/prices';
  import type { View } from '../lib/view.svelte';

  let { plate, piece }: { plate: number; piece: PieceView } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const AXES = ['x', 'y'] as const;
  /** What the user typed and has not sent, for each axis. */
  let typed = $state<[string | null, string | null]>([null, null]);
  let sending = false;

  const shown = (value: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: 1, useGrouping: false }).format(value);
  const text = (axis: number) => typed[axis] ?? shown(piece.at_mm[axis]!);
  const wrong = (axis: number) => typed[axis] !== null && !Number.isFinite(typedNumber(typed[axis]!) ?? Number.NaN);

  async function send(axis: number): Promise<void> {
    const written = typed[axis];
    // Enter also ends the typing, and must not ask twice.
    if (written == null || wrong(axis) || sending) return;
    const value = typedNumber(written)!;
    if (shown(value) !== shown(piece.at_mm[axis]!)) {
      sending = true;
      const at: [number, number] = [...piece.at_mm];
      at[axis] = value;
      await movePiece(core, view, plate, piece, at);
      sending = false;
    }
    if (typed[axis] === written) typed[axis] = null;
  }

  function onkeydown(event: KeyboardEvent, axis: number): void {
    if (event.key === 'Enter') void send(axis);
    else if (event.key === 'Escape' && typed[axis] !== null) {
      typed[axis] = null;
      event.stopPropagation();
    }
  }
</script>

<span class="at" role="group" aria-label={t('plates.position', { piece: pieceName(piece, core) })}>
  {#each AXES as axis, i (axis)}
    <label>
      {t(`plates.${axis}`)}
      <input
        type="text"
        inputmode="decimal"
        autocomplete="off"
        spellcheck="false"
        value={text(i)}
        aria-label={t('plates.along', { piece: pieceName(piece, core), axis: t(`plates.${axis}`) })}
        aria-invalid={wrong(i)}
        title={wrong(i) ? t('plates.positionWrong') : undefined}
        oninput={(event) => (typed[i] = event.currentTarget.value)}
        onchange={() => void send(i)}
        onkeydown={(event) => onkeydown(event, i)}
      />
    </label>
  {/each}
  <span>mm</span>
</span>

<style>
  .at,
  label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
  }
  input {
    width: 46px;
    padding: 2px 5px;
    font: inherit;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    text-align: right;
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
</style>
