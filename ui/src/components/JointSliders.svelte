<script lang="ts">
  // The sliders of one moving joint, or of a shock (F-111): each one moves the parts in the
  // view and nothing in the project, so there is no undo step for it. A slider
  // stops at round values and at both ends of what the joint can do, and it
  // stands where the core says the joint is. A joint of a loop that the others
  // move has no slider, only its position.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { knobsOf, positionOf, positionText, stopAt, stopWords, type Movable } from '../lib/moving';
  import type { View } from '../lib/view.svelte';

  let { joint, called = joint.joint }: { joint: Movable; called?: string } = $props();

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
  p {
    margin: 0 0 4px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
