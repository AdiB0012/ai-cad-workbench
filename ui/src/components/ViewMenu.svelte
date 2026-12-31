<script lang="ts">
  // The view menu at the top right of the viewport, as the mockups draw it:
  // "View: Iso" (F-109). The button names the standard view the camera
  // shows, or "Free" once the user turned it. The menu lists the views with
  // their keys, below them how the lines between smoothly joined faces show,
  // and at the end whether the labels on the model do. Each choice is an
  // action the viewport registers, so the palette reaches it without the
  // menu, and a view's key too (NF-20).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import { shortcutText } from '../lib/shortcuts';
  import { SMOOTH_LINES, type SmoothLines } from '../lib/viewport/mesh';
  import { STANDARD_VIEWS, VIEW_KEYS, type StandardView } from '../lib/viewport/views';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    /** The view the camera shows, if it is a standard one. */
    shown: StandardView | null;
    /** How the lines between smoothly joined faces show. */
    smooth: SmoothLines;
    /** Whether the labels on the model show. */
    labels: boolean;
  }
  let { shown, smooth, labels }: Props = $props();

  const actions = getContext<Actions>('actions');

  const id = $props.id();
  let open = $state(false);
  let picker = $state<HTMLElement>();
  let menu = $state<HTMLElement>();

  function items(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? [])];
  }

  async function toggle(): Promise<void> {
    if (open) {
      close();
      return;
    }
    open = true;
    await tick();
    const at = shown ? STANDARD_VIEWS.indexOf(shown) : 0;
    items()[at]?.focus();
  }

  function close(): void {
    if (!open) return;
    open = false;
    picker?.querySelector('button')?.focus({ preventScroll: true });
  }

  function pick(action: string): void {
    close();
    actions.run(action);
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
      pick(`viewport.view.${view}`);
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

<div class="row">
  <div class="views" bind:this={picker}>
    <ActionButton id="viewport.views" variant="text" popup={open}>
      <span class="cube"><Icon name="cube" /></span>
      <span class="name">{t('viewport.view', { view: t(shown ? `viewport.view.${shown}` : 'viewport.view.free') })}</span>
      <span class="more"><Icon name="chevronDown" size={14} /></span>
    </ActionButton>
    {#snippet item(action: string, label: string, checked: boolean, key?: string, role: 'menuitemradio' | 'menuitemcheckbox' = 'menuitemradio')}
      <button type="button" {role} class="item" tabindex="-1" data-action={action} aria-checked={checked} onclick={() => pick(action)}>
        <span class="mark">{#if checked}<Icon name="check" size={14} />{/if}</span>
        <span class="label">{label}</span>
        {#if key}<kbd aria-hidden="true">{shortcutText(key, t)}</kbd>{/if}
      </button>
    {/snippet}
    {#if open}
      <div bind:this={menu} class="menu" role="menu" tabindex="-1" aria-label={t('viewport.viewsTitle')} {onkeydown}>
        {#each STANDARD_VIEWS as view (view)}
          {@render item(`viewport.view.${view}`, t(`viewport.view.${view}`), shown === view, VIEW_KEYS[view])}
        {/each}
        <div class="group" role="group" aria-labelledby="{id}-smooth">
          <span id="{id}-smooth" class="title">{t('viewport.smooth')}</span>
          {#each SMOOTH_LINES as how (how)}
            {@render item(`viewport.smooth.${how}`, t(`viewport.smooth.${how}`), smooth === how)}
          {/each}
        </div>
        <div class="group" role="none">
          {@render item('viewport.labels', t('viewport.labels'), labels, 'L', 'menuitemcheckbox')}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  /* As wide as the view, to tell how much room there is. Only the button and its menu take clicks. */
  .row {
    position: absolute;
    inset: 12px 12px auto;
    z-index: 1;
    height: 0;
    container-type: inline-size;
    pointer-events: none;
  }
  .views {
    position: absolute;
    top: 0;
    right: 0;
    pointer-events: auto;
  }
  .more {
    display: flex;
  }
  .cube {
    display: none;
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
  .group {
    display: flex;
    flex-direction: column;
    margin-top: 4px;
    padding-top: 4px;
    border-top: 1px solid var(--card-line);
  }
  .title {
    padding: 4px 10px 4px 8px;
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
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
  /* In a narrow view the tool bar needs the room: the cube stands for the
     name, which a screen reader still reads. */
  @container (max-width: 560px) {
    .cube {
      display: flex;
    }
    .name {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
    .more {
      display: none;
    }
    .views > :global(.tb) {
      padding: 0 8px;
    }
  }
</style>
