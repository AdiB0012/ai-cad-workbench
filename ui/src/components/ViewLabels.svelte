<script lang="ts">
  // What the view writes on the model (F-109; docs/architecture.md,
  // "Labels"): names, changed sizes and the signs of findings, each with a
  // line to its face. They stand over the canvas as elements of the page, so
  // they keep their size at any zoom. After each frame the scene draws, every
  // label looks for a spot of its face that shows, and all of them for room.
  // Looking behind a large model costs time, so a frame gets a share of it:
  // the labels it does not reach keep their spots until the next one (NF-01).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import type { ViewLabel } from '../lib/labels';
  import { lineEnd, placeLabels, within, type Point, type Rect } from '../lib/viewport/label-places';
  import type { BodySpot, ViewportScene } from '../lib/viewport/scene';

  interface Props {
    scene: ViewportScene;
    labels: ViewLabel[];
    /** Whether a click belongs to the model, as while measuring: a sign then takes none. */
    quiet: boolean;
  }
  let { scene, labels, quiet }: Props = $props();

  const actions = getContext<Actions>('actions');

  /** How long a frame may look for the spots that show, in ms. */
  const LOOK_MS = 3;
  /** Signs that say the same are one this near to each other, in pixels: a thin wall names both its sides. */
  const SAME_PX = 32;

  let layer: HTMLElement;

  /** A label as it stands. */
  interface Standing {
    label: ViewLabel;
    box: HTMLElement;
    line: SVGGElement;
    size: Point;
    spots: BodySpot[];
    /** The spot it points at, or `null` while none shows. */
    spot: BodySpot | null;
    /** The view changed since its spots were looked at. */
    stale: boolean;
  }

  /** What the user sees of `el`: a frame that draws nothing and lets clicks through, such as the row around a tool bar, is only what stands in it. */
  function drawn(el: Element): Element[] {
    const { pointerEvents, backgroundColor } = getComputedStyle(el);
    const frame = pointerEvents === 'none' && backgroundColor === 'rgba(0, 0, 0, 0)' && el.children.length > 0;
    return frame ? [...el.children].flatMap(drawn) : [el];
  }

  /** The panels over the canvas, which no label covers. */
  function panels(): Rect[] {
    const { left, top } = layer.getBoundingClientRect();
    const beside = [...(layer.parentElement?.children ?? [])].filter((el) => el !== layer && !(el instanceof HTMLCanvasElement));
    const boxes = beside.flatMap(drawn).map((el) => el.getBoundingClientRect());
    return boxes.filter((r) => r.width > 0 && r.height > 0).map((r) => ({ left: r.left - left, top: r.top - top, width: r.width, height: r.height }));
  }

  /** Whether the user sees `spot`: it lies in the picture, beside the panels, and nothing of the model hides it. */
  function inSight(spot: BodySpot, taken: Rect[]): boolean {
    const at = scene.spotOnScreen(spot);
    return at !== null && !taken.some((rect) => within(at, rect)) && scene.sees(spot);
  }

  function put(standing: Standing[], taken: Rect[]): void {
    const size: Point = [layer.clientWidth, layer.clientHeight];
    const seen: { item: Standing; spot: Point }[] = [];
    for (const item of standing) {
      const spot = item.spot && scene.spotOnScreen(item.spot);
      if (!spot) continue;
      const { sign } = item.label;
      // They say the same, so the one that stays leaves out no finding.
      const same = (other: Standing) => sign !== undefined && other.label.sign?.title === sign.title;
      if (seen.some((s) => same(s.item) && Math.hypot(s.spot[0] - spot[0], s.spot[1] - spot[1]) < SAME_PX)) continue;
      seen.push({ item, spot });
    }
    const wanted = seen.map(({ item, spot }) => ({ kind: item.label.kind, spot, size: item.size }));
    const places = seen.length > 0 ? placeLabels(wanted, size, taken, scene.middleOnScreen()) : [];
    const shown = new Map(seen.flatMap(({ item, spot }, i) => (places[i] ? [[item, { spot, place: places[i] }]] : [])));
    for (const item of standing) {
      const at = shown.get(item);
      const visibility = at ? 'visible' : 'hidden';
      item.box.style.visibility = visibility;
      item.line.style.visibility = visibility;
      if (!at) continue;
      item.box.style.transform = `translate(${Math.round(at.place.left)}px, ${Math.round(at.place.top)}px)`;
      const [x, y] = lineEnd(at.spot, at.place);
      const [line, dot] = [item.line.firstElementChild!, item.line.lastElementChild!];
      for (const [name, value] of Object.entries({ x1: at.spot[0], y1: at.spot[1], x2: x, y2: y })) line.setAttribute(name, value.toFixed(1));
      dot.setAttribute('cx', at.spot[0].toFixed(1));
      dot.setAttribute('cy', at.spot[1].toFixed(1));
    }
  }

  $effect(() => {
    const now = labels;
    const current = scene;
    const boxes = layer.querySelectorAll<HTMLElement>('[data-label]');
    const lines = layer.querySelectorAll<SVGGElement>('svg > g');
    const standing = now.map((label, i): Standing => {
      const box = boxes[i]!;
      const spots = label.places.flatMap((place) => current.spotsOn(place));
      return { label, box, line: lines[i]!, size: [box.offsetWidth, box.offsetHeight], spots, spot: null, stale: true };
    });
    let frame = 0;
    /** The label whose turn it is, so each gets one however long a look takes. */
    let turn = 0;
    const look = () => {
      cancelAnimationFrame(frame);
      const until = performance.now() + LOOK_MS;
      const taken = standing.length > 0 ? panels() : [];
      for (let i = 0; i < standing.length; i += 1) {
        const item = standing[turn % standing.length]!;
        if (item.stale) {
          item.spot = item.spots.find((spot) => inSight(spot, taken)) ?? null;
          item.stale = false;
        }
        turn += 1;
        if (performance.now() > until) break;
      }
      put(standing, taken);
      if (standing.some((item) => item.stale)) frame = requestAnimationFrame(look);
    };
    const moved = () => {
      for (const item of standing) item.stale = true;
      look();
    };
    current.onrender = moved;
    moved();
    // A panel that opens, grows or closes over the view hides other spots and leaves other room.
    const later = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(moved);
    };
    const observer = new MutationObserver((changes) => {
      if (changes.some((change) => !layer.contains(change.target))) later();
    });
    observer.observe(layer.parentElement!, { childList: true, subtree: true, characterData: true });
    return () => {
      current.onrender = null;
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  });

  /** The wheel zooms the view over a sign too. */
  function onwheel(event: WheelEvent): void {
    event.preventDefault();
    layer.parentElement?.querySelector('canvas')?.dispatchEvent(new WheelEvent(event.type, event));
  }
</script>

<div class="labels" class:quiet role="group" aria-label={t('labels.group')} bind:this={layer}>
  <svg aria-hidden="true">
    {#each labels as label (label.id)}
      <g class={[label.kind, label.sign?.status]}><line /><circle r="2.5" /></g>
    {/each}
  </svg>
  {#each labels as label (label.id)}
    {#if label.sign}
      {@const { action, status, title } = label.sign}
      <!-- The palette and the Checks tab reach each finding by the keyboard, so the signs are no stops of the Tab key. -->
      <button
        type="button"
        class={['label', 'sign', status]}
        data-label={label.id}
        data-action={action}
        tabindex="-1"
        aria-label={title}
        {title}
        onclick={() => actions.run(action)}
        oncontextmenu={(event) => event.preventDefault()}
        {onwheel}
      >
        <span>{label.text}</span>
      </button>
    {:else}
      <span class={['label', label.kind]} data-label={label.id}>{label.text}</span>
    {/if}
  {/each}
</div>

<style>
  /* Clicks between the signs go to the model. */
  .labels {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  g {
    visibility: hidden;
    stroke: var(--accent);
    fill: var(--accent);
  }
  line {
    stroke-width: 1.5;
  }
  circle {
    stroke: none;
  }
  g.warn {
    stroke: var(--warn);
    fill: var(--warn);
  }
  g.fail {
    stroke: var(--bad);
    fill: var(--bad);
  }
  .label {
    position: absolute;
    left: 0;
    top: 0;
    visibility: hidden;
    box-sizing: border-box;
  }
  /* The lines carry the same classes, and take no click. */
  .label.name,
  .label.size {
    max-width: 260px;
    padding: 4px 9px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel);
    font-size: 12px;
    line-height: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label.size {
    border-color: var(--accent);
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }
  /* Larger to click than the circle it draws. */
  .label.sign {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    background: none;
    cursor: pointer;
    pointer-events: auto;
  }
  .quiet .label.sign {
    pointer-events: none;
  }
  .label.sign span {
    box-sizing: border-box;
    width: 19px;
    height: 19px;
    border: 1.5px solid var(--warn);
    border-radius: 50%;
    background: var(--panel);
    color: var(--warn);
    font-size: 13px;
    font-weight: 700;
    line-height: 16px;
    text-align: center;
  }
  /* Filled, so a failure and a warning differ by more than their colour. */
  .label.sign.fail span {
    border-color: var(--bad);
    background: var(--bad);
    color: var(--panel);
  }
  .label.sign:hover span,
  .label.sign:focus-visible span {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
