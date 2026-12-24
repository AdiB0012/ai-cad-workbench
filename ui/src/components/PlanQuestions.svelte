<script lang="ts">
  // The questions of a project plan (F-901): each with the answer proposed
  // for it and what waits for the answer. One click takes the proposal, or
  // the user writes an answer of their own. An answered one can be opened
  // again. Questions and proposals show as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PlannedQuestion } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import {
    answerQuestion,
    entryName,
    newQuestion,
    removeQuestion,
    setQuestion,
    short,
    TEXT_MAX,
    type Mark,
    type Marks,
    type Plan,
    type PlanChange,
  } from '../lib/project-plan';
  import ActionButton from './ActionButton.svelte';
  import EntryPicker from './EntryPicker.svelte';
  import Icon from './Icon.svelte';

  let {
    plan,
    scope,
    locked,
    marks,
    onchange,
  }: {
    plan: Plan;
    /** Names the actions, as in PlanEntries. */
    scope: 'project.plan' | 'proposal';
    locked: MessageKey | null;
    marks?: Marks;
    onchange: (change: PlanChange, label: string) => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  /** The answers typed so far, by the question's id. */
  let typed = $state<Record<string, string>>({});
  /** The question whose words are edited. */
  let editing = $state<string | null>(null);
  let adding = $state(false);
  let draft = $state({ question: '', proposal: '' });

  // Open questions come first; the answered ones stay to be looked up.
  const ordered = $derived([...plan.questions.filter((q) => !q.answer), ...plan.questions.filter((q) => q.answer)]);
  const names = (ids: string[]) => ids.map((id) => entryName(plan.items.find((item) => item.id === id) ?? { id }, core.parts)).join(', ');
  const byId = (id: string) => plan.questions.find((q) => q.id === id);
  const params = (id: string) => ({ question: short(byId(id)?.question ?? '') });

  function answer(id: string, text: string | null): void {
    onchange(answerQuestion(id, text), t(text === null ? 'edit.plan.reopen' : 'edit.plan.answer', params(id)));
    if (text !== null) delete typed[id];
  }

  const edit = (question: PlannedQuestion) => onchange(setQuestion(question), t('edit.plan.question', params(question.id)));

  function add(event: SubmitEvent): void {
    event.preventDefault();
    if (locked !== null || draft.question.trim() === '' || draft.proposal.trim() === '') return;
    const question = newQuestion(draft.question, draft.proposal, plan);
    onchange(setQuestion(question), t('edit.plan.addQuestion', { question: short(question.question) }));
    draft = { question: '', proposal: '' };
    adding = false;
  }

  const ids = $derived(plan.questions.map((q) => q.id).join(' '));
  $effect.pre(() => {
    const free = { enabled: () => locked === null, why: () => locked };
    const removes = (ids === '' ? [] : ids.split(' ')).flatMap((id) => {
      const shared = { params: () => params(id), ...free };
      return [
        actions.register({
          id: `${scope}.useProposal.${id}`,
          label: () => 'projectPlan.useProposal',
          title: () => 'projectPlan.useProposalTitle',
          ...shared,
          enabled: () => locked === null && !byId(id)?.answer,
          run: () => answer(id, byId(id)?.proposal ?? null),
        }),
        actions.register({
          id: `${scope}.answer.${id}`,
          label: () => 'projectPlan.answer',
          title: () => 'projectPlan.answerTitle',
          palette: false,
          ...shared,
          enabled: () => locked === null && (typed[id] ?? '').trim() !== '',
          run: () => answer(id, typed[id]!.trim()),
        }),
        actions.register({
          id: `${scope}.reopen.${id}`,
          label: () => 'projectPlan.reopen',
          title: () => 'projectPlan.reopenTitle',
          ...shared,
          enabled: () => locked === null && Boolean(byId(id)?.answer),
          run: () => {
            // The answer goes into the field, to be mended there.
            typed[id] = byId(id)?.answer ?? '';
            answer(id, null);
          },
        }),
        actions.register({
          id: `${scope}.question.${id}`,
          label: () => 'projectPlan.editQuestion',
          params: () => params(id),
          palette: false,
          pressed: () => editing === id,
          run: () => (editing = editing === id ? null : id),
        }),
        actions.register({
          id: `${scope}.removeQuestion.${id}`,
          label: () => 'projectPlan.removeQuestion',
          palette: false,
          ...shared,
          run: () => onchange(removeQuestion(id), t('edit.plan.removeQuestion', params(id))),
        }),
      ];
    });
    removes.push(
      actions.register({
        id: `${scope}.addQuestion`,
        label: () => 'projectPlan.addQuestion',
        ...free,
        pressed: () => adding,
        run: () => (adding = !adding),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  const MARKS: Record<Mark, MessageKey> = { new: 'proposal.mark.new', changed: 'proposal.mark.changed', moved: 'proposal.mark.moved' };
</script>

{#if ordered.length > 0}
  <ul class="questions" aria-label={t('projectPlan.questions')}>
    {#each ordered as q (q.id)}
      {@const mark = marks?.questions.get(q.id)}
      <li data-question={q.id} data-open={!q.answer}>
        <div class="top">
          <span class="question">{q.question}</span>
          {#if mark}<span class="mark" data-mark={mark}>{t(MARKS[mark])}</span>{/if}
          <ActionButton id={`${scope}.question.${q.id}`}><Icon name="edit" size={14} /></ActionButton>
        </div>
        {#if q.answer}
          <div class="given">
            <Icon name="check" size={12} /><span>{q.answer}</span>
            <ActionButton id={`${scope}.reopen.${q.id}`} variant="text" />
          </div>
        {:else}
          <p>{t('projectPlan.proposed', { proposal: q.proposal })}</p>
          {#if q.blocks?.length}<p>{t('projectPlan.blocks', { names: names(q.blocks) })}</p>{/if}
          <div class="row">
            <input
              type="text"
              autocomplete="off"
              maxlength={TEXT_MAX}
              placeholder={t('projectPlan.yourAnswer')}
              aria-label={t('projectPlan.answerTo', { question: q.question })}
              disabled={locked !== null}
              value={typed[q.id] ?? ''}
              oninput={(event) => (typed[q.id] = event.currentTarget.value)}
              onkeydown={(event) => event.key === 'Enter' && !event.isComposing && (event.preventDefault(), actions.run(`${scope}.answer.${q.id}`))}
            />
            <ActionButton id={`${scope}.answer.${q.id}`} variant="text" tone="secondary" />
            <ActionButton id={`${scope}.useProposal.${q.id}`} variant="text" tone="secondary" />
          </div>
        {/if}
        {#if editing === q.id}
          <!-- Escape closes the form, wherever in it the focus is. -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="form" onkeydown={(event) => event.key === 'Escape' && (event.stopPropagation(), (editing = null))}>
            <label>
              <span>{t('projectPlan.question')}</span>
              <input
                type="text"
                maxlength={TEXT_MAX}
                value={q.question}
                disabled={locked !== null}
                onchange={(event) => {
                  const question = event.currentTarget.value.trim();
                  // An answer belongs to the question it was given to.
                  if (question !== '') edit({ ...q, question, answer: undefined });
                  else event.currentTarget.value = q.question;
                }}
              />
            </label>
            <label>
              <span>{t('projectPlan.proposal')}</span>
              <input
                type="text"
                maxlength={TEXT_MAX}
                value={q.proposal}
                disabled={locked !== null}
                onchange={(event) => {
                  const proposal = event.currentTarget.value.trim();
                  if (proposal !== '') edit({ ...q, proposal });
                  else event.currentTarget.value = q.proposal;
                }}
              />
            </label>
            <EntryPicker
              label={t('projectPlan.holdsUp')}
              disabled={locked !== null}
              picked={q.blocks ?? []}
              choices={plan.items.map((item) => ({ id: item.id, name: entryName(item, core.parts) }))}
              onchange={(blocks) => edit({ ...q, blocks })}
            />
            <div class="row"><span class="spacer"></span><ActionButton id={`${scope}.removeQuestion.${q.id}`}><Icon name="remove" /></ActionButton></div>
          </div>
        {/if}
      </li>
    {/each}
  </ul>
{/if}
{#if marks && marks.removedQuestions.length > 0}
  <p class="removed">{t('proposal.removes', { names: marks.removedQuestions.map((q) => q.question).join(', ') })}</p>
{/if}
{#if adding}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <form class="form new" onsubmit={add} onkeydown={(event) => event.key === 'Escape' && (event.stopPropagation(), (adding = false))} aria-label={t('projectPlan.addQuestion')}>
    <label><span>{t('projectPlan.question')}</span><input type="text" maxlength={TEXT_MAX} bind:value={draft.question} /></label>
    <label><span>{t('projectPlan.proposal')}</span><input type="text" maxlength={TEXT_MAX} bind:value={draft.proposal} /></label>
    <div class="row">
      <button type="submit" class="tb btn" disabled={locked !== null || draft.question.trim() === '' || draft.proposal.trim() === ''}>{t('form.add')}</button>
      <button type="button" class="tb btn" onclick={() => (adding = false)}>{t('form.cancel')}</button>
    </div>
  </form>
{:else}
  <div class="row"><ActionButton id={`${scope}.addQuestion`} variant="text"><Icon name="plus" size={12} /> {t('projectPlan.addQuestion')}</ActionButton></div>
{/if}

<style>
  .questions {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  li {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 6px 10px;
    border-bottom: 1px solid var(--divider);
  }
  .top {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .question {
    flex: 1;
    min-width: 0;
    padding-top: 3px;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .top :global(.ib) {
    width: 26px;
    height: 26px;
  }
  p {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .given {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 6px;
    overflow-wrap: anywhere;
  }
  .given span {
    min-width: 0;
  }
  .given :global(.tb) {
    padding: 2px 6px;
    font-size: 12px;
    color: var(--accent);
  }
  .given :global(svg) {
    flex: none;
    color: var(--ok);
  }
  .mark {
    flex: none;
    margin-top: 4px;
    padding: 0 6px;
    border-radius: 8px;
    font-size: 11px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .row :global(.tb) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .row input {
    flex: 1 1 140px;
  }
  .spacer {
    flex: 1;
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding: 8px;
    border-radius: 8px;
    background: var(--well);
  }
  .new {
    margin-top: 8px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--muted);
  }
  input[type='text'] {
    min-width: 0;
    font: inherit;
    font-size: 13px;
    padding: 3px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .removed {
    margin-top: 6px;
  }
</style>
