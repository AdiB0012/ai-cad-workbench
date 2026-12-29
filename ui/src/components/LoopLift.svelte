<script lang="ts">
  // What a loop of joints adds to the Joints section (F-111): one part of it,
  // such as a wheel, is lifted or let down by a slider, and every other part
  // of the loop goes where its joints put it. The core says how far that goes
  // and which joint ends it. The button beside the slider moves it up and down
  // by itself (F-113). Below it stand the angles of the wheel that goes along
  // (F-412), and of a picked one that no loop lifts. A loop whose parts do not meet is named here,
  // with what is missing.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Asked, LiftTravel } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { t } from '../lib/i18n/index.svelte';
  import { calledAt, firstLifted, openWords, positionText, stopAt, stopsOf, travelWords, type Knob } from '../lib/moving';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import WheelAngles from './WheelAngles.svelte';

  const actions = getContext<Actions>('actions');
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
  const wheels = $derived(Object.keys(core.jointsMoved.wheels ?? {}).sort());
  const picked = $derived(chosen !== null && wheels.includes(chosen) ? chosen : undefined);
  /** The wheel to show that no loop lifts: the one the user picked, or the first where nothing is lifted. */
  const alone = $derived(place === null ? (picked ?? wheels[0]) : picked !== undefined && !places.includes(picked) ? picked : undefined);
  /** A change that waits for the user shows the parts where they stand. */
  const held = $derived(core.pendingChange !== null);

  function move(stop: number): void {
    const to = untrack(() => knob?.stops[stop]);
    if (place !== null && to !== undefined) view.lift(place, to);
  }

  const PLAY = 'layout.playLift';
  const plays = $derived(view.player.what === PLAY);
  $effect.pre(() => {
    const lifted = place;
    if (lifted === null) return;
    const remove = actions.register({
      id: PLAY,
      label: () => (view.player.what === PLAY ? 'moving.pause' : 'moving.play'),
      params: () => ({ joint: calledAt(lifted, core.places) }),
      enabled: () => !held && knob !== null,
      why: () => (held ? 'moving.playHeld' : 'moving.playStuck'),
      pressed: () => view.player.what === PLAY,
      run: () => {
        if (!knob) return;
        // What ends the travel is known, so the core never falls short.
        const track = { lowest: knob.stops[0]!, highest: knob.stops.at(-1)!, free: false, at: up, reached: () => null };
        if (view.player.what === PLAY) view.player.stop();
        else view.player.play(PLAY, { ...track, go: (to) => view.lift(lifted, to) });
      },
    });
    return () => {
      remove();
      if (untrack(() => view.player.what) === PLAY) view.player.stop();
    };
  });
  // A change that waits shows the parts where they stand.
  $effect(() => {
    if (held && plays) view.player.stop();
  });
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
      <ActionButton id={PLAY}><Icon name={plays ? 'stop' : 'play'} size={12} /></ActionButton>
    </div>
    {#if far}
      {#each travelWords(far, core) as words (words)}<p>{words}</p>{/each}
      {#if far.wheel}<WheelAngles place={far.wheel.place} {up} way={far.wheel.at} />{/if}
    {/if}
  </div>
{/if}
{#if alone !== undefined}<div class="lift"><WheelAngles place={alone} /></div>{/if}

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
  .line :global(.ib) {
    width: 24px;
    height: 24px;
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
