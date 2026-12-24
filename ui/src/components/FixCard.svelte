<script lang="ts">
  // Guided recovery (F-214, UC-11): a change that failed, in plain words,
  // the fixes the core tried and found to rebuild, and the way back to the
  // last good state. The model stays as it was until the user applies a
  // fix; a fix shows first as a preview in the viewport.
  // Names come from the model and show as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { FixesView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureText, fateText, fixText, stepText } from '../lib/fixes';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import PreviewList from './PreviewList.svelte';

  let { view }: { view: FixesView } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  /** A part that was broken when its project opened has no last good state here. */
  const broken = $derived(view.change === null);
  const shown = $derived(view.previewing === null ? null : (view.fixes[view.previewing] ?? null));
  const count = $derived(view.fixes.length);

  $effect.pre(() => {
    const removes = [
      ...Array.from({ length: count }, (_, i) =>
        actions.register({
          id: `fix.preview.${i}`,
          label: () => 'fix.preview',
          title: () => 'fix.previewTitle',
          params: () => ({ fix: view.fixes[i] ? fixText(view.error.part ?? '', view.fixes[i], t) : '' }),
          enabled: () => view.previewing !== i && core.pending === 0,
          run: () => void core.previewFix(i),
        }),
      ),
      actions.register({
        id: 'fix.back',
        label: () => (broken ? 'fix.backBroken' : 'fix.back'),
        title: () => 'fix.backTitle',
        enabled: () => shown !== null,
        run: () => void core.leaveFix(),
      }),
      actions.register({
        id: 'fix.accept',
        label: () => 'fix.accept',
        title: () => 'fix.acceptTitle',
        enabled: () => shown !== null,
        run: () => {
          if (shown) void core.acceptFix(stepText(view, shown, t));
        },
      }),
      actions.register({
        id: 'fix.dismiss',
        label: () => (broken ? 'fix.dismissBroken' : 'fix.dismiss'),
        title: () => (broken ? 'fix.dismissBrokenTitle' : 'fix.dismissTitle'),
        run: () => void core.dismissFixes(),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<section class="fixes card" aria-label={t('fix.card')}>
  <header>
    <span class="dot" aria-hidden="true"></span>
    <h3>{broken ? t('fix.titleBroken', { part: partName(view.error.part ?? '') }) : t('fix.title')}</h3>
    <ActionButton id="fix.dismiss"><Icon name="close" /></ActionButton>
  </header>
  <div class="body">
    <p class="what" role="alert">{failureText(view.error, t)}</p>
    <p class="detail">{view.error.message}</p>
    {#if view.change !== null}<p class="detail">{t('fix.notMade', { change: view.change })}</p>{/if}
  </div>
  {#if count > 0}
    <ol class="list" aria-label={t('fix.list')}>
      {#each view.fixes as fix, i (i)}
        {@const fate = fateText(fix, t)}
        <li data-shown={view.previewing === i} aria-current={view.previewing === i ? 'true' : undefined}>
          <span class="text">
            <span>{fixText(view.error.part ?? '', fix, t)}</span>
            {#if fate}<span class="fate">{fate}</span>{/if}
          </span>
          {#if view.previewing === i}
            <span class="now"><Icon name="check" size={12} />{t('fix.previewing')}</span>
          {:else}
            <ActionButton id={`fix.preview.${i}`} variant="text" tone="secondary" />
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
  <p class="state" role="status">
    {#if view.searching}
      {t('fix.searching')}
    {:else if count === 0}
      {t(broken ? 'fix.noneBroken' : 'fix.none')}
    {:else}
      {t(broken ? 'fix.triedBroken' : 'fix.tried')}
    {/if}
  </p>
  {#if shown}
    <PreviewList />
    <div class="foot">
      <ActionButton id="fix.back" variant="text" tone="secondary" />
      <ActionButton id="fix.accept" variant="text" tone="primary" />
    </div>
  {:else}
    <div class="foot">
      <ActionButton id="problem.open" variant="text" />
      <ActionButton id="fix.dismiss" variant="text" tone="secondary" />
    </div>
  {/if}
</section>

<style>
  /* It floats over the model, like the notice above it: a red dot marks the
     failure, and a soft ring the preview that waits for a decision. */
  .fixes {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden auto;
    box-shadow: var(--elev-2);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
  }
  h3 {
    margin: 0;
    flex: 1;
    min-width: 0;
    font-size: inherit;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--bad);
    flex: none;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 12px;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .detail,
  .fate,
  .state {
    font-size: 12px;
    color: var(--muted);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--divider);
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 34px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--divider);
  }
  .list li[data-shown='true'] {
    background: var(--accent-soft);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
  .list :global(.btn) {
    flex: none;
  }
  .now {
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
  .state {
    padding: 8px 12px;
  }
  .foot {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
</style>
