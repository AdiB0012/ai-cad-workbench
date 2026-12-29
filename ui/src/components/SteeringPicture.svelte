<script lang="ts">
  // A steering at full lock, seen from above (F-412): the whole turn, with
  // the axes of the wheels out to the point they turn about, and the front
  // axle by itself, where the arms and rods are large enough to see. The
  // core gives the angles and the points; the wheels are drawn without a
  // size of their own.
  import type { SteeringMeasure } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { positionText } from '../lib/moving';
  import { drawingOf, pictureText, spots, type Drawing } from '../lib/steering';

  let { measure }: { measure: SteeringMeasure } = $props();

  /** The panel is about as wide at its narrowest; a wider one draws the same larger. */
  const WIDTH = 200;
  const turn = $derived(drawingOf(measure.top_view, true, WIDTH));
  const axle = $derived(drawingOf(measure.top_view, false, WIDTH));
</script>

{#snippet frame({ wheels, pin }: Drawing)}
  <polyline class="bar" points={spots(wheels.map(({ kingpin }) => kingpin))} />
  {#each wheels as { corners, hub, kingpin, arm, rod }, i (i)}
    <polygon class="tyre turned" points={spots(corners)} />
    <polyline class="bar" points={spots([kingpin, hub])} />
    <polyline class="arm" points={spots([kingpin, arm])} />
    <polyline class="rod" points={spots([arm, rod])} />
  {/each}
  {#if pin}
    <polyline class="arm" points={spots([wheels[0]!.rod, pin, wheels[1]!.rod])} />
    <circle class="pin" cx={pin[0]} cy={pin[1]} r="2.2" />
  {:else}
    <polyline class="arm" points={spots(wheels.map(({ rod }) => rod))} />
  {/if}
  {#each wheels.flatMap(({ kingpin, arm, rod }) => [kingpin, arm, rod]) as [x, y], i (i)}
    <circle class="hinge" cx={x} cy={y} r="1.8" />
  {/each}
{/snippet}

<figure data-steering-picture>
  <svg viewBox={`0 0 ${WIDTH} ${axle.height.toFixed(1)}`} role="img" aria-label={pictureText(measure)}>
    {@render frame(axle)}
    {#each axle.wheels as { text }, i (i)}
      <text x={text[0]} y={text[1]}>{positionText(i === 0 ? measure.lock_deg : measure.outer_deg, '°')}</text>
    {/each}
  </svg>
  <svg viewBox={`0 0 ${WIDTH} ${turn.height.toFixed(1)}`} aria-hidden="true" data-turn>
    {#each turn.rears as corners, i (i)}<polygon class="tyre" points={spots(corners)} />{/each}
    <polyline class="bar" points={spots(turn.wheels.map(({ kingpin }) => kingpin))} />
    <polyline class="bar" points={spots([turn.front, turn.rear])} />
    {#each turn.wheels as { corners, kingpin }, i (i)}
      <polyline class="axis" points={spots([kingpin, turn.about[i] ?? turn.about[0]!])} />
      <polygon class="tyre turned" points={spots(corners)} />
    {/each}
    <polyline class="axis" points={spots([turn.rear, turn.about.at(-1)!])} />
    {#each turn.about as [x, y], i (i)}<circle class="centre" cx={x} cy={y} r="3" />{/each}
  </svg>
  <figcaption>
    {t('steering.caption')}
    {#if turn.outside}{t('steering.outside', { left: positionText(Math.round(measure.top_view.centre[1]), 'mm') })}{/if}
  </figcaption>
</figure>

<style>
  figure {
    margin: 4px 0 2px;
  }
  svg {
    display: block;
    width: 100%;
    height: auto;
    overflow: hidden;
  }
  .tyre {
    fill: var(--card);
    stroke: var(--muted);
    stroke-width: 1.2;
    stroke-linejoin: round;
  }
  .turned {
    stroke: var(--accent);
  }
  .bar,
  .arm,
  .rod {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.2;
  }
  .arm {
    stroke: var(--text);
    stroke-width: 2;
    stroke-linejoin: round;
  }
  .rod {
    stroke: var(--text);
  }
  .hinge,
  .pin {
    fill: var(--card);
    stroke: var(--text);
  }
  .axis {
    fill: none;
    stroke: var(--accent);
    stroke-dasharray: 4 3;
  }
  .centre {
    fill: var(--accent);
    stroke: var(--card);
    stroke-width: 1.5;
  }
  text {
    fill: var(--text);
    font-size: 11px;
    text-anchor: middle;
  }
  figcaption {
    margin-top: 4px;
    font-size: 11px;
    color: var(--muted);
  }
</style>
