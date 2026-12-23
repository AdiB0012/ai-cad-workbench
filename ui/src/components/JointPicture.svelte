<script lang="ts">
  // How a kind of joint goes together, in the picker (F-507): piece `a` in
  // the accent colour, piece `b` in the model's.
  import type { JointKind } from '../lib/core';
  import { jointPicture } from '../lib/joints/pictures';

  let { kind }: { kind: JointKind } = $props();

  const picture = $derived(jointPicture(kind));
</script>

<svg viewBox={picture.viewBox} aria-hidden="true">
  {#each picture.shapes as { role, d, light }, i (i)}
    {#if light === null}
      <path class="line {role}" {d} />
    {:else}
      <path class="face {role}" style:--light={`${Math.round(light * 100)}%`} {d} />
    {/if}
  {/each}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .a {
    --solid: color-mix(in srgb, var(--accent-fill) 62%, white);
  }
  .b {
    --solid: color-mix(in srgb, var(--model) 78%, white);
  }
  .key {
    --solid: color-mix(in srgb, var(--warn) 72%, white);
  }
  .metal {
    --solid: color-mix(in srgb, var(--standard-part) 85%, white);
  }
  .face {
    fill: color-mix(in srgb, var(--solid) var(--light), black);
    /* Hides the hairline between the strips of a round face. */
    stroke: color-mix(in srgb, var(--solid) var(--light), black);
    stroke-width: 0.25;
    stroke-linejoin: round;
  }
  .line {
    fill: none;
    stroke: color-mix(in srgb, var(--solid) 45%, black);
    stroke-width: 0.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
