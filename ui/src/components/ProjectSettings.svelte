<script lang="ts">
  // The open project's settings on one page (spec section 7, "Settings"):
  // its name, scale and units, what it is made for with the fit table that
  // target pins, what the user decided for all of it, and how fine its
  // exports are (F-702). What has a place of its own to change it opens
  // there: the settings give way first, since that place is behind them.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { asText, scaleIn } from '../lib/menu/imports';
  import { nozzleLabel } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ExportResolution from './ExportResolution.svelte';
  import ExpressionField from './ExpressionField.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const project = $derived(core.project);
  const made = $derived(project?.made_for ?? null);
  const target = $derived(made?.target ?? null);
  const refused = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    return tool === 'set_scale' && result && !result.ok ? result : null;
  });

  /** Closes the settings, and then runs `next` on the window behind them. */
  function leave(next: () => void): void {
    view.closeDialog();
    void tick().then(next);
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'settings.project.target',
        label: () => 'projectSettings.change',
        title: () => 'target.choose',
        palette: false,
        run: () => leave(() => actions.run('target.choose')),
      }),
      actions.register({
        id: 'settings.project.decisions',
        label: () => 'projectSettings.show',
        title: () => 'projectSettings.showDecisions',
        palette: false,
        run: () => leave(() => view.showTree('decisions')),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if !project}
  <p class="empty">{t('projectSettings.none')}</p>
{:else}
  <div class="card" role="group" aria-labelledby="settings-project-self">
    <div class="head"><h4 id="settings-project-self">{t('projectSettings.project')}</h4></div>
    <dl>
      <!-- The name comes from the project's file and shows as text (F-810). -->
      <div><dt>{t('projectSettings.name')}</dt><dd>{project.name}</dd></div>
      <div>
        <dt>{t('reference.scale')}</dt>
        <dd class="scale">
          <span>1 :</span>
          <span class="field">
            <ExpressionField
              value={asText(core.imports.one_to)}
              label={t('reference.scale')}
              commit={(text) => core.edit('set_scale', { one_to: scaleIn(text) ?? text }, t('edit.scale', { one_to: text }))}
            />
          </span>
        </dd>
      </div>
      <div><dt>{t('projectSettings.units')}</dt><dd>{t('projectSettings.mm')}</dd></div>
      <div>
        <dt>{t('projectSettings.remembers')}</dt>
        <dd>
          {core.decisions.length === 0
            ? t('projectSettings.noDecisions')
            : t(core.decisions.length === 1 ? 'projectSettings.decision' : 'projectSettings.decisions', { count: core.decisions.length })}
        </dd>
        <ActionButton id="settings.project.decisions" variant="text" />
      </div>
    </dl>
    {#if refused?.error?.code === 'INVALID_INPUT'}
      <p class="bad" role="status">{t('reference.scaleWrong')}</p>
    {:else if refused}<EditResultLine result={refused} />{/if}
    <p class="note">{t('projectSettings.scaleAbout')}</p>
  </div>

  <div class="card" role="group" aria-labelledby="settings-project-target">
    <div class="head">
      <h4 id="settings-project-target">{t('target.ofProject')}</h4>
      <ActionButton id="settings.project.target" variant="text" tone="secondary" />
    </div>
    {#if target}
      <dl>
        <div><dt>{t('target.printer')}</dt><dd>{target.printer.name}</dd></div>
        <div><dt>{t('target.nozzleField')}</dt><dd>{nozzleLabel(target.nozzle_mm, target.nozzle_material, t)}</dd></div>
        <div><dt>{t('target.plate')}</dt><dd>{target.plate.name}</dd></div>
        <div><dt>{t('target.material')}</dt><dd>{target.material.name}</dd></div>
        <div>
          <dt>{t('projectSettings.fitTable')}</dt>
          <dd><span class="dot" class:ok={target.calibrated}></span>{t(target.calibrated ? 'calibration.calibrated' : 'calibration.default')}</dd>
          {#if !target.calibrated}
            <ActionButton id="settings.section.printers" variant="text">{t('projectSettings.calibrate')}</ActionButton>
          {/if}
        </div>
      </dl>
      <p class="note">{t('projectSettings.pinned')}</p>
    {:else if made}
      <p class="bad">{t('target.broken', { reason: made.error ?? '' })}</p>
    {:else}
      <p class="note">{t('target.none')}</p>
    {/if}
  </div>

  <ExportResolution />
{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 12px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
  }
  dl {
    margin: 0;
    display: flex;
    flex-direction: column;
  }
  dl > div {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 30px;
  }
  dl > div + div {
    border-top: 1px solid var(--divider);
  }
  dt {
    width: 130px;
    flex: none;
    color: var(--muted);
  }
  dd {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
  }
  dl :global(.tb) {
    flex: none;
    color: var(--accent);
  }
  .scale {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .field {
    width: 80px;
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
  .note,
  .empty {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .empty {
    font-size: 13px;
  }
  .bad {
    margin: 0;
    color: var(--bad);
  }
</style>
