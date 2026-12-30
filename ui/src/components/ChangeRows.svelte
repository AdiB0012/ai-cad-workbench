<script lang="ts">
  // What a change alters, a row for each value with the one before and the
  // one after (F-205). Names come from the model and show as text, never as
  // HTML (F-810).
  import { t } from '../lib/i18n/index.svelte';
  import type { PreviewRow } from '../lib/preview';

  let { rows, label }: { rows: readonly PreviewRow[]; /** What a screen reader calls the list. */ label: string } = $props();
</script>

<dl aria-label={label}>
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

<style>
  dl {
    margin: 0;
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
