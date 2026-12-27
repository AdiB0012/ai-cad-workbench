<script lang="ts">
  // The Ctrl+K command palette: every registered action, and the parts,
  // features and parameters of the open project, found by typing (spec
  // section 7, key interactions; NF-20). The header's search field opens it.
  import { getContext, onMount, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { followAction } from '../lib/plan-actions';
  import { goTo, searchEntries, type SearchResult } from '../lib/search';
  import { shortcutLabel } from '../lib/shortcuts';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  let query = $state('');
  let active = $state(0);
  let list: HTMLUListElement | undefined = $state();
  const found = $derived(searchEntries(actions, core, query, t, locale()));
  type Entry = SearchResult['entries'][number];
  const entries = $derived<Entry[]>(found.entries);
  const current = $derived<Entry | undefined>(entries[active]);

  /**
   * How many rows are drawn at first, and with each step further down. A car
   * has thousands of actions, a few for each part and parameter: to draw all
   * of them would hold the window whenever the palette opens (NF-05).
   */
  const ROWS = 200;
  let drawn = $state(ROWS);

  /** Draws more rows once the end of those drawn comes near. */
  function onscroll({ currentTarget: at }: { currentTarget: HTMLElement }): void {
    if (drawn < entries.length && at.scrollTop + 2 * at.clientHeight > at.scrollHeight) drawn += ROWS;
  }

  /** Runs an entry: the palette closes first, so the action acts on the window. */
  function run(entry: Entry | undefined): void {
    if (!entry?.enabled) {
      return;
    }
    view.closeDialog();
    if ('place' in entry) goTo(core, view, entry.place);
    else if (actions.run(entry.id)) followAction(view, entry.id);
  }

  async function move(to: number): Promise<void> {
    active = Math.max(0, Math.min(entries.length - 1, to));
    if (active >= drawn) {
      drawn = active + ROWS;
      await tick();
    }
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
      void move(to);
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
      oninput={() => {
        active = 0;
        drawn = ROWS;
      }}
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
  <ul id="palette-list" role="listbox" aria-label={t('palette.results')} bind:this={list} {onscroll}>
    {#each entries.slice(0, drawn) as entry, index (entry.id)}
      <!-- The input keeps the focus and takes the keys (aria-activedescendant);
           the options take clicks only. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        id="palette-{entry.id}"
        role="option"
        tabindex="-1"
        aria-selected={index === active}
        aria-disabled={!entry.enabled}
        aria-posinset={index + 1}
        aria-setsize={entries.length}
        data-action-id={'place' in entry ? undefined : entry.id}
        data-index={index}
        onclick={() => run(entry)}
        onmousemove={() => (active = index)}
      >
        <span class="title">{entry.title}</span>
        {#if 'place' in entry}<span class="note">{entry.note}</span>{/if}
        {#if !entry.enabled}<span class="note">{t('palette.disabled')}</span>{/if}
        {#if entry.shortcut}
          <span class="keys">
            {#each shortcutLabel(entry.shortcut, t) as part, i (i)}<kbd>{part}</kbd>{/each}
          </span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if found.more > 0}
    <p class="none" role="status">{t('palette.more', { count: found.more })}</p>
  {/if}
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
    border-bottom: 1px solid var(--divider);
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
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--muted);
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
    border-radius: 4px;
    background: var(--sunken);
  }
  .none {
    margin: 0;
    padding: 14px;
    color: var(--muted);
  }
</style>
