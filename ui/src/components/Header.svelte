<script lang="ts">
  // The window's head (spec section 7): the project with its scale (F-103)
  // and the part in view, the
  // tabs of the project, Plan and Workspace, the modes of the workspace, the
  // search, the panels' buttons, the component library and the settings.
  import { getContext } from 'svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, partNames } from '../lib/names.svelte';
  import { asText, scaleIsShared } from '../lib/menu/imports';
  import { availableModes } from '../lib/modes';
  import ActionButton from './ActionButton.svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { partShown } from '../lib/print-prep';
  import { showsStart } from '../lib/recent';
  import { shortcutLabel } from '../lib/shortcuts';
  import { openVariant, variantName } from '../lib/versions';
  import type { View } from '../lib/view.svelte';
  import { pickedParts } from '../lib/visibility';
  import Icon from './Icon.svelte';
  import ProjectMenu from './ProjectMenu.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  /** The parts the window's panels and keys act on; in Print prep the one on the plate. */
  const parts = $derived.by(() => {
    if (view.mode !== 'print') return pickedParts(core);
    const shown = partShown(core, view);
    return shown ? [shown.id] : [];
  });
  /** The start page has no modes, no panels and nothing to undo. */
  const starting = $derived(showsStart(core));
  /** On its plan a project has two tabs. The modes are the workspace's: there they take the place of its tab (F-901). */
  const planning = $derived(view.planOpen && core.project !== null);

  // A tab that went takes the focus along, so it moves to the one that is picked now.
  let tabs = $state<HTMLElement>();
  let within = false;
  $effect.pre(() => {
    void planning;
    within = tabs?.contains(document.activeElement) ?? false;
  });
  $effect(() => {
    void planning;
    if (within) tabs?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
  });
</script>

<header class="header">
  <div class="start">
    <span class="logo" role="img" aria-label={t('app.name')}><Icon name="cube" /></span>
    <ProjectMenu />
    {#if core.project && !core.project.saved}
      <span class="unsaved" role="img" aria-label={t('header.unsaved')} title={t('header.unsaved')}></span>
    {/if}
    {#if core.project && (core.imports.one_to !== 1 || scaleIsShared(core.imports, core.parts))}
      <span class="scale num"><ActionButton id="layout.scale" variant="text">{t('scale.chip', { one_to: asText(core.imports.one_to) })}</ActionButton></span>
    {/if}
    {#if core.versions.variants.length > 0}
      <span class="variant"><ActionButton id="variant.current" variant="text"><Icon name="version" size={12} /><span class="name">{variantName(openVariant(core) ?? { name: null })}</span></ActionButton></span>
    {/if}
    {#if !starting && !planning && parts.length > 0}
      <span class="slash" aria-hidden="true">/</span>
      <span class="part" data-testid="selected-part">
        {#if parts.length === 1}
          <span class="hidden">{t('header.selectedPart')}</span> <span class="name" title={parts[0]}>{partName(parts[0] ?? '')}</span>
        {:else}
          <span class="name" title={partNames(parts).join(', ')}>{t('header.selectedParts', { count: parts.length })}</span>
        {/if}
      </span>
    {/if}
  </div>
  {#if !starting}
    <nav class="modes" aria-label={t('mode.label')} bind:this={tabs}>
      {#if core.project}
        <ActionButton id="project.plan.open" variant="text">{t('planPage.tab')}</ActionButton>
        {#if !planning}<span class="rule" aria-hidden="true"></span>{/if}
      {/if}
      {#if planning}
        <ActionButton id="project.workspace" variant="text" />
      {:else}
        {#each availableModes() as mode (mode.id)}
          <ActionButton id={`mode.${mode.id}`} variant="text" />
        {/each}
      {/if}
    </nav>
  {/if}
  <div class="end">
    <span class="search">
      <ActionButton id="palette.toggle" variant="text">
        <Icon name="search" size={15} />
        <span class="label">{t('palette.search')}</span>
        <span class="keys" aria-hidden="true">
          {#each shortcutLabel('Ctrl+K', t) as key, i (i)}<kbd>{key}</kbd>{/each}
        </span>
      </ActionButton>
    </span>
    {#if !starting}
      <span class="sep"></span>
      {#if !planning}
        <ActionButton id="panel.project.toggle"><Icon name="panelLeft" /></ActionButton>
        <ActionButton id="panel.checks.toggle"><Icon name="panelBottom" /></ActionButton>
      {/if}
      <ActionButton id="panel.assistant.toggle"><Icon name="panelRight" /></ActionButton>
      <span class="sep"></span>
      <ActionButton id="edit.undo"><Icon name="undo" /></ActionButton>
      <ActionButton id="edit.redo"><Icon name="redo" /></ActionButton>
      <span class="sep"></span>
    {/if}
    <ActionButton id="library.open"><Icon name="library" /></ActionButton>
    <ActionButton id="settings.open"><Icon name="settings" /></ActionButton>
  </div>
</header>

<style>
  .header {
    min-height: 48px;
    display: flex;
    align-items: center;
    gap: 8px 16px;
    padding: 6px 10px 6px 12px;
    box-sizing: border-box;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
    /* The header casts its shadow over the panels below it. */
    position: relative;
    z-index: 2;
    box-shadow: var(--elev-1);
  }
  .start {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 300px;
    min-width: 0;
  }
  .logo {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: var(--primary-bg);
    color: var(--primary-fg);
    display: flex;
    align-items: center;
    justify-content: center;
    flex: none;
  }
  .unsaved {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn);
    flex: none;
  }
  /* The project's scale, which opens its form (F-103). */
  .scale :global(.tb) {
    padding: 2px 7px;
    border: 1px solid var(--border);
    font-size: 12px;
    color: var(--muted);
  }
  /* Which variant is open, as a tag beside the project's name (F-114). */
  .variant {
    display: flex;
    min-width: 0;
  }
  .variant :global(.tb) {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 160px;
    padding: 2px 8px;
    font-size: 12px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .slash {
    color: var(--muted);
  }
  .part {
    display: flex;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .search :global(.tb) {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 170px;
    height: 30px;
    padding: 0 6px 0 10px;
    border: 1px solid var(--border);
    border-radius: 7px;
    color: var(--muted);
  }
  .label {
    flex: 1;
    text-align: left;
  }
  .keys {
    display: flex;
    gap: 3px;
  }
  kbd {
    font: inherit;
    font-size: 11px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--sunken);
  }
  .modes {
    flex: none;
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .rule {
    width: 1px;
    margin: 5px 1px;
    background: var(--border);
  }
  .modes :global(.tb) {
    padding: 5px 12px;
    white-space: nowrap;
    font-weight: 500;
    color: var(--muted);
  }
  .modes :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--raised);
    box-shadow: var(--elev-1);
  }
  .end {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    flex: 1 1 300px;
  }
  .sep {
    width: 1px;
    height: 20px;
    background: var(--border);
    margin: 0 6px;
    flex: none;
  }
  /* One row down to the smallest window: where the words of the modes need
     more room, in German or in a wide font, the names at the left give way. */
  @media (max-width: 1200px) {
    .start,
    .end {
      flex-basis: 160px;
    }
    .header {
      column-gap: 10px;
    }
    .modes :global(.tb) {
      padding: 5px 8px;
    }
    .sep {
      margin: 0 3px;
    }
    .search :global(.tb) {
      min-width: 132px;
    }
  }
  /* Four modes in German leave no room for the field's keys as well: its
     tooltip names them. */
  @media (max-width: 1100px) {
    .start {
      flex-basis: 140px;
    }
    .search :global(.tb) {
      min-width: 122px;
    }
    .keys {
      display: none;
    }
  }
  /* In a narrow window the names need the room: the field shrinks to its
     icon and keeps its name for a screen reader. */
  @media (max-width: 1020px) {
    .search :global(.tb) {
      min-width: 0;
      padding: 0 7px;
      position: relative;
    }
    .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  }
  /* Below that, as on a page that is zoomed in a lot, a second row. */
  @media (max-width: 860px) {
    .header {
      flex-wrap: wrap;
    }
  }
</style>
