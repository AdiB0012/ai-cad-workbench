<script lang="ts">
  // What the user decided for the whole project (F-212, D-17), in the
  // project panel: each decision with its reason and its day, a form for a
  // new one and to change one. The assistant starts each message with the
  // list. One that came with the project from elsewhere says that it does
  // not count until the user confirms it (NF-12). Every text is a person's
  // or the assistant's, and shows as text (F-810).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { DecisionView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { addDecision, changeDecision, DECISION_CHARS, decisionOf, decisionProblem, DECISIONS_MAX, decisionsLocked, removeDecision } from '../lib/decisions';
  import { dayOf, moment } from '../lib/history';
  import { t } from '../lib/i18n/index.svelte';
  import { short } from '../lib/project-plan';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** The open form: for the decision that reads `was`, or a new one with `null`. */
  let form = $state<{ was: string | null; decision: string; why: string } | null>(null);
  let sending = $state(false);
  let rows = $state<HTMLElement>();
  let field = $state<HTMLTextAreaElement>();

  const locked = $derived(sending ? 'design.sending' : decisionsLocked(core));
  const full = $derived(core.decisions.length >= DECISIONS_MAX);
  const problem = $derived(form === null || form.decision.trim() === '' ? null : decisionProblem(form.decision, core.decisions, form.was));
  /** The core's refusal of what the form asked for. */
  const refused = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    return tool === 'set_decisions' && result && !result.ok ? result : null;
  });

  // A decision that is gone, such as by an undo, takes its form along.
  $effect.pre(() => {
    const was = form?.was ?? null;
    if (was !== null && !core.decisions.some((it) => it.decision === was)) form = null;
  });

  function open(entry: DecisionView | null): void {
    form = { was: entry?.decision ?? null, decision: entry?.decision ?? '', why: entry?.why ?? '' };
    // From the palette the form opens in a section that may be folded away.
    view.showTree('decisions');
    void tick().then(() => field?.focus());
  }

  /** The button that adds one stands in the section's head, before the rows. */
  const button = (action: string) => rows?.closest('section')?.querySelector<HTMLElement>(`[data-action="${CSS.escape(action)}"]`);

  /** Gives the focus to a decision's first button; without that row, to the button that adds one. */
  async function focus(decision: string | undefined): Promise<void> {
    await tick();
    const at = core.decisions.findIndex((it) => it.decision === decision);
    (button(`decision.edit.${at}`) ?? button('decision.add'))?.focus();
  }

  function close(): void {
    const was = form?.was ?? undefined;
    form = null;
    void focus(was);
  }

  async function save(event?: Event): Promise<void> {
    event?.preventDefault();
    if (form === null || locked !== null || form.decision.trim() === '' || problem !== null) return;
    const { was } = form;
    const entry = decisionOf(form.decision, form.why);
    const said = { decision: short(entry.decision) };
    sending = true;
    const result = await core.editDecisions(
      was === null ? addDecision(entry) : changeDecision(was, entry),
      t(was === null ? 'edit.decision.add' : 'edit.decision.change', said),
    );
    sending = false;
    // No answer at all is a failure, which the window shows, or nothing to change.
    if (result && !result.ok) return;
    form = null;
    void focus(entry.decision);
  }

  async function remove(at: number): Promise<void> {
    const entry = core.decisions[at];
    if (!entry) return;
    const focused = rows?.contains(document.activeElement) ?? false;
    const beside = core.decisions[at + 1] ?? core.decisions[at - 1];
    const result = await core.editDecisions(removeDecision(entry.decision), t('edit.decision.remove', { decision: short(entry.decision) }));
    if (result?.ok && focused) void focus(beside?.decision);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.stopPropagation();
      close();
    } else if (event.key === 'Enter' && event.target instanceof HTMLTextAreaElement) {
      // One line of text: Enter saves it, as in the other fields.
      void save(event);
    }
  }

  $effect.pre(() =>
    actions.register({
      id: 'decision.add',
      label: () => 'decision.add',
      title: () => 'decision.addTitle',
      enabled: () => locked === null && (!full || form?.was === null),
      why: () => locked ?? 'decisions.full',
      pressed: () => form !== null && form.was === null,
      run: () => {
        if (form !== null && form.was === null) close();
        else open(null);
      },
    }),
  );

  // The rows are known by their place, which each of their actions reads as it is now.
  const count = $derived(core.decisions.length);
  $effect.pre(() => {
    const removes = Array.from({ length: count }, (_, at) => {
      const now = () => core.decisions[at];
      const shared = { params: () => ({ decision: short(now()?.decision ?? '') }), why: () => locked };
      return [
        actions.register({
          id: `decision.edit.${at}`,
          label: () => 'decision.edit',
          ...shared,
          enabled: () => locked === null,
          pressed: () => form !== null && form.was === now()?.decision,
          run: () => {
            const entry = now();
            if (entry) open(entry);
          },
        }),
        actions.register({
          id: `decision.remove.${at}`,
          label: () => 'decision.remove',
          title: () => 'decision.removeTitle',
          ...shared,
          enabled: () => locked === null,
          run: () => void remove(at),
        }),
        actions.register({
          id: `decision.confirm.${at}`,
          label: () => 'decision.confirmThis',
          title: () => 'decision.confirmTitle',
          ...shared,
          enabled: () => now()?.own === false,
          run: () => void core.confirmDecision(now()?.decision ?? ''),
        }),
      ];
    }).flat();
    return () => removes.forEach((remove) => remove());
  });
</script>

{#snippet fields()}
  {#if form}
    <!-- Escape puts the form away, wherever in it the focus is. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form onsubmit={save} {onkeydown} aria-label={t(form.was === null ? 'decisions.new' : 'decisions.change')}>
      <label>
        <span>{t('decisions.what')}</span>
        <textarea rows="2" maxlength={DECISION_CHARS} bind:value={form.decision} bind:this={field} placeholder={t('decisions.example')} aria-invalid={problem !== null}
        ></textarea>
      </label>
      <label>
        <span>{t('decisions.why')}</span>
        <input type="text" autocomplete="off" maxlength={DECISION_CHARS} bind:value={form.why} />
      </label>
      {#if problem}<p class="problem" role="status">{t(problem)}</p>{/if}
      {#if refused}<EditResultLine result={refused} />{/if}
      <div class="row">
        <button type="submit" class="tb btn primary" disabled={form.decision.trim() === '' || problem !== null || locked !== null} title={locked ? t(locked) : undefined}>
          {t('decisions.save')}
        </button>
        <button type="button" class="tb btn" onclick={close}>{t('decisions.cancel')}</button>
      </div>
    </form>
  {/if}
{/snippet}

<TreeSection section="decisions" count={core.decisions.length}>
  {#snippet extra()}<ActionButton id="decision.add"><Icon name="plus" size={14} /></ActionButton>{/snippet}
  <div class="rows" bind:this={rows}>
    {#if form?.was === null}{@render fields()}{/if}
    {#if core.decisions.length === 0}
      {#if form === null}<p class="empty">{t('decisions.empty')}</p>{/if}
    {:else}
      <ul aria-label={t('decisions.title')}>
        {#each core.decisions as entry, at (entry.decision)}
          {@const day = dayOf(entry.made)}
          <li data-decision={at} data-own={entry.own}>
            {#if form !== null && form.was === entry.decision}
              {@render fields()}
            {:else}
              <div class="line">
                <span class="decision">{entry.decision}</span>
                <span class="tools">
                  <ActionButton id={`decision.edit.${at}`}><Icon name="edit" size={12} /></ActionButton>
                  <ActionButton id={`decision.remove.${at}`}><Icon name="remove" size={12} /></ActionButton>
                </span>
              </div>
              {#if entry.why || day !== ''}
                <p class="note" title={day === '' ? undefined : moment(entry.made)}>{[entry.why, day].filter(Boolean).join(' · ')}</p>
              {/if}
              {#if !entry.own}
                <!-- NF-12: whoever shared the project may have written it. -->
                <div class="foreign">
                  <p>{t('decisions.foreign')}</p>
                  <ActionButton id={`decision.confirm.${at}`} variant="text" tone="secondary">{t('decision.confirm')}</ActionButton>
                </div>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</TreeSection>

<style>
  .rows {
    padding: 4px 8px 0 22px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    padding: 4px 0;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  .line {
    display: flex;
    align-items: flex-start;
    gap: 4px;
  }
  .decision {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  /* As in the list of parameters: the buttons show at the row in use. */
  .tools {
    display: flex;
    flex: none;
    opacity: 0;
  }
  li:hover .tools,
  li:focus-within .tools {
    opacity: 1;
  }
  .tools :global(.ib) {
    width: 20px;
    height: 20px;
  }
  .note,
  .foreign p,
  .empty {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* What does not count yet reads fainter than what does. */
  li[data-own='false'] .decision {
    color: var(--muted);
  }
  .foreign {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    margin-top: 4px;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--warn-soft);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 8px;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 7px;
    background: var(--card);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--muted);
  }
  input,
  textarea {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    font: inherit;
    padding: 3px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  textarea {
    resize: vertical;
  }
  .row {
    display: flex;
    gap: 6px;
  }
  .problem {
    margin: 0;
    font-size: 12px;
    color: var(--bad);
  }
</style>
