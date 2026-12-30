<script lang="ts">
  // The handle that pushes a battery along the car (F-406, docs/architecture.md,
  // "The vehicle's balance"). It stands over the canvas at the battery's
  // middle, so it keeps its size at any zoom, and its arrows show the way
  // ahead and back. It does what the slider in the panel does, and takes the
  // arrow keys too. Seen straight along the car a drag has no direction on
  // the screen: then it goes, and the slider stays.
  import { pushText, type Pushed } from '../lib/balance';
  import type { Vec3 } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import type { ViewportScene } from '../lib/viewport/scene';

  let {
    scene,
    name,
    place,
    at,
    way,
    reach,
    mm,
    push,
  }: {
    scene: ViewportScene;
    name: string;
    place: string;
    /** The battery's middle where the project has it. */
    at: Vec3;
    /** The way ahead. */
    way: Vec3;
    /** How far back and ahead it may go, in mm. */
    reach: [number, number];
    /** How far ahead it is pushed now. */
    mm: number;
    push: (pushed: Pushed) => void;
  } = $props();

  /** The least part of a move along the car that shows on the screen: the sine of about 10 degrees. */
  const LEAST = 0.17;

  let layer: HTMLElement;
  let handle = $state<HTMLElement | null>(null);
  /** A drag: how far along the car it was held, and how far the battery was pushed then. */
  let drag: { from: number; mm: number } | null = null;

  const stands = (): Vec3 => at.map((n, i) => n + way[i]! * mm) as Vec3;

  function put(): void {
    if (!handle) return;
    const point = stands();
    const { angle, shows } = scene.runOnScreen(point, way);
    const visible = drag !== null || shows >= LEAST;
    handle.style.visibility = visible ? 'visible' : 'hidden';
    if (!visible) return;
    const [x, y] = scene.screenPoint(point);
    handle.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -50%)`;
    handle.style.setProperty('--turn', `${angle.toFixed(3)}rad`);
  }
  $effect(() => scene.followFrames(put));
  $effect(() => {
    void [at, way, mm, handle];
    put();
  });

  /** Whole millimetres, as the slider goes. */
  const go = (to: number): void => push({ place, mm: Math.min(reach[1], Math.max(reach[0], Math.round(to))) });

  const along = (event: PointerEvent): number => {
    const { left, top } = layer.getBoundingClientRect();
    return scene.alongLine(at, way, event.clientX - left, event.clientY - top);
  };

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0 || !event.isPrimary) return;
    handle?.setPointerCapture(event.pointerId);
    drag = { from: along(event), mm };
  }

  function onpointermove(event: PointerEvent): void {
    if (drag) go(drag.mm + along(event) - drag.from);
  }

  function onpointerup(): void {
    drag = null;
    put();
  }

  /** The keys of a slider (WAI-ARIA): the arrows move one step, the page keys ten, Home and End to the ends. */
  function onkeydown(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const to: Record<string, number> = {
      ArrowRight: mm + 1,
      ArrowUp: mm + 1,
      ArrowLeft: mm - 1,
      ArrowDown: mm - 1,
      PageUp: mm + 10,
      PageDown: mm - 10,
      Home: reach[0],
      End: reach[1],
    };
    if (to[event.key] === undefined) return;
    event.preventDefault();
    go(to[event.key]!);
  }
</script>

<div class="layer" bind:this={layer}>
  <div
    class="handle"
    bind:this={handle}
    role="slider"
    tabindex="0"
    data-battery-handle={place}
    aria-label={t('balance.battery.handle', { battery: name })}
    title={t('balance.battery.handle', { battery: name })}
    aria-valuemin={reach[0]}
    aria-valuemax={reach[1]}
    aria-valuenow={mm}
    aria-valuetext={pushText(mm)}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
    {onkeydown}
    oncontextmenu={(event) => event.preventDefault()}
  >
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12h16M7.5 8.5 4 12l3.5 3.5M16.5 8.5 20 12l-3.5 3.5" /></svg>
  </div>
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
