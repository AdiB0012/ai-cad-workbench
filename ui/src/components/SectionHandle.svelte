<script lang="ts">
  // The handle that drags the cut's plane (F-109, docs/architecture.md,
  // "Section view"). It stands over the canvas at the frame around the cut,
  // so it keeps its size at any zoom, and its arrows show the way the plane
  // moves. It takes the arrow keys too. Seen straight along that way a drag
  // has no direction on the screen: then it goes, and the slider stays.
  import { t } from '../lib/i18n/index.svelte';
  import type { Vec3 } from '../lib/core';
  import type { Cutting } from '../lib/viewport/cutting.svelte';
  import { within, type Point, type Rect } from '../lib/viewport/label-places';
  import { panelsAround } from '../lib/viewport/panels';
  import type { ViewportScene } from '../lib/viewport/scene';

  let { scene, cutting }: { scene: ViewportScene; cutting: Cutting } = $props();

  /** What stays free around the handle's middle, in CSS pixels. */
  const ROOM = 22;
  /** How far out of the frame it stands, in CSS pixels, so that it hides nothing of a thin cut. */
  const OUT = 18;
  /** The least part of a move along the way that shows on the screen: the sine of about 10 degrees. */
  const LEAST = 0.17;

  let layer: HTMLElement;
  let handle = $state<HTMLElement | null>(null);
  /** Which spot of the frame it stands at: it stays there while that one is free. */
  let spot = 0;
  /** A drag: the point it holds, how far along the way it was held there, and where the plane stood. */
  let drag: { point: Vec3; from: number; at: number } | null = null;

  /** Where the handle may stand: the middles of the frame's sides, its corners, then a spot of the plane that is in the picture for sure. */
  function spots(): Vec3[] {
    const corners = scene.frameAround;
    if (!corners) return [];
    const middles = corners.map((corner, i) => corner.map((c, k) => (c + corners[(i + 1) % 4]![k]!) / 2) as Vec3);
    const [width, height] = [layer.clientWidth, layer.clientHeight];
    const seen = [[0.75, 0.5], [0.5, 0.7], [0.25, 0.6]].flatMap(([x, y]) => scene.planeAt(x! * width, y! * height) ?? []);
    const inSight = Array.from({ length: seen.length / 3 }, (_, i) => seen.slice(3 * i, 3 * i + 3) as Vec3);
    return [...middles, ...corners, ...inSight];
  }

  /** Where on the screen the handle stands for the spot `i` of `all`: one of the frame's lies a little outside of it. */
  function standsAt(all: Vec3[], i: number): Point {
    const [x, y] = scene.screenPoint(all[i]!);
    const corners = scene.frameAround;
    if (!corners || i >= 2 * corners.length) return [x, y];
    const [mx, my] = scene.screenPoint([0, 1, 2].map((k) => (corners[0]![k]! + corners[2]![k]!) / 2) as Vec3);
    const away = Math.hypot(x - mx, y - my) || 1;
    return [x + (OUT * (x - mx)) / away, y + (OUT * (y - my)) / away];
  }

  /** Where the plane's way runs on the screen from `point`: its direction there, and how much of it shows, from 0 to 1. */
  function run(point: Vec3, way: Vec3): { angle: number; shows: number } {
    const [x, y] = scene.screenPoint(point);
    // One millimetre is enough: only the direction counts, and how long it is beside one square to the view.
    const [ax, ay] = scene.screenPoint(point.map((c, i) => c + way[i]!) as Vec3);
    const flat = Math.hypot(ax - x, ay - y);
    return { angle: Math.atan2(ay - y, ax - x), shows: flat * scene.mmAt(point) };
  }

  const free = ([x, y]: Point, taken: Rect[]): boolean =>
    x > ROOM && y > ROOM && x < layer.clientWidth - ROOM && y < layer.clientHeight - ROOM && !taken.some((rect) => within([x, y], { left: rect.left - ROOM, top: rect.top - ROOM, width: rect.width + 2 * ROOM, height: rect.height + 2 * ROOM }));

  function put(): void {
    const section = cutting.section;
    if (!handle || !section) return;
    const all = spots();
    // The labels make room for the handle, not the handle for them.
    const taken = panelsAround(layer, (el) => el.classList.contains('labels'));
    const stands = (i: number) => all[i] !== undefined && free(standsAt(all, i), taken);
    if (!drag && !stands(spot)) {
      // The one farthest right, where the picture has the most room beside the tools.
      const middles = [0, 1, 2, 3].filter(stands).sort((a, b) => scene.screenPoint(all[b]!)[0] - scene.screenPoint(all[a]!)[0]);
      spot = middles[0] ?? all.findIndex((_, i) => stands(i));
    }
    const point = all[Math.max(spot, 0)];
    const { angle, shows } = point ? run(point, section.way) : { angle: 0, shows: 0 };
    const visible = drag !== null || (spot >= 0 && point !== undefined && shows >= LEAST);
    if (spot < 0) spot = 0;
    handle.style.visibility = visible ? 'visible' : 'hidden';
    if (!visible || !point) return;
    const [x, y] = standsAt(all, spot);
    handle.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -50%)`;
    handle.style.setProperty('--turn', `${angle.toFixed(3)}rad`);
  }

  $effect(() => scene.followFrames(put));
  $effect(() => {
    void [cutting.section, cutting.extent, handle];
    // A handle that goes with the cut in the middle of a drag hears no end of it.
    if (!handle) drag = null;
    put();
  });

  const local = (event: PointerEvent): Point => {
    const { left, top } = layer.getBoundingClientRect();
    return [event.clientX - left, event.clientY - top];
  };

  function onpointerdown(event: PointerEvent): void {
    const point = spots()[spot];
    if (event.button !== 0 || !event.isPrimary || !cutting.section || !point) return;
    handle?.setPointerCapture(event.pointerId);
    drag = { point, from: scene.alongLine(point, cutting.section.way, ...local(event)), at: cutting.section.at };
  }

  function onpointermove(event: PointerEvent): void {
    if (!drag || !cutting.section) return;
    cutting.move(drag.at + scene.alongLine(drag.point, cutting.section.way, ...local(event)) - drag.from);
  }

  function onpointerup(): void {
    drag = null;
    put();
  }

  /** The keys of a slider (WAI-ARIA): the arrows move the plane one step, the page keys ten, Home and End to the ends. */
  function onkeydown(event: KeyboardEvent): void {
    const { section, extent, step } = cutting;
    if (!section || !extent || event.ctrlKey || event.metaKey || event.altKey) return;
    const to: Record<string, number> = {
      ArrowRight: section.at + step,
      ArrowUp: section.at + step,
      ArrowLeft: section.at - step,
      ArrowDown: section.at - step,
      PageUp: section.at + 10 * step,
      PageDown: section.at - 10 * step,
      Home: extent[0],
      End: extent[1],
    };
    if (to[event.key] === undefined) return;
    event.preventDefault();
    cutting.move(to[event.key]!);
  }
</script>

<div class="layer" bind:this={layer}>
  {#if cutting.section && cutting.extent}
    <div
      class="handle"
      bind:this={handle}
      role="slider"
      tabindex="0"
      aria-label={t('viewport.sectionHandle')}
      title={t('viewport.sectionHandle')}
      aria-valuemin={cutting.extent[0]}
      aria-valuemax={cutting.extent[1]}
      aria-valuenow={cutting.section.at}
      aria-valuetext={t('viewport.sectionValue', { value: cutting.section.at.toFixed(2) })}
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointercancel={onpointerup}
      {onkeydown}
      oncontextmenu={(event) => event.preventDefault()}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12h16M7.5 8.5 4 12l3.5 3.5M16.5 8.5 20 12l-3.5 3.5" /></svg>
    </div>
  {/if}
</div>

<style>
  .layer {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  .handle {
    position: absolute;
    left: 0;
    top: 0;
    visibility: hidden;
    box-sizing: border-box;
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border: 1.5px solid var(--accent);
    border-radius: 50%;
    background: var(--panel);
    color: var(--accent);
    box-shadow: var(--elev-2);
    cursor: grab;
    pointer-events: auto;
    touch-action: none;
  }
  .handle:active {
    cursor: grabbing;
  }
  .handle:hover {
    background: var(--accent-soft);
  }
  .handle:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  svg {
    width: 20px;
    height: 20px;
    rotate: var(--turn, 0rad);
    fill: none;
    stroke: currentcolor;
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
