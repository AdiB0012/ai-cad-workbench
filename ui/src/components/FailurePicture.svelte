<script lang="ts">
  // A small drawing of what can go wrong with a print (F-907): the plate, the
  // part, and in red what is wrong. The text beside it says the same.
  import type { WentWrong } from '../lib/core';

  let { cause }: { cause: WentWrong } = $props();
</script>

<svg viewBox="0 0 48 34" aria-hidden="true">
  {#if cause !== 'does_not_fit' && cause !== 'broke_elsewhere'}<path class="plate" d="M3 30.5h42" />{/if}
  {#if cause === 'came_off'}
    <path class="part" d="M19 7.5 34.6 11.7 30.9 25.6 15.3 21.4z" />
    <path class="wrong" d="M9 26.5h8M7 23h5M31 28h7" />
  {:else if cause === 'corner_lifted'}
    <path class="part" d="M7 30V17h34v7.5C35 25 30 30 23 30z" />
    <path class="wrong" d="M41 24.5C35 25 30 30 23 30M41 30v-3" />
  {:else if cause === 'sagged'}
    <path class="part" d="M8 30V8h32v6.5c-3 4.5-5 1-8 4s-6-2-9-1-4.5-2.5-6-3V30z" />
    <path class="wrong" d="M40 14.5c-3 4.5-5 1-8 4s-6-2-9-1-4.5-2.5-6-3" />
  {:else if cause === 'strings'}
    <path class="part" d="M8 30V7h8v23zM32 30V7h8v23z" />
    <path class="wrong thin" d="M16 10c5 3 11 1 16 1M16 15c4 1 10 4 16 1M16 20c6-1 9 3 16 2M16 25c5 2 11-1 16 1" />
  {:else if cause === 'broke_along_layer'}
    <path class="part" d="M16 30V19h16v11zM19 16V5h16v11z" />
    <path class="layer" d="M16 22.5h16M16 26h16M19 8.5h16M19 12h16" />
    <path class="wrong" d="M16 19h16M19 16h16" />
  {:else if cause === 'broke_elsewhere'}
    <path class="part" d="M4 13h17l3 4-4 3 3 4H4zM45 11 27 13l3 4-4 3 3 4 17-3z" />
    <path class="wrong" d="M21 13l3 4-4 3 3 4M27 13l3 4-4 3 3 4" />
  {:else}
    <path class="part" d="M6 18h11v7h14v-7h11v13H6z" />
    <path class="part" d="M14.5 3h19v10h-19z" />
    <path class="wrong" d="M17 18v-3.5M31 18v-3.5M14.5 13h19" />
  {/if}
</svg>

<style>
  svg {
    width: 48px;
    height: 34px;
    fill: none;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .plate {
    stroke: var(--muted);
    stroke-width: 1.5;
  }
  .part {
    fill: var(--accent-soft);
    stroke: var(--text);
    stroke-width: 1;
  }
  .layer {
    stroke: var(--muted);
    stroke-width: 0.6;
  }
  .wrong {
    stroke: var(--bad);
    stroke-width: 1.8;
  }
  .thin {
    stroke-width: 0.9;
  }
</style>
