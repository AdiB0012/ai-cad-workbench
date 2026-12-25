<script lang="ts">
  // The card of a project plan the assistant proposed (F-901, UC-10): the
  // plan as it would be, with what is new in it. The user edits it right
  // here, answers its questions, and accepts or declines it. Until then
  // nothing of it is in the project. The core works out the plan from the
  // proposal and the plan there is; the user's edits stay in the card and go
  // to the core with the click on Accept.
  // The assistant wrote it: it shows as text, never as HTML (F-810).
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ChatProposal } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { answerTyped, marksOf, planOf, samePlan, tidy, whole, type Plan, type PlanChange } from '../lib/project-plan';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import PlanEntries from './PlanEntries.svelte';
  import PlanQuestions from './PlanQuestions.svelte';

  let { proposal }: { proposal: ChatProposal } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** The newest proposal, while it waits: the only one the user can decide on. */
  const waits = $derived(proposal.state === 'proposed' && core.chat.waiting === 'project_plan' && proposal.plan !== null);
  const offered = $derived(whole(proposal.plan));
  /** The user's version, once they changed something. */
  let draft = $state.raw<Plan | null>(null);
  /** What the user typed as an answer without entering it. */
  let typed = $state<Record<string, string>>({});
  const plan = $derived(draft ?? offered);
  /** What it changes in the plan there is. In a first plan everything is new, which needs no marks. */
  const marks = $derived(core.plan.items.length + core.plan.questions.length > 0 ? marksOf(planOf(core.plan), plan) : undefined);
  /** The project's plan changed under the card, such as by an undo, so the user's edits here are gone. */
  let restarted = $state(false);
  let busy = $state(false);
  const locked = $derived(busy ? 'design.sending' : lockedBy(core));

  // Every patch of the conversation brings the plan again, so what counts is
  // what it says.
  const content = $derived(JSON.stringify(tidy(offered)));
  $effect.pre(() => {
    void content;
    untrack(() => {
      restarted = draft !== null;
      draft = null;
    });
  });

  const refused = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    return waits && tool === 'chat_proposal_accept' && result && !result.ok ? result : null;
  });

  function change(edit: PlanChange): void {
    const next = edit(plan);
    draft = samePlan(next, offered) ? null : next;
    restarted = false;
  }

  async function accept(): Promise<void> {
    busy = true;
    try {
      // An answer that still stands in its field counts as given.
      const version = answerTyped(typed)(plan);
      const result = await core.acceptProposal(proposal.reply, samePlan(version, offered) ? null : tidy(version), t('edit.plan.accept'));
      // The plan shows what is in it now. A plan that is open stays as it is.
      if (result?.ok && !view.planOpen) {
        view.openPlan();
        view.planChat = true;
      }
    } finally {
      busy = false;
    }
  }

  async function decline(): Promise<void> {
    busy = true;
    try {
      await core.declineProposal(proposal.reply);
    } finally {
      busy = false;
    }
  }

  $effect.pre(() => {
    if (!waits) return;
    const why = () => locked;
    const removes = [
      actions.register({
        id: 'proposal.accept',
        label: () => 'proposal.accept',
        title: () => 'proposal.acceptTitle',
        enabled: () => locked === null,
        why,
        run: () => void accept(),
      }),
      actions.register({
        id: 'proposal.decline',
        label: () => 'proposal.decline',
        title: () => 'proposal.declineTitle',
        enabled: () => !busy && core.chat.turn === null,
        why,
        run: () => void decline(),
      }),
      actions.register({
        id: 'proposal.reset',
        label: () => 'chat.discardEdit',
        title: () => 'proposal.resetTitle',
        enabled: () => draft !== null && !busy,
        run: () => {
          draft = null;
          typed = {};
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<section class="card" data-state={proposal.state} aria-label={t('proposal.card')}>
  <header>
    <span class="title">{t('projectPlan.title')}</span>
    <span class="state">{t(`proposal.state.${proposal.state}`)}</span>
    <span class="spacer"></span>
    {#if waits && draft}<span class="edit"><ActionButton id="proposal.reset" variant="text" /></span>{/if}
  </header>
  {#if waits}
    <div class="body">
      <p class="note">{t('proposal.hint')}</p>
      {#if restarted}<p class="note" role="status">{t('proposal.restarted')}</p>{/if}
      <PlanEntries {plan} {locked} {marks} scope="proposal" onchange={change} />
      <h4>{t('projectPlan.questions')}</h4>
      <PlanQuestions {plan} {locked} {marks} bind:typed scope="proposal" onchange={change} />
      {#if refused}<EditResultLine result={refused} />{/if}
    </div>
    <div class="foot">
      <ActionButton id="proposal.decline" variant="text" tone="secondary" />
      <ActionButton id="proposal.accept" variant="text" tone="primary" />
    </div>
  {:else}
    <div class="body">
      <p class="note">{t('proposal.named', { entries: proposal.entries, questions: proposal.questions })}</p>
      {#if proposal.edited}<p class="note">{t('proposal.edited')}</p>{/if}
    </div>
  {/if}
</section>

<style>
  /* As the plan card of a build: a header band, the plan, and a footer band with the decision. */
  section {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  section[data-state='proposed'] {
    border-color: var(--accent);
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 22px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
  }
  .title {
    font-weight: 600;
  }
  .state {
    font-size: 12px;
    color: var(--muted);
  }
  .state::before {
    content: '·';
    margin-right: 6px;
  }
  .edit :global(.tb) {
    padding: 2px 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
  .spacer {
    flex: 1;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  h4 {
    margin: 8px 0 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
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
