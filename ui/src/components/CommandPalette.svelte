<script lang="ts">
  // The Ctrl+K command palette: every registered action, found by typing
  // (spec section 7, key interactions; NF-20).
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { paletteEntries, type PaletteEntry } from '../lib/palette';
  import { shortcutLabel } from '../lib/shortcuts';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  let query = $state('');
  let active = $state(0);
  let list: HTMLUListElement | undefined = $state();
  const entries = $derived(paletteEntries(actions, query, t, locale()));
  const current = $derived<PaletteEntry | undefined>(entries[active]);

  /** Runs an entry: the palette closes first, so the action acts on the window. */
  function run(entry: PaletteEntry | undefined): void {
    if (!entry?.enabled) {
      return;
    }
    view.closeDialog();
    actions.run(entry.id);
  }

  function move(to: number): void {
    active = Math.max(0, Math.min(entries.length - 1, to));
    list?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  function onkeydown(event: KeyboardEvent): void {
    const page = 8;
    const moves: Record<string, number> = {
      ArrowDown: active + 1,
      ArrowUp: active - 1,
      PageDown: active + page,
      PageUp: active - page,
    };
    const to = moves[event.key];
    if (to !== undefined) {
      move(to);
    } else if (event.key === 'Enter') {
      run(current);
    } else {
      return;
    }
    event.preventDefault();
  }

  let input: HTMLInputElement | undefined = $state();
  onMount(() => input?.focus());
</script>

<Modal label={t('palette.open')} onclose={() => view.closeDialog()} class="palette">
  <div class="search">
    <Icon name="search" />
    <input
      bind:this={input}
      bind:value={query}
      oninput={() => (active = 0)}
      {onkeydown}
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-autocomplete="list"
      aria-activedescendant={current ? `palette-${current.id}` : undefined}
      aria-label={t('palette.open')}
      placeholder={t('palette.placeholder')}
      autocomplete="off"
      spellcheck="false"
    />
  </div>
  <ul id="palette-list" role="listbox" aria-label={t('palette.results')} bind:this={list}>
    {#each entries as entry, index (entry.id)}
      <!-- The input keeps the focus and takes the keys (aria-activedescendant);
           the options take clicks only. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        id="palette-{entry.id}"
        role="option"
        tabindex="-1"
        aria-selected={index === active}
        aria-disabled={!entry.enabled}
        data-action-id={entry.id}
        data-index={index}
        onclick={() => run(entry)}
        onmousemove={() => (active = index)}
      >
        <span class="title">{entry.title}</span>
        {#if !entry.enabled}<span class="note">{t('palette.disabled')}</span>{/if}
        {#if entry.shortcut}
          <span class="keys">
            {#each shortcutLabel(entry.shortcut, t) as part, i (i)}<kbd>{part}</kbd>{/each}
          </span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if entries.length === 0}
    <p class="none" role="status">{t('palette.none')}</p>
  {/if}
</Modal>

<style>
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border);
    color: var(--muted);
  }
  input {
    flex: 1;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 15px;
    padding: 14px 0;
  }
  /* The field is the palette's only focus target and always has the focus;
     the global focus ring would cut across the dialog's edge. */
  input:focus-visible {
    outline: none;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    max-height: min(360px, 60vh);
    overflow-y: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 6px;
    cursor: pointer;
  }
  li[aria-selected='true'] {
    background: var(--sunken);
  }
  li[aria-disabled='true'] {
    cursor: default;
    color: var(--muted);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    font-size: 12px;
  }
  .keys {
    display: flex;
    gap: 3px;
  }
  kbd {
    font: inherit;
    font-size: 11px;
    color: var(--muted);
    padding: 1px 5px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--panel);
  }
  .none {
    margin: 0;
    padding: 14px;
    color: var(--muted);
  }
</style>
