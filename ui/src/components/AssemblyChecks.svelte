<script lang="ts">
  // The assembly's own rows above the checks of its parts (spec section 7,
  // "Modes"): whether every part stands where the layout puts it, which
  // parts run into each other or come nearer than the user wants (F-112),
  // and what the app cannot check yet, so that a green row is never taken
  // for more than it says. Show marks a finding in the view. A finding holds
  // no part's status: it is about where the parts stand. In the other modes
  // the rows stand here only while something is in the way.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { clashDetail, clashKey, clashLabel, clashSummary, sideName, toggleClash, touchLine } from '../lib/collisions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { placesCheck } from '../lib/inspector';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { jumpTo } from '../lib/reveal';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ClearanceField from './ClearanceField.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  /** How many findings the list shows before the user asks for the rest. */
  const FIRST = 8;

  const check = $derived(placesCheck(core));
  const summary = $derived(clashSummary(core.collisions));
  const touching = $derived(touchLine(core.collisions));
  let all = $state(false);
  const findings = $derived(core.collisions.findings);
  const listed = $derived(all ? findings : findings.slice(0, FIRST));
  let summaryRow = $state<HTMLElement>();

  const showId = (key: string) => `clash.show.${key}`;
  /** Why no finding shows now: the view has a change that waits, or the one of an open form. */
  const whyNotShown = (): MessageKey | null => {
    if (core.pendingChange !== null || core.fixPreviewed) return 'design.waiting';
    return menu.draft === null ? null : 'clash.whyDraft';
  };
  // Each Show button is an action, so the palette lists it (NF-20). It is
  // registered before the list draws the button, which looks it up.
  $effect.pre(() => {
    const removes = findings.map((found) => {
      const key = clashKey(found);
      return actions.register({
        id: showId(key),
        label: () => 'checks.showFaces',
        title: () => 'clash.showTitle',
        params: () => ({ a: sideName(found.a), b: sideName(found.b) }),
        enabled: () => whyNotShown() === null,
        why: whyNotShown,
        pressed: () => view.mode === 'assemble' && view.clash === key,
        run: () => toggleClash(view, found),
      });
    });
    removes.push(
      actions.register({
        id: 'clash.all',
        label: () => (all ? 'clash.fewer' : 'clash.all'),
        params: () => ({ count: String(core.collisions.findings.length) }),
        palette: false,
        run: () => (all = !all),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The Interference button of the tool bar asks for these rows.
  $effect(() => {
    if (view.reveal !== 'collisions' || !summaryRow) return;
    untrack(() => (view.reveal = null));
    void tick().then(() => summaryRow && jumpTo(summaryRow));
  });
</script>

<div class="head"><span class="name">{t('assembly.title')}</span></div>
<ul>
  {#if view.mode === 'assemble'}
    <li data-check="places" data-status={check.status}>
      <span class={['badge', check.status]} aria-hidden="true"></span>
      <span class="label">{t('assembly.places')}</span>
      <span class="detail">{check.detail}</span>
      {#if check.action}<ActionButton id={check.action} variant="text">{t(check.status === 'fail' ? 'assembly.change' : 'assembly.place')}</ActionButton>{/if}
      <span class="status">{t(check.status === 'none' ? 'checks.status.notChecked' : `checks.status.${check.status}`)}</span>
    </li>
  {/if}
  {#if core.collisions.state !== 'nothing'}
    <li data-check="collisions" data-state={core.collisions.state} data-status={summary.status} tabindex="-1" bind:this={summaryRow}>
      <span class={['badge', summary.status]} aria-hidden="true"></span>
      <span class="label">{t('clash.title')}</span>
      <span class="detail" role="status">{summary.detail}</span>
      {#if view.mode === 'assemble'}<ClearanceField />{:else}<ActionButton id="layout.interference" variant="text">{t('clash.look')}</ActionButton>{/if}
      <span class="status">{t(summary.status === 'none' ? 'checks.status.notChecked' : `checks.status.${summary.status}`)}</span>
    </li>
  {/if}
  {#if view.mode === 'assemble'}
    {#each listed as found (clashKey(found))}
      {@const status = found.kind === 'overlap' ? 'fail' : 'warn'}
      <li data-check="collision" data-status={status} tabindex="-1">
        <span class={['badge', status]} aria-hidden="true"></span>
        <span class="label">{clashLabel(found)}</span>
        <span class="detail">{clashDetail(found)}</span>
        <ActionButton id={showId(clashKey(found))} variant="text" />
        <span class="status">{t(`checks.status.${status}`)}</span>
      </li>
    {/each}
    {#if findings.length > FIRST}
      <li><ActionButton id="clash.all" variant="text" /></li>
    {/if}
    {#each core.collisions.not_compared as { places, message } (places.join())}
      <li data-check="not_compared" data-status="not_checked">
        <span class="badge none" aria-hidden="true"></span>
        <span class="label">{t('clash.notCompared')}</span>
        <span class="detail">{t('clash.notComparedWhy', { places: places.join(', '), why: message })}</span>
        <span class="status">{t('checks.status.notChecked')}</span>
      </li>
    {/each}
    {#if touching}
      <li data-check="touching" data-status="pass">
        <span class="badge pass" aria-hidden="true"></span>
        <span class="label">{t('clash.touching')}</span>
        <span class="detail">{t('clash.touchingDetail', { pairs: touching })}</span>
        <span class="status">{t('checks.status.pass')}</span>
      </li>
    {/if}
    <li data-check="later" data-status="not_checked">
      <span class="badge none" aria-hidden="true"></span>
      <span class="label">{t('assembly.later')}</span>
      <span class="detail">{t('assembly.laterDetail')}</span>
      <span class="status">{t('checks.status.notChecked')}</span>
    </li>
  {/if}
</ul>

<style>
  /* The rows are drawn as those of the parts are (see IssuesList). */
  .head {
    display: flex;
    align-items: center;
    min-height: 30px;
    padding: 2px 8px 0;
  }
  .name {
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 4px;
  }
</style>
