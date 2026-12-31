<script lang="ts">
  // What the part on the plate prints on, at the foot of Print prep's list
  // as the mockup draws it: the printer, its nozzle, the material and the
  // plate (F-800), and whether the fit table was measured on that printer
  // (F-501). A warning the user accepted to print with supports says to turn
  // them on in the slicer (F-900). Then what the part takes to print there,
  // as the slicer works it out (F-510). Without a part it is the project's
  // target.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { fitTable, partOnPlate } from '../lib/print-prep';
  import { supportSettings, supportTitle } from '../lib/slicing';
  import { nozzleLabel } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import SliceFacts from './SliceFacts.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const part = $derived(partOnPlate(core, view));
  const made = $derived((part ?? core.project)?.made_for ?? null);
  const target = $derived(made?.target ?? null);
  const checks = $derived(core.checks.find((c) => c.part === part?.id));
  const table = $derived(fitTable(made, checks));
  const supports = $derived(checks?.accepted.some((a) => a.supports) ?? false);
</script>

{#if core.project}
  <section class="card" aria-label={t('prep.printer')}>
    {#if target}
      <p class="printer">{target.printer.name}</p>
      <p class="what">{[nozzleLabel(target.nozzle_mm, target.nozzle_material, t), target.material.name, target.plate.name].join(' · ')}</p>
    {:else}
      <p class="printer">{made ? t('target.unreadable', { name: made.name }) : t('target.none')}</p>
    {/if}
    {#if table}
      <p class="what" data-fit-table={table.ok ? 'calibrated' : 'default'}>
        <span class={['dot', table.ok ? 'ok' : 'warn']} aria-hidden="true"></span>{t(table.text)}
      </p>
    {/if}
    {#if supports}<p class="what" data-supports title={supportTitle()}>{t('checks.supports')} {supportSettings(core.slicer)}</p>{/if}
    {#if part}<SliceFacts part={part.id} place="prep" />{/if}
    <div class="acts">
      <ActionButton id="prep.target" variant="text" />
      {#if table?.step === 'coupon'}<ActionButton id="prep.coupon" variant="text" />{/if}
      {#if table?.step === 'rest'}<ActionButton id="prep.rest" variant="text" />{/if}
      {#if table?.step === 'apply'}<ActionButton id="prep.fits" variant="text" />{/if}
    </div>
  </section>
{/if}

<style>
  .card {
    padding: 10px 12px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .printer {
    font-weight: 600;
  }
  .what {
    margin-top: 3px;
    font-size: 12px;
    color: var(--muted);
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .dot.ok {
    background: var(--ok);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 12px;
    margin-top: 6px;
  }
  .acts :global(.tb) {
    padding: 1px 3px;
    margin: 0 -3px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
</style>
