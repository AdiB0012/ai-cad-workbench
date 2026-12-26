<script lang="ts">
  // The preview of a build's change (F-205): what it alters, each value
  // before and after, as the core compared the staged model with the saved
  // one. The viewport draws the change as a ghost meanwhile. Names come
  // from the model and show as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { previewRows } from '../lib/preview';

  const core = getContext<CoreState>('core');
  const rows = $derived(core.pendingChange ? previewRows(core.pendingChange, t, core.slicing.parts) : []);
</script>

{#if core.pendingChange}
  <section class="preview" aria-labelledby="preview-title">
    <header>
      <h4 id="preview-title">{t('preview.title')}</h4>
      <span class="state">{t('preview.notApplied')}</span>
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
      <p class="empty">{t('preview.none')}</p>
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
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
