<script lang="ts">
  // The section view's panel (F-109): across which axis the plane stands and
  // where, the ways to set it, and what it goes through. The names say what
  // the colours in the view mean, so no colour has to tell it alone.
  import type { CutThing } from '../lib/cut-things';
  import { t } from '../lib/i18n/index.svelte';
  import { HATCHES } from '../lib/viewport/cut';
  import type { Cutting } from '../lib/viewport/cutting.svelte';
  import { AXES, axisOf, placeText, type Axis } from '../lib/viewport/section';
  import ActionButton from './ActionButton.svelte';

  interface Props {
    cutting: Cutting;
    /** What the plane goes through, each thing once. */
    things: CutThing[];
    /** Cuts across an axis. */
    onaxis: (axis: Axis) => void;
  }
  let { cutting, things, onaxis }: Props = $props();

  /** So many things are named; the rest is counted. */
  const MOST = 6;

  const section = $derived(cutting.section);
  const axis = $derived(section && axisOf(section));
  const value = $derived(t('viewport.sectionValue', { value: placeText(section?.at ?? 0) }));
  const named = $derived(things.length > MOST + 1 ? things.slice(0, MOST) : things);

  /** The swatch as the view fills the cut: its colour with the lines across it, or empty where the cut has no inside. */
  function swatch({ paint: { color, hatch, open } }: CutThing): string {
    if (open) return '';
    // A gradient runs across its stripes, clockwise from the top.
    const angle = 180 - HATCHES[hatch]!;
    return `background: repeating-linear-gradient(${angle}deg, color-mix(in srgb, var(--cut-line) 55%, var(--cut-${color})) 0 1px, var(--cut-${color}) 1px 4px)`;
  }
</script>

{#if section && cutting.extent}
  {@const [low, high] = cutting.extent}
  <div class="section" role="group" aria-label={t('viewport.sectionPanel')}>
    <div class="row">
      <div class="axes" role="radiogroup" aria-label={t('viewport.sectionAxis')}>
        {#each AXES as one (one)}
          <label>
            <input type="radio" name="section-axis" value={one} checked={axis === one} onchange={() => onaxis(one)} />
            {one.toUpperCase()}
          </label>
        {/each}
        {#if axis === null}
          <label>
            <input type="radio" name="section-axis" value="slanted" checked />
            {t('viewport.sectionSlanted')}
          </label>
        {/if}
      </div>
      <label class="at">
        <span>{t('viewport.sectionAt')}</span>
        <input
          type="range"
          min={low}
          max={high}
          step={cutting.step}
          value={section.at}
          aria-valuetext={value}
          oninput={(event) => cutting.move(Number(event.currentTarget.value))}
        />
        <span class="num">{value}</span>
      </label>
      <div class="ways">
        <ActionButton id="section.place" variant="text" tone="secondary" />
        <ActionButton id="section.flip" variant="text" tone="secondary" />
      </div>
    </div>
    {#if cutting.placing}
      <p class="hint" class:refused={cutting.refused} role="status">{t(cutting.refused ? 'viewport.sectionPlaceRefused' : 'viewport.sectionPlaceHint')}</p>
    {:else if things.length === 0}
      <p class="hint">{t('viewport.sectionNothing')}</p>
    {:else}
      <ul class="things" aria-label={t('viewport.sectionThings')}>
        {#each named as thing (thing.id)}
          <li data-cut-color={thing.paint.color}><span class="swatch" style={swatch(thing)} aria-hidden="true"></span><span class="name">{thing.name}</span></li>
        {/each}
        {#if named.length < things.length}<li>{t('viewport.sectionMore', { count: things.length - named.length })}</li>{/if}
      </ul>
    {/if}
  </div>
{/if}

<style>
  .section {
    flex: none;
    align-self: flex-start;
    pointer-events: auto;
    box-sizing: border-box;
    /* Room for the view menu beside it. */
    max-width: calc(100% - 136px);
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px 6px 6px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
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
  .ways {
    display: flex;
    gap: 6px;
  }
  .ways :global(.btn) {
    min-height: 26px;
    padding: 2px 9px;
  }
  .ways :global(.btn[aria-pressed='true']) {
    border-color: var(--accent);
    color: var(--accent);
  }
  .hint {
    margin: 0;
    max-width: 460px;
    color: var(--muted);
  }
  .hint.refused {
    color: var(--bad);
  }
  .things {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin: 0;
    padding: 0;
    list-style: none;
    max-width: 560px;
  }
  .things li {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .name {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .swatch {
    flex: none;
    box-sizing: border-box;
    width: 18px;
    height: 12px;
    border: 1px solid var(--cut-line);
  }
</style>
