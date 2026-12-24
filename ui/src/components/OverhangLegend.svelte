<script lang="ts">
  // What the colours of the overhang map mean (F-600): a scale from a wall
  // to a ceiling with the limit in it, so no colour has to be known by heart
  // and none is the only thing that tells the sides of the limit apart.
  import { locale, t } from '../lib/i18n/index.svelte';
  import { mapSteps } from '../lib/viewport/overhang';

  let {
    limit,
  }: {
    /** The steepest overhang that prints without support, in degrees from the vertical. */
    limit: number;
  } = $props();

  const degrees = (value: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: 0 }).format(value);
  const steps = $derived(mapSteps(limit));
  const colors = $derived(steps.slice(0, -1).map((from, i) => ({ from, to: steps[i + 1]!, color: `var(--overhang-${i + 1})` })));
</script>

<section class="legend" aria-label={t('analyze.legend')}>
  <h3>{t('analyze.legendTitle')}</h3>
  <ul class="scale">
    {#each colors as { from, to, color } (from)}
      <li class:past={from >= limit} style:background={color} data-step={`${degrees(from)}-${degrees(to)}`}>
        <span class="said">{t(from >= limit ? 'analyze.legendPast' : 'analyze.legendUpTo', { from: degrees(from), to: degrees(to) })}</span>
      </li>
    {/each}
  </ul>
  <div class="ticks" aria-hidden="true">
    {#each steps as step, i (step)}
      <span class:limit={step === limit} style:left={`${(100 * i) / (steps.length - 1)}%`}>{t('analyze.degrees', { angle: degrees(step) })}</span>
    {/each}
  </div>
  <div class="sides" aria-hidden="true">
    <span>{t('analyze.legendPrints')}</span>
    <span>{t('analyze.legendNeeds')}</span>
  </div>
  <p><span class="swatch" aria-hidden="true"></span>{t('analyze.legendNone')}</p>
</section>

<style>
  /* Below the view menu, as the mockup draws it. */
  .legend {
    flex: none;
    align-self: flex-end;
    box-sizing: border-box;
    width: min(280px, 100%);
    padding: 8px 14px 9px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  h3 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
  }
  .scale {
    display: flex;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .scale li {
    position: relative;
    flex: 1;
    height: 14px;
  }
  /* The limit parts the scale in two. */
  .scale li.past:not(.past ~ .past)::before {
    content: '';
    position: absolute;
    top: -3px;
    bottom: -4px;
    left: -2px;
    width: 2px;
    background: var(--text);
  }
  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .ticks {
    position: relative;
    height: 16px;
    margin-top: 4px;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .ticks span {
    position: absolute;
    transform: translateX(-50%);
  }
  .ticks .limit {
    font-weight: 600;
    color: var(--text);
  }
  .sides {
    display: flex;
    gap: 8px;
    color: var(--muted);
  }
  .sides span {
    flex: 1;
    text-align: center;
  }
  p {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 6px 0 0;
    color: var(--muted);
  }
  .swatch {
    flex: none;
    width: 14px;
    height: 10px;
    background: var(--overhang-0);
    border: 1px solid var(--border);
  }
</style>
