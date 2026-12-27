<script lang="ts">
  // The preview of a build's change (F-205): what it alters, each value
  // before and after, as the core compared the staged model with the saved
  // one, and which other parts change with it (F-118). The viewport draws the
  // change as a ghost meanwhile. Names come from the model and show as text,
  // never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { alsoAffected, previewRows, type PreviewRow } from '../lib/preview';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  let {
    title,
    empty,
    rows: given,
  }: {
    /** What the list is headed, in place of "Preview, not applied". */
    title?: string;
    /** What it says when nothing differs. */
    empty?: string;
    /** The rows, for a card that has more to say than the change does. */
    rows?: PreviewRow[];
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const rows = $derived(given ?? (core.pendingChange ? previewRows(core.pendingChange, t, core.slicing.parts) : []));
  // What a change does to other parts says nothing of a kept version, which has all of them.
  const also = $derived(given || !core.pendingChange ? null : alsoAffected(core.pendingChange));

  $effect.pre(() =>
    actions.register({
      id: 'preview.assemble',
      label: () => 'preview.assemble',
      title: () => 'preview.assembleTitle',
      palette: false,
      run: () => {
        if (!also) return;
        view.mode = 'assemble';
        // The card with the decision stays in sight beside the parts.
        view.showAssistant();
        view.setHidden(also.parts, false);
        view.frame(also.parts[0]!, null);
      },
    }),
  );
</script>

{#if core.pendingChange}
  <section class="preview" aria-labelledby="preview-title">
    <header>
      <h4 id="preview-title">{title ?? t('preview.title')}</h4>
      {#if title === undefined}<span class="state">{t('preview.notApplied')}</span>{/if}
    </header>
    {#if rows.length > 0}
      <dl aria-label={t('preview.list')}>
        {#each rows as row, i (i)}
          <div class="row" class:warning={row.warning}>
            <dt>{row.label}</dt>
            <dd>
              {#if row.before !== null}<span class="before">{row.before}</span>{/if}
              {#if row.before !== null && row.after !== null}
                <span class="arrow" aria-hidden="true">→</span><span class="sr">{t('preview.to')}</span>
              {/if}
              {#if row.after !== null}<b class="after">{row.after}</b>{/if}
              {#if row.note}<span class="note">{row.note}</span>{/if}
            </dd>
          </div>
        {/each}
      </dl>
    {:else}
      <p class="empty">{empty ?? t('preview.none')}</p>
    {/if}
    {#if also}
      <div class="also">
        <span class="dot" aria-hidden="true"></span>
        <p>
          <strong>{t('preview.also', { parts: also.parts.map((part) => partName(part)).join(', ') })}</strong>
          {#if !also.moved}{t('preview.alsoShapeOnly')}{:else if also.reshaped.length > 0}{t('preview.alsoReshaped', { parts: also.reshaped.map((part) => partName(part)).join(', ') })}{/if}
          {#if also.moved}{t('preview.alsoMoved', { parts: also.moved })}{/if}
          {#if view.mode !== 'assemble'}<ActionButton id="preview.assemble" variant="text" />{/if}
        </p>
      </div>
    {/if}
  </section>
{/if}

<style>
  /* Inside the plan card: an accent band names the change, then its values. */
  .preview {
    border-top: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--accent-soft);
  }
  h4 {
    margin: 0;
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-size: inherit;
    font-weight: 600;
  }
  .state,
  .empty {
    font-size: 12px;
    color: var(--muted);
  }
  .empty {
    margin: 0;
    padding: 8px 12px;
  }
  dl {
    margin: 0;
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-variant-numeric: tabular-nums;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0 12px;
  }
  dt {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  dd {
    margin: 0 0 0 auto;
    text-align: right;
    overflow-wrap: anywhere;
  }
  .arrow {
    margin: 0 4px;
    color: var(--muted);
  }
  .after {
    font-weight: 600;
    color: var(--accent);
  }
  .warning dt,
  .warning .after {
    color: var(--warn);
  }
  .note {
    margin-left: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  /* A band under the values, as the mockup draws it. */
  .also {
    display: flex;
    gap: 8px;
    padding: 8px 12px;
    border-top: 1px solid var(--divider);
    background: var(--warn-soft);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .also p {
    margin: 0;
  }
  .also strong {
    font-weight: 600;
  }
  .also :global(.tb) {
    padding: 0;
    color: var(--accent);
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    margin-top: 5px;
    border-radius: 50%;
    background: var(--warn);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
