<script lang="ts">
  // One parameter, edited by hand (F-107; spec section 7, key interaction 4).
  // The expression field sends set_parameter when it changes; a number typed
  // without a unit is in the parameter's own. A parameter
  // that is a plain number gets a slider: dragging previews each value
  // through the core, only the newest one at a time, and releasing commits
  // it once as one undo step (architecture, "Live edits"). The UI keeps no
  // copy of the value: the change comes back as a patch.
  // A length can follow the project's scale (F-103). Its field and its
  // slider then hold the size of the real thing, with both sizes in view.
  // Below it stands what uses the parameter: what the slider moves. A new
  // name follows everywhere, and only a parameter nothing uses can be
  // deleted (F-102). "Why?" tells its reason, what it follows and who set it
  // when (F-208).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, ParameterView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { canFollow, realSize, scaled, untied } from '../lib/edit/full-size';
  import { nameProblem, typedValue, usersOf } from '../lib/edit/parameters';
  import { expressionAt, literal, sliderRange } from '../lib/edit/slider';
  import { t } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ExpressionField from './ExpressionField.svelte';
  import Icon from './Icon.svelte';
  import WhyAnswer from './WhyAnswer.svelte';

  let {
    parameter,
    onrenamed,
    ondeleted,
  }: {
    parameter: ParameterView;
    /** The focus was here as the parameter got the name `name`: its row is another one now. */
    onrenamed?: (name: string) => void;
    /** The focus was here as the parameter `name` went. */
    ondeleted?: (name: string) => void;
  } = $props();
  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const users = $derived(usersOf(parameter.used_by));
  const taken = $derived(core.parameters.map((p) => p.name));
  /** The name being typed, or `null` while the parameter keeps its own. */
  let renaming = $state<string | null>(null);
  let nameField = $state<HTMLInputElement>();
  let row = $state<HTMLElement>();
  const problem = $derived(renaming === null || renaming.trim() === parameter.name ? null : nameProblem(renaming.trim(), taken));

  /** Whether the answer to "Why?" shows. */
  let asking = $state(false);

  /** The size of the real thing that the field holds, or `null` where it holds the expression itself. */
  const real = $derived(realSize(parameter));
  /** What the core gets for the text of the field or the slider. */
  const written = (text: string): string => (real === null ? text : scaled(text));
  /** Whether the user can let it follow the scale, or keep it from that. */
  const ties = $derived(canFollow(parameter, core.imports.one_to));

  const number = $derived(parameter.error === null ? literal(real ?? parameter.expression) : null);
  const range = $derived(number ? sliderRange(number.value, number.unit) : null);
  /** The slider's position while a drag is under way. */
  let dragging = $state<number | null>(null);
  /** Counts the slider's moves, so a commit ends only the drag it came from. */
  let moves = 0;
  /** The expression the newest preview answered for, and its answer. */
  let shown = $state<{ expression: string; result: EditResult } | null>(null);
  /** The core's answer to the last edit, if it was made on this parameter. */
  const committed = $derived.by(() => {
    const answer = core.answer;
    const input = answer?.input as { name?: unknown; follow?: unknown[] } | undefined;
    const own = ['set_parameter', 'rename_parameter', 'delete_parameter'];
    const tied = answer?.tool === 'set_scale' && input?.follow?.length === 1 && input.follow[0] === parameter.name;
    return answer && (tied || (own.includes(answer.tool) && input?.name === parameter.name)) ? answer.result : null;
  });

  const live = new Coalescer<string>(async (expression) => {
    const result = await core.preview('set_parameter', { name: parameter.name, value: written(expression) });
    // A preview that failed leaves no older answer behind for its value.
    if (dragging !== null) {
      shown = result ? { expression, result } : null;
    }
  });

  function positionText(value: number): string {
    return number && range ? expressionAt(value, number.unit, range.step) : String(value);
  }

  function oninput(event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    moves += 1;
    dragging = value;
    live.push(positionText(value));
  }

  async function commit(text: string): Promise<EditResult | null> {
    const mine = moves;
    live.drop();
    const expression = written(text);
    const label = t('edit.setParameter', { name: parameter.name, value: expression });
    const result = await core.edit('set_parameter', { name: parameter.name, value: expression }, label);
    // A newer move, such as a held arrow key, keeps its own drag going.
    if (moves === mine) {
      dragging = null;
      shown = null;
    }
    return result;
  }

  /** Lets the parameter follow the scale at the size it has, or keeps it there from now on. */
  async function tie(event: Event & { currentTarget: HTMLInputElement }): Promise<void> {
    const [box, { name }, { one_to }] = [event.currentTarget, parameter, core.imports];
    if (real === null) await core.edit('set_scale', { one_to, follow: [name] }, t('edit.follow', { name }));
    else {
      const value = untied(real, one_to);
      await core.edit('set_parameter', { name, value }, t('edit.setParameter', { name, value }));
    }
    // The patch says what holds, also when the core refused.
    box.checked = real !== null;
  }

  function onrelease(event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    void commit(positionText(value));
  }

  /**
   * Ends the renaming, and sends the new name if there is one. A name that
   * cannot be waits to be mended. The focus stays with the parameter when a
   * key ended it (`keyed`), and where the user clicked otherwise.
   */
  async function rename(keyed: boolean): Promise<void> {
    const to = renaming?.trim();
    if (to === undefined || problem !== null) return;
    endRenaming(keyed);
    if (to === '' || to === parameter.name) return;
    const { name } = parameter;
    const result = await core.edit('rename_parameter', { name, to }, t('edit.renameParameter', { name, to }));
    if (result?.ok && keyed) onrenamed?.(to);
  }

  /** Puts the field for the new name away, and the focus back on the button that opened it. */
  function endRenaming(keyed: boolean): void {
    renaming = null;
    if (keyed) void tick().then(() => row?.querySelector<HTMLElement>('[data-action^="parameter.rename."]')?.focus());
  }

  function onnamekey(event: KeyboardEvent): void {
    if (event.key === 'Enter') void rename(true);
    if (event.key === 'Escape') endRenaming(true);
  }

  /** Deletes the parameter. Its row goes, and the focus with it, if it was there. */
  async function remove(name: string): Promise<void> {
    const focused = row?.contains(document.activeElement) ?? false;
    const result = await core.edit('delete_parameter', { name }, t('edit.deleteParameter', { name }));
    if (result?.ok && focused) ondeleted?.(name);
  }

  function endWhy(): void {
    asking = false;
    row?.querySelector<HTMLElement>('[data-action^="parameter.why."]')?.focus();
  }

  // Asking, renaming and deleting are actions, so the palette lists them (NF-20).
  $effect.pre(() => {
    const { name } = parameter;
    const removes = [
      actions.register({
        id: `parameter.why.${name}`,
        label: () => 'why.askTitle',
        params: () => ({ what: name, value: parameter.value ?? t('project.noValue') }),
        pressed: () => asking,
        run: () => {
          asking = !asking;
          if (asking) view.showTree('parameters');
        },
      }),
      actions.register({
        id: `parameter.rename.${name}`,
        label: () => 'parameter.rename',
        title: () => 'parameter.renameTitle',
        params: () => ({ name }),
        run: () => {
          renaming = name;
          view.showTree('parameters');
          void tick().then(() => nameField?.select());
        },
      }),
      actions.register({
        id: `parameter.delete.${name}`,
        label: () => 'parameter.delete',
        title: () => (users.length > 0 ? 'parameter.deleteUsed' : 'parameter.deleteTitle'),
        params: () => ({ name, users: users.join(', ') }),
        enabled: () => users.length === 0,
        run: () => void remove(name),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<div class="parameter" role="group" aria-label={parameter.name} bind:this={row}>
  <div class="line">
    {#if renaming !== null}
      <input
        class="rename"
        type="text"
        spellcheck="false"
        aria-label={t('parameter.newName', { name: parameter.name })}
        aria-invalid={problem !== null}
        bind:value={renaming}
        bind:this={nameField}
        onkeydown={onnamekey}
        onblur={() => rename(false)}
      />
    {:else}
      <!-- A long name breaks behind an underscore. -->
      <span class="name">{#each parameter.name.split(/(?<=_)/) as piece, i (i)}{piece}<wbr />{/each}</span>
      <span class="tools">
        <ActionButton id={`parameter.rename.${parameter.name}`}><Icon name="edit" size={12} /></ActionButton>
        <ActionButton id={`parameter.delete.${parameter.name}`}><Icon name="remove" size={12} /></ActionButton>
      </span>
    {/if}
    {#if dragging !== null}
      <span class="num next">{t('edit.preview', { value: positionText(dragging) })}</span>
    {:else}
      <span class="num value" class:error={parameter.error !== null} title={parameter.error ?? undefined}>
        {parameter.value ?? t('project.noValue')}
      </span>
    {/if}
  </div>
  {#if problem && renaming !== null}<p class="problem" role="status">{t(problem, { name: renaming })}</p>{/if}
  <div class="field">
    <ExpressionField
      value={real ?? parameter.expression}
      label={t(real === null ? 'parameter.expression' : 'parameter.realSize', { name: parameter.name })}
      read={(text) => typedValue(text, parameter.value)}
      {commit}
    />
    <ActionButton id={`parameter.why.${parameter.name}`}><Icon name="why" size={14} /></ActionButton>
  </div>
  {#if ties || (parameter.to_scale === 'follows' && parameter.full_size)}
    <div class="scale">
      {#if ties}<label><input type="checkbox" checked={real !== null} onchange={tie} />{t('scale.follows')}</label>{/if}
      {#if parameter.to_scale === 'follows' && parameter.full_size}<span class="num">{t('scale.real', { size: parameter.full_size })}</span>{/if}
    </div>
  {/if}
  {#if number && range}
    <input
      class="slider"
      type="range"
      min={range.min}
      max={range.max}
      step={range.step}
      value={dragging ?? number.value}
      aria-label={t('parameter.slider', { name: parameter.name })}
      aria-valuetext={positionText(dragging ?? number.value)}
      {oninput}
      onchange={onrelease}
    />
  {/if}
  {#if shown && dragging !== null}
    <!-- An answer for an older position than the slider's shows dimmed until the newest arrives. -->
    <div class:stale={shown.expression !== positionText(dragging)}><EditResultLine result={shown.result} /></div>
  {:else if committed && !committed.ok}
    <EditResultLine result={committed} />
  {:else}
    <p class="users" title={users.join(', ')}>
      {users.length > 0 ? t('edit.usedBy', { features: users.join(', ') }) : t('parameter.unused')}
    </p>
  {/if}
  {#if asking}
    <WhyAnswer
      id={`parameter.${parameter.name}`}
      question={{ parameter: parameter.name }}
      what={`${parameter.name} ${parameter.value ?? ''}`}
      onclose={endWhy}
    />
  {/if}
</div>

<style>
  .parameter {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 4px 0;
  }
  .line {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  /* The tools show while the pointer or the focus is on the parameter. */
  .tools {
    display: flex;
    align-self: center;
    margin-right: auto;
    opacity: 0;
  }
  .parameter:hover .tools,
  .parameter:focus-within .tools {
    opacity: 1;
  }
  /* "Why?" stands beside the value, as in a feature's properties. */
  .field {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .field > :global(input) {
    flex: 1;
    min-width: 0;
  }
  .field > :global(.ib) {
    flex: none;
    width: 22px;
    height: 22px;
  }
  .scale {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 12px;
    font-size: 12px;
    color: var(--muted);
  }
  .scale label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .scale input {
    margin: 0;
  }
  .tools :global(.ib) {
    width: 20px;
    height: 20px;
  }
  .rename {
    flex: 1;
    min-width: 0;
    font: inherit;
    font-weight: 500;
    padding: 0 6px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--card);
    color: inherit;
  }
  .problem {
    margin: 0;
    font-size: 12px;
    color: var(--bad);
  }
  .users {
    margin: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 12px;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .value.error {
    color: var(--bad);
  }
  .next {
    color: var(--accent);
  }
  .stale {
    opacity: 0.6;
  }
  .slider {
    width: 100%;
    margin: 0;
    accent-color: var(--accent-fill);
  }
</style>
