<script lang="ts">
  // A part has become too big for its printer (F-804): the app asks whether
  // to split it, or says that it did, as the split mode in the settings has
  // it. The card stands over the view, and the core forgets a part the user
  // said no to until it has fitted once.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { inPieces } from '../lib/pieces';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import SplitAnswer from './SplitAnswer.svelte';

  let { part, done }: { part: string; done: boolean } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const shown = $derived(core.parts.find(({ id }) => id === part));
  const says = $derived({ part: partName(part), printer: shown?.made_for?.target?.printer.name ?? '' });
  const again = $derived(inPieces(shown));
  const picked = $derived(shown?.cuts?.some(({ joint }) => joint) ?? false);
  const looking = $derived(view.splitting === part);
  /** Whether the last try did not work: the answer below says why. */
  const refused = $derived(core.answer?.tool === 'split_part' && !core.answer.result.ok);
</script>

<section class="offer card" aria-label={t('split.cardTitle')}>
  <div class="text" role="status">
    {#if done}
      <strong>{t('split.byItself', says)}</strong>
    {:else}
      <strong>{t(again ? 'split.pieceTooBig' : 'split.tooBig', says)}</strong>
      {#if !looking && !refused}<span>{t(picked ? 'split.askPicked' : again ? 'split.askAgain' : 'split.ask')}</span>{/if}
    {/if}
  </div>
  <div class="answer"><SplitAnswer {part} /></div>
  <div class="foot">
    {#if done}
      <ActionButton id="splitCard.undo" variant="text" tone="secondary" />
      <ActionButton id="splitCard.ok" variant="text" tone="primary" />
    {:else}
      <ActionButton id="splitCard.no" variant="text" tone="secondary" />
      <ActionButton id={`split.cuts.${part}`} variant="text" tone="secondary" />
      <ActionButton id={`split.run.${part}`} variant="text" tone="primary" />
    {/if}
  </div>
</section>

<style>
  .offer {
    box-shadow: var(--elev-2);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px 0;
    overflow-wrap: anywhere;
  }
  .text span {
    font-size: 12px;
    color: var(--muted);
  }
  .answer {
    padding: 4px 12px 10px;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  .foot :global(.btn) {
    flex: 1 1 auto;
    min-height: 34px;
  }
</style>
