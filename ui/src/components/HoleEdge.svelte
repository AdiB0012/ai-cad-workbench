<script lang="ts">
  // What flat triangles make of a round hole (F-702): its upper edge drawn
  // large and true to scale, with the round hole it stands for and the
  // largest pin that goes through, and the whole hole below with the place
  // the picture is from. The core works out the sides and the pin.
  import type { ScrewHole } from '../lib/core';
  import { EDGE, edgeOf, LARGER, mm, outline } from '../lib/resolution';
  import { t } from '../lib/i18n/index.svelte';

  let { hole, cut }: { hole: ScrewHole; cut: ScrewHole['cut'][number] } = $props();

  /** The small picture of the whole hole, below the large one. */
  const WHOLE = { x: 110, y: EDGE.height + 56, r: 36 };
  const HEIGHT = WHOLE.y + WHOLE.r + 8;

  const drawn = $derived(edgeOf(hole, cut));
  const says = $derived({ screw: hole.screw, hole: mm(hole.hole_d_mm), sides: cut.sides, admits: mm(cut.admits_mm) });
  /** How large the large picture's box is in the small one. */
  const frame = $derived.by(() => {
    const share = WHOLE.r / ((hole.hole_d_mm / 2) * LARGER * (96 / 25.4));
    return { width: Math.max(8, EDGE.width * share), height: Math.max(5, EDGE.height * share) };
  });
</script>

<figure data-testid="hole-edge">
  <svg viewBox="0 0 {EDGE.width} {HEIGHT}" width={EDGE.width} height={HEIGHT} role="img" aria-label={t('resolution.hole.picture', says)}>
    <defs>
      <clipPath id="hole-edge-box"><rect width={EDGE.width} height={EDGE.height} rx="6" /></clipPath>
    </defs>
    <path
      class="from"
      d="M0 {EDGE.height - 4}L{WHOLE.x - frame.width / 2} {WHOLE.y - WHOLE.r - frame.height / 2}M{EDGE.width} {EDGE.height - 4}L{WHOLE.x + frame.width / 2} {WHOLE.y - WHOLE.r - frame.height / 2}"
    />
    <g clip-path="url(#hole-edge-box)">
      <rect class="plastic" width={EDGE.width} height={EDGE.height} />
      <path class="hole" d={drawn.hole} />
      <path class="pin" d={drawn.pin} />
      <path class="round" d={drawn.round} />
      <path class="sides" d={drawn.sides} />
    </g>
    <polygon class="whole" points={outline(cut.sides, WHOLE.r, WHOLE.x, WHOLE.y)} />
    <circle class="pin" cx={WHOLE.x} cy={WHOLE.y} r={(WHOLE.r * cut.admits_mm) / hole.hole_d_mm} />
    <rect
      class="frame"
      x={WHOLE.x - frame.width / 2}
      y={WHOLE.y - WHOLE.r - frame.height / 2}
      width={frame.width}
      height={frame.height}
      rx="1.5"
    />
  </svg>
  <figcaption>
    {t('resolution.hole.cut', says)}
    <span class="admits">{t('resolution.hole.admits', says)}</span>
    <span class="how">{t('resolution.hole.larger', { times: LARGER })}</span>
  </figcaption>
</figure>

<style>
  figure {
    width: 220px;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  svg {
    max-width: 100%;
    height: auto;
  }
  .plastic {
    fill: var(--model);
  }
  .hole {
    fill: var(--sunken);
  }
  .sides {
    fill: none;
    stroke: var(--text);
    stroke-width: 1.5;
    stroke-linejoin: round;
  }
  .round {
    fill: none;
    stroke: var(--text);
    stroke-width: 1;
    stroke-dasharray: 4 3;
  }
  .pin {
    fill: var(--accent);
    fill-opacity: 0.16;
    stroke: var(--accent);
    stroke-width: 1.5;
  }
  .whole {
    fill: var(--sunken);
    stroke: var(--text);
    stroke-width: 1.5;
    stroke-linejoin: round;
  }
  .frame {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1;
  }
  .from {
    fill: none;
    stroke: var(--input-border);
    stroke-width: 1;
  }
  figcaption {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .admits {
    display: block;
    font-weight: 600;
  }
  .how {
    display: block;
    color: var(--muted);
  }
</style>
