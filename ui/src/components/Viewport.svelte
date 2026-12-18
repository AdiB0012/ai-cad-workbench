<script lang="ts">
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PartMesh } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { Theme } from '../lib/view.svelte';
  import { parseMesh, type ParsedMesh } from '../lib/viewport/mesh';
  import { ViewportScene, hasWebGL2, type SceneBody, type SceneColors } from '../lib/viewport/scene';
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
   * Parsed meshes by handle. A handle names its content, so a mesh is read
   * once. The meshes of the view before stay too, so an undo shows at once.
   */
  const parsed = new Map<string, ParsedMesh>();
  const loading = new Map<string, Promise<ParsedMesh>>();
  let before = new Set<string>();

  function load(handle: string): Promise<ParsedMesh> {
    const done = parsed.get(handle);
    if (done) {
      return Promise.resolve(done);
    }
    let pending = loading.get(handle);
    if (!pending) {
      pending = core
        .loadMesh(handle)
        .then((bytes) => {
          const mesh = parseMesh(bytes);
          parsed.set(handle, mesh);
          return mesh;
        })
        .finally(() => loading.delete(handle));
      loading.set(handle, pending);
    }
    return pending;
  }

  /** Loads every mesh `meshes` names, then draws them, unless `stale` says a newer view came first. */
  async function show(current: ViewportScene, meshes: PartMesh[], stale: () => boolean): Promise<void> {
    const wanted = meshes.flatMap((part) =>
      part.bodies.map((body) => ({ part: part.part, handle: body.handle, waiting: part.state === 'building' })),
    );
    const failed: [string, string][] = [];
    const bodies: SceneBody[] = [];
    await Promise.all(
      wanted.map(async ({ part, handle, waiting }) => {
        try {
          bodies.push({ handle, waiting, mesh: await load(handle) });
        } catch (err) {
          failed.push([part, err instanceof Error ? err.message : String(err)]);
        }
      }),
    );
    if (stale()) {
      return;
    }
    // The model's order, whatever order the loads finished in.
    const order = new Map(wanted.map((w, i) => [w.handle, i]));
    bodies.sort((a, b) => (order.get(a.handle) ?? 0) - (order.get(b.handle) ?? 0));
    current.setBodies(bodies);
    drawn = current.drawn;
    unloaded = failed;
    const now = new Set(order.keys());
    for (const handle of parsed.keys()) {
      if (!now.has(handle) && !before.has(handle)) {
        parsed.delete(handle);
      }
    }
    before = now;
  }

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
    const unregister = actions.register({
      id: 'viewport.fit',
      label: () => 'viewport.fit',
      shortcut: 'F',
      run: () => current.fitView(),
    });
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
      unregister();
      current.dispose();
      scene = null;
      parsed.clear();
    };
  });

  // The scene follows the core's meshes slice.
  $effect(() => {
    const current = scene;
    const meshes = core.meshes;
    if (!current) {
      return;
    }
    let stale = false;
    void show(current, meshes, () => stale);
    return () => {
      stale = true;
    };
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
  ></canvas>
  {#if webgl}
    {#if scene}
      <div class="tools" role="toolbar" aria-label={t('viewport.tools')} aria-orientation="vertical">
        <ActionButton id="viewport.fit"><Icon name="fit" /></ActionButton>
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
