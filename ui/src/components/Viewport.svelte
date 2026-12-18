<script lang="ts">
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { Theme } from '../lib/view.svelte';
  import { MeshLoader } from '../lib/viewport/loader';
  import { ViewportScene, hasWebGL2, type Axis, type SceneColors, type Section } from '../lib/viewport/scene';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { theme }: { theme: Theme } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  let host: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  // A class instance: Svelte tracks the reference, not the scene's insides.
  let scene = $state.raw<ViewportScene | null>(null);
  let webgl = $state(true);
  /** What the scene draws, for the status line and for tests. */
  let drawn = $state({ bodies: 0, triangles: 0 });
  /** Meshes that did not load, as `[part, why]`. */
  let unloaded = $state<[string, string][]>([]);
  /**
   * The view settings: a cut across the model and see-through bodies. They
   * belong to the window, not to the model (AD-01).
   */
  let section = $state<Section | null>(null);
  let transparent = $state(false);
  /** Where the model begins and ends along the section's axis, in mm. */
  let extent = $state<[number, number] | null>(null);
  const AXES: Axis[] = ['x', 'y', 'z'];

  /** A slider step of 1, 2 or 5 times a power of ten, about a 500th of `span`, at least 0.01 mm. */
  function stepFor(span: number): number {
    const rough = Math.max(span / 500, 0.01);
    const power = 10 ** Math.floor(Math.log10(rough));
    const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough) ?? rough;
    return Number(step.toPrecision(1));
  }

  /** Cuts along `axis`, through the middle of the model. */
  function cutAlong(axis: Axis): void {
    const span = scene?.extent(axis);
    extent = span ?? null;
    section = span ? { axis, at: (span[0] + span[1]) / 2 } : null;
  }

  /** After the model changed: the cut stays where it was, inside the model, and ends with the model. */
  function keepSection(current: ViewportScene): void {
    if (!section) {
      return;
    }
    const span = current.extent(section.axis);
    extent = span;
    section = span ? { ...section, at: Math.min(Math.max(section.at, span[0]), span[1]) } : null;
  }

  const loader = new MeshLoader((handle) => core.loadMesh(handle));

  /** Parts that wait for a rebuild, and parts or bodies the view cannot show, with why. */
  const waiting = $derived(core.meshes.filter((m) => m.state === 'building').length);
  const notShown = $derived<[string, string][]>([
    ...core.meshes.filter((m) => m.error !== null).map((m): [string, string] => [m.part, m.error ?? '']),
    ...unloaded,
  ]);

  function colors(): SceneColors {
    const style = getComputedStyle(host);
    return {
      grid: style.getPropertyValue('--grid').trim() || '#D9D9DE',
      gridMajor: style.getPropertyValue('--edge').trim() || '#8A8A93',
      model: style.getPropertyValue('--model').trim() || '#B8BCC6',
      modelEdge: style.getPropertyValue('--model-edge').trim() || '#3A3D45',
      modelCut: style.getPropertyValue('--model-cut').trim() || '#7EA2F0',
    };
  }

  /** Calls `changed` whenever the device pixel ratio changes. */
  function watchPixelRatio(changed: () => void): () => void {
    let query: MediaQueryList | null = null;
    const listen = () => {
      query = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      query.addEventListener('change', onChange, { once: true });
    };
    const onChange = () => {
      changed();
      listen();
    };
    listen();
    return () => query?.removeEventListener('change', onChange);
  }

  onMount(() => {
    if (!hasWebGL2()) {
      webgl = false;
      return;
    }
    const current = new ViewportScene(canvas, colors());
    scene = current;
    const unregister = [
      actions.register({
        id: 'viewport.fit',
        label: () => 'viewport.fit',
        shortcut: 'F',
        run: () => current.fitView(),
      }),
      actions.register({
        id: 'viewport.section',
        label: () => 'viewport.section',
        shortcut: 'S',
        enabled: () => drawn.bodies > 0,
        pressed: () => section !== null,
        run: () => (section ? (section = null) : cutAlong('z')),
      }),
      actions.register({
        id: 'viewport.transparency',
        label: () => 'viewport.transparency',
        shortcut: 'T',
        pressed: () => transparent,
        run: () => (transparent = !transparent),
      }),
    ];
    const observer = new ResizeObserver(([entry]) => {
      if (entry) {
        current.resize(entry.contentRect.width, entry.contentRect.height);
      }
    });
    observer.observe(canvas);
    // Moving the window to a screen with another scale changes the pixel
    // ratio but not the CSS size, so the resize observer stays silent.
    const stopDpr = watchPixelRatio(() => current.resize(canvas.clientWidth, canvas.clientHeight));
    return () => {
      stopDpr();
      observer.disconnect();
      unregister.forEach((remove) => remove());
      current.dispose();
      scene = null;
      loader.clear();
    };
  });

  // The scene follows the core's meshes slice.
  $effect(() => {
    const current = scene;
    const meshes = core.meshes;
    if (!current) {
      return;
    }
    void loader.view(meshes).then((loaded) => {
      // A newer view, or a scene taken down, makes this one stale.
      if (!loaded || scene !== current) {
        return;
      }
      current.setBodies(loaded.bodies);
      drawn = current.drawn;
      unloaded = loaded.failed;
      keepSection(current);
    });
  });

  $effect(() => {
    scene?.setSection(section ? { ...section } : null);
  });

  $effect(() => {
    scene?.setTransparent(transparent);
  });

  // The grid follows the theme.
  $effect(() => {
    void theme;
    scene?.setColors(colors());
  });
</script>

<div class="viewport" bind:this={host}>
  <canvas
    bind:this={canvas}
    aria-label={t('viewport.label')}
    data-bodies={drawn.bodies}
    data-triangles={drawn.triangles}
    data-section={section ? `${section.axis}:${section.at.toFixed(2)}` : undefined}
    data-transparent={transparent}
  ></canvas>
  {#if webgl}
    {#if scene}
      <div class="tools" role="toolbar" aria-label={t('viewport.tools')} aria-orientation="vertical">
        <ActionButton id="viewport.section"><Icon name="section" /></ActionButton>
        <ActionButton id="viewport.transparency"><Icon name="transparency" /></ActionButton>
        <ActionButton id="viewport.fit"><Icon name="fit" /></ActionButton>
      </div>
    {/if}
    {#if section && extent}
      {@const [low, high] = extent}
      <div class="section" role="group" aria-label={t('viewport.sectionPanel')}>
        <div class="axes" role="radiogroup" aria-label={t('viewport.sectionAxis')}>
          {#each AXES as axis (axis)}
            <label>
              <input
                type="radio"
                name="section-axis"
                value={axis}
                checked={section.axis === axis}
                onchange={() => cutAlong(axis)}
              />
              {axis.toUpperCase()}
            </label>
          {/each}
        </div>
        <label class="at">
          <span>{t('viewport.sectionAt')}</span>
          <input
            type="range"
            min={low}
            max={high}
            step={stepFor(high - low)}
            value={section.at}
            aria-valuetext={`${section.at.toFixed(2)} mm`}
            oninput={(event) => {
              if (section) section = { ...section, at: Number(event.currentTarget.value) };
            }}
          />
          <span class="num">{section.at.toFixed(2)} mm</span>
        </label>
      </div>
    {/if}
    {#if waiting > 0 || notShown.length > 0}
      <ul class="status" role="status" aria-label={t('viewport.status')}>
        {#if waiting > 0}
          <li>{t('viewport.building', { count: waiting })}</li>
        {/if}
        {#each notShown as [part, why], i (i)}
          <li class="not-shown">{t('viewport.notShown', { part, reason: why })}</li>
        {/each}
      </ul>
    {/if}
  {:else}
    <p class="no-webgl" role="alert">{t('viewport.noWebgl')}</p>
  {/if}
</div>

<style>
  .viewport {
    flex: 1;
    position: relative;
    min-height: 0;
    background: var(--viewport);
    overflow: hidden;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    outline: none;
  }
  .tools {
    position: absolute;
    left: 12px;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .section {
    position: absolute;
    left: 12px;
    top: 12px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    padding: 6px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
  }
  .axes {
    display: flex;
    gap: 8px;
  }
  .axes label,
  .at {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .at input {
    width: 160px;
    accent-color: var(--accent);
  }
  .num {
    font-variant-numeric: tabular-nums;
    min-width: 64px;
    text-align: right;
  }
  .status {
    position: absolute;
    left: 12px;
    bottom: 12px;
    max-width: min(480px, calc(100% - 24px));
    margin: 0;
    padding: 6px 10px;
    list-style: none;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .not-shown {
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .no-webgl {
    position: absolute;
    inset: 0;
    margin: auto;
    height: fit-content;
    max-width: 360px;
    text-align: center;
    color: var(--muted);
  }
</style>
