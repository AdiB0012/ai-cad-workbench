<script lang="ts">
  // The short form of a tool from the right-click menu (F-120;
  // docs/architecture.md, "Right-click menu"). It is built from the tool's
  // input schema: the selection is filled in, and the form asks for the rest.
  // "Add" sends one edit_call, the call the AI makes for the same feature
  // (F-902, AC-23). A refusal shows here and the form stays open.
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, FeatureView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { fieldName, optionName, toolName } from '../lib/menu/actions';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { choicesOf, inputOf, shownFields, startValues, type ShownField, type ToolForm } from '../lib/menu/forms';
  import { selectionLabel } from '../lib/selection-label';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';

  let { form }: { form: ToolForm } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  const name = $derived(toolName(form.tool.name));
  const part = $derived(core.parts.find((p) => p.id === form.target.part));
  const features = $derived<FeatureView[]>(part?.features ?? []);
  // The dialog is made for one form: a new form is a new dialog.
  let values = $state(untrack(() => startValues(form, part, name)));
  const fields = $derived(shownFields(form, values));
  const input = $derived(inputOf(form, values, core.parameters.map((p) => p.name)));
  const own = $derived((form.tool.input.properties ?? {}) as Record<string, unknown>);
  let sending = $state(false);
  /** Why the tool refused the last try, until the user changes something. */
  let refused = $state.raw<EditResult | null>(null);
  /** The last try did not reach the tool; `core.failure` says why. */
  let failed = $state(false);
  let frame = $state<HTMLElement>();

  const what = $derived(
    form.target.references.map((reference) =>
      selectionLabel({ part: form.target.part, kind: 'face' in reference ? 'face' : 'edge', reference }),
    ),
  );

  function unit(field: string): string {
    if (field.endsWith('_mm')) return 'mm';
    return field.endsWith('_deg') ? '°' : '';
  }

  function text(field: string): string {
    const value = values[field];
    return typeof value === 'string' ? value : '';
  }

  function list(field: string): string[] {
    const value = values[field];
    return Array.isArray(value) ? value : [];
  }

  function set(field: string, value: string | boolean | string[]): void {
    values = { ...values, [field]: value };
    refused = null;
    failed = false;
  }

  function close(): void {
    view.closeDialog();
    menu.form = null;
  }

  async function apply(): Promise<void> {
    if (!input || sending) return;
    const feature = typeof input.id === 'string' ? `${form.target.part}.${input.id}` : form.target.part;
    const label = t('id' in input ? 'edit.add' : 'edit.tool', { feature, tool: name });
    if (form.tool.risk === 'confirm') {
      menu.question = { tool: form.tool.name, input, label, title: name, text: t('confirm.tool'), yes: 'confirm.run' };
      view.dialog = 'confirm';
      menu.form = null;
      return;
    }
    sending = true;
    const result = await core.edit(form.tool.name, input, label);
    sending = false;
    if (result?.ok) {
      // The new feature is picked, so its properties show what changed.
      if (typeof input.id === 'string') core.select(form.target.part, input.id);
      close();
    } else {
      refused = result;
      failed = result === null;
    }
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'tool.apply',
        label: () => ('id' in own ? 'form.add' : 'form.apply'),
        palette: false,
        enabled: () => input !== null && !sending,
        run: () => void apply(),
      }),
      actions.register({ id: 'tool.cancel', label: () => 'form.cancel', palette: false, run: close }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // The first value to type gets the focus.
  onMount(() => {
    const typed = [...(frame?.querySelectorAll<HTMLInputElement | HTMLSelectElement>('.field input, .field select') ?? [])];
    (typed.find((field) => field.value === '') ?? typed[0])?.focus();
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('tool.apply');
    }
  }
</script>

{#snippet label(field: string, optional: boolean)}
  <label for={`tool-${field}`}>{fieldName(field)}{#if optional}<span class="optional">{t('form.optional')}</span>{/if}</label>
{/snippet}

{#snippet ask({ name: field, kind, required }: ShownField)}
  {#if kind.kind === 'features'}
    <fieldset class="field features">
      <legend>{fieldName(field)}</legend>
      <div class="ticks">
        {#each choicesOf('features', features) as id (id)}
          <label class="tick">
            <input
              type="checkbox"
              checked={list(field).includes(id)}
              onchange={(event) =>
                set(field, choicesOf('features', features).filter((f) => (f === id ? event.currentTarget.checked : list(field).includes(f))))}
            />
            {id}
          </label>
        {/each}
      </div>
    </fieldset>
  {:else if kind.kind === 'position'}
    <div class="field" role="group" aria-label={fieldName(field)}>
      <span class="name">{fieldName(field)}</span>
      <div class="value">
        {#each ['X', 'Y'] as axis, i (axis)}
          <input
            type="text"
            inputmode="decimal"
            spellcheck="false"
            autocomplete="off"
            placeholder={axis}
            aria-label={t('form.axis', { field: fieldName(field), axis })}
            value={list(field)[i] ?? ''}
            oninput={(event) => set(field, list(field).map((was, j) => (j === i ? event.currentTarget.value : was)))}
          />
        {/each}
        <span class="unit">mm</span>
      </div>
      <p class="hint">{t('form.positionHint')}</p>
    </div>
  {:else}
    <div class="field">
      {@render label(field, !required)}
      <div class="value">
        {#if kind.kind === 'choice' || kind.kind === 'sketch'}
          <select id={`tool-${field}`} value={text(field)} onchange={(event) => set(field, event.currentTarget.value)}>
            {#if text(field) === '' || !required}<option value="">{t(required ? 'form.choose' : 'form.default')}</option>{/if}
            {#each kind.kind === 'choice' ? kind.options : choicesOf('sketch', features) as option (option)}
              <option value={option}>{kind.kind === 'choice' ? optionName(option) : option}</option>
            {/each}
          </select>
        {:else if kind.kind === 'switch'}
          <input
            id={`tool-${field}`}
            type="checkbox"
            checked={values[field] === true}
            onchange={(event) => set(field, event.currentTarget.checked)}
          />
        {:else}
          <input
            id={`tool-${field}`}
            type="text"
            inputmode={kind.kind === 'quantity' && kind.words.length === 0 ? 'decimal' : 'text'}
            spellcheck="false"
            autocomplete="off"
            title={kind.kind === 'quantity' ? t('form.quantityTitle') : undefined}
            value={text(field)}
            oninput={(event) => set(field, event.currentTarget.value)}
          />
          {#if unit(field)}<span class="unit">{unit(field)}</span>{/if}
        {/if}
      </div>
      {#if kind.kind === 'quantity' && kind.words.length > 0}
        <p class="hint">{t('form.words', { words: kind.words.join(', ') })}</p>
      {/if}
    </div>
  {/if}
{/snippet}

<Modal labelledby="tool-title" onclose={close} class="tool">
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="frame" bind:this={frame} {onkeydown}>
    <h2 id="tool-title">{name}</h2>
    <ul class="what" aria-label={t('selection.panel')}>
      {#each what as line, i (i)}<li>{line}</li>{/each}
    </ul>
    {#each fields as field (field.name)}{@render ask(field)}{/each}
    {#if 'id' in own || 'intent' in own}
      <div class="about">
        {#each ['id', 'intent'].filter((field) => field in own) as field (field)}
          <div class="field">
            {@render label(field, false)}
            <div class="value">
              <input
                id={`tool-${field}`}
                type="text"
                spellcheck={field === 'intent'}
                autocomplete="off"
                value={text(field)}
                oninput={(event) => set(field, event.currentTarget.value)}
              />
            </div>
          </div>
        {/each}
      </div>
    {/if}
    {#if refused}<EditResultLine result={refused} />{/if}
    {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    <div class="choices">
      <ActionButton id="tool.cancel" variant="text" tone="secondary" />
      <ActionButton id="tool.apply" variant="text" tone="primary" />
    </div>
  </div>
</Modal>

<style>
  :global(.modal.tool) {
    width: min(400px, calc(100vw - 32px));
  }
  .frame {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .what {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 96px;
    overflow-y: auto;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .field {
    display: grid;
    grid-template-columns: 120px 1fr;
    align-items: center;
    gap: 2px 10px;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  .field > label,
  .name,
  legend {
    color: var(--muted);
  }
  .optional {
    display: block;
    font-size: 11px;
  }
  .value {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .value input[type='text'],
  select {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .unit {
    color: var(--muted);
    font-size: 12px;
  }
  .hint {
    grid-column: 2;
    margin: 0;
    font-size: 11px;
    color: var(--muted);
  }
  legend {
    padding: 0 0 4px;
  }
  .features {
    display: block;
  }
  .ticks {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 140px;
    overflow-y: auto;
    padding: 6px 8px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
  }
  .tick {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .about {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--divider);
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .choices :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
