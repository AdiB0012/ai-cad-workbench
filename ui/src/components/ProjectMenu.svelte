<script lang="ts">
  // ACW-96: the project's name in the header opens the projects opened last,
  // so going on with another one needs no dialog. New, Open and Close follow
  // them, with the export of the whole assembly (F-703). One click must not throw away what the assistant does: while it
  // works, or something waits for the user, the menu says what to do first.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { usedAt } from '../lib/chats';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { recentNames, switchHeld } from '../lib/recent';
  import { shortcutText } from '../lib/shortcuts';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const items = $derived(core.recent.items);
  const names = $derived(recentNames(items));
  const held = $derived(switchHeld(core));

  let open = $state(false);
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();
  let place = $state({ top: 0, left: 0 });

  /** Puts the menu right under the button, inside the window. */
  function placeMenu(): void {
    if (!button) return;
    const at = button.getBoundingClientRect();
    const width = menu?.offsetWidth ?? 0;
    place = { top: at.bottom + 6, left: Math.max(4, Math.min(at.left, window.innerWidth - width - 4)) };
  }

  /** The menu's items that can take the focus, in order. */
  function choices(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])') ?? [])];
  }

  function toggle(): void {
    if (open) close();
    else show();
  }

  function show(): void {
    // What changed since the last look shows while the menu is open.
    core.lookForRecent();
    placeMenu();
    open = true;
    void tick().then(() => {
      placeMenu();
      (choices()[0] ?? menu)?.focus();
    });
  }

  function close(): void {
    if (!open) return;
    open = false;
    button?.focus();
  }

  /** Runs what the user picked, once the menu is gone and has given the focus back. */
  function pick(id: string): void {
    close();
    actions.run(id);
  }

  $effect.pre(() =>
    actions.register({
      id: 'recent.menu',
      label: () => 'recent.menu',
      // From the palette, after it has closed and given its focus back.
      run: () => void tick().then(toggle),
    }),
  );

  function onmenukey(event: KeyboardEvent): void {
    const list = choices();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const to =
      event.key === 'ArrowDown' ? at + 1 : event.key === 'ArrowUp' ? at - 1 : event.key === 'Home' ? 0 : event.key === 'End' ? -1 : null;
    if (to === null || list.length === 0) return;
    event.preventDefault();
    list[(to + list.length) % list.length]?.focus();
  }

  // A click or a focus outside the menu closes it.
  function onoutside(event: Event): void {
    if (!open) return;
    const target = event.target as Node | null;
    if (target && (menu?.contains(target) || button?.contains(target))) return;
    open = false;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} {onkeydown} />
<svelte:window onresize={() => open && placeMenu()} />

{#snippet command(id: string)}
  {@const action = actions.get(id)}
  <button type="button" role="menuitem" class="item" data-action={id} disabled={!(action.enabled?.() ?? true)} tabindex="-1" onclick={() => pick(id)}>
    <span class="label">{t(action.label())}</span>
    {#if action.shortcut}<span class="when">{shortcutText(action.shortcut, t)}</span>{/if}
  </button>
{/snippet}

<!-- The system draws the tooltip over the page: it would cover the menu's first item. -->
<button
  bind:this={button}
  type="button"
  class="trigger"
  class:none={!core.project}
  data-testid="project-menu"
  data-action="recent.menu"
  aria-haspopup="menu"
  aria-expanded={open}
  title={open ? undefined : (core.project?.folder ?? t('recent.menu'))}
  onclick={() => actions.run('recent.menu')}
>
  <span class="project">{core.project?.name ?? t('header.noProject')}</span>
  <Icon name="chevronDown" size={14} />
</button>
{#if open}
  <div
    bind:this={menu}
    class="menu"
    role="menu"
    tabindex="-1"
    aria-label={t('recent.menu')}
    style:top={`${place.top}px`}
    style:left={`${place.left}px`}
    onkeydown={onmenukey}
  >
    {#if items.length > 0}
      <div class="head" role="none">{t('recent.title')}</div>
      {#if held}<p class="note">{t(held)}</p>{/if}
      <div class="list" role="group" aria-label={t('recent.title')}>
        <!-- Names and folders can come from someone else's project: they show as text (F-810). -->
        {#each items as { folder, missing, opened_at } (folder)}
          {@const current = core.project?.folder === folder}
          {@const id = missing && !current ? `recent.find.${folder}` : `recent.open.${folder}`}
          <button
            type="button"
            role="menuitemradio"
            class="item"
            data-action={id}
            aria-checked={current}
            title={folder}
            disabled={held !== null || core.openingRecent !== null}
            tabindex="-1"
            onclick={() => (current ? close() : pick(id))}
          >
            <span class="label" class:muted={missing}>
              {names.get(folder)}
              {#if missing}<span class="why">{t('recent.missingFind')}</span>{/if}
            </span>
            <span class="when">{usedAt(opened_at)}</span>
            <span class="check" aria-hidden="true">{#if current}<Icon name="check" size={14} />{/if}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#if core.recent.error}<p class="note" title={core.recent.error}>{t('recent.notKept')}</p>{/if}
    {#if items.length > 0 || core.recent.error}<div class="rule" role="separator"></div>{/if}
    {@render command('project.new')}
    {@render command('project.open')}
    {#if core.project}
      {@render command('settings.section.project')}
      {@render command('layout.export')}
      {@render command('project.close')}
    {/if}
  </div>
{/if}

<style>
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    margin-left: -6px;
    padding: 5px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }
  .trigger.none {
    color: var(--muted);
    font-weight: inherit;
  }
  .trigger:hover,
  .trigger[aria-expanded='true'] {
    background: var(--hover);
  }
  .trigger:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .trigger :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .project {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* As the menu of the conversations, under the project's name. */
  .menu {
    position: fixed;
    z-index: 20;
    box-sizing: border-box;
    width: min(340px, calc(100vw - 8px));
    padding: 4px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow:
      var(--elev-2),
      0 10px 30px var(--shadow);
    display: flex;
    flex-direction: column;
  }
  .menu:focus {
    outline: none;
  }
  .list {
    display: flex;
    flex-direction: column;
    max-height: min(400px, 60vh);
    overflow-y: auto;
  }
  .head {
    padding: 6px 10px 2px;
    font-size: 11px;
    font-weight: 500;
    color: var(--muted);
  }
  .rule {
    height: 1px;
    margin: 4px 0;
    background: var(--divider);
  }
  .note {
    margin: 0;
    padding: 6px 10px;
    font-size: 12px;
    color: var(--muted);
  }
  .item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    min-height: 30px;
    padding: 4px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .item[aria-checked='true'] {
    background: var(--sunken);
  }
  .item:hover:not([disabled]),
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .item[disabled] {
    color: var(--muted);
    cursor: default;
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .muted {
    color: var(--muted);
  }
  .why {
    display: block;
    font-size: 11px;
  }
  .when {
    flex: none;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .check {
    flex: none;
    width: 14px;
    display: inline-flex;
  }
</style>
