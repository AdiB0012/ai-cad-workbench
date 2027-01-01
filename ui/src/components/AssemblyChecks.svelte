<script lang="ts">
  // The assembly's own rows above the checks of its parts (spec section 7,
  // "Modes"): whether every part stands where the layout puts it, whether the
  // rules of the layout the project started from hold (F-411, F-413), whether
  // the wheels stand as far apart as they should and nothing hangs too low
  // (F-411), whether the weight splits between the axles as wanted and each
  // battery comes out (F-406), which parts run into each other or come
  // nearer than the user wants (F-112), which components lack the room they need (F-404, F-407),
  // what the parts run into while the joints move (F-113), what no key, no
  // soldering iron and no straight way reaches (F-112), and what the app
  // cannot check yet, so that a green row is never taken for more than it
  // says. Show marks a finding in the view. A finding holds no part's status:
  // it is about where the parts stand. In the other modes the rows stand here
  // only while something is in the way.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { orderDetail, orderKey, orderLabel, orderSummary, toggleOrder } from '../lib/assembly-order';
  import { balanceRows } from '../lib/balance';
  import { clashDetail, clashKey, clashLabel, clashStatus, clashSummary, mm, roomDetail, roomLabel, roomStatus, sideName, toggleClash, touchLine } from '../lib/collisions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { placesCheck } from '../lib/inspector';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { placeName } from '../lib/names.svelte';
  import { jumpTo } from '../lib/reveal';
  import { rulesCheck } from '../lib/starting-layout';
  import { movedWords, toggleWay, wayDetail, wayKey, wayLabel, wayStatus, waySummary } from '../lib/on-the-way';
  import { vehicleRows } from '../lib/vehicle';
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
  /** The rules of the layout the project started from, which hold the wheelbase and the gears too. */
  const rules = $derived(core.layout && rulesCheck(core.layout));
  const partAt = (place: string) => core.places.find((one) => one.place === place)?.part ?? place;
  /** What the project calls each of the `places` something could not be said of. */
  const placesNamed = (places: string[]) => places.map((place) => placeName(place, partAt(place))).join(', ');
  const vehicle = $derived(vehicleRows(core.vehicle, partAt).filter((row) => view.mode === 'assemble' || row.status === 'warn'));
  /** The wanted split, and whether each battery comes out (F-406). */
  const balance = $derived(balanceRows(core).filter((row) => view.mode === 'assemble' || row.status === 'warn'));
  const summary = $derived(clashSummary(core.collisions));
  const touching = $derived(touchLine(core.collisions));
  let all = $state(false);
  const findings = $derived(core.collisions.findings);
  const listed = $derived(all ? findings : findings.slice(0, FIRST));
  const order = $derived(orderSummary(core.assemblyOrder));
  const stuck = $derived(core.assemblyOrder.findings);
  let allStuck = $state(false);
  const listedStuck = $derived(allStuck ? stuck : stuck.slice(0, FIRST));
  const ways = $derived(waySummary(core.onTheWay));
  const passes = $derived(core.onTheWay.findings);
  /** The smallest gap, which is no finding of its own while it is one of the list. */
  const nearest = $derived(core.onTheWay.nearest && !passes.some((found) => wayKey(found) === wayKey(core.onTheWay.nearest!)) ? core.onTheWay.nearest : null);
  let allPasses = $state(false);
  const listedPasses = $derived(allPasses ? passes : passes.slice(0, FIRST));
  /** What could not be looked at on the way, but for what the collisions name already. */
  const notMoved = $derived(
    core.onTheWay.not_compared.filter(({ places }) => !core.collisions.not_compared.some((one) => one.places.join() === places.join())),
  );
  /** What the collisions could not look at either stands with them. */
  const notLooked = $derived(
    core.assemblyOrder.not_looked_at.filter(({ places }) => !core.collisions.not_compared.some((one) => one.places.join() === places.join())),
  );
  let summaryRow = $state<HTMLElement>();

  const showId = (key: string) => `clash.show.${key}`;
  /** Why no finding shows now: the view has a change that waits, or the one of an open form. */
  const whyNotShown = (): MessageKey | null => {
    if (core.waits !== null) return core.waits;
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
    for (const found of stuck) {
      const key = orderKey(found);
      removes.push(
        actions.register({
          id: showId(key),
          label: () => 'checks.showFaces',
          title: () => 'order.showTitle',
          params: () => ({ what: sideName(found.what) }),
          enabled: () => whyNotShown() === null,
          why: whyNotShown,
          pressed: () => view.mode === 'assemble' && view.clash === key,
          run: () => toggleOrder(view, found),
        }),
      );
    }
    for (const found of [...passes, ...(nearest ? [nearest] : [])]) {
      const key = wayKey(found);
      removes.push(
        actions.register({
          id: showId(key),
          label: () => 'checks.showFaces',
          title: () => 'way.showTitle',
          params: () => ({ a: sideName(found.a), b: sideName(found.b), moved: movedWords(found.asked, core) }),
          enabled: () => whyNotShown() === null,
          why: whyNotShown,
          pressed: () => view.mode === 'assemble' && view.clash === key,
          run: () => toggleWay(view, found),
        }),
      );
    }
    removes.push(
      actions.register({
        id: 'way.all',
        label: () => (allPasses ? 'clash.fewer' : 'clash.all'),
        params: () => ({ count: String(core.onTheWay.findings.length) }),
        palette: false,
        run: () => (allPasses = !allPasses),
      }),
      actions.register({
        id: 'clash.all',
        label: () => (all ? 'clash.fewer' : 'clash.all'),
        params: () => ({ count: String(core.collisions.findings.length) }),
        palette: false,
        run: () => (all = !all),
      }),
      actions.register({
        id: 'order.all',
        label: () => (allStuck ? 'clash.fewer' : 'clash.all'),
        params: () => ({ count: String(core.assemblyOrder.findings.length) }),
        palette: false,
        run: () => (allStuck = !allStuck),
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
  {#if view.mode === 'assemble' && core.parts.length > 0}
    <li data-check="places" data-status={check.status}>
      <span class={['badge', check.status]} aria-hidden="true"></span>
      <span class="label">{t('assembly.places')}</span>
      <span class="detail">{check.detail}</span>
      {#if check.action}<ActionButton id={check.action} variant="text">{t(check.status === 'fail' ? 'assembly.change' : 'assembly.place')}</ActionButton>{/if}
      <span class="status">{t(check.status === 'none' ? 'checks.status.notChecked' : `checks.status.${check.status}`)}</span>
    </li>
  {/if}
  {#if rules && (view.mode === 'assemble' || rules.status === 'warn')}
    <li data-check="layout" data-status={rules.status}>
      <span class={['badge', rules.status]} aria-hidden="true"></span>
      <span class="label">{t('layouts.check')}</span>
      <span class="detail">{rules.detail}</span>
      <ActionButton id="layout.rules" variant="text">{t('clash.look')}</ActionButton>
      <span class="status">{t(`checks.status.${rules.status}`)}</span>
    </li>
  {/if}
  {#each vehicle as row (row.key)}
    <li data-check={row.key} data-status={row.status}>
      <span class={['badge', row.status]} aria-hidden="true"></span>
      <span class="label">{row.label}</span>
      <span class="detail">{row.detail}</span>
      {#if row.place}<ActionButton id={`layout.place.${row.place}`} variant="text">{t('assembly.change')}</ActionButton>{/if}
      <span class="status">{t(row.status === 'none' ? 'checks.status.notChecked' : `checks.status.${row.status}`)}</span>
    </li>
  {/each}
  {#each balance as row (row.key)}
    <li data-check={row.key} data-status={row.status}>
      <span class={['badge', row.status]} aria-hidden="true"></span>
      <span class="label">{row.label}</span>
      <span class="detail">{row.detail}</span>
      <ActionButton id="analyze.balance" variant="text">{t('clash.look')}</ActionButton>
      <span class="status">{t(row.status === 'none' ? 'checks.status.notChecked' : `checks.status.${row.status}`)}</span>
    </li>
  {/each}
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
    {#each core.collisions.no_room as found (found.place)}
      {@const status = roomStatus(found)}
      <li data-check="no_room" data-status={status} tabindex="-1">
        <span class={['badge', status]} aria-hidden="true"></span>
        <span class="label">{roomLabel(found)}</span>
        <span class="detail">{roomDetail(found)}</span>
        <ActionButton id={`layout.place.${found.place}`} variant="text">{t('assembly.change')}</ActionButton>
        <span class="status">{t(`checks.status.${status}`)}</span>
      </li>
    {/each}
    {#each listed as found (clashKey(found))}
      {@const status = clashStatus(found)}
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
        <span class="detail">{t('clash.notComparedWhy', { places: placesNamed(places), why: message })}</span>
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
  {/if}
  <!-- Without a joint the parts were compared where they stand, and the row says that nothing was moved. -->
  {#if view.mode === 'assemble' ? core.onTheWay.state !== 'nothing' || core.collisions.state !== 'nothing' : passes.length > 0}
    <li data-check="ways" data-state={core.onTheWay.state} data-status={ways.status}>
      <span class={['badge', ways.status]} aria-hidden="true"></span>
      <span class="label">{t('way.title')}</span>
      <span class="detail" role="status">{ways.detail}</span>
      {#if view.mode !== 'assemble'}<ActionButton id="layout.interference" variant="text">{t('clash.look')}</ActionButton>
      {:else if core.onTheWay.state === 'nothing'}<ActionButton id="layout.joint" variant="text">{t('moving.add')}</ActionButton>{/if}
      <span class="status">{t(ways.status === 'none' ? 'checks.status.notChecked' : `checks.status.${ways.status}`)}</span>
    </li>
  {/if}
  {#if view.mode === 'assemble'}
    {#each listedPasses as found (wayKey(found))}
      {@const status = wayStatus(found)}
      <li data-check="way" data-status={status} tabindex="-1">
        <span class={['badge', status]} aria-hidden="true"></span>
        <span class="label">{wayLabel(found)}</span>
        <span class="detail">{wayDetail(found, core)}</span>
        <ActionButton id={showId(wayKey(found))} variant="text" />
        <span class="status">{t(`checks.status.${status}`)}</span>
      </li>
    {/each}
    {#if passes.length > FIRST}
      <li><ActionButton id="way.all" variant="text" /></li>
    {/if}
    {#if nearest?.kind === 'close'}
      <li data-check="nearest" data-status="pass" tabindex="-1">
        <span class="badge pass" aria-hidden="true"></span>
        <span class="label">{t('way.nearest', { gap: mm(nearest.gap_mm) })}</span>
        <span class="detail">{wayDetail(nearest, core)}</span>
        <ActionButton id={showId(wayKey(nearest))} variant="text" />
        <span class="status">{t('checks.status.pass')}</span>
      </li>
    {/if}
    {#each notMoved as { places, message } (places.join())}
      <li data-check="not_moved" data-status="not_checked">
        <span class="badge none" aria-hidden="true"></span>
        <span class="label">{t('way.notMoved')}</span>
        <span class="detail">{t('clash.notComparedWhy', { places: placesNamed(places), why: message })}</span>
        <span class="status">{t('checks.status.notChecked')}</span>
      </li>
    {/each}
  {/if}
  {#if core.assemblyOrder.state !== 'nothing' && (view.mode === 'assemble' || stuck.length > 0)}
    <li data-check="order" data-state={core.assemblyOrder.state} data-status={order.status}>
      <span class={['badge', order.status]} aria-hidden="true"></span>
      <span class="label">{t('order.title')}</span>
      <span class="detail" role="status">{order.detail}</span>
      {#if view.mode !== 'assemble'}<ActionButton id="layout.interference" variant="text">{t('clash.look')}</ActionButton>{/if}
      <span class="status">{t(order.status === 'none' ? 'checks.status.notChecked' : `checks.status.${order.status}`)}</span>
    </li>
  {/if}
  {#if view.mode === 'assemble'}
    {#each listedStuck as found (orderKey(found))}
      <li data-check="stuck" data-status="warn" tabindex="-1">
        <span class="badge warn" aria-hidden="true"></span>
        <span class="label">{orderLabel(found)}</span>
        <span class="detail">{orderDetail(found)}</span>
        <ActionButton id={showId(orderKey(found))} variant="text" />
        <span class="status">{t('checks.status.warn')}</span>
      </li>
    {/each}
    {#if stuck.length > FIRST}
      <li><ActionButton id="order.all" variant="text" /></li>
    {/if}
    {#each notLooked as { places, message } (places.join())}
      <li data-check="not_looked_at" data-status="not_checked">
        <span class="badge none" aria-hidden="true"></span>
        <span class="label">{t('order.notLooked')}</span>
        <span class="detail">{t('clash.notComparedWhy', { places: placesNamed(places), why: message })}</span>
        <span class="status">{t('checks.status.notChecked')}</span>
      </li>
    {/each}
    {#if !rules}
      <li data-check="later" data-status="not_checked">
        <span class="badge none" aria-hidden="true"></span>
        <span class="label">{t('assembly.later')}</span>
        <span class="detail">{t('assembly.laterDetail')}</span>
        <span class="status">{t('checks.status.notChecked')}</span>
      </li>
    {/if}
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
