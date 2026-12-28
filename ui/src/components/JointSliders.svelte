<script lang="ts">
  // The sliders of one moving joint (F-111): each one moves the parts in the
  // view and nothing in the project, so there is no undo step for it. A slider
  // stops at round values and at both ends of what the joint can do, and it
  // stands where the core says the joint is.
  import { getContext } from 'svelte';
  import type { JointView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { knobsOf, positionOf, positionText, stopAt } from '../lib/moving';
  import type { View } from '../lib/view.svelte';

  let { joint }: { joint: JointView } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const knobs = $derived(knobsOf(joint));
  const position = $derived(positionOf(core, joint));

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
      aria-label={knob.name ? t('moving.moveBy', { joint: joint.joint, way: t(`moving.${knob.name}`) }) : t('moving.move', { joint: joint.joint })}
      aria-valuetext={text}
      oninput={(event) => move(i, knob.stops[Number(event.currentTarget.value)] ?? 0)}
    />
    <span class="at num">{text}</span>
  </label>
{/each}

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
  }
</style>
