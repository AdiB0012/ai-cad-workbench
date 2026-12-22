<script lang="ts">
  // The picked feature's properties (F-107). First why the feature exists,
  // who wrote that and when (F-207). Each input shows as its add tool takes
  // it; a changed field goes to the core as one set_feature call and comes
  // back as a patch. Suppressing and moving are registered actions (NF-20).
  // Fields the tool cannot change in this version stay read-only
  // (Appendix A, 2.1).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { fieldText, fieldValue, isScalar, type PropertyRow, propertyRows, setFor } from '../lib/edit/fields';
  import { t } from '../lib/i18n/index.svelte';
  import { byline } from '../lib/intent';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const selection = $derived(core.selection);
  const name = $derived(selection ? `${selection.part}.${selection.feature.id}` : '');
  /** The inputs the panel lists, a group's fields each on a row of their own. */
  const rows = $derived(selection ? propertyRows(selection.feature.inputs) : []);
  /** Whether a row is shown as text only: lists, and anything else the panel cannot edit as one line. */
  const fixed = (row: PropertyRow) => !selection?.feature.settable || !isScalar(row.value);
  /**
   * The core's answer to the last edit, if it was made on this feature, or
   * made the feature (F-120). A refused `add_` made none: its form says why,
   * also when it asked for this feature's id.
   */
  const last = $derived.by(() => {
    const answer = core.answer;
    const input = answer?.input as { part?: unknown; id?: unknown } | undefined;
    if (!answer || !selection || input?.part !== selection.part || input.id !== selection.feature.id) return null;
    return answer.result.ok || !answer.tool.startsWith('add_') ? answer.result : null;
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

  async function onfield(event: Event, row: PropertyRow, shown: string): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const sel = selection;
    const text = input.value.trim();
    if (!sel || text === '' || text === shown) {
      input.value = shown;
      return;
    }
    const label = t('edit.setFeature', { feature: name, field: row.label, value: text });
    const value = fieldValue(row.key ?? row.field, text, core.parameters.map((p) => p.name));
    await core.edit(
      'set_feature',
      { part: sel.part, id: sel.feature.id, set: setFor(row, sel.feature.inputs, value) },
      label,
    );
  }
</script>

<section class="properties" bind:this={panel} tabindex="-1" aria-labelledby="feature-properties">
  <h3 id="feature-properties">{t('properties.title')}</h3>
  {#if selection}
    <p class="which">
      <span class="name">{name}</span>
      <span class="kind">{selection.feature.kind}</span>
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
    <div class="actions">
      <ActionButton id="feature.suppress" variant="text" />
      <ActionButton id="feature.moveUp" variant="text" />
      <ActionButton id="feature.moveDown" variant="text" />
    </div>
    {#if !selection.feature.settable}
      <p class="note">{t('properties.readOnly', { kind: selection.feature.kind })}</p>
    {:else if rows.some(fixed)}
      <p class="note">{t('properties.listsShown')}</p>
    {/if}
    <dl>
      {#each rows as row (`${name}/${row.label}`)}
        {@const shown = fieldText(row.value)}
        <dt>{row.label}</dt>
        <dd>
          {#if !fixed(row)}
            <input
              type="text"
              spellcheck="false"
              aria-label={t('properties.field', { field: row.label, feature: name })}
              value={shown}
              onchange={(event) => onfield(event, row, shown)}
            />
          {:else}
            <span class="fixed">{shown}</span>
          {/if}
        </dd>
      {/each}
    </dl>
    {#if last}
      <EditResultLine result={last} />
    {/if}
  {:else}
    <p class="empty">{t('properties.none')}</p>
  {/if}
</section>

<style>
  .properties:focus {
    outline: none;
  }
  .properties:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
  }
  h3 {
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
  .note,
  .empty {
    color: var(--muted);
    margin: 0 0 6px;
    font-size: 12px;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 3px 8px;
    margin: 0;
    font-size: 12px;
    align-items: center;
  }
  dt {
    color: var(--muted);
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
  .fixed {
    overflow-wrap: anywhere;
    font-family: var(--mono, monospace);
    font-size: 11px;
  }
</style>
