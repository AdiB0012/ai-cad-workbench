<script lang="ts">
  // What a loop of joints adds to the Joints section (F-111): one part of it,
  // such as a wheel, is lifted or let down by a slider, and every other part
  // of the loop goes where its joints put it. The core says how far that goes
  // and which joint ends it. A loop whose parts do not meet is named here,
  // with what is missing.
  import { getContext, untrack } from 'svelte';
  import type { Asked, LiftTravel } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { t } from '../lib/i18n/index.svelte';
  import { calledAt, firstLifted, openWords, positionText, stopAt, stopsOf, travelWords, type Knob } from '../lib/moving';
  import type { View } from '../lib/view.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const lifts = $derived(core.jointsMoved.lifts ?? {});
  const places = $derived(Object.keys(lifts).sort());
  const open = $derived(core.jointsMoved.open ?? []);
  /** The part the user chose in the list or in the view, whichever came last. */
  let chosen = $state<string | null>(null);
  $effect(() => {
    if (view.pickedPlace !== null) chosen = view.pickedPlace;
  });
  const place = $derived(chosen !== null && places.includes(chosen) ? chosen : firstLifted(places, core.joints));

  /** How far the part goes, for the question it answers: a late answer for another part shows nowhere. */
  let travel = $state.raw<{ place: string; of: LiftTravel } | null>(null);
  const asking = new Coalescer<{ place: string; asked: Asked[] }>(async ({ place, asked }) => {
    const of = await core.liftTravel(place, asked);
    travel = of && { place, of };
  });
  /** What else the user looks at in another position, which can shorten the way. */
  const others = $derived(JSON.stringify(view.moved.filter((one) => !('place' in one) || one.place !== place)));
  $effect(() => {
    void core.joints;
    void core.places;
    if (place !== null) asking.push({ place, asked: JSON.parse(others) as Asked[] });
  });
  const far = $derived(travel !== null && travel.place === place ? travel.of : null);
  const knob = $derived<Knob | null>(far && far.highest - far.lowest >= 0.005 ? { name: null, unit: 'mm', stops: stopsOf(far.lowest, far.highest, 'mm') } : null);
  const up = $derived(place === null ? 0 : (lifts[place] ?? 0));
  /** A change that waits for the user shows the parts where they stand. */
  const held = $derived(core.pendingChange !== null);

  function move(stop: number): void {
    const to = untrack(() => knob?.stops[stop]);
    if (place !== null && to !== undefined) view.lift(place, to);
  }
</script>

{#each open as one (one.joint)}<p class="open" role="status">{openWords(one, core.places)}</p>{/each}
{#if place !== null}
  {@const text = positionText(up, 'mm')}
  <div class="lift" data-lift={place} title={t('moving.liftHint')}>
    <div class="line">
      <label for="lift-place">{t('moving.lift')}</label>
      <select id="lift-place" value={place} disabled={held} onchange={(event) => (chosen = event.currentTarget.value)}>
        {#each places as one (one)}<option value={one}>{calledAt(one, core.places)}</option>{/each}
      </select>
    </div>
    <div class="line">
      <input
        type="range"
        min="0"
        max={knob ? knob.stops.length - 1 : 0}
        step="1"
        value={knob ? stopAt(knob, up) : 0}
        disabled={held || knob === null}
        aria-label={t('moving.liftBy', { place: calledAt(place, core.places) })}
        aria-valuetext={text}
        oninput={(event) => move(Number(event.currentTarget.value))}
      />
      <span class="at num">{text}</span>
    </div>
    {#if far}
      {#each travelWords(far, core) as words (words)}<p>{words}</p>{/each}
    {/if}
  </div>
{/if}

<style>
  .lift {
    margin: 0 0 8px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--divider);
    font-size: 12px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }
  label {
    flex: 0 0 44px;
    color: var(--muted);
  }
  select,
  input {
    flex: 1;
    min-width: 0;
  }
  input {
    accent-color: var(--accent);
  }
  .at {
    flex: 0 0 62px;
    text-align: right;
    white-space: nowrap;
  }
  p {
    margin: 2px 0 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .open {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--bad);
  }
</style>
