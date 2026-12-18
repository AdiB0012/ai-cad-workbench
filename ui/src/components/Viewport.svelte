<script lang="ts">
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import type { Theme } from '../lib/view.svelte';
  import { ViewportScene, hasWebGL2, type SceneColors } from '../lib/viewport/scene';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { theme }: { theme: Theme } = $props();

  const actions = getContext<Actions>('actions');
  let host: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  // A class instance: Svelte tracks the reference, not the scene's insides.
  let scene = $state.raw<ViewportScene | null>(null);
  let webgl = $state(true);

  function colors(): SceneColors {
    const style = getComputedStyle(host);
    return {
      grid: style.getPropertyValue('--grid').trim() || '#D9D9DE',
      gridMajor: style.getPropertyValue('--edge').trim() || '#8A8A93',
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
    };
  });

  // The grid follows the theme.
  $effect(() => {
    void theme;
    scene?.setColors(colors());
  });
</script>

<div class="viewport" bind:this={host}>
  <canvas bind:this={canvas} aria-label={t('viewport.label')}></canvas>
  {#if webgl}
    {#if scene}
      <div class="tools" role="toolbar" aria-label={t('viewport.tools')} aria-orientation="vertical">
        <ActionButton id="viewport.fit"><Icon name="fit" /></ActionButton>
      </div>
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
