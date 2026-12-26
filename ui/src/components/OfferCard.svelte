<script lang="ts">
  // What the assistant offers to remember for the whole project (F-212): the
  // decision, why, and the one it takes the place of. One click keeps it,
  // one says no, and until then nothing of it is in the project. Nothing
  // waits for the answer: the card stays in the conversation, and the
  // buttons work whenever the assistant is not at work. An offer that may come
  // from a picture or a file asks whether the user decided it (NF-12).
  // The assistant wrote it: it shows as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ChatOffer } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { DECISIONS_MAX, decisionsLocked, sameDecision } from '../lib/decisions';
  import { t } from '../lib/i18n/index.svelte';
  import { short } from '../lib/project-plan';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';

  let { offer }: { offer: ChatOffer } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const waits = $derived(offer.state === 'offered');
  /** A decision it takes the place of makes room for it. */
  const takesPlace = $derived(core.decisions.some((it) => it.decision === offer.replaces || sameDecision(it.decision, offer.decision)));
  const full = $derived(core.decisions.length >= DECISIONS_MAX && !takesPlace);
  let busy = $state(false);
  const locked = $derived(busy ? 'design.sending' : decisionsLocked(core));
  const refused = $derived.by(() => {
    const { tool, input, result } = core.answer ?? {};
    const mine = tool === 'chat_offer_keep' && (input as { offer?: unknown }).offer === offer.at;
    return waits && mine && result && !result.ok ? result : null;
  });

  async function decide(keep: boolean): Promise<void> {
    busy = true;
    try {
      await (keep ? core.keepOffer(offer.at, t('edit.decision.add', { decision: short(offer.decision) })) : core.declineOffer(offer.at));
    } finally {
      busy = false;
    }
  }

  $effect.pre(() => {
    if (!waits) return;
    const { at } = offer;
    const params = () => ({ decision: short(offer.decision) });
    const removes = [
      actions.register({
        id: `offer.keep.${at}`,
        label: () => 'offer.keepThis',
        title: () => 'offer.keepTitle',
        params,
        enabled: () => locked === null && !full,
        why: () => locked ?? 'decisions.full',
        run: () => void decide(true),
      }),
      actions.register({
        id: `offer.decline.${at}`,
        label: () => 'offer.declineThis',
        title: () => 'offer.declineTitle',
        params,
        enabled: () => locked === null,
        why: () => locked,
        run: () => void decide(false),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<section class="card" data-state={offer.state} data-offer={offer.at} aria-label={t('offer.card')}>
  {#if waits}
    <p class="title">{t(offer.outside ? 'offer.titleOutside' : 'offer.title')}</p>
    <p class="decision">{offer.decision}</p>
    {#if offer.why}<p class="note">{t('offer.why', { why: offer.why })}</p>{/if}
    {#if offer.replaces}<p class="note">{t('offer.replaces', { decision: offer.replaces })}</p>{/if}
    {#if offer.outside}<p class="note">{t('offer.outside')}</p>{/if}
    {#if full}<p class="note" role="status">{t('decisions.full')}</p>{/if}
    {#if refused}<EditResultLine result={refused} />{/if}
    <div class="row">
      <span class="spacer"></span>
      <ActionButton id={`offer.decline.${offer.at}`} variant="text" tone="secondary">{t('offer.decline')}</ActionButton>
      <ActionButton id={`offer.keep.${offer.at}`} variant="text" tone="primary">{t(offer.outside ? 'offer.keepOutside' : 'offer.keep')}</ActionButton>
    </div>
  {:else}
    <p class="done">
      {#if offer.state === 'kept'}<Icon name="check" size={12} />{/if}
      <span>{t(offer.state === 'kept' ? 'offer.kept' : 'offer.declined', { decision: offer.decision })}</span>
    </p>
  {/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
  }
  section:not([data-state='offered']) {
    padding: 6px 12px;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .title {
    font-weight: 600;
  }
  .note,
  .done {
    font-size: 12px;
    color: var(--muted);
  }
  .done {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .row {
    display: flex;
    gap: 6px;
    margin-top: 2px;
  }
  .spacer {
    flex: 1;
  }
</style>
