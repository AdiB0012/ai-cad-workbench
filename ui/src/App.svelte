<script lang="ts">
  import { onMount, setContext } from 'svelte';
  import ChecksPanel from './components/ChecksPanel.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import Header from './components/Header.svelte';
  import SettingsDialog from './components/SettingsDialog.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import Viewport from './components/Viewport.svelte';
  import { Actions } from './lib/actions';
  import { core, type AppInfo } from './lib/core';
  import { t } from './lib/i18n/index.svelte';
  import { isTextField, runShortcut } from './lib/keyboard';
  import { registerShellActions } from './lib/shell-actions';
  import { View, systemTheme } from './lib/view.svelte';

  const view = new View(systemTheme());
  const actions = new Actions();
  registerShellActions(actions, view);
  setContext('view', view);
  setContext('actions', actions);

  let info = $state<AppInfo | null>(null);

  onMount(() => {
    core
      .invoke('app_info')
      .then((answer) => (info = answer))
      .catch((err: unknown) => console.error('app_info failed:', err));
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.isComposing || event.repeat) {
      return;
    }
    if (runShortcut(event, { inTextField: isTextField(event.target) }, actions, view)) {
      event.preventDefault();
    }
  }

  // The page behind the app follows the theme too (scroll bars, overscroll).
  $effect(() => {
    document.documentElement.dataset.theme = view.theme;
  });
</script>

<svelte:window {onkeydown} />

<div class="app" data-theme={view.theme}>
  <Header />
  <div class="body">
    <SidePanel
      panel="project"
      side="left"
      state={view.panels.project}
      title="panel.project"
      minimizedLabel="panel.project.minimized"
      icon="cube"
    >
      <p class="empty">{t('project.empty')}</p>
    </SidePanel>
    <main class="centre">
      <Viewport theme={view.theme} />
      <ChecksPanel state={view.panels.checks} tab={view.bottomTab} />
    </main>
    <SidePanel
      panel="assistant"
      side="right"
      state={view.panels.assistant}
      title="panel.assistant"
      minimizedLabel="panel.assistant.minimized"
      icon="chat"
    >
      <p class="empty">{t('assistant.empty')}</p>
    </SidePanel>
  </div>
  <StatusBar {info} />
  {#if view.dialog === 'palette'}
    <CommandPalette />
  {:else if view.dialog === 'settings'}
    <SettingsDialog />
  {/if}
</div>

<style>
  .app {
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    color: var(--text);
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .centre {
    flex: 1 1 560px;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .empty {
    color: var(--muted);
    margin: 0;
  }
</style>
