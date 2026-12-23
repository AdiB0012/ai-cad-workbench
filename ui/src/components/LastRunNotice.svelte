<script lang="ts">
  // The run of the app before this one did not end as it should (NF-16): the
  // window says so once and offers the problem report, which holds the crash.
  // Nothing is sent; the note goes when the user closes it or saves a report.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { LastRunView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { run }: { run: LastRunView } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');

  const started = $derived(
    new Date(run.started).toLocaleString(locale(), { dateStyle: 'medium', timeStyle: 'short' }),
  );

  $effect.pre(() =>
    actions.register({ id: 'lastRun.dismiss', label: () => 'lastRun.dismiss', run: () => void core.dismissLastRun() }),
  );
</script>

<section class="last" aria-label={t('lastRun.label')}>
  <span class="dot" aria-hidden="true"></span>
  <div class="text">
    <strong role="status">{t(run.crashed ? 'lastRun.crashed' : 'lastRun.ended')}</strong>
    <span class="detail">{t(run.crashed ? 'lastRun.crashedAbout' : 'lastRun.endedAbout')} {t('lastRun.started', { time: started })}</span>
    <div class="act"><ActionButton id="problem.open" variant="text" tone="secondary" /></div>
  </div>
  <ActionButton id="lastRun.dismiss"><Icon name="close" /></ActionButton>
</section>

<style>
  /* A card that floats over the model, as a failure's: a yellow dot, since nothing is wrong now. */
  .last {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 8px 12px 14px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-2);
  }
  .dot {
    width: 7px;
    height: 7px;
    margin-top: 6px;
    border-radius: 50%;
    background: var(--warn);
    flex: none;
  }
  .text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .detail {
    font-size: 12px;
    color: var(--muted);
  }
  .act {
    margin-top: 8px;
  }
</style>
