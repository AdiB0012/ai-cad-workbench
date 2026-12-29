<script lang="ts">
  // The start page of a project (F-901; spec section 7, "Project plan"): how
  // far the parts are, what to do next, the open questions and every part by
  // its status. "Edit plan" shows the plan's entries and questions instead,
  // to be edited; each edit is an undo step of its own. Where a part stands
  // is the core's word (F-900, AD-14).
  import { getContext, untrack } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { PlanItemView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { readable } from '../lib/names.svelte';
  import { planLocked } from '../lib/plan-actions';
  import { aboutProject, pageParts, progressOf } from '../lib/plan-page';
  import { addItem, planOf, toBeBuilt, type PlanChange } from '../lib/project-plan';
  import { ownParts } from '../lib/references';
  import { nameOf } from '../lib/rename';
  import type { Actions } from '../lib/actions';
  import { panelRoom, type View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import OpenQuestions from './OpenQuestions.svelte';
  import PlanBoard from './PlanBoard.svelte';
  import PlanEntries from './PlanEntries.svelte';
  import PlanNext from './PlanNext.svelte';
  import PlanQuestions from './PlanQuestions.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const shown = $derived(core.plan);
  const plan = $derived(planOf(shown));
  const empty = $derived(plan.items.length + plan.questions.length === 0);
  const locked = $derived(planLocked(core));
  const parts = $derived(pageParts(shown, core.parts));
  const progress = $derived(progressOf(parts));
  /** The parts that the plan does not name; all of them, while there is no plan. */
  const outside = $derived(empty ? ownParts(core).map((part) => part.id) : shown.unplanned);
  const open = $derived(plan.questions.filter((q) => !q.answer).length);
  /** What the assistant beside the page takes of the window. */
  const beside = $derived(
    view.planChat ? view.shown('assistant', panelRoom('assistant', innerWidth.current ?? Infinity, innerHeight.current ?? Infinity)) : 0,
  );

  // The button that opened or closed the editing goes with it, so the focus
  // moves to the entry that opens, or to the button that leads back.
  let page = $state<HTMLElement>();
  let edited = view.planEditing && view.planEntry === null;
  $effect(() => {
    const editing = view.planEditing;
    if (editing === edited) return;
    edited = editing;
    const entry = untrack(() => (editing ? view.planEntry : null));
    const at = entry === null ? '[data-action="project.plan.edit"]' : `[data-action="project.plan.entry.${entry}"]`;
    page?.querySelector<HTMLElement>(at)?.focus();
  });

  /** What waits for the user elsewhere in the window: fixes or a preview over the model, or the assistant. */
  const waits = $derived.by((): { text: MessageKey; inWorkspace: boolean } | null => {
    const { waiting } = core.chat;
    if (core.versions.comparing !== null) return { text: 'versions.planWaits', inWorkspace: true };
    if (core.fixes !== null) return { text: 'planPage.fixesWait', inWorkspace: true };
    if (waiting === 'review' || waiting === 'run' || core.pendingChange !== null) return { text: 'planPage.changeWaits', inWorkspace: true };
    if (waiting === null) return null;
    return { text: waiting === 'project_plan' ? 'projectPlan.proposalWaits' : 'planPage.assistantWaits', inWorkspace: false };
  });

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
</script>

<!-- What an open entry offers: a part without a shape is built, any other one shows. -->
{#snippet more(item: PlanItemView)}
  {#if item.task}
    {#if !item.done}<ActionButton id={`project.plan.done.${item.id}`} variant="text" tone="secondary" />{/if}
  {:else if toBeBuilt(item, core.parts)}
    <ActionButton id={`project.plan.assistant.${item.id}`} variant="text" tone="secondary" />
    <ActionButton id={`project.plan.byHand.${item.id}`} variant="text" tone="secondary" />
  {:else}
    <ActionButton id={`project.plan.show.${item.id}`} variant="text" tone="secondary" />
  {/if}
{/snippet}

<main class="page" bind:this={page} style:right={`${beside}px`} aria-label={t('projectPlan.title')}>
  <div class="inner">
    <div class="top">
      <div class="words">
        <h1>{core.project?.name}</h1>
        <p class="about">{aboutProject(core, parts)}</p>
      </div>
      {#if progress.total > 0}
        <section class="progress" aria-label={t('planPage.progress')}>
          <p class="line">
            <span id="plan-page-confirmed">{t('planPage.confirmed', { count: progress.confirmed, total: progress.total })}</span>
            <span class="share num">{t('planPage.percent', { percent: progress.percent })}</span>
          </p>
          <div class="bar" role="progressbar" aria-labelledby="plan-page-confirmed" aria-valuemin="0" aria-valuemax={progress.total} aria-valuenow={progress.confirmed}>
            <span style:width={`${(progress.confirmed / progress.total) * 100}%`}></span>
          </div>
          {#if progress.open.length > 0}
            <p class="note">{progress.open.map(({ status, count }) => t(`planPage.count.${status}`, { count })).join(' · ')}</p>
          {/if}
        </section>
      {/if}
    </div>

    {#if waits}
      <div class="card waits" role="status">
        <p>{t(waits.text)}</p>
        {#if waits.inWorkspace}
          <ActionButton id="project.plan.waiting" variant="text" tone="secondary" />
        {:else if !view.planChat}
          <ActionButton id="panel.assistant.expand" variant="text" tone="secondary">{t('planPage.toAssistant')}</ActionButton>
        {/if}
      </div>
    {/if}
    {#if refused}<EditResultLine result={refused} />{/if}

    {#if view.planEditing}
      <div class="row">
        <section class="card main" aria-labelledby="project-plan-entries">
          <div class="head">
            <h2 id="project-plan-entries">{t('projectPlan.entries')}{#if plan.items.length > 0}<span class="count num">{plan.items.length}</span>{/if}</h2>
            <ActionButton id="project.plan.ask" variant="text" tone="secondary" />
            <ActionButton id="project.plan.edit" variant="text" tone="primary" />
          </div>
          <PlanEntries {plan} {shown} {locked} {more} scope="project.plan" bind:picked={view.planEntry} onchange={change} onrename={rename} />
          {#if outside.length > 0}
            <div class="outside">
              <p class="note">{t('projectPlan.outside', { names: outside.map((id) => nameOf({ part: id, feature: null })).join(', ') })}</p>
              <ActionButton id="project.plan.addParts" variant="text" tone="secondary" />
            </div>
          {/if}
        </section>
        <section class="card aside" aria-labelledby="project-plan-questions">
          <div class="head">
            <h2 id="project-plan-questions">{t('projectPlan.questions')}{#if open > 0}<span class="count num">{open}</span>{/if}</h2>
          </div>
          <PlanQuestions {plan} {locked} scope="project.plan" onchange={change} />
        </section>
      </div>
    {:else}
      <div class="row">
        <div class="main"><PlanNext /></div>
        {#if !empty}
          <section class="card aside" aria-labelledby="plan-page-questions">
            <div class="head">
              <h2 id="plan-page-questions">{t('planPage.openQuestions')}</h2>
              {#if open > 0}<span class="count num">{open}</span>{/if}
            </div>
            <OpenQuestions {plan} {locked} onchange={change} />
          </section>
        {/if}
      </div>
      <PlanBoard {parts} />
    {/if}
  </div>
</main>

<style>
  /* Over the panels and the viewport, which the window hides meanwhile. */
  .page {
    position: absolute;
    inset: 0;
    z-index: 8;
    visibility: visible;
    overflow: auto;
    background: var(--bg);
    container: plan-page / inline-size;
  }
  .inner {
    max-width: 1240px;
    box-sizing: border-box;
    margin: 0 auto;
    padding: 36px 24px 40px;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px 32px;
  }
  .words {
    flex: 1 1 300px;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font-size: 26px;
    font-weight: 600;
    letter-spacing: -0.01em;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .about {
    margin-top: 6px;
    color: var(--muted);
  }
  .progress {
    flex: 0 1 420px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .line {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    font-weight: 500;
  }
  .share {
    font-weight: 400;
    color: var(--muted);
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--input-border);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--primary-bg);
  }
  .note {
    font-size: 13px;
    color: var(--muted);
  }
  .waits {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 10px 14px;
  }
  .waits p {
    flex: 1 1 260px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: stretch;
    gap: 16px;
  }
  .main {
    flex: 3 1 520px;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .main > :global(.card) {
    flex: 1;
  }
  .aside {
    flex: 2 1 340px;
    min-width: 0;
  }
  .card.main,
  .card.aside {
    padding: 20px;
    box-sizing: border-box;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  h2 {
    flex: 1;
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .count {
    font-weight: 400;
    color: var(--muted);
  }
  h2 .count {
    margin-left: 6px;
  }
  .outside {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--divider);
  }
  .outside p {
    flex: 1 1 200px;
  }
</style>
