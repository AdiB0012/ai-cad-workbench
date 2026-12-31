<script lang="ts">
  // A part's export (F-702): the button in its row of the project tree opens
  // a small menu with the formats, and the 3MF for the slicer on its
  // target's plate (F-509). A pick writes the part to the project's exports/
  // folder, and the lines under the row (ExportAnswer) say how it went. The
  // core names the file and picks no other place. DXF and SVG hold the
  // outline of the flat face that is picked (F-703), so they wait for one.
  //
  // The button before it opens the part in the user's slicer with one click:
  // the core writes that 3MF if this version has none and starts the slicer
  // with it (F-509).
  //
  // `lead` goes right before the buttons, such as the part's lifecycle
  // status, so they stay side by side when the row wraps; the lines under
  // the row keep the row's whole width.
  import { getContext, tick, type Snippet } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { EXPORT_KINDS, openInSlicerText } from '../lib/project-actions';
  import ActionButton from './ActionButton.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import Icon from './Icon.svelte';

  let { part, lead }: { part: string; lead?: Snippet } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  let open = $state(false);
  /** Where the menu sits in the window: it floats above the panel, so the
   *  panel's edge does not cut it off. */
  let place = $state({ left: 0, top: 0 });
  let picker = $state<HTMLElement>();
  let menu = $state<HTMLElement>();

  const menuId = $derived(`export.menu.${part}`);

  function items(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])') ?? [])];
  }

  /** The gap between the window's edge and the menu. */
  const EDGE = 4;

  /** Puts the menu right under its button, or above it for want of room. */
  function placeMenu(): void {
    const at = picker?.querySelector('button')?.getBoundingClientRect();
    if (!at) return;
    const width = menu?.offsetWidth ?? 0;
    const height = menu?.offsetHeight ?? 0;
    const below = at.bottom + EDGE;
    place = {
      left: Math.max(EDGE, Math.min(at.left, window.innerWidth - EDGE - width)),
      top: below + height > window.innerHeight - EDGE ? Math.max(EDGE, at.top - EDGE - height) : below,
    };
  }

  async function toggle(): Promise<void> {
    if (open) {
      close();
      return;
    }
    open = true;
    await tick();
    placeMenu();
    items()[0]?.focus();
  }

  function close(): void {
    if (!open) return;
    open = false;
    picker?.querySelector('button')?.focus({ preventScroll: true });
  }

  /** Runs the picked entry's action, which the window registers for every part. */
  function pick(action: string): void {
    close();
    actions.run(action);
  }

  $effect.pre(() =>
    actions.register({
      id: menuId,
      label: () => 'export.menu',
      params: () => ({ part: partName(part) }),
      // From the palette, after it has closed and given its focus back.
      run: () => void tick().then(toggle),
    }),
  );

  function onkeydown(event: KeyboardEvent): void {
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: list.length - 1 }[event.key];
    if (to === undefined || list.length === 0) return;
    event.preventDefault();
    list[(to + list.length) % list.length]?.focus();
  }

  // A click or a focus outside closes the menu.
  function onoutside(event: Event): void {
    if (open && !picker?.contains(event.target as Node | null)) open = false;
  }

  // So does scrolling what holds the button, which would leave the menu
  // behind it. Anything else may scroll, such as the chat under a reply.
  function onscroll(event: Event): void {
    if (picker && (event.target as Node).contains(picker)) close();
  }

  function ondocumentkey(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

{#snippet item(action: string, name: string, use: string)}
  {@const why = actions.isEnabled(action) ? null : actions.get(action).why?.()}
  <button
    type="button"
    role="menuitem"
    class="item"
    tabindex="-1"
    data-action={action}
    disabled={!actions.isEnabled(action)}
    title={why ? t(why) : undefined}
    onclick={() => pick(action)}
  >
    <span>{name}</span><span class="use">{use}</span>
  </button>
{/snippet}

<svelte:document
  onpointerdown={onoutside}
  onfocusin={onoutside}
  onscrollcapture={onscroll}
  onkeydowncapture={ondocumentkey}
/>
<svelte:window onresize={() => open && placeMenu()} />

<span class="end">
  {@render lead?.()}
  <span class="opener"><ActionButton id={`slicer.open.${part}`}><Icon name="open" size={14} /></ActionButton></span>
  <span class="picker" bind:this={picker}>
    <ActionButton id={menuId} popup={open}><Icon name="export" size={14} /></ActionButton>
    {#if open}
      <div
        bind:this={menu}
        class="menu"
        role="menu"
        tabindex="-1"
        aria-label={t('export.menu', { part: partName(part) })}
        style:left={`${place.left}px`}
        style:top={`${place.top}px`}
        {onkeydown}
      >
        {@render item(`slicer.open.${part}`, openInSlicerText(core), t('slicer.openUse'))}
        {#each EXPORT_KINDS as kind (kind.id)}
          {@const waits = kind.ofFace && !actions.isEnabled(`export.${kind.id}.${part}`)}
          {@render item(`export.${kind.id}.${part}`, t(kind.name), t(waits ? 'export.use.needsFace' : kind.use))}
        {/each}
      </div>
    {/if}
  </span>
</span>
<ExportAnswer {part} />

<style>
  /* The lead and the button, side by side at the end of the row. */
  .end {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }
  .opener,
  .picker {
    flex: none;
  }
  .opener :global(.ib),
  .picker :global(.ib) {
    width: 24px;
    height: 24px;
  }
  /* A small menu, as the model menu is. */
  .menu {
    position: fixed;
    z-index: 20;
    width: max-content;
    min-width: 200px;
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
    justify-content: space-between;
    gap: 16px;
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
  /* --hover is too close to the card in the dark theme. */
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .item[disabled] {
    color: var(--muted);
    background: none;
    cursor: default;
  }
  .use {
    font-size: 12px;
    color: var(--muted);
  }
</style>
