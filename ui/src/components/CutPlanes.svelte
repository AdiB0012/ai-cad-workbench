<script lang="ts">
  // The cuts of a part as planes over the view, while their form is open
  // (F-803; docs/architecture.md, "Split parts"). Each has a handle that
  // moves it along its axis: by dragging, or with the arrow keys as a slider.
  // It keeps its size at any zoom. Seen straight along the axis a drag has no
  // direction on the screen, so then the handle goes, and the field stays.
  import { t } from '../lib/i18n/index.svelte';
  import type { Axis3, Vec3 } from '../lib/core';
  import type { Slicing } from '../lib/menu/edit-menu.svelte';
  import type { Point } from '../lib/viewport/label-places';
  import type { ViewportScene } from '../lib/viewport/scene';
  import { placeText, snapped, stepFor, wayOf, type Axis } from '../lib/viewport/section';

  let { scene, slicing }: { scene: ViewportScene; slicing: Slicing } = $props();

  type Cut = Slicing['cuts'][number];

  /** The least part of a move along the axis that shows on the screen: the sine of about 10 degrees. */
  const LEAST = 0.17;

  let layer: HTMLElement;
  /** Counts the frames in which the camera moved, so each plane is drawn anew. */
  let drawn = $state(0);
  /** A drag: the cut, the point it is held at, how far along the axis that was, and where the cut lay. */
  let drag: { id: string; point: Vec3; way: Vec3; from: number; at: number } | null = null;

  const way = (axis: Axis3): Vec3 => wayOf(axis.toLowerCase() as Axis);

  const planes = $derived.by(() => {
    void drawn;
    return slicing.cuts.map((cut) => {
      const points = cut.corners.map((corner) => scene.screenPoint(corner));
      const grip = cut.corners[gripOf(points)]!;
      const { angle, shows } = scene.runOnScreen(grip, way(cut.across));
      return { cut, points, grip, at: scene.screenPoint(grip), angle, shows: shows >= LEAST };
    });
  });

  /** The corner that stands highest on the screen: the part hides the least of the way there. */
  function gripOf(points: Point[]): number {
    return points.reduce((best, [, y], i) => (y < points[best]![1] - 0.5 ? i : best), 0);
  }

  $effect(() => scene.followFrames(() => (drawn += 1)));

  const local = (event: PointerEvent): Point => {
    const { left, top } = layer.getBoundingClientRect();
    return [event.clientX - left, event.clientY - top];
  };

  function move(cut: Cut, to: number): void {
    const at = snapped(to, slicing.reach(cut.across));
    if (at !== cut.at) slicing.onmove(cut.id, at);
  }

  function onpointerdown(event: PointerEvent, cut: Cut, point: Vec3): void {
    if (event.button !== 0 || !event.isPrimary) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    slicing.onpick(cut.id);
    drag = { id: cut.id, point, way: way(cut.across), from: scene.alongLine(point, way(cut.across), ...local(event)), at: cut.at };
  }

  function onpointermove(event: PointerEvent, cut: Cut): void {
    if (drag?.id === cut.id) move(cut, drag.at + scene.alongLine(drag.point, drag.way, ...local(event)) - drag.from);
  }

  /** The keys of a slider (WAI-ARIA): the arrows move the cut one step, the page keys ten, Home and End to the ends. */
  function onkeydown(event: KeyboardEvent, cut: Cut): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const [low, high] = slicing.reach(cut.across);
    const step = stepFor(high - low);
    const to: Record<string, number> = {
      ArrowRight: cut.at + step,
      ArrowUp: cut.at + step,
      ArrowLeft: cut.at - step,
      ArrowDown: cut.at - step,
      PageUp: cut.at + 10 * step,
      PageDown: cut.at - 10 * step,
      Home: low,
      End: high,
    };
    if (to[event.key] === undefined) return;
    event.preventDefault();
    move(cut, to[event.key]!);
  }
</script>

<div class="layer" bind:this={layer}>
  <svg aria-hidden="true">
    {#each planes as { cut, points } (cut.id)}
      <polygon class:picked={slicing.picked === cut.id} data-plane={cut.id} points={points.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ')} />
    {/each}
  </svg>
  {#each planes as { cut, grip, at: [x, y], angle, shows } (cut.id)}
    {@const [low, high] = slicing.reach(cut.across)}
    <div
      class="handle"
      class:picked={slicing.picked === cut.id}
      class:gone={!shows}
      role="slider"
      tabindex={shows ? 0 : -1}
      aria-label={t('cuts.cut', { number: String(cut.number) })}
      title={t('cuts.handle', { number: String(cut.number) })}
      aria-valuemin={low}
      aria-valuemax={high}
      aria-valuenow={cut.at}
      aria-valuetext={t('viewport.sectionValue', { value: placeText(cut.at) })}
      data-handle={cut.id}
      style:transform={`translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -50%)`}
      style:--turn={`${angle.toFixed(3)}rad`}
      onpointerdown={(event) => onpointerdown(event, cut, grip)}
      onpointermove={(event) => onpointermove(event, cut)}
      onpointerup={() => (drag = null)}
      onpointercancel={() => (drag = null)}
      onfocus={() => slicing.onpick(cut.id)}
      onkeydown={(event) => onkeydown(event, cut)}
      oncontextmenu={(event) => event.preventDefault()}
    >
      <svg viewBox="0 0 40 40" aria-hidden="true"><path d="M2 20h5M33 20h5M6 15l-5 5 5 5M34 15l5 5-5 5" /></svg>
      <span>{cut.number}</span>
    </div>
  {/each}
</div>

<style>
  .layer,
  .layer > svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: hidden;
    pointer-events: none;
  }
  polygon {
    fill: var(--accent);
    fill-opacity: 0.14;
    stroke: var(--accent);
    stroke-opacity: 0.6;
    stroke-width: 1.5;
    stroke-linejoin: round;
  }
  polygon.picked {
    fill-opacity: 0.26;
    stroke-opacity: 1;
  }
  .handle {
    position: absolute;
    left: 0;
    top: 0;
    box-sizing: border-box;
    width: 40px;
    height: 40px;
    display: grid;
    place-items: center;
    color: var(--accent);
    cursor: grab;
    pointer-events: auto;
    touch-action: none;
  }
  .handle.gone {
    visibility: hidden;
  }
  .handle:active {
    cursor: grabbing;
  }
  .handle span,
  .handle svg {
    grid-area: 1 / 1;
  }
  .handle span {
    box-sizing: border-box;
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    border: 1.5px solid var(--accent);
    border-radius: 50%;
    background: var(--panel);
    box-shadow: var(--elev-2);
    font-size: 12px;
    font-weight: 600;
  }
  .handle.picked span {
    background: var(--accent-fill);
    color: var(--on-accent);
  }
  .handle:focus-visible {
    outline: none;
  }
  .handle:focus-visible span {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .handle svg {
    width: 40px;
    height: 40px;
    rotate: var(--turn, 0rad);
    fill: none;
    stroke: currentcolor;
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
