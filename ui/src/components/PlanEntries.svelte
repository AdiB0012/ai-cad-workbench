<script lang="ts">
  // The parts and tasks of a project plan, in the order to work in (F-901).
  // A click on one opens it: its name, its note, what it needs first and its
  // place, each of them an edit of its own. The plan view shows the
  // project's plan this way, with where each entry stands, and the
  // assistant's card shows a proposed one, with what it would change.
  // Names and notes can come from the assistant or from someone else's
  // project: they show as text, never as HTML (F-810).
  import { getContext, type Snippet } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PlanItemView, PlannedItem, ProjectPlanView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { lifecycleLabel, lifecycleTitle } from '../lib/lifecycle';
  import { NAME_MAX, nameTaken, tidied } from '../lib/names.svelte';
  import { instead, notMadeTitle } from '../lib/references';
  import {
    addItem,
    dependents,
    entryName,
    heldText,
    moveItem,
    newItem,
    placeItem,
    plannedName,
    removeItem,
    setItem,
    setNeed,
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
    shown,
    marks,
    more,
    picked = $bindable(null),
    onchange,
    onrename,
  }: {
    plan: Plan;
    /** Names the actions: the plan view and a card can stand side by side. */
    scope: 'project.plan' | 'proposal';
    /** Why nothing can be edited now. */
    locked: MessageKey | null;
    /** Where the entries stand, for the project's own plan. */
    shown?: ProjectPlanView;
    /** What a proposed plan changes. */
    marks?: Marks;
    /** What else an open entry offers. */
    more?: Snippet<[PlanItemView]>;
    /** The open entry, by its id. */
    picked?: string | null;
    onchange: (change: PlanChange, label: string) => void;
    /** Gives a part of the project another name. Without it such a part keeps its name here. */
    onrename?: (id: string, name: string) => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const uid = $props.id();

  /** The open entry, while the plan has it. */
  const open = $derived(plan.items.some((item) => item.id === picked) ? picked : null);

  const nameOf = (item: PlannedItem) => entryName(item, core.parts);
  const nameById = (id: string) => nameOf(plan.items.find((item) => item.id === id) ?? { id });
  /** Another entry or part has the typed name already, so it is not taken. */
  let refused = $state<{ id: string; name: string } | null>(null);

  function toggle(id: string): void {
    picked = open === id ? null : id;
    refused = null;
  }

  function rename(item: PlannedItem, typed: string): void {
    const [name, exists] = [tidied(typed), !item.task && core.parts.some((part) => part.id === item.id)];
    refused = null;
    if (name === nameOf(item)) return;
    const taken = name !== '' && (nameTaken(core.parts, item.id, name) ?? plan.items.find((i) => i.id !== item.id && nameOf(i).toLowerCase() === name.toLowerCase()));
    if (taken) {
      refused = { id: item.id, name };
    } else if (exists) {
      onrename?.(item.id, name);
    } else {
      onchange(setItem(item.id, { name: plannedName(item.id, name) }), t('edit.plan.rename', { name: nameOf(item), to: name || nameById(item.id) }));
    }
  }

  const change = (id: string, fields: Partial<PlannedItem>) => onchange(setItem(id, fields), t('edit.plan.change', { name: nameById(id) }));

  // The rows are actions, so a key or a test can open one; the palette
  // leaves them out, since its search finds the parts themselves (NF-20).
  const ids = $derived(plan.items.map((item) => item.id).join(' '));
  $effect.pre(() => {
    const removes = (ids === '' ? [] : ids.split(' ')).map((id) =>
      actions.register({
        id: `${scope}.entry.${id}`,
        label: () => 'projectPlan.openEntry',
        params: () => ({ name: nameById(id) }),
        palette: false,
        run: () => toggle(id),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  $effect.pre(() => {
    const id = open;
    if (id === null) return;
    const at = () => plan.items.findIndex((item) => item.id === id);
    const params = () => ({ name: nameById(id) });
    const move = (by: -1 | 1) => onchange(moveItem(id, by), t('edit.plan.move', { name: nameById(id) }));
    const removes = [
      actions.register({
        id: `${scope}.up`,
        label: () => 'projectPlan.up',
        title: () => 'projectPlan.upTitle',
        params,
        enabled: () => locked === null && at() > 0,
        why: () => locked,
        run: () => move(-1),
      }),
      actions.register({
        id: `${scope}.down`,
        label: () => 'projectPlan.down',
        title: () => 'projectPlan.downTitle',
        params,
        enabled: () => locked === null && at() < plan.items.length - 1,
        why: () => locked,
        run: () => move(1),
      }),
      actions.register({
        id: `${scope}.remove`,
        label: () => 'projectPlan.remove',
        title: () => (core.parts.some((part) => part.id === id) ? 'projectPlan.removeKeepsPart' : 'projectPlan.removeTitle'),
        params,
        enabled: () => locked === null,
        why: () => locked,
        run: () => onchange(removeItem(id), t('edit.plan.remove', params())),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // The line that adds an entry.
  let typed = $state('');
  let kind = $state<'part' | 'task'>('part');
  const made = $derived(newItem(typed, kind === 'task', plan, core.parts));

  function add(event: SubmitEvent): void {
    event.preventDefault();
    if (locked !== null || !made || !('item' in made)) return;
    onchange(addItem(made.item), t('edit.plan.add', { name: entryName(made.item, core.parts) }));
    typed = '';
  }

  const MARKS: Record<Mark, MessageKey> = { new: 'proposal.mark.new', changed: 'proposal.mark.changed', moved: 'proposal.mark.moved' };

  /** The menu that says after which entry this one comes. */
  function place(id: string, after: string): void {
    onchange(placeItem(id, after === '' ? null : after), t('edit.plan.move', { name: nameById(id) }));
  }
</script>

{#if plan.items.length > 0}
  <ol class="entries" aria-label={t('projectPlan.entries')}>
    {#each plan.items as item, i (item.id)}
      {@const at = shown?.items.find((one) => one.id === item.id)}
      {@const part = item.task ? undefined : core.parts.find((p) => p.id === item.id)}
      {@const word = part ? instead(part) : null}
      {@const held = at && shown ? heldText(at, shown, t) : null}
      {@const mark = marks?.items.get(item.id)}
      <li class:open={open === item.id} data-entry={item.id} data-next={shown?.next[0] === item.id || undefined}>
        <div class="line">
          <button
            type="button"
            class="head"
            data-action={`${scope}.entry.${item.id}`}
            aria-expanded={open === item.id}
            aria-controls={open === item.id ? `${uid}-${item.id}` : undefined}
            onclick={() => actions.run(`${scope}.entry.${item.id}`)}
          >
            <span class="n num">{i + 1}</span>
            <span class="words">
              <span class="name" class:finished={at?.finished}>{nameOf(item)}</span>
              {#if held}<span class="held">{held}</span>{/if}
              {#if !shown && item.note}<span class="held">{item.note}</span>{/if}
            </span>
            {#if mark}<span class="mark" data-mark={mark}>{t(MARKS[mark])}</span>{/if}
          </button>
          {#if item.task && shown}
            <label class="tick">
              <input
                type="checkbox"
                checked={item.done ?? false}
                disabled={locked !== null}
                onchange={(event) => {
                  const done = event.currentTarget.checked;
                  // The box follows the plan, not the click: the core may refuse it.
                  event.currentTarget.checked = item.done ?? false;
                  onchange(setItem(item.id, { done }), t(done ? 'edit.plan.done' : 'edit.plan.undone', { name: nameOf(item) }));
                }}
              />
              {t('projectPlan.task')}
            </label>
          {:else if item.task}
            <span class="status">{t('projectPlan.task')}</span>
          {:else if part && word}
            <span class="status" title={t(notMadeTitle(part))}>{t(word)}</span>
          {:else if part}
            <span class="status" data-status={part.lifecycle.status} title={lifecycleTitle(part.lifecycle, t)}>{lifecycleLabel(part.lifecycle, t)}</span>
          {:else}
            <span class="status" data-status="planned">{t('lifecycle.planned')}</span>
          {/if}
        </div>
        {#if open === item.id}
          {@const after = plan.items[i - 1]?.id ?? ''}
          {@const later = dependents(plan, item.id)}
          <!-- Escape closes the entry, wherever in it the focus is. -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="form" id={`${uid}-${item.id}`} onkeydown={(event) => event.key === 'Escape' && (event.stopPropagation(), toggle(item.id))}>
            <label>
              <span>{t('projectPlan.name')}</span>
              <input
                type="text"
                spellcheck="false"
                autocomplete="off"
                maxlength={NAME_MAX}
                value={nameOf(item)}
                disabled={locked !== null || (part !== undefined && !onrename)}
                title={part && !onrename ? t('projectPlan.nameOfPart') : undefined}
                aria-invalid={refused?.id === item.id}
                onchange={(event) => rename(item, event.currentTarget.value)}
              />
            </label>
            {#if refused?.id === item.id}<p class="problem" role="status">{t('projectPlan.taken', { name: refused.name })}</p>{/if}
            <label>
              <span>{t('projectPlan.note')}</span>
              <textarea rows="2" maxlength={TEXT_MAX} value={item.note ?? ''} disabled={locked !== null} onchange={(event) => change(item.id, { note: event.currentTarget.value })}></textarea>
            </label>
            <EntryPicker
              label={t('projectPlan.needs')}
              disabled={locked !== null}
              picked={item.needs ?? []}
              choices={plan.items
                .filter((other) => other.id !== item.id)
                .map((other) => ({ id: other.id, name: nameOf(other), ...(later.has(other.id) ? { why: t('projectPlan.needsThis') } : {}) }))}
              onpick={(id, on) => onchange(setNeed(item.id, id, on), t('edit.plan.change', { name: nameOf(item) }))}
            />
            <label>
              <span>{t('projectPlan.after')}</span>
              <select value={after} disabled={locked !== null || plan.items.length < 2} onchange={(event) => place(item.id, event.currentTarget.value)}>
                <option value="">{t('projectPlan.first')}</option>
                {#each plan.items.filter((other) => other.id !== item.id) as other (other.id)}<option value={other.id}>{nameOf(other)}</option>{/each}
              </select>
            </label>
            <div class="row">
              {#if at}{@render more?.(at)}{/if}
              <span class="spacer"></span>
              <ActionButton id={`${scope}.up`}><Icon name="chevronUp" /></ActionButton>
              <ActionButton id={`${scope}.down`}><Icon name="chevronDown" /></ActionButton>
              <ActionButton id={`${scope}.remove`}><Icon name="remove" /></ActionButton>
            </div>
          </div>
        {/if}
      </li>
    {/each}
  </ol>
{/if}
{#if marks && marks.removedItems.length > 0}
  <p class="removed">{t('proposal.removes', { names: marks.removedItems.map(nameOf).join(', ') })}</p>
{/if}

<form class="add" onsubmit={add} aria-label={t('projectPlan.add')}>
  <input
    type="text"
    spellcheck="false"
    autocomplete="off"
    maxlength={NAME_MAX}
    placeholder={t('projectPlan.addName')}
    aria-label={t('projectPlan.addName')}
    bind:value={typed}
    disabled={locked !== null}
  />
  <select bind:value={kind} aria-label={t('projectPlan.kind')} disabled={locked !== null}>
    <option value="part">{t('projectPlan.part')}</option>
    <option value="task">{t('projectPlan.task')}</option>
  </select>
  <button type="submit" class="tb btn" disabled={locked !== null || !made || !('item' in made)}>{t('form.add')}</button>
</form>
{#if made && 'there' in made}<p class="problem" role="status">{t('projectPlan.taken', { name: made.there })}</p>{/if}

<style>
  .entries {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  li {
    border-bottom: 1px solid var(--divider);
  }
  li.open {
    background: var(--well);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 7px 4px 7px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    text-align: left;
  }
  .head:hover {
    background: var(--hover);
  }
  .head:focus-visible {
    outline-offset: -2px;
  }
  .n {
    flex: none;
    min-width: 16px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
  .words {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .name.finished {
    color: var(--muted);
  }
  .held {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .status,
  .tick {
    flex: none;
    max-width: 45%;
    padding-right: 8px;
    font-size: 12px;
    color: var(--muted);
    text-align: right;
  }
  .status[data-status='checked'],
  .status[data-status='print_ready'],
  .status[data-status='printed'],
  .status[data-status='fit_confirmed'] {
    color: var(--ok);
  }
  .tick {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .mark {
    flex: none;
    padding: 0 6px;
    border-radius: 8px;
    font-size: 11px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 8px 10px 30px;
  }
  label:not(.tick) {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--muted);
  }
  input[type='text'],
  textarea,
  select {
    min-width: 0;
    font: inherit;
    font-size: 13px;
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
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .spacer {
    flex: 1;
  }
  .add {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
  }
  .add input {
    flex: 1 1 140px;
  }
  .removed,
  .problem {
    margin: 6px 0 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .problem {
    color: var(--bad);
  }
</style>
