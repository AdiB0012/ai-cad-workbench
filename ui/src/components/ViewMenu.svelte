<script lang="ts">
  // The view menu at the top right of the viewport, as the mockups draw it:
  // "View: Iso" (F-109). The button names the standard view the camera
  // shows, or "Free" once the user turned it. The menu lists the views with
  // their keys. Each view is an action the viewport registers, so the
  // palette and the keys reach it without the menu (NF-20).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import { shortcutText } from '../lib/shortcuts';
  import { STANDARD_VIEWS, VIEW_KEYS, type StandardView } from '../lib/viewport/views';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { shown }: { /** The view the camera shows, if it is a standard one. */ shown: StandardView | null } = $props();

  const actions = getContext<Actions>('actions');

  let open = $state(false);
  let picker = $state<HTMLElement>();
  let menu = $state<HTMLElement>();

  function items(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? [])];
  }

  async function toggle(): Promise<void> {
    if (open) {
      close();
      return;
    }
    open = true;
    await tick();
    const list = items();
    (list.find((item) => item.getAttribute('aria-checked') === 'true') ?? list[0])?.focus();
  }

  function close(): void {
    if (!open) return;
    open = false;
    picker?.querySelector('button')?.focus({ preventScroll: true });
  }

  function pick(view: StandardView): void {
    close();
    actions.run(`viewport.view.${view}`);
  }

  $effect.pre(() =>
    actions.register({
      id: 'viewport.views',
      label: () => 'viewport.view',
      title: () => 'viewport.viewsTitle',
      params: () => ({ view: t(shown ? `viewport.view.${shown}` : 'viewport.view.free') }),
      // From the palette, after it has closed and given its focus back.
      run: () => void tick().then(toggle),
    }),
  );

  function onkeydown(event: KeyboardEvent): void {
    // A key with Ctrl or Alt is a shortcut of the window. A view's own key
    // picks it here too, and the rest are the menu's.
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    event.stopPropagation();
    const view = STANDARD_VIEWS.find((v) => VIEW_KEYS[v] === event.key);
    if (view) {
      event.preventDefault();
      pick(view);
      return;
    }
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: list.length - 1 }[event.key];
    if (to !== undefined && list.length > 0) {
      event.preventDefault();
      list[(to + list.length) % list.length]?.focus();
    } else if (event.key === 'Tab') {
      event.preventDefault();
      close();
    }
  }

  // A press or a focus outside closes the menu.
  function onoutside(event: Event): void {
    if (open && !picker?.contains(event.target as Node | null)) open = false;
  }

  function ondocumentkey(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document onpointerdowncapture={onoutside} onfocusin={onoutside} onkeydowncapture={ondocumentkey} />

<div class="views" bind:this={picker}>
  <ActionButton id="viewport.views" variant="text" popup={open}>
    {t('viewport.view', { view: t(shown ? `viewport.view.${shown}` : 'viewport.view.free') })}
    <Icon name="chevronDown" size={14} />
  </ActionButton>
  {#if open}
    <div bind:this={menu} class="menu" role="menu" tabindex="-1" aria-label={t('viewport.viewsTitle')} {onkeydown}>
      {#each STANDARD_VIEWS as view (view)}
        <button
          type="button"
          role="menuitemradio"
          class="item"
          tabindex="-1"
          data-action={`viewport.view.${view}`}
          aria-checked={shown === view}
          onclick={() => pick(view)}
        >
          <span class="mark">{#if shown === view}<Icon name="check" size={14} />{/if}</span>
          <span class="label">{t(`viewport.view.${view}`)}</span>
          <kbd aria-hidden="true">{shortcutText(VIEW_KEYS[view], t)}</kbd>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .views {
    position: absolute;
    top: 12px;
    right: 12px;
    z-index: 1;
  }
  .views > :global(.tb) {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: var(--elev-2);
    white-space: nowrap;
  }
  /* --hover lets the model show through. */
  .views > :global(.tb:hover:not(:disabled)) {
    background: var(--sunken);
  }
  /* A small menu, as the export menu is. */
  .menu {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    min-width: 150px;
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
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    padding: 4px 10px 4px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  /* --hover is too close to the card in the dark theme. */
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .mark {
    width: 14px;
    height: 14px;
    flex: none;
  }
  .label {
    flex: 1;
  }
  kbd {
    font: inherit;
    font-size: 12px;
    color: var(--muted);
  }
</style>
