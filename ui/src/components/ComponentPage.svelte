<script lang="ts">
  // A component of the library to read (F-400, F-402): the drawing, the
  // sizes in one line each, and once, what is left to measure and where the
  // values come from. A group the component does not have is left out.
  import type { ComponentSpec, Unmeasured } from '../lib/core';
  import { lies } from '../lib/component-drawing';
  import { electricalLines, sizeLines, sizeNumber, sourcesOf, toMeasureText, zoneLines } from '../lib/component-text';
  import { t } from '../lib/i18n/index.svelte';
  import ComponentDrawing from './ComponentDrawing.svelte';
  import Icon from './Icon.svelte';

  const { spec, unmeasured }: { spec: ComponentSpec; unmeasured: readonly Unmeasured[] } = $props();

  let tall = $state(900);
  const sizes = $derived(sizeLines(spec));
  const electrical = $derived(electricalLines(spec));
  const zones = $derived(zoneLines(spec));
  const sources = $derived(sourcesOf(spec));
</script>

<svelte:window bind:innerHeight={tall} />

{#snippet confirmed()}
  <span class="ok" role="img" aria-label={t('components.isMeasured')} title={t('components.isMeasured')}><Icon name="check" size={13} /></span>
{/snippet}

{#snippet lines(rows: { label: string; value: string }[])}
  <dl>
    {#each rows as { label, value }, i (i)}
      <div><dt>{label}</dt><dd>{value}</dd></div>
    {/each}
  </dl>
{/snippet}

<div class="page">
  <section class="card drawn">
    <ComponentDrawing {spec} height={Math.round(Math.min(460, Math.max(260, tall * 0.42)))} />
    <p class="note">{t(lies(spec) ? 'components.frameLying' : 'components.frameShort')}</p>
  </section>

  <section class="card" aria-labelledby="component-sizes">
    <h4 id="component-sizes">{t('components.keySizes')}</h4>
    <dl class="sizes">
      {#each sizes as line (line.group)}
        <div data-size={line.group}>
          <dt>{t(`components.group.${line.group}`)}{#if line.measured}{@render confirmed()}{/if}</dt>
          <dd>
            {#if line.unknown}<span class="unknown">{t('components.notKnown')}</span>
            {:else if line.values.length === 0}<span class="none">{t('components.noHoles')}</span>{/if}
            {#each line.values as { value, detail }, i (i)}
              <span class="value">{value}</span>
              {#if detail}<span class="detail">{detail}</span>{/if}
            {/each}
          </dd>
        </div>
      {/each}
    </dl>
    {#if unmeasured.length > 0}
      <p class="measure" role="note">{toMeasureText(unmeasured)}</p>
    {:else}
      <p class="measure all"><Icon name="check" size={14} />{t('components.allMeasured')}</p>
    {/if}
  </section>
</div>

<div class="more">
  {#if electrical.length > 0}
    <section class="card" aria-labelledby="component-electrical">
      <h4 id="component-electrical">{t('components.group.electrical')}{#if spec.electrical?.measured}{@render confirmed()}{/if}</h4>
      {@render lines(electrical)}
    </section>
  {/if}
  {#if zones.length > 0}
    <section class="card" aria-labelledby="component-zones">
      <h4 id="component-zones">{t('components.group.keep_out')}{#if spec.keep_out?.measured}{@render confirmed()}{/if}</h4>
      {@render lines(zones)}
    </section>
  {/if}
  {#if spec.note || spec.price}
    <section class="card" aria-labelledby="component-notes">
      <h4 id="component-notes">{t('components.group.more')}</h4>
      {#if spec.note}<p>{spec.note}</p>{/if}
      {#if spec.price}{@render lines([{ label: t('components.price'), value: `${sizeNumber(spec.price.amount)} ${spec.price.currency}` }])}{/if}
    </section>
  {/if}
  {#if sources.cited.length > 0 || sources.typed || spec.license}
    <section class="card sources" aria-labelledby="component-sources">
      <h4 id="component-sources">{t('components.sources')}</h4>
      <!-- A source is text: the window opens nothing from it (F-810). -->
      {#each sources.cited as { key, title, source, groups } (key)}
        <p>
          {title}<br />
          {#if source.url}<span class="note">{source.url}</span><br />{/if}
          <span class="note">{t('components.sourceFor', { groups, checked: source.checked })}</span>
        </p>
      {/each}
      {#if sources.typed}<p>{t('components.typedFor', { groups: sources.typed })}</p>{/if}
      {#if spec.license}<p class="note">{t('components.license')}: {spec.license}</p>{/if}
    </section>
  {/if}
</div>

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(290px, 1fr);
    gap: 16px;
  }
  .more {
    margin-top: 16px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 16px;
    align-items: start;
  }
  /* The place is narrow only where the text is enlarged. */
  @container library (max-width: 620px) {
    .page {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .card {
    min-width: 0;
    box-sizing: border-box;
    padding: 14px 16px;
  }
  .drawn {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
  }
  h4 {
    margin: 0 0 8px;
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 0 0 8px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  p:last-child {
    margin-bottom: 0;
  }
  dl {
    margin: 0;
    user-select: text;
  }
  dl > div {
    display: flex;
    gap: 14px;
    padding: 7px 0;
    border-top: 1px solid var(--divider);
  }
  dl > div:first-child {
    border-top: 0;
    padding-top: 2px;
  }
  dt {
    width: 42%;
    flex: none;
    color: var(--muted);
  }
  dd {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-variant-numeric: tabular-nums;
  }
  .sizes dt {
    width: 128px;
  }
  .value,
  .detail {
    display: block;
  }
  .value {
    font-weight: 600;
  }
  .detail,
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .none {
    color: var(--muted);
  }
  .unknown {
    color: var(--warn);
  }
  .ok {
    display: inline-block;
    margin-left: 6px;
    color: var(--ok);
    vertical-align: -2px;
  }
  .measure {
    margin: 10px 0 0;
    padding: 9px 11px;
    border-radius: 8px;
    font-size: 12px;
    background: var(--warn-soft);
  }
  .measure.all {
    display: flex;
    align-items: center;
    gap: 7px;
    background: var(--ok-soft);
  }
  .measure.all :global(svg) {
    color: var(--ok);
  }
</style>
