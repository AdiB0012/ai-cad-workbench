<script lang="ts">
  // A component drawn to scale from its spec or its form (F-402): from
  // above, and from the side with the mounting face as a dashed line, each
  // with its main sizes. A size typed into the wrong field shows at once.
  import { fromAbove, fromSide, ROW, sheet, type Dimension, type Drawn, type Placed } from '../lib/component-drawing';
  import { sizeNumber } from '../lib/component-text';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';

  const { spec, height }: { spec: Drawn; /** In pixels; the width is what the place leaves it. */ height: number } = $props();

  let room = $state(0);
  /** The sheet's width in pixels. It is drawn one to one, so the sizes read the same at any width. */
  const width = $derived(room > 0 ? room : 480);
  const views = $derived([fromAbove(spec), fromSide(spec)] as const);
  const drawn = $derived(sheet(views, width, height));
  const LABELS = ['components.drawing.above', 'components.drawing.side'] as const satisfies readonly MessageKey[];

  /** How long a line must be to take its number beside it; a shorter one has it next to its end. */
  const LONG = 34;
  const said = ({ mm, round }: Dimension) => `${round ? 'Ø' : ''}${sizeNumber(mm)}`;

  /** The line of a size on the sheet, from the view's edge outwards, with the two lines that lead to it. */
  function line({ view, x, y }: Placed, d: Dimension) {
    const { scale } = drawn;
    const { box } = view;
    const mid = { x: box.x + box.w / 2, y: box.y + box.h / 2 };
    const px = (mm: number) => x + (mm - mid.x) * scale;
    const py = (mm: number) => y - (mm - mid.y) * scale;
    const out = 8 + ROW * d.level + ROW / 2;
    if (d.at === 'above' || d.at === 'below') {
      const edge = d.at === 'above' ? py(box.y + box.h) : py(box.y);
      const at = d.at === 'above' ? edge - out : edge + out;
      return { flat: true, from: px(d.from), to: px(d.to), at, edge: edge + Math.sign(at - edge) * 3 };
    }
    const edge = d.at === 'right' ? px(box.x + box.w) : px(box.x);
    const at = d.at === 'right' ? edge + out : edge - out;
    return { flat: false, from: py(d.from), to: py(d.to), at, edge: edge + Math.sign(at - edge) * 3 };
  }
</script>

{#snippet dimension(placed: Placed, d: Dimension)}
  {@const l = line(placed, d)}
  {@const long = Math.abs(l.to - l.from) >= LONG}
  {@const mid = (l.from + l.to) / 2}
  <g class="size">
    {#if l.flat}
      <path d={`M${l.from} ${l.edge}V${l.at + Math.sign(l.at - l.edge) * 4}M${l.to} ${l.edge}V${l.at + Math.sign(l.at - l.edge) * 4}`} class="lead" />
      <path d={`M${l.from} ${l.at}H${l.to}`} marker-start="url(#component-arrow)" marker-end="url(#component-arrow)" />
      <text x={long ? mid : l.to + 6} y={l.at} text-anchor={long ? 'middle' : 'start'}>{said(d)}</text>
    {:else}
      <path d={`M${l.edge} ${l.from}H${l.at + Math.sign(l.at - l.edge) * 4}M${l.edge} ${l.to}H${l.at + Math.sign(l.at - l.edge) * 4}`} class="lead" />
      <path d={`M${l.at} ${l.from}V${l.to}`} marker-start="url(#component-arrow)" marker-end="url(#component-arrow)" />
      {#if long}
        <text x={l.at} y={mid} text-anchor="middle" transform={`rotate(-90 ${l.at} ${mid})`}>{said(d)}</text>
      {:else}
        <text x={l.at} y={Math.min(l.from, l.to) - 9} text-anchor="middle">{said(d)}</text>
      {/if}
    {/if}
  </g>
{/snippet}

<div class="drawing" bind:clientWidth={room}>
  <svg {width} {height} viewBox={`0 0 ${width} ${height}`}>
    <defs>
      <marker id="component-arrow" viewBox="0 0 8 6" refX="8" refY="3" markerWidth="8" markerHeight="6" orient="auto-start-reverse">
        <path d="M0 0 8 3 0 6z" class="arrow" />
      </marker>
    </defs>
    {#each drawn.placed as placed, i (i)}
      {@const { view, x, y, label } = placed}
      {@const { scale } = drawn}
      {@const { box } = view}
      <text class="name" x={label.x} y={label.y + 6}>{t(LABELS[i]!)}</text>
      <g role="img" aria-label={t(LABELS[i]!)}>
        <!-- In millimetres, with y running up. -->
        <g transform={`translate(${x} ${y}) scale(${scale} ${-scale}) translate(${-(box.x + box.w / 2)} ${-(box.y + box.h / 2)})`}>
          {#each view.shapes as shape, k (k)}
            {#if shape.kind === 'rect'}
              <rect class={shape.role} x={shape.x} y={shape.y} width={shape.w} height={shape.h} />
            {:else if shape.kind === 'polygon'}
              <polygon class={shape.role} points={shape.points.map((p) => p.join(',')).join(' ')} />
            {:else}
              <circle class={shape.role} cx={shape.x} cy={shape.y} r={shape.r} />
            {/if}
          {/each}
          {#if i === 1}<line class="face" x1={box.x - 8 / scale} x2={box.x + box.w + 8 / scale} y1="0" y2="0" />{/if}
        </g>
        {#each view.sizes as d, k (k)}{@render dimension(placed, d)}{/each}
      </g>
    {/each}
  </svg>
</div>

<style>
  .drawing {
    min-width: 0;
    overflow: hidden;
    border-radius: 8px;
    background: var(--well);
  }
  svg {
    display: block;
  }
  rect,
  circle,
  polygon,
  .face {
    vector-effect: non-scaling-stroke;
    stroke: var(--text);
    stroke-width: 1.25px;
    fill: none;
  }
  .body {
    fill: color-mix(in srgb, var(--muted) 22%, var(--well));
  }
  .flange {
    fill: color-mix(in srgb, var(--muted) 38%, var(--well));
  }
  .boss,
  .shaft {
    fill: color-mix(in srgb, var(--muted) 50%, var(--well));
  }
  /* Seen through, since the housing and the rod run inside. */
  .spring {
    fill: color-mix(in srgb, var(--muted) 18%, transparent);
    stroke-dasharray: 3 3;
  }
  .bore,
  .hole {
    fill: var(--well);
  }
  .hole,
  .face {
    stroke: var(--accent);
    stroke-width: 1.5px;
  }
  .face {
    stroke-dasharray: 6 4;
  }
  .size path {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1px;
  }
  .size .lead {
    opacity: 0.45;
  }
  .arrow {
    fill: var(--muted);
  }
  text {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    fill: var(--text);
    dominant-baseline: central;
    /* The line gives way to the number on it. */
    paint-order: stroke;
    stroke: var(--well);
    stroke-width: 6px;
  }
  .name {
    fill: var(--muted);
  }
</style>
