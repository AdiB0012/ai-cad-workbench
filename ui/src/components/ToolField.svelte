<script lang="ts">
  // One line of a form of the Design tool bar: a name, its controls side by
  // side, their unit, and what there is to say about them.
  import type { Snippet } from 'svelte';
  import { t } from '../lib/i18n/index.svelte';

  let {
    name,
    control = null,
    optional = false,
    unit = '',
    hint = '',
    now = false,
    children,
  }: {
    name: string;
    /** The id of the one control the name is of; several controls are a group with that name. */
    control?: string | null;
    optional?: boolean;
    unit?: string;
    hint?: string;
    /** Whether the hint says how it stands now, and not how the field is meant. */
    now?: boolean;
    children: Snippet;
  } = $props();
</script>

<div class="field" role={control === null ? 'group' : undefined} aria-label={control === null ? name : undefined}>
  {#snippet title()}{name}{#if optional}<span class="optional">{t('form.optional')}</span>{/if}{/snippet}
  {#if control === null}<span class="name">{@render title()}</span>{:else}<label class="name" for={control}>{@render title()}</label>{/if}
  <div class="value">
    {@render children()}
    {#if unit}<span class="unit">{unit}</span>{/if}
  </div>
  {#if hint}<p class="hint" class:now role={now ? 'status' : undefined}>{hint}</p>{/if}
</div>

<style>
  .field {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
    min-width: 0;
  }
  .name {
    color: var(--muted);
    overflow-wrap: anywhere;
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
  .value :global(input:not([type='checkbox'], [type='radio'])),
  .value :global(select) {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    scroll-margin-bottom: var(--foot, 0);
  }
  .value :global(input[type='range']) {
    padding: 0;
    border: none;
    background: none;
  }
  .value :global(:is(input, select):disabled) {
    opacity: 0.5;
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
    overflow-wrap: anywhere;
  }
  .hint.now {
    color: var(--text);
  }
</style>
