<script lang="ts">
  // The project's named sizes (F-102): each with its slider, and a form for
  // a new one. A new parameter is a set_parameter call like any other, so
  // the form refuses a name that is taken: the call would change that
  // parameter instead.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { nameProblem, typedValue } from '../lib/edit/parameters';
  import { t } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import ParameterEditor from './ParameterEditor.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  let adding = $state(false);
  let name = $state('');
  let value = $state('');
  let rows = $state<HTMLElement>();
  let nameField = $state<HTMLInputElement>();
  const taken = $derived(core.parameters.map((p) => p.name));
  const problem = $derived(name === '' ? null : nameProblem(name, taken));
  /** The core's refusal of what the form asked for. */
  const refused = $derived.by(() => {
    const { tool, input, result } = core.answer ?? {};
    const asked = (input as { name?: unknown } | undefined)?.name;
    return tool === 'set_parameter' && asked === name && !taken.includes(name) && result && !result.ok ? result : null;
  });

  /** Puts the form away, and the focus back on the button that opened it. */
  function close(): void {
    adding = false;
    name = '';
    value = '';
    addButton()?.focus();
  }

  // The button stands in the section's head, before the rows.
  const addButton = () => rows?.closest('section')?.querySelector<HTMLElement>('[data-action="parameter.add"]');

  /**
   * The parameter's own row, once the core shows it. The focus goes to its
   * first button: in a text field, Ctrl+Z would not undo the step.
   */
  async function focus(parameter: string): Promise<void> {
    await tick();
    rows?.querySelector<HTMLElement>(`[data-parameter="${CSS.escape(parameter)}"] [data-action]`)?.focus();
  }

  // The parameter the search found (NF-20).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || !('parameter' in want)) return;
    untrack(() => {
      view.reveal = null;
      void focus(want.parameter);
    });
  });

  /** The row that follows a deleted one, else the one before it, else the button that adds one. */
  function focusBeside(gone: string): void {
    const rest = core.parameters.filter((p) => p.name !== gone);
    const beside = rest.find((p) => p.name > gone) ?? rest.at(-1);
    if (beside) void focus(beside.name);
    else addButton()?.focus();
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const input = { name: name.trim(), value: typedValue(value, null) };
    if (input.value === '' || nameProblem(input.name, taken) !== null) return;
    const result = await core.edit('set_parameter', input, t('edit.addParameter', input));
    if (result?.ok) {
      close();
      await focus(input.name);
    }
  }

  $effect.pre(() =>
    actions.register({
      id: 'parameter.add',
      label: () => 'parameter.add',
      title: () => 'parameter.addTitle',
      pressed: () => adding,
      run: () => {
        if (adding) {
          close();
        } else {
          adding = true;
          // From the palette the form opens in a tree that Print prep folds away.
          view.showTree('parameters');
          void tick().then(() => nameField?.focus());
        }
      },
    }),
  );
</script>

<TreeSection section="parameters" count={core.parameters.length}>
  {#snippet extra()}<ActionButton id="parameter.add"><Icon name="plus" size={14} /></ActionButton>{/snippet}
  <div class="rows" bind:this={rows}>
    {#if adding}
      <!-- Escape puts the form away, wherever in it the focus is. -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <form onsubmit={add} onkeydown={(event) => event.key === 'Escape' && close()} aria-label={t('parameter.addTitle')}>
        <label>
          <span>{t('parameter.name')}</span>
          <input type="text" spellcheck="false" autocomplete="off" bind:value={name} bind:this={nameField} placeholder="plate_length" aria-invalid={problem !== null} />
        </label>
        <label>
          <span>{t('parameter.value')}</span>
          <input type="text" spellcheck="false" autocomplete="off" bind:value placeholder="60 mm" />
        </label>
        {#if problem}<p class="problem" role="status">{t(problem, { name })}</p>{/if}
        {#if refused}<EditResultLine result={refused} />{/if}
        <div class="row">
          <button type="submit" class="tb btn primary" disabled={name === '' || value.trim() === '' || problem !== null}>{t('parameter.create')}</button>
          <button type="button" class="tb btn" onclick={close}>{t('parameter.cancel')}</button>
        </div>
      </form>
    {/if}
    {#if core.parameters.length === 0}
      {#if !adding}<p class="empty">{t('project.noParameters')}</p>{/if}
    {:else}
      <ul class="parameters" aria-label={t('project.parameters')}>
        {#each core.parameters as parameter (parameter.name)}
          <li data-parameter={parameter.name}><ParameterEditor {parameter} onrenamed={focus} ondeleted={focusBeside} /></li>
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
  /* A car has hundreds of them: the browser lays out only those in view,
     and takes the others to be as high as they were last. Nothing shows
     outside such a row, so it is wider by the focus ring of its fields. */
  li {
    margin: 0 -4px;
    padding: 0 4px;
    content-visibility: auto;
    contain-intrinsic-height: auto 60px;
  }
  li + li {
    border-top: 1px solid var(--divider);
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
    display: grid;
    grid-template-columns: 48px 1fr;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  input {
    min-width: 0;
    font: inherit;
    padding: 2px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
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
  .empty {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
