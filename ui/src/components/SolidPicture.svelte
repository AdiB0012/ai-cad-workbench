<script lang="ts">
  // A small isometric drawing (`lib/isometric.ts`): how a joint goes
  // together (F-507), how a piece of the fit coupon is tried (F-501), or
  // what a tool of a tool bar does.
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
  .bed {
    --solid: color-mix(in srgb, var(--model) 38%, white);
  }
  .clash {
    --solid: color-mix(in srgb, var(--bad) 82%, white);
  }
  .ghost {
    --solid: color-mix(in srgb, var(--model) 78%, white);
  }
  .mild {
    --solid: color-mix(in srgb, var(--overhang-2) 80%, white);
  }
  .steep {
    --solid: color-mix(in srgb, var(--overhang-5) 90%, white);
  }
  .paper {
    --solid: white;
  }
  .done {
    --solid: color-mix(in srgb, var(--ok) 88%, black);
  }
  .ink {
    --solid: color-mix(in srgb, var(--model) 20%, black);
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
  .face.ghost {
    fill-opacity: 0.3;
    stroke-opacity: 0;
  }
  .line.ghost {
    stroke: color-mix(in srgb, var(--model) 60%, var(--text));
  }
  .line.arrow {
    stroke: var(--accent);
    stroke-width: 1.4;
  }
  .line.guide {
    stroke: var(--accent);
    stroke-width: 0.9;
    stroke-dasharray: 2.4 2;
  }
  .line.tick {
    stroke: white;
    stroke-width: 1.8;
  }
  .line.ink {
    stroke: var(--solid);
    stroke-width: 1;
  }
  text {
    font-size: 6.5px;
    font-weight: 700;
    text-anchor: middle;
    fill: color-mix(in srgb, var(--model) 30%, black);
  }
</style>
