<script lang="ts">
  // The open questions on the start page of a project (F-901): each with the
  // answer proposed for it and what waits for it. One click takes the
  // proposal; the other opens a field for an answer of the user's own. The
  // answered ones, and new questions, are in the plan's own list
  // (PlanQuestions). Questions and proposals show as text, never as HTML
  // (F-810).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { answerQuestion, entryName, short, TEXT_MAX, type Plan, type PlanChange } from '../lib/project-plan';
  import ActionButton from './ActionButton.svelte';

  let { plan, locked, onchange }: { plan: Plan; locked: MessageKey | null; onchange: (change: PlanChange, label: string) => void } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const uid = $props.id();

  /** The question the user writes an answer to, and what stands in its field. */
  let writing = $state<{ id: string; text: string } | null>(null);
  let field = $state<HTMLInputElement>();

  const open = $derived(plan.questions.filter((q) => !q.answer));
  const answered = $derived(plan.questions.length - open.length);
  const byId = (id: string) => plan.questions.find((q) => q.id === id);
  const names = (ids: string[]) => ids.map((id) => entryName(plan.items.find((item) => item.id === id) ?? { id }, core.parts)).join(', ');

  function answer(id: string, text: string): void {
    onchange(answerQuestion(id, text), t('edit.plan.answer', { question: short(byId(id)?.question ?? '') }));
    if (writing?.id === id) writing = null;
  }

  async function write(id: string): Promise<void> {
    writing = writing?.id === id ? null : { id, text: '' };
    await tick();
    field?.focus();
  }

  /** Escape puts the field away, wherever in its row the focus is, and leads back to the button that opened it. */
  function leave(event: KeyboardEvent & { currentTarget: HTMLElement }): void {
    if (event.key !== 'Escape') return;
    event.stopPropagation();
    const button = event.currentTarget.previousElementSibling?.querySelector<HTMLElement>('[aria-pressed]');
    writing = null;
    button?.focus();
  }

  const ids = $derived(open.map((q) => q.id).join(' '));
  $effect.pre(() => {
    const removes = (ids === '' ? [] : ids.split(' ')).flatMap((id) => {
      const shared = { params: () => ({ question: short(byId(id)?.question ?? '') }), why: () => locked };
      return [
        actions.register({
          id: `project.questions.use.${id}`,
          label: () => 'projectPlan.useProposal',
          title: () => 'projectPlan.useProposalTitle',
          ...shared,
          enabled: () => locked === null,
          run: () => answer(id, byId(id)!.proposal),
        }),
        actions.register({
          id: `project.questions.other.${id}`,
          label: () => 'planPage.otherAnswer',
          title: () => 'planPage.otherAnswerTitle',
          ...shared,
          enabled: () => locked === null,
          pressed: () => writing?.id === id,
          run: () => void write(id),
        }),
        actions.register({
          id: `project.questions.answer.${id}`,
          label: () => 'projectPlan.answer',
          title: () => 'projectPlan.answerTitle',
          palette: false,
          ...shared,
          enabled: () => locked === null && writing?.id === id && writing.text.trim() !== '',
          run: () => answer(id, writing!.text.trim()),
        }),
      ];
    });
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if open.length > 0}
  <ul class="questions" aria-labelledby="plan-page-questions">
    {#each open as q, i (q.id)}
      <li data-question={q.id}>
        <p class="question" id={`${uid}-${i}`}>{q.question}</p>
        <p class="note">
          {t('projectPlan.proposed', { proposal: q.proposal })}{#if q.blocks?.length}<br />{t('projectPlan.blocks', { names: names(q.blocks) })}{/if}
        </p>
        <div class="row">
          <span class="use"><ActionButton id={`project.questions.use.${q.id}`} variant="text" /></span>
          <ActionButton id={`project.questions.other.${q.id}`} variant="text" />
        </div>
        {#if writing?.id === q.id}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="row" onkeydown={leave}>
            <input
              bind:this={field}
              type="text"
              autocomplete="off"
              maxlength={TEXT_MAX}
              placeholder={t('projectPlan.yourAnswer')}
              aria-label={t('projectPlan.answerTo', { question: q.question })}
              disabled={locked !== null}
              bind:value={writing.text}
              onkeydown={(event) => event.key === 'Enter' && !event.isComposing && (event.preventDefault(), actions.run(`project.questions.answer.${q.id}`))}
            />
            <ActionButton id={`project.questions.answer.${q.id}`} variant="text" tone="secondary" />
          </div>
        {/if}
      </li>
    {/each}
  </ul>
{:else}
  <p class="note">{t('planPage.noQuestions')}</p>
{/if}
{#if answered > 0}
  <p class="note">{answered === 1 ? t('planPage.answeredOne') : t('planPage.answered', { count: answered })}</p>
{/if}

<style>
  .questions {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  li {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--well);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .question {
    font-weight: 500;
  }
  .note {
    font-size: 13px;
    color: var(--muted);
  }
  .questions + .note {
    margin-top: 10px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  /* The buttons line up with the text above them. */
  .row > :global(.tb:not(.btn)),
  .use :global(.tb) {
    padding: 3px 8px;
    margin-left: -8px;
    font-weight: 500;
    color: var(--muted);
  }
  .use :global(.tb:enabled) {
    color: var(--accent);
  }
  .use {
    margin-right: 8px;
  }
  input {
    flex: 1 1 140px;
    min-width: 0;
    font: inherit;
    font-size: 13px;
    padding: 4px 7px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
</style>
