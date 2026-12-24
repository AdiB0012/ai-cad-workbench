<script lang="ts">
  // The project plan over the viewport (F-901; spec section 7, "Project
  // plan"): what to work on next and the two ways to start it, the open
  // questions, and every part and task with where it stands. Each edit is
  // an undo step of its own. Where an entry stands is the core's word
  // (F-900, AD-14).
  import { getContext } from 'svelte';
  import type { PlanItemView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lifecycleLabel } from '../lib/lifecycle';
  import { nameOf } from '../lib/rename';
  import { readable } from '../lib/names.svelte';
  import { stepText } from '../lib/next-step';
  import { planLocked } from '../lib/plan-actions';
  import { addItem, nothingNext, planOf, toBeBuilt, type PlanChange } from '../lib/project-plan';
  import type { Actions } from '../lib/actions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import PlanEntries from './PlanEntries.svelte';
  import PlanQuestions from './PlanQuestions.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const shown = $derived(core.plan);
  const plan = $derived(planOf(shown));
  const empty = $derived(plan.items.length + plan.questions.length === 0);
  const locked = $derived(planLocked(core));
  const ready = $derived(shown.next.flatMap((id) => shown.items.find((item) => item.id === id) ?? []));
  const first = $derived(ready[0]);
  /** The parts that the plan does not name; all of them, while there is no plan. */
  const outside = $derived(empty ? core.parts.map((part) => part.id) : shown.unplanned);
  const open = $derived(plan.questions.filter((q) => !q.answer).length);

  /** What the core did not take of the last edit here. */
  const refused = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    return (tool === 'set_project_plan' || tool === 'set_name' || tool === 'create_part') && result && !result.ok ? result : null;
  });

  const change = (edit: PlanChange, label: string) => void core.editPlan(edit, label);

  /** A part of the project has its name from the project, so that is what changes (D-03). */
  function rename(part: string, name: string): void {
    const was = nameOf({ part, feature: null });
    const input = name === '' || name === readable(part) ? { part } : { part, name };
    void core.edit('set_name', input, t('edit.rename', { name: was, to: name || readable(part) }));
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'project.plan.addParts',
        label: () => 'projectPlan.addParts',
        title: () => 'projectPlan.addPartsTitle',
        enabled: () => outside.length > 0 && locked === null,
        why: () => locked,
        run: () => {
          const ids = outside;
          change((before) => ids.reduce((after, id) => addItem({ id })(after), before), t('edit.plan.addParts'));
        },
      }),
      actions.register({
        id: 'project.plan.ask',
        label: () => 'projectPlan.ask',
        title: () => 'projectPlan.askTitle',
        enabled: () => core.chat.model !== null,
        why: () => 'projectPlan.noModel',
        run: () => view.writeRequest(t(empty ? 'projectPlan.askRequest' : 'projectPlan.changeRequest')),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  /** What there is to do on an entry that comes next. */
  function step(item: PlanItemView): string {
    const part = item.exists ? core.parts.find((p) => p.id === item.id) : undefined;
    if (part) return `${lifecycleLabel(part.lifecycle, t)} · ${t('projectPlan.nextStep', { step: stepText(part.lifecycle.next, t) })}`;
    return item.task ? t('projectPlan.task') : t('lifecycle.planned');
  }
</script>

<!-- The ways to go on with an entry: a part to be built, one that has a shape, or a task. -->
{#snippet start(item: PlanItemView, main = false)}
  {#if item.task}
    {#if !item.done}<ActionButton id={`project.plan.done.${item.id}`} variant="text" tone={main ? 'primary' : 'secondary'} />{/if}
  {:else if !toBeBuilt(item, core.parts)}
    <ActionButton id={`project.plan.show.${item.id}`} variant="text" tone={main ? 'primary' : 'secondary'} />
  {:else}
    <ActionButton id={`project.plan.assistant.${item.id}`} variant="text" tone={main ? 'primary' : 'secondary'} />
    <ActionButton id={`project.plan.byHand.${item.id}`} variant="text" tone="secondary" />
  {/if}
{/snippet}
{#snippet more(item: PlanItemView)}{@render start(item)}{/snippet}

<section class="page" aria-labelledby="project-plan-title">
  <header>
    <h2 id="project-plan-title">{t('projectPlan.title')}</h2>
    <span class="spacer"></span>
    <ActionButton id="project.plan.ask" variant="text" tone="secondary" />
    <ActionButton id="project.plan.toggle"><Icon name="close" /></ActionButton>
  </header>
  <div class="scroll">
    <div class="inner">
      {#if core.chat.waiting === 'project_plan'}<p class="note" role="status">{t('projectPlan.proposalWaits')}</p>{/if}
      {#if refused}<EditResultLine result={refused} />{/if}
      {#if empty}
        <div class="card block">
          <p>{t('projectPlan.empty')}</p>
        </div>
      {:else if first}
        <section class="card block next" aria-labelledby="project-plan-next">
          <h3 id="project-plan-next">{t('projectPlan.next')}</h3>
          <p class="first" data-testid="plan-next">{first.name}</p>
          <p class="note">{step(first)}</p>
          {#if first.note}<p>{first.note}</p>{/if}
          <div class="row">{@render start(first, true)}</div>
          {#if ready.length > 1}
            <p class="note">{t('projectPlan.also', { names: ready.slice(1, 4).map((item) => item.name).join(', ') })}</p>
          {/if}
        </section>
      {:else if nothingNext(shown)}
        <div class="card block"><p role="status">{t(nothingNext(shown)!)}</p></div>
      {/if}

      <section class="card block" aria-labelledby="project-plan-questions">
        <h3 id="project-plan-questions">{t('projectPlan.questions')}{#if open > 0}<span class="count num">{open}</span>{/if}</h3>
        <PlanQuestions {plan} {locked} scope="project.plan" onchange={change} />
      </section>

      <section class="card block" aria-labelledby="project-plan-entries">
        <h3 id="project-plan-entries">{t('projectPlan.entries')}{#if plan.items.length > 0}<span class="count num">{plan.items.length}</span>{/if}</h3>
        <PlanEntries {plan} {shown} {locked} {more} scope="project.plan" onchange={change} onrename={rename} />
        {#if outside.length > 0}
          <div class="row outside">
            <p class="note">{t('projectPlan.outside', { names: outside.map((id) => nameOf({ part: id, feature: null })).join(', ') })}</p>
            <ActionButton id="project.plan.addParts" variant="text" tone="secondary" />
          </div>
        {/if}
      </section>
    </div>
  </div>
</section>

<style>
  /* Over the viewport and the bottom panel, which the window hides meanwhile. */
  .page {
    position: absolute;
    inset: 0;
    z-index: 8;
    visibility: visible;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px 8px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .spacer {
    flex: 1;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .inner {
    max-width: 760px;
    box-sizing: border-box;
    margin: 0 auto;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .block {
    padding: 12px 14px;
  }
  h3 {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin: 0 0 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .count {
    font-weight: 400;
  }
  .next {
    border-color: var(--accent);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .first {
    font-size: 16px;
    font-weight: 600;
  }
  .next p + p {
    margin-top: 2px;
  }
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .next .row {
    margin: 10px 0 6px;
  }
  .outside {
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--divider);
  }
  .outside p {
    flex: 1 1 200px;
  }
</style>
