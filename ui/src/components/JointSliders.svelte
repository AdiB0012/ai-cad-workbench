<script lang="ts">
  // The sliders of one moving joint, or of a shock (F-111): each one moves the parts in the
  // view and nothing in the project, so there is no undo step for it. A slider
  // stops at round values and at both ends of what the joint can do, and it
  // stands where the core says the joint is. A joint of a loop that the others
  // move has no slider, only its position. The button beside the slider moves
  // the joint back and forth (F-113).
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { knobsOf, positionOf, positionText, stopAt, stopWords, type Movable } from '../lib/moving';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { joint, called = joint.joint }: { joint: Movable; called?: string } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const follows = $derived(core.jointsMoved.follows?.includes(joint.joint) === true);
  const knobs = $derived(follows ? [] : knobsOf(joint));
  const position = $derived(positionOf(core, joint));
  /** Why this one, which was moved last, goes no further than another joint of its loop lets it. */
  const stop = $derived.by(() => {
    const { stopped } = core.jointsMoved;
    const last = view.moved.at(-1);
    if (!stopped || !last || !('joint' in last) || last.joint !== joint.joint) return null;
    return stopped !== 'reach' && stopped.joint.joint === joint.joint ? null : stopWords(stopped, core);
  });

  /** A change that waits for the user shows the parts where they stand. */
  const held = $derived(core.pendingChange !== null);

  function move(which: number, to: number): void {
    view.moveJoint(joint.joint, position.map((was, i) => (i === which ? to : was)));
  }

  const playId = $derived(`layout.play.${joint.joint}`);
  const plays = $derived(view.player.what === playId);
  /** How far the core got the last time it was asked for this joint. */
  function reached(): { asked: number; got: number } | null {
    const asked = core.jointsAsked.find((one) => 'joint' in one && one.joint === joint.joint);
    const got = core.jointsMoved.positions[joint.joint]?.[0];
    return asked && 'joint' in asked && got !== undefined ? { asked: asked.position[0]!, got } : null;
  }
  $effect.pre(() => {
    const [id, name, moves] = [playId, called, knobs.length > 0];
    if (!moves) return;
    const remove = actions.register({
      id,
      label: () => (view.player.what === id ? 'moving.pause' : 'moving.play'),
      params: () => ({ joint: name }),
      enabled: () => !held,
      why: () => 'moving.playHeld',
      pressed: () => view.player.what === id,
      run: () => {
        const { stops } = knobs[0]!;
        if (view.player.what === id) view.player.stop();
        else view.player.play(id, { lowest: stops[0]!, highest: stops.at(-1)!, free: joint.range?.free === true, at: position[0]!, go: (to) => move(0, to), reached });
      },
    });
    return () => {
      remove();
      if (untrack(() => view.player.what) === id) view.player.stop();
    };
  });
  // A change that waits shows the parts where they stand.
  $effect(() => {
    if (held && plays) view.player.stop();
  });
</script>

{#each knobs as knob, i (knob.name)}
  {@const text = positionText(position[i] ?? 0, knob.unit)}
  <label class="knob">
    {#if knob.name}<span class="name">{t(`moving.${knob.name}`)}</span>{/if}
    <input
      type="range"
      min="0"
      max={knob.stops.length - 1}
      step="1"
      value={stopAt(knob, position[i] ?? 0)}
      disabled={held}
      aria-label={knob.name ? t('moving.moveBy', { joint: called, way: t(`moving.${knob.name}`) }) : t('moving.move', { joint: called })}
      aria-valuetext={text}
      oninput={(event) => move(i, knob.stops[Number(event.currentTarget.value)] ?? 0)}
    />
    <span class="at num">{text}</span>
    {#if i === 0}<ActionButton id={playId}><Icon name={plays ? 'stop' : 'play'} size={12} /></ActionButton>{/if}
  </label>
{/each}
{#if follows}<p>{t('moving.follows', { at: positionText(position[0] ?? 0, joint.kind === 'slider' ? 'mm' : '°') })}</p>{/if}
{#if stop}<p role="status">{t('moving.stops', { why: stop })}</p>{/if}

<style>
  .knob {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 24px;
    font-size: 12px;
  }
  .name {
    flex: 0 0 44px;
    color: var(--muted);
  }
  input {
    flex: 1;
    min-width: 0;
    accent-color: var(--accent);
  }
  .at {
    flex: 0 0 62px;
    text-align: right;
    white-space: nowrap;
  }
  .knob :global(.ib) {
    width: 24px;
    height: 24px;
  }
  p {
    margin: 0 0 4px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
