<script lang="ts">
  // The right-click menu (F-120; docs/architecture.md, "Right-click menu"):
  // a small desktop menu at the pointer with the actions for the selection,
  // or for the feature picked in the project tree. Its entries are registered
  // actions, also while the menu is closed, so the palette lists the same
  // ones for the current selection (NF-20).
  import { getContext, tick, untrack } from 'svelte';
  import type { Action, Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { kindName } from '../lib/gist';
  import { t } from '../lib/i18n/index.svelte';
  import { mirrorEntries } from '../lib/mirror-actions';
  import { buyEntries } from '../lib/not-printed';
  import { fullName } from '../lib/names.svelte';
  import { swapEntries } from '../lib/swap-actions';
  import { FEATURE_ENTRIES, registerFeatureEntries, selectionEntries } from '../lib/menu/actions';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { selectionLabel } from '../lib/selection-label';
  import { shortcutText } from '../lib/shortcuts';
  import { outlineEntries } from '../lib/project-actions';
  import { splitEntries } from '../lib/split-actions';
  import type { View } from '../lib/view.svelte';
  import { PART_VIEW_ENTRIES } from '../lib/visibility';
  import Icon from './Icon.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');
  const context = { actions, core, view, menu };

  const entries = $derived(selectionEntries(context));
  $effect.pre(() => registerFeatureEntries(context));
  $effect.pre(() => {
    const removes = entries.map(({ action }) => actions.register(action));
    return () => removes.forEach((remove) => remove());
  });

  /** The entries of the open menu, with a line before each new group. */
  const rows = $derived.by(() => {
    if (menu.open?.about === 'feature') {
      const [edit, ...others] = FEATURE_ENTRIES;
      return [edit!, ...swapEntries(actions, core, 'feature'), ...others].map((id) => ({ action: actions.get(id), apart: id === 'feature.delete' }));
    }
    // Among several parts, the menu also shows only the selected ones, or
    // hides them (F-109); deleting stays last.
    // Before all of them, another component in the place of a bought one (F-405).
    const swaps = swapEntries(actions, core, 'selection').map((id) => ({ action: actions.get(id), group: 'swap' }));
    const listed: { action: Action; group: string }[] = [...swaps, ...entries];
    const beforeDelete = (more: { action: Action; group: string }[]) => {
      const last = listed.findIndex((entry) => entry.group === 'delete');
      listed.splice(last < 0 ? listed.length : last, 0, ...more);
    };
    // The outline of a picked flat face, for a laser cutter (F-703).
    if (listed.length > 0) beforeDelete(outlineEntries(core, menu).map((id) => ({ action: actions.get(id), group: 'outline' })));
    // The other side of a part, or the way from a mirrored part to its original (F-101).
    if (listed.length > 0) beforeDelete(mirrorEntries(actions, core).map((id) => ({ action: actions.get(id), group: 'mirror' })));
    // A split part whole again, cut anew or in pieces, or the split of one that is too big (F-803).
    if (listed.length > 0) beforeDelete(splitEntries(actions, core).map((id) => ({ action: actions.get(id), group: 'split' })));
    // A part that is bought, such as a steel rod, or printed after all (F-404).
    if (listed.length > 0) beforeDelete(buyEntries(actions, core).map((id) => ({ action: actions.get(id), group: 'buy' })));
    if (listed.length > 0 && core.parts.length > 1) {
      beforeDelete(PART_VIEW_ENTRIES.map((id) => ({ action: actions.get(id), group: 'view' })));
    }
    // A whole part can get another name (D-03).
    if (listed.length > 0 && core.selectedRefs.length === 1 && core.selectedRefs[0]?.kind === 'part') {
      beforeDelete([{ action: actions.get('rename'), group: 'rename' }]);
    }
    return listed.map(({ action, group }, i) => ({ action, apart: i > 0 && listed[i - 1]?.group !== group }));
  });

  /** What the menu is about, as its first line says. */
  const about = $derived.by(() => {
    const picked = core.selection;
    if (menu.open?.about === 'feature') {
      return picked ? `${fullName(picked.part, picked.feature.id)} · ${kindName(picked.feature)}` : '';
    }
    const [first, ...others] = core.selectedRefs;
    if (!first) return '';
    return others.length === 0 ? selectionLabel(first) : t('menu.selected', { count: core.selectedRefs.length });
  });

  let box = $state<HTMLElement>();
  let place = $state({ left: 0, top: 0 });
  /** What had the focus before the menu opened. */
  let opener: Element | null = null;

  /** The gap between the window's edge and the menu. */
  const EDGE = 4;

  /** Puts the menu at the pointer, or to its left or above it for want of room. */
  function placeAt(x: number, y: number): void {
    const width = box?.offsetWidth ?? 0;
    const height = box?.offsetHeight ?? 0;
    const left = x + width > window.innerWidth - EDGE ? x - width : x;
    const top = y + height > window.innerHeight - EDGE ? y - height : y;
    place = { left: Math.max(EDGE, left), top: Math.max(EDGE, top) };
  }

  $effect.pre(() => {
    const open = menu.open;
    if (!open) return;
    untrack(() => {
      // "Rename…" is about what the menu is about.
      core.latest = open.about === 'feature' ? 'feature' : 'selection';
      if (!box?.contains(document.activeElement)) opener = document.activeElement;
      placeAt(open.x, open.y);
    });
    void tick().then(() => {
      placeAt(open.x, open.y);
      items()[0]?.focus();
    });
  });

  // What the menu was about is gone, such as a selection the model dropped,
  // or a dialog came over it.
  $effect(() => {
    if (menu.open && (about === '' || rows.length === 0 || view.dialog !== null)) menu.hide();
  });

  function items(): HTMLElement[] {
    return [...(box?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])') ?? [])];
  }

  /** Closes the menu and gives the focus back. */
  function close(): void {
    menu.hide();
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }

  function run(id: string): void {
    // The menu goes first, so the action acts on the window and a dialog it
    // opens gives the focus back to where it was before the menu.
    close();
    actions.run(id);
  }

  function onkeydown(event: KeyboardEvent): void {
    // A key with Ctrl or Alt is a shortcut of the window; the rest are the menu's.
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    event.stopPropagation();
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const to = {
      ArrowDown: at + 1,
      ArrowUp: at < 0 ? list.length - 1 : at - 1,
      Home: 0,
      End: list.length - 1,
    }[event.key];
    if (to !== undefined && list.length > 0) {
      event.preventDefault();
      list[(to + list.length) % list.length]?.focus();
    } else if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      close();
    }
  }

  // A press outside the menu, or the focus going elsewhere, closes it.
  function onoutside(event: Event): void {
    if (menu.open && !box?.contains(event.target as Node | null)) menu.hide();
  }

  // A press or a key while a menu waits for the core drops it.
  function onnext(): void {
    if (!menu.open) menu.hide();
  }

  function onpress(event: Event): void {
    onoutside(event);
    onnext();
  }
</script>

<svelte:document onpointerdowncapture={onpress} onkeydowncapture={onnext} onfocusin={onoutside} />
<svelte:window onresize={() => menu.hide()} onblur={() => menu.hide()} />

{#if menu.open}
  <div
    bind:this={box}
    class="menu"
    role="menu"
    tabindex="-1"
    aria-label={t('menu.label', { about })}
    style:left={`${place.left}px`}
    style:top={`${place.top}px`}
    {onkeydown}
    oncontextmenu={(event) => event.preventDefault()}
  >
    <div class="head" role="none" title={about}>{about}</div>
    {#each rows as { action, apart } (action.id)}
      {@const pressed = action.pressed?.()}
      {#if apart}<div class="rule" role="separator"></div>{/if}
      <button
        type="button"
        role={pressed === undefined ? 'menuitem' : 'menuitemcheckbox'}
        class="item"
        data-action={action.id}
        aria-checked={pressed}
        title={t((action.title ?? action.label)(), action.params?.())}
        disabled={!(action.enabled?.() ?? true)}
        tabindex="-1"
        onclick={() => run(action.id)}
        onpointermove={(event) => event.currentTarget.focus()}
      >
        <span class="label">{t(action.label(), action.params?.())}</span>
        {#if pressed}<Icon name="check" size={14} />{/if}
        {#if action.shortcut}<kbd aria-hidden="true">{shortcutText(action.shortcut, t)}</kbd>{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  /* A desktop menu at the pointer, over everything but a dialog. It looks as
     the model menu does. */
  .menu {
    position: fixed;
    z-index: 30;
    width: max-content;
    min-width: 200px;
    max-width: 320px;
    max-height: calc(100vh - 8px);
    overflow-y: auto;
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
  .head {
    padding: 6px 10px 4px;
    font-size: 11px;
    font-weight: 500;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rule {
    height: 1px;
    flex: none;
    margin: 4px 6px;
    background: var(--divider);
  }
  .item {
    width: 100%;
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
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
  /* On a card, --hover is too close to the card in the dark theme: the row
     under the pointer or the focus takes the accent tint. */
  .item:hover:not([disabled]),
  .item:focus {
    background: var(--accent-soft);
    outline: none;
  }
  .item[disabled] {
    color: var(--muted);
    cursor: default;
  }
  kbd {
    font: inherit;
    font-size: 12px;
    color: var(--muted);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
