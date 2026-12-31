<script lang="ts">
  // The build plate Print prep shows, at the foot of the view as the mockup
  // draws it (F-511): its name, how many pieces lie on it, what it takes to
  // print as the slicer works it out (F-510), and what to do with it. Below
  // that, the piece the user picked: its place in numbers, and the plate it
  // lies on. For a part that shows alone it says how many are needed, and
  // puts it on a plate. The core says what is in a piece's way; the window
  // only words it. "Print plate…" opens the print dialog (F-807): the app
  // starts no print by itself (F-810).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { openPlateText } from '../lib/plate-actions';
  import { leftOver, piecesOf, pickedPiece, pieceCount, pieceName, plateBareNote, plateNotes, platesBeside, plateSlicing, plateSupportNote, slicerMoveNote } from '../lib/plates';
  import { partOnPlate, plateShown } from '../lib/print-prep';
  import { reasonText } from '../lib/refusal';
  import { mayWork, plateFacts, sliceState, sliceTitle, supportSettings, supportTitle, whyNotSliced } from '../lib/slicing';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import PlacePiece from './PlacePiece.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const plate = $derived(plateShown(core, view));
  const piece = $derived(pickedPiece(core, view, plate));
  const notes = $derived(plate ? plateNotes(plate, core) : []);
  const supports = $derived(plate ? plateSupportNote(plate) : null);
  /** Where the slicer moves what lies here (F-509). */
  const moves = $derived(plate ? slicerMoveNote(plate, core) : null);
  const row = $derived(plate ? plateSlicing(core, plate.number) : null);
  const bare = $derived(plate ? plateBareNote(core, plate, row?.sliced ?? null) : null);
  const beside = $derived(plate && piece ? platesBeside(core, plate) : []);

  /** What the core said of the last change, while the model is still as that left it. */
  const answer = $derived(view.plateAnswer?.revision === core.project?.revision ? (view.plateAnswer?.result ?? null) : null);
  const left = $derived(answer ? leftOver(answer.measure) : null);

  /** A part that shows alone and could lie on a plate. */
  const alone = $derived.by(() => {
    if (plate || core.pendingChange !== null) return null;
    const part = partOnPlate(core, view);
    const pieces = part && piecesOf(core, part.id);
    return part && pieces && core.plates.some((on) => on.part === part.id && on.pose !== null) ? { part, pieces } : null;
  });
</script>

{#snippet said()}
  {#if answer?.error}<p class="note bad" role="alert" title={answer.error.message}>{reasonText(answer.error)}</p>{/if}
  {#if left}<p class="note warn" role="status">{left}</p>{/if}
{/snippet}

{#if plate}
  {@const number = plate.number}
  <section class="plate-bar" aria-label={t('plates.name', { plate: number })} data-build-plate={number}>
    <div class="line">
      <p class="facts">
        <strong>{t('plates.name', { plate: number })}</strong>
        <span>{pieceCount(plate.pieces.length)}</span>
        {#if row?.sliced}
          <span class="sliced" title={sliceTitle(row.sliced)}>{plateFacts(row.sliced, plate.target.material.name)}</span>
        {/if}
        {#if plate.prepared}<span class="saved" title={t('plates.savedTitle')}><Icon name="check" size={12} />{t('plates.saved')}</span>{/if}
      </p>
      <div class="acts">
        <ActionButton id={`plate.export.${number}`} variant="text" tone="secondary" />
        <ActionButton id={`plate.open.${number}`} variant="text" tone="secondary">{openPlateText(core)}</ActionButton>
        <ActionButton id={`plate.record.${number}`} variant="text" tone="secondary" />
        <ActionButton id={`plate.print.${number}`} variant="text" tone="secondary" />
        <ActionButton id={`plate.lock.${number}`} variant="text"><Icon name={plate.locked ? 'lock' : 'unlock'} size={13} />{t(plate.locked ? 'plates.unlock' : 'plates.lock')}</ActionButton>
      </div>
    </div>
    {#if row && sliceState(row) === 'waiting'}
      <p class="note">{t('slicing.waiting')}</p>
    {:else if row?.not_sliced}
      <p class="note" title={row.not_sliced.detail}>{whyNotSliced(row.not_sliced, 'plate')}{#if mayWork(row.not_sliced)}<ActionButton id="slicing.again" variant="text" />{/if}</p>
    {/if}
    {#if supports}<p class="note" title={supportTitle(supports.how)}>{supports.text} {supportSettings(core.slicer)}</p>{/if}
    {#if bare}<p class="note warn" data-bare>{bare}</p>{/if}
    {#each notes as { text, stops } (text)}<p class={['note', stops ? 'bad' : 'warn']} data-plate-note={stops ? 'stops' : 'warns'}>{text}</p>{/each}
    {#if moves}<p class={['note', moves.blocks && 'warn']} data-slicer-moves={moves.blocks ? 'blocks' : 'clear'} title={t('plates.slicerMovesHow')}>{moves.text}</p>{/if}
    {#if plate.printable === false}<div class="acts"><ActionButton id="prep.plate" variant="text" tone="secondary">{t('plates.again')}</ActionButton></div>{/if}
    {@render said()}
    {#if piece}
      <div class="line piece" role="group" aria-label={pieceName(piece, core)} data-piece={`${piece.part} ${piece.copy}`}>
        <strong>{pieceName(piece, core)}</strong>
        {#if plate.locked}
          <span>{t('plates.whyLocked')}</span>
        {:else}
          {#key `${number} ${piece.part} ${piece.copy}`}<PlacePiece plate={number} {piece} />{/key}
          <ActionButton id="piece.turn" variant="text" />
          <ActionButton id="piece.more" variant="text" />
          <ActionButton id="piece.off" variant="text" />
          <span class="to" role="group" aria-label={t('plates.moveTo')}>
            <span>{t('plates.moveTo')}</span>
            {#each beside as other (other.number)}<ActionButton id={`piece.to.${other.number}`} variant="text">{t('plates.name', { plate: other.number })}</ActionButton>{/each}
            <ActionButton id="piece.new" variant="text" />
          </span>
        {/if}
      </div>
    {:else if !plate.locked}
      <p class="note">{t('plates.dragHint')}</p>
    {/if}
  </section>
{:else if alone}
  {@const { needed, printed } = alone.pieces}
  <section class="plate-bar" aria-label={t('plates.barAlone', { part: partName(alone.part.id) })}>
    <div class="line">
      <p class="facts">
        <strong>{partName(alone.part.id)}</strong>
        {#if needed > 1}<span>{t('plates.needed', { needed })}</span>{/if}
        {#if printed > 0 && needed > 1}<span>{t('plates.printedOf', { printed, needed })}</span>{/if}
      </p>
      <div class="acts"><ActionButton id="prep.put" variant="text" tone="secondary" /></div>
    </div>
    {@render said()}
  </section>
{/if}

<style>
  .plate-bar {
    pointer-events: auto;
    box-sizing: border-box;
    max-width: 100%;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  p {
    margin: 0;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
  }
  .facts {
    flex: 1 1 auto;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 10px;
    font-variant-numeric: tabular-nums;
  }
  strong {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .saved {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--ok);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .plate-bar :global(.tb) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 24px;
    padding: 1px 8px;
    font-size: 12px;
    white-space: nowrap;
  }
  .piece {
    padding-top: 5px;
    border-top: 1px solid var(--card-line);
    gap: 4px 8px;
  }
  .to {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 2px;
    color: var(--muted);
  }
  .note {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note.bad {
    color: var(--bad);
  }
  .note.warn {
    color: var(--warn);
  }
</style>
