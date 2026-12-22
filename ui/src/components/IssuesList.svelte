<script lang="ts">
  // The issues panel's checks (F-504, F-802): each part's results against
  // its target, with green, yellow and red badges. A finding that names
  // faces has a Show button, which selects them and frames them in the
  // viewport. A check that could not run shows an empty badge and why.
  // The core checks; the panel only shows its checks slice.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import {
    checkName,
    checksError,
    notCheckedDetail,
    resultDetail,
    resultLabel,
    showFaces,
    statusName,
  } from '../lib/checks';
  import type { CheckName, CheckResult, PartChecks } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { madeForLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const showId = (part: string, result: CheckResult) => `checks.show.${part}.${result.check}`;
  /**
   * The part's badge: a warning or a failure shows whatever else ran; a
   * check that could not run keeps a pass from showing green.
   */
  const partBadge = (part: PartChecks) =>
    part.worst === 'warn' || part.worst === 'fail' || part.not_checked.length === 0 ? (part.worst ?? 'none') : 'none';
  const shows = (result: CheckResult) => result.status !== 'pass' && (result.faces?.length ?? 0) > 0;

  /**
   * The part's checks, or one check's row, that a click on a blocker asked
   * to see (F-906), and how many times: each new request flashes it again.
   */
  let revealed = $state<{ part: string; check: CheckName | null; times: number } | null>(null);
  let root = $state<HTMLElement>();

  $effect(() => {
    const want = view.reveal;
    if (want === null || 'print' in want || !root) return;
    untrack(() => {
      view.reveal = null;
      revealed = { part: want.part, check: want.check, times: (revealed?.times ?? 0) + 1 };
    });
    void tick().then(() => {
      const section = [...(root?.querySelectorAll<HTMLElement>('section.part') ?? [])].find((s) => s.dataset.part === want.part);
      const row = want.check ? [...(section?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.check === want.check) : undefined;
      const shown = row ?? section;
      shown?.scrollIntoView({ block: 'nearest' });
      shown?.focus({ preventScroll: true });
    });
  });

  /** Whether `part`'s checks, or its row of `check`, flash as revealed. */
  const flashes = (part: string, check: CheckName | null) => revealed?.part === part && revealed.check === check;
  /** Two names of one animation, so a second request plays it again. */
  const flash = () => `reveal-${(revealed?.times ?? 0) % 2}`;

  // Each Show button is an action, so the palette lists it (NF-20). It is
  // registered before the list draws the button, which looks it up.
  $effect.pre(() => {
    const removes = core.checks.flatMap((part) =>
      part.results.filter(shows).map((result) => {
        const faces = [...(result.faces ?? [])];
        return actions.register({
          id: showId(part.part, result),
          label: () => 'checks.showFaces',
          title: () => 'checks.showFacesTitle',
          params: () => ({ part: part.part, check: checkName(result.check) }),
          run: () => void showFaces(core, view, part.part, faces),
        });
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
</script>

<div class="issues" bind:this={root}>
  {#if core.checks.length === 0}
    <p class="empty">{t('checks.empty')}</p>
  {:else}
    {#each core.checks as part (part.part)}
      <section class="part" aria-label={part.part} data-part={part.part} data-state={part.state} tabindex="-1">
        <div class={['head', flashes(part.part, null) && 'revealed']} style:animation-name={flashes(part.part, null) ? flash() : undefined}>
          <span class={['badge', partBadge(part)]} aria-hidden="true"></span>
          <span class="name">{part.part}</span>
          {#if part.made_for}
            <span class="against">{t('checks.against', { target: madeForLine(part.made_for, t) })}</span>
          {/if}
          {#if part.state === 'checking'}<span class="note" role="status">{t('checks.checking')}</span>{/if}
        </div>
        {#if part.error}<p class="error">{checksError(part.error)}</p>{/if}
        {#if part.results.length > 0 || part.not_checked.length > 0}
          <ul>
            {#each part.results as result (result.check)}
              <li
                data-check={result.check}
                data-status={result.status}
                tabindex="-1"
                class:revealed={flashes(part.part, result.check)}
                style:animation-name={flashes(part.part, result.check) ? flash() : undefined}
              >
                <span class={['badge', result.status]} aria-hidden="true"></span>
                <span class="label">{resultLabel(result)}</span>
                <span class="detail">{resultDetail(result)}</span>
                {#if shows(result)}<ActionButton id={showId(part.part, result)} variant="text" />{/if}
                <span class="status">{statusName(result.status)}</span>
              </li>
            {/each}
            {#each part.not_checked as skipped (skipped.check)}
              <li
                data-check={skipped.check}
                data-status="not_checked"
                tabindex="-1"
                class:revealed={flashes(part.part, skipped.check)}
                style:animation-name={flashes(part.part, skipped.check) ? flash() : undefined}
              >
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{checkName(skipped.check)}</span>
                <span class="detail">{notCheckedDetail(skipped.reason)}</span>
                <span class="status">{t('checks.status.notChecked')}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
  .part + .part {
    border-top: 1px solid var(--divider);
  }
  .part:focus,
  li:focus {
    outline: none;
  }
  .part:focus-visible,
  li:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* A cause a blocker jumped to flashes for a moment (F-906). */
  .revealed {
    border-radius: 6px;
    animation-duration: 1.6s;
    animation-timing-function: ease-out;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    min-height: 30px;
    padding: 2px 8px 0;
  }
  .name {
    font-weight: 600;
  }
  .against,
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .error {
    margin: 0;
    padding: 0 8px 6px 25px;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 4px;
  }
  /* One row per check, as the mockup draws it: badge, label, detail, Show, status. */
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 12px;
    min-height: 34px;
    padding: 2px 8px;
  }
  .badge {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
    box-sizing: border-box;
  }
  .badge.pass {
    background: var(--ok);
  }
  .badge.warn {
    background: var(--warn);
  }
  .badge.fail {
    background: var(--bad);
  }
  .badge.none {
    border: 1.5px solid var(--muted);
  }
  .label {
    width: 170px;
    font-weight: 500;
  }
  .detail {
    flex: 1 1 260px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  li :global(.tb) {
    padding: 4px 8px;
    color: var(--accent);
    font-weight: 500;
  }
  .status {
    width: 72px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
</style>
