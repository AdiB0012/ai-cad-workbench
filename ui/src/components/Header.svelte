<script lang="ts">
  import { getContext } from 'svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { availableModes } from '../lib/modes';
  import ActionButton from './ActionButton.svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';

  const view = getContext<View>('view');
  const core = getContext<CoreState>('core');
</script>

<header class="header">
  <div class="start">
    <span class="logo" role="img" aria-label={t('app.name')}><Icon name="cube" /></span>
    {#if core.project}
      <span class="project open" title={core.project.folder}>{core.project.name}</span>
      {#if !core.project.saved}
        <span class="unsaved" role="img" aria-label={t('header.unsaved')} title={t('header.unsaved')}></span>
      {/if}
    {:else}
      <span class="project">{t('header.noProject')}</span>
    {/if}
  </div>
  <nav class="modes" aria-label={t('mode.label')}>
    {#each availableModes() as mode (mode.id)}
      <ActionButton id={`mode.${mode.id}`} variant="text" />
    {/each}
  </nav>
  <div class="end">
    <ActionButton id="panel.project.toggle"><Icon name="panelLeft" /></ActionButton>
    <ActionButton id="panel.checks.toggle"><Icon name="panelBottom" /></ActionButton>
    <ActionButton id="panel.assistant.toggle"><Icon name="panelRight" /></ActionButton>
    <span class="sep"></span>
    <ActionButton id="edit.undo"><Icon name="undo" /></ActionButton>
    <ActionButton id="edit.redo"><Icon name="redo" /></ActionButton>
    <ActionButton id="view.toggleTheme"><Icon name={view.theme === 'dark' ? 'sun' : 'moon'} /></ActionButton>
    <ActionButton id="settings.open"><Icon name="settings" /></ActionButton>
  </div>
</header>

<style>
  .header {
    min-height: 48px;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 6px 10px 6px 12px;
    box-sizing: border-box;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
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
  .project {
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .project.open {
    color: var(--text);
    font-weight: 600;
  }
  .unsaved {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn);
    flex: none;
  }
  .modes {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .modes :global(.tb) {
    padding: 5px 12px;
    font-weight: 500;
    color: var(--muted);
  }
  .modes :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--panel);
    box-shadow: 0 1px 2px var(--shadow);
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
</style>
