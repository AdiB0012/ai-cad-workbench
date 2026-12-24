<script lang="ts">
  // A component drawn to scale from its form (F-402): from above, and from
  // the side with the mounting face as a dashed line. A size typed into
  // the wrong field shows at once.
  import type { ComponentDraft } from '../lib/core';
  import { fromAbove, fromSide, type Projection } from '../lib/component-drawing';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';

  const { spec }: { spec: ComponentDraft } = $props();

  const above = $derived(fromAbove(spec));
  const side = $derived(fromSide(spec));
  /** Both views at one scale: the span of the larger one, with a margin. */
  const span = $derived(Math.max(above.box.w, above.box.h, side.box.w, side.box.h) * 1.12 || 1);

  /** The view's middle in the middle of a square of `span`, with y running down as SVG wants it. */
  const frame = ({ box }: Projection) =>
    `${box.x + box.w / 2 - span / 2} ${-(box.y + box.h / 2) - span / 2} ${span} ${span}`;
</script>

{#snippet view(projection: Projection, label: MessageKey, face: boolean)}
  <figure>
    <svg viewBox={frame(projection)} role="img" aria-label={t(label)}>
      {#each projection.shapes as shape, i (i)}
        {#if shape.kind === 'rect'}
          <rect class={shape.role} x={shape.x} y={-shape.y - shape.h} width={shape.w} height={shape.h} />
        {:else}
          <circle class={shape.role} cx={shape.x} cy={-shape.y} r={shape.r} />
        {/if}
      {/each}
      {#if face}
        <line class="face" x1={-span} x2={span} y1="0" y2="0" stroke-dasharray={`${span / 40} ${span / 60}`} />
      {/if}
    </svg>
    <figcaption>{t(label)}</figcaption>
  </figure>
{/snippet}

<div class="drawing">
  {@render view(above, 'components.drawing.above', false)}
  {@render view(side, 'components.drawing.side', true)}
</div>

<style>
  .drawing {
    display: flex;
    gap: 12px;
  }
  figure {
    margin: 0;
    flex: 1;
    min-width: 0;
  }
  svg {
    display: block;
    width: 100%;
    max-height: 190px;
    border-radius: 8px;
    background: var(--sunken);
  }
  figcaption {
    margin-top: 4px;
    font-size: 11px;
    color: var(--muted);
    text-align: center;
  }
  rect,
  circle,
  line {
    vector-effect: non-scaling-stroke;
    stroke: var(--text);
    stroke-width: 1px;
    fill: none;
  }
  .body {
    fill: color-mix(in srgb, var(--muted) 22%, transparent);
  }
  .flange {
    fill: color-mix(in srgb, var(--muted) 38%, transparent);
  }
  .boss,
  .shaft {
    fill: color-mix(in srgb, var(--muted) 50%, transparent);
  }
  .bore,
  .hole {
    fill: var(--panel);
  }
  .hole {
    stroke: var(--accent);
    stroke-width: 1.5px;
  }
  .face {
    stroke: var(--accent);
  }
</style>
