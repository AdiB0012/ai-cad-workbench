<script lang="ts">
  // D-11: the project's conversations, in the assistant panel's head. A
  // small menu opens right under the button: a new conversation first, then
  // the earlier ones, the last used on top, each by its first request and
  // when it was used. A pick shows it again, to read and go on with. While
  // the assistant works, or its change or a tool waits for the user, the
  // menu says what to do first. While the conversation cannot be written,
  // it asks before the user leaves it.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { chatHeld, chatName, recentChats, usedAt } from '../lib/chats';
  import type { ChatItem } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { writtenAt } from '../lib/intent';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const chats = $derived(core.chats);
  const held = $derived(chatHeld(core.chat));
  const recent = $derived(recentChats(chats));

  let open = $state(false);
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();
  let place = $state({ top: 0, right: 0 });
  /** The pick that would lose the conversation shown: an earlier one's id, or `null` for a new one. */
  let leaving = $state<{ to: string | null } | null>(null);

  /** Puts the menu right under the button, against its right edge and inside the window. */
  function placeMenu(): void {
    if (!button) return;
    const at = button.getBoundingClientRect();
    const width = menu?.offsetWidth ?? 0;
    const right = window.innerWidth - at.right;
    place = { top: at.bottom + 6, right: Math.max(4, Math.min(right, window.innerWidth - width - 4)) };
  }

  /** The menu's items that can take the focus, in order. */
  function items(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])') ?? [])];
  }

  function toggle(): void {
    if (open) close();
    else show();
  }

  function show(): void {
    placeMenu();
    open = true;
    void tick().then(() => {
      placeMenu();
      (items()[0] ?? menu)?.focus();
    });
  }

  function close(): void {
    if (!open) return;
    open = false;
    leaving = null;
    button?.focus();
  }

  /**
   * Shows the conversation `to`, or a new one for `null`. The menu then
   * closes, and the next key goes into the message box.
   */
  async function go(to: string | null, dropUnsaved = false): Promise<void> {
    if (!(await (to === null ? core.newChat(dropUnsaved) : core.openChat(to, dropUnsaved)))) {
      if (core.failure?.code !== 'chat_unsaved') return;
      // The menu asks, also after a pick in the palette.
      core.dismissFailure();
      leaving = { to };
      show();
      return;
    }
    open = false;
    leaving = null;
    if (actions.get('chat.focus').enabled?.() ?? true) actions.run('chat.focus');
  }

  function titleOf(item: ChatItem): string {
    if (item.error !== null) return t('chats.unreadableTitle');
    const when = item.at === '' ? '' : writtenAt(item.at);
    return when === '' ? chatName(item) : `${chatName(item)}\n${when}`;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'chats.menu',
        label: () => 'chats.menu',
        // From the palette, after it has closed and given its focus back.
        run: () => void tick().then(toggle),
      }),
      actions.register({
        id: 'chat.new',
        label: () => 'chat.new',
        enabled: () => held === null && core.chat.messages.length > 0,
        run: () => void go(null),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each conversation is an action of its own, so the palette can go to the
  // last few too (NF-20).
  $effect.pre(() => {
    const removes = chats.items.map((item) =>
      actions.register({
        id: `chat.open.${item.id}`,
        label: () => 'chats.open',
        params: () => ({ name: chatName(item) }),
        palette: recent.has(item.id) && item.error === null && item.id !== chats.current,
        enabled: () => held === null && item.error === null,
        pressed: () => item.id === chats.current,
        run: () => void go(item.id),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The answers to the menu's question are there while it asks.
  $effect.pre(() => {
    if (!leaving) return;
    const { to } = leaving;
    const removes = [
      actions.register({ id: 'chats.stay', label: () => 'chats.stay', run: close }),
      actions.register({ id: 'chats.leave', label: () => 'chats.leave', run: () => void go(to, true) }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onmenukey(event: KeyboardEvent): void {
    const list = items();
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
    leaving = null;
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

<!-- The system draws the tooltip over the page: it would cover the menu's first item. -->
<button
  bind:this={button}
  type="button"
  class="trigger"
  data-testid="chat-menu"
  data-action="chats.menu"
  aria-haspopup="menu"
  aria-expanded={open}
  aria-label={t('chats.menu')}
  title={open ? undefined : t('chats.menuTitle')}
  onclick={() => actions.run('chats.menu')}
>
  <Icon name="history" />
</button>
{#if open}
  <div
    bind:this={menu}
    class="menu"
    role="menu"
    tabindex="-1"
    aria-label={t('chats.menu')}
    style:top={`${place.top}px`}
    style:right={`${place.right}px`}
    onkeydown={onmenukey}
  >
    {#if leaving}
      <p class="note" data-testid="chat-leaving" title={chats.save_error}>{t('chats.leaveUnsaved')}</p>
      {#each ['chats.stay', 'chats.leave'] as const as id (id)}
        <button type="button" role="menuitem" class="item" data-action={id} tabindex="-1" onclick={() => actions.run(id)}>
          <span class="label">{t(id)}</span>
        </button>
      {/each}
    {:else}
      {#if held}<p class="note">{t(held)}</p>{/if}
      <button
        type="button"
        role="menuitem"
        class="item"
        data-action="chat.new"
        title={t(held ?? 'chat.newTitle')}
        disabled={held !== null || core.chat.messages.length === 0}
        tabindex="-1"
        onclick={() => actions.run('chat.new')}
      >
        <Icon name="plus" size={14} /><span class="label">{t('chat.new')}</span>
      </button>
      {#if chats.items.length > 0}
        <div class="rule" role="separator"></div>
        <div class="head" role="none">{t('chats.earlier')}</div>
        <div class="list" role="group" aria-label={t('chats.earlier')}>
          <!-- The first requests are the user's or a shared project's: they show as text (F-810). -->
          {#each chats.items as item (item.id)}
            {@const current = item.id === chats.current}
            <button
              type="button"
              role="menuitemradio"
              class="item"
              data-action={`chat.open.${item.id}`}
              aria-checked={current}
              title={titleOf(item)}
              disabled={held !== null}
              aria-disabled={item.error !== null}
              tabindex="-1"
              onclick={() => actions.run(`chat.open.${item.id}`)}
            >
              <span class="label">
                {chatName(item)}
                <!-- The reason shows, so it is there for the keyboard and a screen reader too. -->
                {#if item.error !== null}<span class="why">{item.error}</span>{/if}
              </span>
              <span class="when">{usedAt(item.at)}</span>
              <span class="check" aria-hidden="true">{#if current}<Icon name="check" size={14} />{/if}</span>
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
  .trigger:hover,
  .trigger[aria-expanded='true'] {
    background: var(--hover);
    border-color: var(--border);
    color: var(--text);
  }
  .trigger:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  /* A small menu right under the button, over the panel. */
  .menu {
    position: fixed;
    z-index: 20;
    box-sizing: border-box;
    width: min(320px, calc(100vw - 8px));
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
    max-height: min(320px, 50vh);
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
  /* The conversation shown sits a step down, as the model menu marks its model. */
  .item[aria-checked='true'] {
    background: var(--sunken);
  }
  .item:hover:not([disabled]),
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .item[disabled],
  .item[aria-disabled='true'] {
    color: var(--muted);
    cursor: default;
  }
  .why {
    display: block;
    font-size: 11px;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
