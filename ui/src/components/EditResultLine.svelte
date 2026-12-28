<script lang="ts">
  // What the core answered for an edit or its preview: the refusal, the
  // notes, the measurements that say what changed (Appendix A, 2.2), and
  // the other parts it alters or moves (F-118, F-119). Only a refusal is red: a note, such as a
  // hole sized by a default fit table, has the badge it has in the Checks
  // tab. The window words both, and the core's own words are the tooltip.
  // When not the input but the kernel or its process failed, it offers a
  // problem report (F-121); two sides that meet only along an edge are the
  // input's.
  // Text from the core is shown as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { movedParts } from '../lib/assembly';
  import { calledAt } from '../lib/moving';
  import { kernelBroke } from '../lib/failure';
  import { touchingFaces } from '../lib/fixes';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, pathName } from '../lib/names.svelte';
  import { refusalText } from '../lib/refusal';
  import { warningNotes } from '../lib/warnings';
  import ReportLink from './ReportLink.svelte';

  let {
    result,
    layout = false,
  }: {
    result: EditResult;
    /** Whether the change is one of the layout: it then says so when it moves nothing. */
    layout?: boolean;
  } = $props();

  const broken = $derived(result.error !== null && kernelBroke(result.error) && touchingFaces(result.error).length === 0);

  const core = getContext<CoreState>('core');
  const notes = $derived(result.error ? [] : warningNotes(result.warnings, core));

  const lines = $derived.by(() => {
    const out: string[] = [];
    if (result.error) return out;
    const m = result.measure;
    if (typeof m.volume_mm3 === 'number' && typeof m.volume_change_mm3 === 'number') {
      out.push(t('edit.volume', { volume: m.volume_mm3.toFixed(1), change: m.volume_change_mm3.toFixed(1) }));
    }
    // A parameter or a value of the layout can alter any part, also one that
    // names it nowhere and takes a side of an interface instead. A change of
    // the layout names them all, and a parameter's list of users the rest.
    const users = !layout && Array.isArray(m.used_by) ? m.used_by.map(String) : null;
    const reshaped = layout ? result.rebuilt : users ? result.rebuilt.filter((part) => !users.some((user) => user.startsWith(`${part}/`))) : [];
    if (users) {
      // The layout may use it alone: then a line below says what it does.
      if (users.length > 0) out.push(t('edit.usedBy', { features: users.map((user) => pathName(user)).join(', ') }));
      else if (result.moves.length + reshaped.length === 0) out.push(t('edit.unused'));
    }
    // A joint moves nothing by itself: it says what goes along once the part moves (F-111).
    const carries = Array.isArray(m.carries) ? m.carries.map(String) : null;
    if (carries && carries.length > 0) out.push(t('moving.carries', { places: carries.map((place) => calledAt(place, core.places)).join(', ') }));
    if (reshaped.length > 0) out.push(t('edit.reshapes', { parts: reshaped.map((part) => partName(part)).join(', ') }));
    if (result.moves.length > 0) {
      out.push(t('edit.moves', { parts: movedParts(result.moves) }));
    } else if (layout && !carries && reshaped.length === 0) {
      out.push(t('edit.movesNone'));
    }
    return out;
  });
</script>

{#if result.error || notes.length > 0 || lines.length > 0}
  <ul class="result" role="status">
    {#if result.error}<li class="bad" title={result.error.message}>{refusalText(result.error)}</li>{/if}
    {#each notes as note, i (i)}
      <li class="told" title={note.said || undefined}>
        <span class={['badge', note.tone]} aria-hidden="true"></span>
        <span><strong>{note.label}.</strong> {note.text}</span>
      </li>
    {/each}
    {#each lines as line, i (i)}
      <li>{line}</li>
    {/each}
  </ul>
{/if}
{#if broken}<ReportLink />{/if}

<style>
  .result {
    list-style: none;
    margin: 2px 0 0;
    padding: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--bad);
  }
  .told {
    display: flex;
    gap: 6px;
    margin: 2px 0;
  }
  .told strong {
    font-weight: 600;
  }
  /* The badges of the Checks tab. */
  .badge {
    flex: none;
    box-sizing: border-box;
    width: 8px;
    height: 8px;
    margin-top: 4px;
    border-radius: 50%;
    border: 1.5px solid var(--muted);
  }
  .badge.warn {
    border-color: transparent;
    background: var(--warn);
  }
</style>
