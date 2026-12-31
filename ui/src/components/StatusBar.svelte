<script lang="ts">
  // The bar at the bottom of the window (spec section 7): whether the
  // project is saved, its revision, what the last rebuild took (NF-02), in
  // Assemble mode how many parts stand in their places (F-111), the model in use and where it runs, and the connections under way, with a
  // click to their log (F-304), and the programs from outside that are
  // connected (F-310), and the test of a model under way (F-312). On the project's plan, what the assistant
  // cost this month (F-305) takes the place of the rebuild and the places. It
  // shows the core's slices as they are.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { AppInfo } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { count, monthName, usd } from '../lib/costs';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { monthCost } from '../lib/plan-page';
  import { modelInUse, openHosts, rebuildLine, rebuildTitle } from '../lib/status';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  let { info }: { info: AppInfo | null } = $props();
  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const model = $derived(modelInUse(core));
  /** How many parts stand somewhere, each at every one of its places (F-111). */
  const placed = $derived(core.places.filter((place) => place.pose !== null).length);
  /** What the assistant cost this month, on the project's plan (F-901). */
  const cost = $derived(view.planOpen && core.project ? monthCost(core.costs) : null);
  const open = $derived(core.privacy.connections.filter((c) => c.open));

  $effect.pre(() =>
    actions.register({
      id: 'status.connections',
      label: () => 'status.connections',
      title: () => (open.length > 0 ? 'status.connections.openTitle' : 'status.connections.title'),
      params: () => ({ hosts: openHosts(open) }),
      run: () => view.openSettings('privacy'),
    }),
  );
</script>

<footer class="status" aria-label={t('status.label')}>
  {#if core.project}
    {#if core.project.save_error}
      <span class="saved bad" title={core.project.save_error.detail}>
        <span class="dot" aria-hidden="true"></span>
        {t('status.saveFailed', { reason: failureMessage(core.project.save_error.code) })}
      </span>
      <span class="report"><ActionButton id="problem.open" variant="text" /></span>
    {:else}
      <span class="saved" class:unsaved={!core.project.saved}>
        <span class="dot" aria-hidden="true"></span>
        {core.project.saved ? t('status.saved') : t('status.unsaved')}
      </span>
    {/if}
    <span class="num" title={t('status.revisionTitle')}>{t('status.revision', { revision: core.project.revision })}</span>
    {#if core.rebuild && !view.planOpen}
      <span class="num" title={rebuildTitle(core.rebuild)}>{rebuildLine(core.rebuild)}</span>
    {/if}
    {#if view.mode === 'assemble' && placed > 0 && !view.planOpen}
      <span class="num">{placed === 1 ? t('status.placedOne') : t('status.placed', { count: placed })}</span>
    {/if}
  {:else}
    <span>{t('status.noProject')}</span>
  {/if}
  <!-- The live region stays in the page, so a screen reader announces the text when it appears. -->
  <span class="live" role="status">{core.pending > 0 ? t('status.working') : ''}</span>
  <span class="fill"></span>
  {#if cost}
    <span
      class="num"
      title={[
        t('status.monthTitle', { month: monthName(core.costs.month) }),
        ...(cost.unpriced_tokens > 0 ? [t('cost.unpriced', { count: count(cost.unpriced_tokens) })] : []),
      ].join(' ')}>{t('status.month', { cost: usd(cost.cost_usd) })}</span
    >
  {/if}
  <span class="model" title={model?.id}>
    {#if model}
      {t('status.model')} <span class="name">{model.name}</span>{#if model.where}<span class="where">· {t(model.where)}</span>{/if}
    {:else}
      {t('status.noModel')}
    {/if}
  </span>
  <!-- F-304: always in view while the mode is on; it opens the privacy settings. -->
  {#if core.privacy.local_only}
    <span class="local-only"><ActionButton id="settings.section.privacy" variant="text">{t('status.localOnly')}</ActionButton></span>
  {/if}
  <!-- NF-15: in view while a program from outside is connected; it opens their settings. -->
  {#if core.clients.connected.length > 0}
    <span class="programs"><ActionButton id="status.programs" variant="text" /></span>
  {/if}
  <!-- F-312: in view while a model is tested, since it can cost money; it opens the test. -->
  {#if core.benchmark.running}
    <span class="programs"><ActionButton id="status.benchmark" variant="text" /></span>
  {/if}
  <span class="connections">
    <ActionButton id="status.connections" variant="text">
      {#if open.length > 0}<span class="dot" aria-hidden="true"></span>{/if}
      {open.length === 0
        ? t('status.connections.none')
        : open.length === 1
          ? t('status.connections.one')
          : t('status.connections.some', { count: open.length })}
    </ActionButton>
  </span>
  <span>{t('status.units')}</span>
  <span class="language"><ActionButton id="language.toggle" variant="text" /></span>
  {#if info}<span class="num">{t('status.version', { version: info.version })}</span>{/if}
</footer>

<style>
  .status {
    min-height: 28px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 18px;
    padding: 4px 14px;
    box-sizing: border-box;
    background: var(--panel);
    border-top: 1px solid var(--border);
    font-size: 12px;
    color: var(--muted);
  }
  .fill {
    flex: 1;
  }
  .bad {
    color: var(--bad);
  }
  .saved {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    flex: none;
  }
  .unsaved .dot {
    background: var(--warn);
  }
  .bad .dot {
    background: var(--bad);
  }
  /* A model's id can be long, as a local one with its variant. */
  .model {
    display: inline-flex;
    gap: 4px;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
  }
  .local-only :global(.tb) {
    padding: 0 6px;
    line-height: 18px;
    font-size: 12px;
    color: var(--accent);
    border: 1px solid currentColor;
    border-radius: 9px;
  }
  .connections :global(.tb) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .report :global(.tb),
  .programs :global(.tb),
  .connections :global(.tb),
  .language :global(.tb) {
    /* 18 px high, so the 28 px bar keeps its height. */
    padding: 0 6px;
    line-height: 18px;
    font-size: 12px;
    color: var(--muted);
  }
  /* An empty live region takes no gap in the row. */
  .live:empty {
    margin-inline-start: -18px;
  }
</style>
