<script lang="ts">
  // The layout the project started from, in the project panel (F-413;
  // docs/architecture.md, "Layouts to start from"): a line for each bought
  // component it has a place for, with what is in it and which part brings it
  // along, or a choice of what the library has, and its rules, each with what
  // it misses. Where a part holds a component that stands beside its place,
  // the line says why, and offers no second one before the user asks for it.
  // The user can let go of a rule and says why, and can take it up again. A
  // project may come from elsewhere, so its texts show as text (NF-12). A
  // project that started empty has no such section.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, RuleView, SlotView } from '../lib/core';
  import { componentTitle } from '../lib/component-text';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { partName } from '../lib/names.svelte';
  import { jumpTo } from '../lib/reveal';
  import { besideText, candidates, fillCall, missText, WHY_CHARS } from '../lib/starting-layout';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import TreeSection from './TreeSection.svelte';

  type Row = `slot.${string}` | `rule.${string}`;

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** What the user picked for a slot, by the slot. Before that, what the layout proposes stands there. */
  let picks = $state<Record<string, string>>({});
  /** The slots for which the user asked for another component than the one a part holds beside it. */
  let others = $state<string[]>([]);
  /** The open form that lets go of a rule. */
  let leaving = $state<{ rule: string; why: string } | null>(null);
  let sending = $state(false);
  /** What the core said to the last change here, and the row it stands in: a slot and a rule may have the same id. */
  let answer = $state.raw<{ at: Row; result: EditResult } | null>(null);
  let field = $state<HTMLInputElement>();
  let rows = $state<HTMLElement>();

  const layout = $derived(core.layout);
  const locked = $derived(sending ? 'design.sending' : lockedBy(core));
  const library = $derived(core.components.components);
  const nameOf = (component: string) => {
    const spec = library.find((c) => c.id === component)?.spec;
    return spec ? componentTitle(spec) : component;
  };
  const slotNow = (id: string) => layout?.slots.find((slot) => slot.id === id);
  const ruleNow = (id: string) => layout?.rules.find((rule) => rule.id === id);
  const hasRow = (row: Row) => (row.startsWith('slot.') ? slotNow(row.slice(5)) : ruleNow(row.slice(5))) !== undefined;

  /** Whether the row of `slot` offers a component: not beside one that a part holds, unless the user asks. */
  const offers = (slot: SlotView) => slot.component === null && (slot.beside === null || others.includes(slot.id));

  /** What the list of `slot` stands on, as long as the library has it. */
  function picked(slot: SlotView): string {
    const all = candidates(slot, library);
    const wanted = picks[slot.id] ?? slot.proposed;
    return all.find((one) => one.id === wanted)?.id ?? '';
  }

  // What was picked or typed belongs to its project, also when the next one
  // started from the same layout.
  let folder = untrack(() => core.project?.folder);
  $effect.pre(() => {
    if (core.project?.folder === folder) return;
    folder = core.project?.folder;
    [picks, others, leaving, answer] = [{}, [], null, null];
  });

  /** Whether a part brings the component of the row's slot along by now: what was said of one that stood there by itself is over. */
  const isBrought = (row: Row) => row.startsWith('slot.') && (slotNow(row.slice(5))?.brought_by ?? null) !== null;

  // A project that closes, or an undo, takes the open form and the answer along.
  $effect.pre(() => {
    if (leaving !== null && ruleNow(leaving.rule)?.left !== null) leaving = null;
    if (answer !== null && (!hasRow(answer.at) || isBrought(answer.at))) answer = null;
    if (others.some((id) => !slotNow(id)?.beside)) others = others.filter((id) => slotNow(id)?.beside);
  });

  // The row of the checks asks for the rules: the first broken one, or the first.
  $effect(() => {
    if (view.reveal !== 'rules' || !rows) return;
    const row = rows.querySelector<HTMLElement>('[data-state="missed"]') ?? rows.querySelector<HTMLElement>('[data-rule]');
    untrack(() => (view.reveal = null));
    if (row) void tick().then(() => jumpTo(row));
  });

  async function send(at: Row, tool: string, input: Record<string, unknown>, label: string, confirmed = false): Promise<boolean> {
    if (sending) return false;
    sending = true;
    answer = null;
    const result = await core.edit(tool, input, label, confirmed);
    sending = false;
    // No answer at all is a failure, which the window shows.
    if (result && (!result.ok || result.warnings.length > 0)) answer = { at, result };
    return result?.ok === true;
  }

  /** Shows what else could go into a slot, or puts that away again. */
  function toggleOthers(id: string): void {
    others = others.includes(id) ? others.filter((other) => other !== id) : [...others, id];
  }

  async function fill(id: string): Promise<void> {
    const slot = slotNow(id);
    const component = slot && picked(slot);
    if (!slot || !component) return;
    const { tool, input } = fillCall(slot, component);
    if (!(await send(`slot.${id}`, tool, input as Record<string, unknown>, t('edit.layout.fill', { name: nameOf(component) })))) return;
    // The button is gone: the focus stays in the row.
    await tick();
    button(`slot.show.${id}`)?.focus();
  }

  const button = (action: string) => rows?.querySelector<HTMLElement>(`[data-action="${CSS.escape(action)}"]`);

  function open(rule: string): void {
    leaving = { rule, why: '' };
    view.showTree('layout');
    void tick().then(() => field?.focus());
  }

  function close(): void {
    const rule = leaving?.rule;
    leaving = null;
    void tick().then(() => button(`rule.leave.${rule}`)?.focus());
  }

  /** The click in the form is the user's own, as the tool asks for (F-209). */
  async function leave(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const why = leaving?.why.trim();
    if (!leaving || !why || locked) return;
    const { rule } = leaving;
    if (!(await send(`rule.${rule}`, 'set_layout_rule', { rule, keep: false, why }, t('edit.layout.leave'), true))) return;
    await tick();
    button(`rule.keep.${rule}`)?.focus();
  }

  async function keep(rule: string): Promise<void> {
    if (!(await send(`rule.${rule}`, 'set_layout_rule', { rule, keep: true }, t('edit.layout.keep'), true))) return;
    await tick();
    button(`rule.leave.${rule}`)?.focus();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.isComposing) return;
    event.stopPropagation();
    close();
  }

  const slots = $derived(layout?.slots.map((slot) => slot.id).join('\n') ?? '');
  const rules = $derived(layout?.rules.map((rule) => rule.id).join('\n') ?? '');
  $effect.pre(() => {
    const removes = slots.split('\n').filter(Boolean).flatMap((id) => [
      actions.register({
        id: `slot.fill.${id}`,
        label: () => 'layouts.fill',
        title: () => 'layouts.fillTitle',
        params: () => ({ slot: slotNow(id)?.name ?? id }),
        enabled: () => locked === null && slotNow(id) !== undefined && offers(slotNow(id)!) && picked(slotNow(id)!) !== '',
        why: () => locked ?? (slotNow(id)?.component !== null ? 'layouts.filled' : offers(slotNow(id)!) ? 'layouts.pickFirst' : 'layouts.isBeside'),
        run: () => void fill(id),
      }),
      actions.register({
        id: `slot.show.${id}`,
        label: () => 'layouts.show',
        params: () => ({ slot: slotNow(id)?.name ?? id }),
        enabled: () => (slotNow(id)?.component ?? slotNow(id)?.beside ?? null) !== null,
        why: () => 'layouts.waits',
        run: () => void core.selectTarget({ part: { part: slotNow(id)?.brought_by ?? slotNow(id)?.beside?.part ?? String(slotNow(id)?.input.part) } }, false),
      }),
      actions.register({
        id: `slot.other.${id}`,
        label: () => 'layouts.other',
        title: () => 'layouts.otherTitle',
        params: () => ({ slot: slotNow(id)?.name ?? id }),
        enabled: () => (slotNow(id)?.beside ?? null) !== null,
        why: () => 'layouts.noneBeside',
        pressed: () => others.includes(id),
        run: () => toggleOthers(id),
      }),
    ]);
    return () => removes.forEach((remove) => remove());
  });
  $effect.pre(() => {
    const removes = rules.split('\n').filter(Boolean).flatMap((id) => {
      const params = () => ({ rule: ruleNow(id)?.text ?? id });
      return [
        actions.register({
          id: `rule.leave.${id}`,
          label: () => 'layouts.leave',
          title: () => 'layouts.leaveTitle',
          params,
          enabled: () => locked === null && ruleNow(id)?.left === null,
          why: () => locked ?? 'layouts.isLeft',
          pressed: () => leaving?.rule === id,
          run: () => (leaving?.rule === id ? close() : open(id)),
        }),
        actions.register({
          id: `rule.keep.${id}`,
          label: () => 'layouts.keep',
          title: () => 'layouts.keepTitle',
          params,
          enabled: () => locked === null && (ruleNow(id)?.left ?? null) !== null,
          why: () => locked ?? 'layouts.isKept',
          run: () => void keep(id),
        }),
      ];
    });
    return () => removes.forEach((remove) => remove());
  });
</script>

{#snippet slotRow(slot: SlotView)}
  {@const all = offers(slot) ? candidates(slot, library) : []}
  <li data-slot={slot.id} data-filled={slot.component !== null} data-beside={(slot.beside ?? slot.moved)?.why}>
    {#if slot.component !== null}
      <button type="button" class="line filled" data-action={`slot.show.${slot.id}`} title={t('layouts.showTitle')} onclick={() => actions.run(`slot.show.${slot.id}`)}>
        {#if slot.moved === null}
          <span class="mark ok"><Icon name="check" size={12} /></span>
        {:else}
          <span class="mark"><span class="dot"></span></span>
        {/if}
        <span class="what">
          <span>{slot.name}</span>
          <span class="note">{slot.brought_by === null ? nameOf(slot.component) : t('layouts.broughtBy', { component: nameOf(slot.component), part: partName(slot.brought_by) })}</span>
          {#if slot.moved !== null}<span class="missed">{besideText(slot.moved)}</span>{/if}
        </span>
      </button>
    {:else}
      {#if slot.beside !== null}
        <button type="button" class="line filled" data-action={`slot.show.${slot.id}`} title={t('layouts.showTitle')} onclick={() => actions.run(`slot.show.${slot.id}`)}>
          <span class="mark"><span class="dot"></span></span>
          <span class="what">
            <span>{slot.name}</span>
            <span class="note">{t('layouts.broughtBy', { component: nameOf(slot.beside.component), part: partName(slot.beside.part) })}</span>
            <span class="missed">{besideText(slot.beside)}</span>
          </span>
        </button>
      {/if}
      <div class="line" class:under={slot.beside !== null}>
        {#if slot.beside !== null}
          <ActionButton id={`slot.other.${slot.id}`} variant="text" tone="secondary">{t('layouts.otherShort')}<span class="to">: {slot.name}</span></ActionButton>
        {:else}
          <span class="mark"><Icon name="component" size={12} /></span>
          <span class="what">
            <span>{slot.name}</span>
            {#if all.length === 0}<span class="note">{t('layouts.noneInLibrary')}</span>{/if}
          </span>
        {/if}
        {#if all.length > 0}
          <ActionButton id={`slot.fill.${slot.id}`} variant="text" tone="secondary">{t('layouts.fillShort')}<span class="to">: {slot.name}</span></ActionButton>
        {/if}
      </div>
      {#if all.length > 0}
        <select aria-label={t('layouts.choose', { slot: slot.name })} title={nameOf(picked(slot))} value={picked(slot)} disabled={locked !== null} onchange={(event) => (picks[slot.id] = event.currentTarget.value)}>
          {#if picked(slot) === ''}<option value="">{t('layouts.chooseOne')}</option>{/if}
          {#each all as one (one.id)}<option value={one.id}>{one.id === slot.proposed ? t('layouts.proposed', { name: one.name }) : one.name}</option>{/each}
        </select>
      {/if}
    {/if}
    {#if answer?.at === `slot.${slot.id}`}<EditResultLine result={answer.result} />{/if}
  </li>
{/snippet}

{#snippet ruleRow(rule: RuleView)}
  <li data-rule={rule.id} tabindex="-1" data-state={rule.left !== null ? 'left' : rule.miss ? 'missed' : 'holds'}>
    <div class="line">
      {#if rule.left !== null}
        <span class="mark"><Icon name="unlock" size={12} /></span>
      {:else if rule.miss}
        <span class="mark warn" role="img" aria-label={t('layouts.missed')}><span class="dot"></span></span>
      {:else}
        <span class="mark ok" role="img" aria-label={t('layouts.holds')}><Icon name="check" size={12} /></span>
      {/if}
      <span class="what">
        <span class="text">{rule.text}</span>
        {#if rule.left !== null}
          <span class="note">{t('layouts.leftBecause', { why: rule.left })}</span>
        {:else if rule.miss}
          <span class="missed">{missText(rule.miss, layout?.slots ?? [])}</span>
        {/if}
      </span>
      <span class="tools">
        {#if rule.left !== null}
          <ActionButton id={`rule.keep.${rule.id}`}><Icon name="undo" size={12} /></ActionButton>
        {:else}
          <ActionButton id={`rule.leave.${rule.id}`}><Icon name="unlock" size={12} /></ActionButton>
        {/if}
      </span>
    </div>
    {#if leaving?.rule === rule.id}
      <!-- Escape puts the form away, wherever in it the focus is. -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <form onsubmit={leave} {onkeydown} aria-label={t('layouts.leaveForm')}>
        <label>
          <span>{t('layouts.why')}</span>
          <input type="text" autocomplete="off" maxlength={WHY_CHARS} bind:value={leaving.why} bind:this={field} />
        </label>
        <p class="note">{t('layouts.leaveNote')}</p>
        <div class="row">
          <button type="submit" class="tb btn primary" disabled={leaving.why.trim() === '' || locked !== null} title={locked ? t(locked) : undefined}>{t('layouts.leaveYes')}</button>
          <button type="button" class="tb btn" onclick={close}>{t('form.cancel')}</button>
        </div>
      </form>
    {/if}
    {#if answer?.at === `rule.${rule.id}`}<EditResultLine result={answer.result} layout />{/if}
  </li>
{/snippet}

{#if layout}
  <div class="starting">
    <TreeSection section="layout" of={layout.name} count={layout.slots.length}>
      <div class="rows" bind:this={rows}>
        <h4 id="layout-slots">{t('layouts.slots')}</h4>
        <ul aria-labelledby="layout-slots">{#each layout.slots as slot (slot.id)}{@render slotRow(slot)}{/each}</ul>
        <h4 id="layout-rules">{t('layouts.rules')}</h4>
        <ul aria-labelledby="layout-rules">{#each layout.rules as rule (rule.id)}{@render ruleRow(rule)}{/each}</ul>
        {#if layout.sources.length > 0}
          <details>
            <summary>{t('layouts.sources')}</summary>
            {#each layout.sources as source (source.url)}<p class="source">{source.title}<br /><span class="note">{source.url}</span></p>{/each}
          </details>
        {/if}
      </div>
    </TreeSection>
  </div>
{/if}

<style>
  /* As the project tree below it, whose rows' own padding stands in for the panel's. */
  .starting {
    margin: 0 -6px 10px;
  }
  .rows {
    padding: 4px 8px 0 22px;
  }
  h4 {
    margin: 6px 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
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
    gap: 6px;
    width: 100%;
  }
  .under {
    padding: 4px 0 0 20px;
  }
  .filled {
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .filled:hover {
    background: var(--hover);
  }
  .filled:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .mark {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 18px;
    color: var(--muted);
  }
  .ok {
    color: var(--ok);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--warn);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .note,
  .missed {
    margin: 0;
    font-size: 12px;
  }
  .note {
    color: var(--muted);
  }
  .missed {
    color: var(--warn);
  }
  li[data-state='left'] .text {
    color: var(--muted);
    text-decoration: line-through;
  }
  /* The buttons look alike: a screen reader hears whose each one is. */
  .to {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .line :global(.btn) {
    position: relative;
    min-height: 22px;
    padding: 1px 8px;
    font-size: 12px;
  }
  select {
    width: calc(100% - 20px);
    height: 26px;
    margin: 4px 0 2px 20px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    font: inherit;
    font-size: 12px;
  }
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
  form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 6px 0;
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
  input {
    box-sizing: border-box;
    width: 100%;
    font: inherit;
    padding: 3px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .row {
    display: flex;
    gap: 6px;
  }
  details {
    margin: 8px 0 4px;
    font-size: 12px;
  }
  summary {
    color: var(--muted);
    cursor: pointer;
  }
  .source {
    margin: 4px 0 0;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
