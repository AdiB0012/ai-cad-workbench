<script lang="ts">
  // What Balance shows in Analyze mode (F-406, F-608; docs/architecture.md,
  // "The vehicle's balance"): what the whole car weighs and what is missing
  // from that, what each axle carries, what pushing the battery does to it,
  // and how long the cables have to be. The core works all of it out. A push
  // shows as a ghost and in every number, and moves nothing in the project
  // until the user keeps it: then it is one undo step.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { massText } from '../lib/analyze-results';
  import {
    accessOf,
    balanceThen,
    centreLines,
    endKey,
    exactText,
    missingRows,
    pushCalls,
    pushText,
    reachOf,
    splitText,
    stepText,
    sumLines,
    tenths,
    thingAt,
    wantedText,
  } from '../lib/balance';
  import type { BatteryView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import CableList from './CableList.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import WantedSplit from './WantedSplit.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  const draft = new Draft(core, menu, () => pushCalls(core.balance, view.pushed));
  /** As the change on its way leaves it, and else as it is. */
  const then = $derived(balanceThen(core, menu.draft));
  const shown = $derived(then ?? core.balance);
  const axles = $derived(shown.axles);
  const split = $derived(axles.state === 'two' ? axles.split : null);
  const missing = $derived(missingRows(shown));
  /** What it was, where a change on its way alters it. */
  const was = $derived.by(() => {
    const before = then && splitText(core.balance.axles);
    return before && before !== splitText(axles) ? before : null;
  });
  const wasMass = $derived(then && core.balance.all && shown.all && massText(core.balance.all.mass_g) !== massText(shown.all.mass_g) ? massText(core.balance.all.mass_g) : null);

  const at = (battery: BatteryView): number => (view.pushed?.place === battery.place ? view.pushed.mm : 0);
  const push = (battery: BatteryView, mm: number): void => {
    view.pushed = { place: battery.place, mm };
  };
  const wantedId = (battery: BatteryView) => `balance.toWanted.${battery.place}`;
  const pushable = $derived(core.balance.axles.state === 'two' ? core.balance.batteries.filter(({ moves }) => moves) : []);

  /** Why a battery cannot go to the wanted split, or `null` when it can. */
  function whyNotWanted({ place }: BatteryView): MessageKey | null {
    const now = core.balance.batteries.find((one) => one.place === place);
    if (core.balance.wanted_pct === null) return 'balance.whyNoWanted';
    if (now?.points_per_10_mm == null) return 'balance.battery.noMass';
    if (now.to_wanted_mm === null) return 'balance.whyTooFar';
    return Math.abs(now.to_wanted_mm) < 0.05 ? 'balance.whyThere' : lockedBy(core);
  }

  async function keep(): Promise<void> {
    const { pushed } = view;
    const battery = core.balance.batteries.find(({ place }) => place === pushed?.place);
    if (!pushed || !battery) return;
    const kept = await draft.send(t('balance.pushEdit', { battery: thingAt(core, battery), by: pushText(pushed.mm) }));
    if (kept && view.pushed === pushed) view.pushed = null;
  }

  $effect.pre(() => {
    const removes = pushable.map((battery) =>
      actions.register({
        id: wantedId(battery),
        label: () => 'balance.toWanted',
        title: () => 'balance.toWantedTitle',
        params: () => ({ battery: thingAt(core, battery) }),
        enabled: () => whyNotWanted(battery) === null,
        why: () => whyNotWanted(battery),
        run: () => {
          const to = core.balance.batteries.find(({ place }) => place === battery.place)?.to_wanted_mm;
          if (to != null) push(battery, Math.round(to * 10) / 10);
        },
      }),
    );
    const pushed = () => view.pushed !== null && view.pushed.mm !== 0;
    removes.push(
      actions.register({
        id: 'balance.keep',
        label: () => 'balance.keep',
        title: () => 'balance.keepTitle',
        enabled: () => pushed() && draft.ready,
        why: () => (pushed() ? lockedBy(core) : 'balance.whyNotPushed'),
        run: () => void keep(),
      }),
      actions.register({
        id: 'balance.back',
        label: () => 'balance.back',
        title: () => 'balance.backTitle',
        enabled: pushed,
        why: () => 'balance.whyNotPushed',
        run: () => (view.pushed = null),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
  // A battery that is gone, or a change that waits for the user, ends the push. So does leaving Balance.
  $effect(() => {
    const [gone, held] = [!pushable.some(({ place }) => place === view.pushed?.place), core.pendingChange !== null];
    if (gone || held) untrack(() => (view.pushed = null));
  });
  $effect(() => () => {
    view.pushed = null;
  });
</script>

{#snippet lines(of: [string, string][])}
  <dl>
    {#each of as [label, value] (label)}<div><dt>{label}</dt><dd>{value}</dd></div>{/each}
  </dl>
{/snippet}

<div class="results" data-results="balance">
  <div class="head">
    <h2>{t('analyze.balance')}</h2>
    <p>{t('balance.subtitle')}</p>
  </div>
  <section class="card" aria-label={t('balance.weight')} data-card="weight">
    <h3>{t('balance.weight')}</h3>
    {#if shown.all}
      <p class="main"><span>{t(missing.length > 0 || shown.waits ? 'balance.soFar' : 'balance.whole')}</span> <strong>{massText(shown.all.mass_g)}</strong></p>
      {#if wasMass}<p class="was">{t('balance.was', { was: wasMass })}</p>{/if}
      {@render lines(sumLines(shown))}
    {:else}
      <p class="why">{t(shown.placed ? 'balance.noWeight' : 'balance.nothing')}</p>
    {/if}
    {#if shown.waits}<p class="why" role="status">{t('balance.waits')}</p>{/if}
    {#if missing.length > 0}
      <p class="lacks"><span class="dot" aria-hidden="true"></span>{t('balance.incomplete')}</p>
      <ul class="missing">
        {#each missing as { key, name, why } (key)}<li><strong>{name}</strong>: {why}</li>{/each}
      </ul>
    {/if}
  </section>
  {#if shown.placed}
    <section class="card" aria-label={t('balance.axles')} data-card="axles">
      <h3>{t('balance.axles')}</h3>
      {#if axles.state !== 'two'}
        <p class="why">{t(axles.state === 'more' ? 'balance.moreAxles' : 'balance.noAxles')}</p>
      {:else}
        {#if split}
          <p class="main" aria-live="polite"><span>{t('balance.front')} : {t('balance.rear')}</span> <strong>{splitText(axles)}</strong></p>
          {#if was}<p class="was">{t('balance.was', { was })}</p>{/if}
          <div class="bar" aria-hidden="true">
            <span class="front" style:width={`${Math.min(100, Math.max(0, split.front_pct))}%`}></span>
            {#if shown.wanted_pct !== null}<span class="aim" style:left={`${shown.wanted_pct}%`}></span>{/if}
          </div>
          <div class="ends">
            <span>{t('balance.front')}<br />{t('balance.share', { share: tenths(split.front_pct), mass: Math.round(split.front_g) })}</span>
            <span>{t('balance.rear')}<br />{t('balance.share', { share: tenths(100 - split.front_pct), mass: Math.round(split.rear_g) })}</span>
          </div>
        {/if}
        <WantedSplit />
        {#if split && shown.wanted_pct !== null}
          <p class="wants" data-status={shown.off_points === null ? 'pass' : 'warn'}><span class={['dot', { ok: shown.off_points === null }]} aria-hidden="true"></span>{wantedText(shown)}</p>
        {/if}
        {#if axles.centre}
          <h3 class="next">{t('analyze.centre')}</h3>
          {@render lines(centreLines(axles))}
        {/if}
      {/if}
    </section>
  {/if}
  {#each shown.batteries as battery (endKey(battery))}
    {@const name = thingAt(core, battery)}
    {@const access = accessOf(core, battery)}
    {@const now = core.balance.batteries.find(({ place }) => place === battery.place)}
    <section class="card" aria-label={name} data-card="battery" data-battery={battery.place}>
      <h3>{name}</h3>
      <p class="step">{stepText(battery)}</p>
      {#if now && battery.moves && core.balance.axles.state === 'two'}
        {@const [least, most] = reachOf(core.balance.axles, now)}
        <label class="push">
          <input
            type="range"
            min={least}
            max={most}
            step="1"
            value={at(battery)}
            disabled={lockedBy(core) !== null}
            aria-label={t('balance.battery.push', { battery: name })}
            aria-valuetext={pushText(at(battery))}
            oninput={(event) => push(battery, Number(event.currentTarget.value))}
          />
          <span class="num">{pushText(at(battery))}</span>
        </label>
        <div class="buttons">
          <ActionButton id={wantedId(battery)} variant="text" />
          {#if at(battery) !== 0}
            <ActionButton id="balance.keep" variant="text" />
            <ActionButton id="balance.back" variant="text" />
          {/if}
        </div>
        {#if at(battery) !== 0}
          {#if draft.shown?.result && (draft.shown.result.error || draft.shown.result.warnings.length > 0)}<EditResultLine result={draft.shown.result} layout />{/if}
          <p class="hint">{t('balance.battery.keepNote')}</p>
        {/if}
      {:else if !battery.moves}
        <p class="hint">{t('balance.battery.held')}</p>
      {/if}
      <p class="access" data-status={access.status}><span class={['dot', { ok: access.status === 'pass', none: access.status === 'none' }]} aria-hidden="true"></span>{access.text}</p>
    </section>
  {/each}
  <CableList {shown} />
  {#if exactText(shown)}<p class="exact"><strong>{t('analyze.exactness')}</strong>{exactText(shown)}</p>{/if}
</div>

<style>
  .results {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .head p {
    margin: 3px 0 0;
    color: var(--muted);
  }
  .card {
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
    padding: 8px 12px 10px;
  }
  h3 {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .next {
    margin-top: 6px;
  }
  .main {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px 12px;
    margin: 0;
    padding: 2px 0 4px;
  }
  .main strong {
    margin-left: auto;
    font-size: 18px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .was {
    margin: -4px 0 4px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .why,
  .step,
  .hint,
  .access,
  .wants,
  .lacks {
    margin: 0;
    padding: 2px 0;
    overflow-wrap: anywhere;
  }
  .hint {
    font-size: 12px;
    color: var(--muted);
  }
  dl {
    margin: 0;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
    padding: 4px 0;
  }
  dt {
    max-width: 60%;
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-width: 0;
    text-align: right;
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
  .missing {
    margin: 0;
    padding: 2px 0 2px 15px;
    list-style: none;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .missing li {
    padding: 2px 0;
  }
  .missing strong {
    font-weight: 500;
  }
  /* The front axle on the left, as in "43 : 57". The mark is where it should end. */
  .bar {
    position: relative;
    height: 10px;
    margin: 2px 0 6px;
    border-radius: 5px;
    background: var(--sunken);
    border: 1px solid var(--border);
  }
  .front {
    display: block;
    height: 100%;
    border-radius: 5px 0 0 5px;
    background: var(--accent);
  }
  .aim {
    position: absolute;
    top: -4px;
    bottom: -4px;
    width: 2px;
    margin-left: -1px;
    background: var(--text);
  }
  .ends {
    display: flex;
    justify-content: space-between;
    padding-bottom: 4px;
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .ends > :last-child {
    text-align: right;
  }
  .push {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }
  .push input {
    flex: 1;
    min-width: 0;
    accent-color: var(--accent);
  }
  .push .num {
    flex: 0 0 96px;
    text-align: right;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    margin-left: -6px;
  }
  .buttons :global(.tb) {
    padding: 3px 6px;
    font-weight: 500;
    color: var(--accent);
  }
  .buttons :global(.tb[aria-disabled='true']),
  .buttons :global(.tb:disabled) {
    color: var(--muted);
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 8px;
    border-radius: 50%;
    background: var(--warn);
    vertical-align: 1px;
  }
  .dot.ok {
    background: var(--ok);
  }
  .dot.none {
    background: var(--muted);
  }
  .exact {
    margin: 0;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    background: var(--accent-soft);
  }
  .exact strong {
    display: block;
  }
</style>
