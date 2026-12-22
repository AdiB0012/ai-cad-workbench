<script lang="ts">
  // The issues panel's checks (F-504, F-802): each part's results against
  // its target, with green, yellow and red badges. A finding that names
  // faces has a Show button, which selects them and frames them in the
  // viewport. A check that could not run shows an empty badge and why.
  // The core checks; the panel only shows its checks slice.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import {
    checkName,
    checksError,
    notCheckedDetail,
    resultDetail,
    resultLabel,
    selectionOf,
    statusName,
  } from '../lib/checks';
  import type { CheckResult, PartChecks } from '../lib/core';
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

  /** Selects the finding's faces and frames them in the viewport. */
  async function show(part: string, names: string[]): Promise<void> {
    view.frame(part, names);
    for (const { target, add } of selectionOf(core.meshes, part, names)) {
      if (!(await core.selectTarget(target, add))) return;
    }
  }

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
          run: () => void show(part.part, faces),
        });
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if core.checks.length === 0}
  <p class="empty">{t('checks.empty')}</p>
{:else}
  {#each core.checks as part (part.part)}
    <section class="part" aria-label={part.part} data-part={part.part} data-state={part.state}>
      <div class="head">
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
            <li data-check={result.check} data-status={result.status}>
              <span class={['badge', result.status]} aria-hidden="true"></span>
              <span class="label">{resultLabel(result)}</span>
              <span class="detail">{resultDetail(result)}</span>
              {#if shows(result)}<ActionButton id={showId(part.part, result)} variant="text" />{/if}
              <span class="status">{statusName(result.status)}</span>
            </li>
          {/each}
          {#each part.not_checked as skipped (skipped.check)}
            <li data-check={skipped.check} data-status="not_checked">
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

<style>
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
  .part + .part {
    border-top: 1px solid var(--divider);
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
