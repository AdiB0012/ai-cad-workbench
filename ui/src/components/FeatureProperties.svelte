<script lang="ts">
  // The picked feature's properties (F-107), below the list of the open
  // part's features while it is one of them. First why the feature exists,
  // who wrote that and when (F-207). Each input has a name and its unit in
  // the user's language; a field holds the value as its add tool takes it,
  // and anything else is told in words (F-900). A changed field goes to the
  // core as one set_feature call and comes back as a patch. Suppressing and
  // moving are registered actions (NF-20). Fields the tool cannot change in
  // this version stay read-only (Appendix A, 2.1). A plain number can become
  // a parameter (F-102): then a slider changes it, and with it every number
  // in line with it. The core says which numbers those are, also inside the
  // lists. A bought component shows its name, and which of its sizes nobody
  // has measured (F-414).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { componentTitle, unmeasuredText } from '../lib/component-text';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { EditResult, Size } from '../lib/core';
  import { describe, describeOne, fieldLabel, fieldUnit } from '../lib/edit/describe';
  import { fieldText, fieldValue, isScalar, type PropertyRow, propertyRows, setFor } from '../lib/edit/fields';
  import { kindName } from '../lib/gist';
  import { nameProblem, sizeLabel, suggestName } from '../lib/edit/parameters';
  import { t } from '../lib/i18n/index.svelte';
  import { fullName } from '../lib/names.svelte';
  import { byline } from '../lib/intent';
  import { openedPart, openPart } from '../lib/project-tree';
  import { originText } from '../lib/references';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ExpressionField from './ExpressionField.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');
  const selection = $derived(core.selection);
  const shown = $derived(selection !== null && selection.part === openedPart(core, view)?.id);
  /** Tells the picked feature from the others, and what it is called. */
  const key = $derived(selection ? `${selection.part}.${selection.feature.id}` : '');
  const name = $derived(selection ? fullName(selection.part, selection.feature.id) : '');
  /** The inputs the panel lists, a group's fields each on a row of their own. */
  const rows = $derived(selection ? propertyRows(selection.feature.inputs).filter((row) => imported === null || row.field !== 'file') : []);
  /** The file an import holds, as the project knows it (F-709): it stands there by the name it came with, not by its hash. */
  const imported = $derived(selection?.feature.kind === 'import' ? (core.imports.files.find((known) => known.file === selection.feature.inputs.file) ?? null) : null);
  /** Whether a row is shown as text only: lists, and anything else the panel cannot edit as one line. */
  const fixed = (row: PropertyRow) => !selection?.feature.settable || !isScalar(row.value);
  const sizes = $derived(selection?.feature.sizes ?? []);
  /** The size a row of its own shows. */
  const sizeOf = (row: PropertyRow) => sizes.find((s) => s.field === row.path);
  /** The sizes inside the lists, such as an outline's length: the rows show no field for them. */
  const inLists = $derived(sizes.filter((s) => !rows.some((row) => row.path === s.field)));
  /** The bought component the feature places: its name, and its sizes nobody has measured, as the project keeps them. */
  const bought = $derived.by(() => {
    const id = selection?.feature.kind === 'component' ? selection.feature.inputs.component : undefined;
    if (!selection || typeof id !== 'string') return null;
    const { part } = selection;
    const note = core.checks.find((c) => c.part === part)?.components.find((n) => n.component === id);
    const held = core.components.components.find((c) => c.id === id)?.spec;
    return { name: note?.name ?? (held ? componentTitle(held) : id), unmeasured: note?.unmeasured ?? [] };
  });
  const taken = $derived(core.parameters.map((p) => p.name));
  /** The number that is getting a name, with the name so far. */
  let naming = $state<{ feature: string; field: string; name: string } | null>(null);
  const named = $derived(naming?.feature === key ? naming : null);
  const problem = $derived(named ? nameProblem(named.name.trim(), taken) : null);
  let nameField = $state<HTMLInputElement>();
  /**
   * The core's answer to the last edit, if it was made on this feature, or
   * made the feature (F-120). A refused `add_` made none: its form says why,
   * also when it asked for this feature's id.
   */
  const last = $derived.by(() => {
    const answer = core.answer;
    const input = answer?.input as { part?: unknown; id?: unknown } | undefined;
    if (answer?.tool === 'make_parameter' && answer.result.ok) return null;
    if (!answer || !selection || input?.part !== selection.part || input.id !== selection.feature.id) return null;
    if (!answer.result.ok) return answer.tool.startsWith('add_') ? null : answer.result;
    // The sizes nobody has measured stand in the panel already.
    return { ...answer.result, warnings: answer.result.warnings.filter((w) => w.code !== 'COMPONENT_UNMEASURED') };
  });
  let panel = $state<HTMLElement>();

  // Where the menu's "Edit" goes: the first field to change, or the panel
  // when the feature has none.
  $effect.pre(() =>
    actions.register({
      id: 'properties.focus',
      label: () => 'properties.title',
      palette: false,
      run: () => (panel?.querySelector<HTMLElement>('input') ?? panel)?.focus(),
    }),
  );

  // Each number that can become a parameter has its own action (NF-20).
  $effect.pre(() => {
    const sel = selection;
    if (!sel) return;
    const removes = sel.feature.sizes.map((size) =>
      actions.register({
        id: `feature.makeParameter.${size.field}`,
        label: () => 'parameter.make',
        title: () => (size.places > 1 ? 'parameter.makeTitleMany' : 'parameter.makeTitle'),
        params: () => ({ what: sizeLabel(size, t), feature: name, count: String(size.places), value: size.value }),
        run: () => {
          naming = { feature: key, field: size.field, name: suggestName(sel.part, sel.feature, size, taken) };
          openPart(core, view, sel.part);
          view.showTree('features');
          void tick().then(() => nameField?.select());
        },
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  async function make(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const sel = selection;
    if (!sel || !named || problem !== null) return;
    const { field } = named;
    const to = named.name.trim();
    const input = { part: sel.part, id: sel.feature.id, field, name: to };
    const result = await core.edit('make_parameter', input, t('edit.makeParameter', { name: to, feature: name }));
    if (!result?.ok) return;
    naming = null;
    // The size is a parameter now, so its button went with the form.
    panel?.focus();
  }

  /** Puts the form for a name away, and the focus back on the button that opened it. */
  function endNaming(field: string): void {
    naming = null;
    panel?.querySelector<HTMLElement>(`[data-action="feature.makeParameter.${CSS.escape(field)}"]`)?.focus();
  }

  async function setField(row: PropertyRow, text: string): Promise<EditResult | null> {
    const sel = selection;
    if (!sel) return null;
    const value = fieldValue(row.key ?? row.field, text, core.parameters.map((p) => p.name));
    const told = describeOne(row.path, value, sel.part);
    const label = t('edit.setFeature', { feature: name, field: fieldLabel(row.path), value: told });
    return core.edit(
      'set_feature',
      { part: sel.part, id: sel.feature.id, set: setFor(row, sel.feature.inputs, value) },
      label,
    );
  }
</script>

{#snippet makeButton(size: Size)}
  <ActionButton id={`feature.makeParameter.${size.field}`}><Icon name="slider" size={14} /></ActionButton>
{/snippet}

{#snippet nameForm(size: Size)}
  {#if named?.field === size.field}
    <!-- Escape puts the form away, wherever in it the focus is. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form onsubmit={make} onkeydown={(event) => event.key === 'Escape' && endNaming(size.field)}>
      <input
        type="text"
        spellcheck="false"
        autocomplete="off"
        aria-label={t('parameter.nameFor', { what: sizeLabel(size, t) })}
        aria-invalid={problem !== null}
        bind:value={named.name}
        bind:this={nameField}
      />
      <button type="submit" class="tb btn primary" disabled={problem !== null}>{t('parameter.create')}</button>
      {#if problem}
        <p class="problem" role="status">{t(problem, { name: named.name })}</p>
      {:else if size.places > 1}
        <p class="note">{t('parameter.inLine', { count: String(size.places) })}</p>
      {/if}
    </form>
  {/if}
{/snippet}

{#if selection && shown}
  <section class="properties" bind:this={panel} tabindex="-1" aria-labelledby="feature-properties">
    <h4 id="feature-properties">{t('properties.title')}</h4>
    <p class="which">
      <span class="name" title={key}>{name}</span>
      <span class="kind">{kindName(selection.feature)}</span>
      {#if selection.feature.suppressed}<span class="mark">{t('feature.suppressedMark')}</span>{/if}
    </p>
    {#if selection.feature.intent}
      <div class="intent">
        <p class="why"><span class="label">{t('intent.label')}</span> {selection.feature.intent.text}</p>
        <p class="by">{byline(selection.feature.intent)}</p>
      </div>
    {:else}
      <p class="note">{t('intent.missingNote')}</p>
    {/if}
    {#if bought}
      <p class="bought">
        <span class="name">{bought.name}</span>
        {#if bought.unmeasured.length > 0}<br /><span class="note">{unmeasuredText(bought.unmeasured)}</span>{/if}
      </p>
    {/if}
    {#if imported}
      <p class="bought"><span class="name">{imported.name}</span><br /><span class="note">{originText(imported)}</span></p>
    {/if}
    <div class="actions">
      <ActionButton id="feature.suppress" variant="text" />
      <ActionButton id="feature.moveUp" variant="text" />
      <ActionButton id="feature.moveDown" variant="text" />
    </div>
    {#if !selection.feature.settable}
      <p class="note">{t('properties.readOnly')}</p>
    {:else if rows.some(fixed)}
      <p class="note">{t('properties.listsShown')}</p>
    {/if}
    <dl>
      {#each rows as row (`${key}/${row.path}`)}
        {@const label = fieldLabel(row.path)}
        {@const unit = fixed(row) ? '' : fieldUnit(row.path)}
        {@const size = sizeOf(row)}
        <dt title={row.path}>{label}{#if unit}{' '}<span class="unit">({unit})</span>{/if}</dt>
        <dd class:sized={size}>
          {#if !fixed(row)}
            <ExpressionField
              value={fieldText(row.value)}
              label={t('properties.field', { field: unit ? `${label} (${unit})` : label, feature: name })}
              commit={(text) => setField(row, text)}
            />
          {:else}
            {@const lines = describe(row.path, row.value, selection.part)}
            {#if lines.length === 1}
              <span class="fixed">{lines[0]}</span>
            {:else}
              <!-- A long list scrolls by itself, so the fields below it stay in reach. -->
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <ol class="fixed" aria-label={t('properties.field', { field: label, feature: name })} tabindex="0">
                {#each lines as line, i (i)}<li>{line}</li>{/each}
              </ol>
            {/if}
          {/if}
          {#if size}{@render makeButton(size)}{@render nameForm(size)}{/if}
        </dd>
      {/each}
    </dl>
    {#if inLists.length > 0}
      <h5 id="feature-sizes">{t('properties.sizes')}</h5>
      <ul class="sizes" aria-labelledby="feature-sizes">
        {#each inLists as size (size.field)}
          <li title={size.field}>
            <span class="what">{sizeLabel(size, t)}</span>
            <span class="value">{size.value}</span>
            {@render makeButton(size)}
            {@render nameForm(size)}
          </li>
        {/each}
      </ul>
    {/if}
    {#if last}
      <EditResultLine result={last} />
    {/if}
  </section>
{/if}

<style>
  /* It belongs to the row above it, so a line at its side ties it to the list. */
  .properties {
    margin: 6px 8px 4px 22px;
    padding: 2px 0 2px 10px;
    border-left: 2px solid var(--accent-soft);
  }
  .properties:focus {
    outline: none;
  }
  .properties:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  h4 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .which {
    margin: 0 0 6px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: baseline;
  }
  .name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .kind,
  .mark {
    color: var(--muted);
    font-size: 12px;
  }
  .bought {
    margin: 0 0 8px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .intent {
    margin: 0 0 8px;
    font-size: 12px;
  }
  .intent p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .label,
  .by {
    color: var(--muted);
  }
  .label {
    font-weight: 600;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 8px;
  }
  .actions :global(.tb) {
    padding: 3px 8px;
    font-size: 12px;
    background: var(--card);
    border: 1px solid var(--card-line);
    box-shadow: var(--elev-1);
  }
  .actions :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
    color: var(--accent);
    border-color: var(--accent);
  }
  .actions :global(.tb:disabled) {
    color: var(--muted);
    opacity: 0.6;
  }
  .note {
    color: var(--muted);
    margin: 0 0 6px;
    font-size: 12px;
  }
  dl {
    display: grid;
    /* A long name wraps, so that the field beside it keeps its room. */
    grid-template-columns: fit-content(45%) 1fr;
    gap: 3px 8px;
    margin: 0;
    font-size: 12px;
    align-items: center;
  }
  dt {
    color: var(--muted);
  }
  /* Beside a list the name stands at its first line. */
  dt:has(+ dd > ol) {
    align-self: start;
  }
  dd {
    margin: 0;
    min-width: 0;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    padding: 2px 6px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
    color: inherit;
  }
  .sized,
  .sizes li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .sized > :global(input),
  .sizes .what {
    flex: 1;
    min-width: 0;
  }
  .sized :global(.ib),
  .sizes :global(.ib) {
    flex: none;
    width: 22px;
    height: 22px;
  }
  h5 {
    margin: 10px 0 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .sizes {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12px;
  }
  .sizes .what {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  form {
    flex: 1 0 100%;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  form input {
    flex: 1;
    min-width: 0;
  }
  form .tb {
    padding: 2px 8px;
    font-size: 12px;
  }
  form p {
    flex: 1 0 100%;
    margin: 0;
  }
  .problem {
    font-size: 12px;
    color: var(--bad);
  }
  .fixed {
    overflow-wrap: anywhere;
  }
  ol.fixed {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 33vh;
    overflow: auto;
  }
  ol.fixed li + li {
    margin-top: 2px;
  }
</style>
