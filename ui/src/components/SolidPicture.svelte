<script lang="ts">
  // A small isometric drawing (`lib/isometric.ts`): how a joint goes
  // together (F-507), or how a piece of the fit coupon is tried (F-501).
  // Piece `a` shows in the accent colour, piece `b` in the model's. `texts`
  // are laid on it, such as the numbers on the coupon.
  import type { Picture } from '../lib/isometric';

  let { picture, texts = [] }: { picture: Picture; texts?: { text: string; transform: string }[] } =
    $props();
</script>

<svg viewBox={picture.viewBox} aria-hidden="true">
  {#each picture.shapes as { role, d, light }, i (i)}
    {#if light === null}
      <path class="line {role}" {d} />
    {:else}
      <path class="face {role}" style:--light={`${Math.round(light * 100)}%`} {d} />
    {/if}
  {/each}
  {#each texts as { text, transform } (transform)}
    <text {transform}>{text}</text>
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
  .face.open {
    fill: var(--card);
    stroke: var(--card);
  }
  .line.arrow {
    stroke: var(--accent);
    stroke-width: 1.4;
  }
  text {
    font-size: 6.5px;
    font-weight: 700;
    text-anchor: middle;
    fill: color-mix(in srgb, var(--model) 30%, black);
  }
</style>
