<script lang="ts">
  import { onMount, setContext, untrack } from 'svelte';
  import AssemblePanel from './components/AssemblePanel.svelte';
  import AssistantPanel from './components/AssistantPanel.svelte';
  import ChatMenu from './components/ChatMenu.svelte';
  import ChecksPanel from './components/ChecksPanel.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import FirstRun from './components/FirstRun.svelte';
  import FixCard from './components/FixCard.svelte';
  import Header from './components/Header.svelte';
  import JointPicker from './components/JointPicker.svelte';
  import Notice from './components/Notice.svelte';
  import ProjectTree from './components/ProjectTree.svelte';
  import RecoveryDialog from './components/RecoveryDialog.svelte';
  import SettingsDialog from './components/SettingsDialog.svelte';
  import SessionCost from './components/SessionCost.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import TargetPicker from './components/TargetPicker.svelte';
  import ToolForm from './components/ToolForm.svelte';
  import Viewport from './components/Viewport.svelte';
  import { Actions } from './lib/actions';
  import { core, type AppInfo } from './lib/core';
  import { CoreState } from './lib/core-state.svelte';
  import { registerFirstRunActions } from './lib/first-run';
  import { locale, setLocale, systemLocale } from './lib/i18n/index.svelte';
  import { isTextField, runShortcut } from './lib/keyboard';
  import { registerLayoutActions, registerLayoutRows } from './lib/layout-actions';
  import { registerDesignActions } from './lib/menu/design-bar';
  import { EditMenu } from './lib/menu/edit-menu.svelte';
  import { registerExportActions, registerProjectActions } from './lib/project-actions';
  import { registerShellActions } from './lib/shell-actions';
  import { partsPointedAt, registerPartVisibility, registerVisibilityActions } from './lib/visibility';
  import { View, systemTheme } from './lib/view.svelte';

  const view = new View(systemTheme());
  setLocale(systemLocale());
  const coreState = new CoreState(core);
  const actions = new Actions();
  const menu = new EditMenu();
  registerShellActions(actions, view);
  registerProjectActions(actions, coreState);
  registerFirstRunActions(actions, coreState, view);
  registerVisibilityActions(actions, coreState, view);
  registerDesignActions(actions, coreState, view, menu);
  registerLayoutActions(actions, coreState, view);
  setContext('view', view);
  setContext('actions', actions);
  setContext('core', coreState);
  setContext('menu', menu);

  // The exports of each part belong to the window, not to the project panel,
  // so the palette has them while the panel is closed (F-702, NF-20).
  $effect.pre(() => {
    const removes = coreState.parts.map((part) => registerExportActions(actions, coreState, view, part.id));
    return () => removes.forEach((remove) => remove());
  });

  // So do the eyes of the parts (F-109).
  $effect.pre(() => {
    const removes = coreState.parts.map((part) => registerPartVisibility(actions, coreState, view, part.id));
    return () => removes.forEach((remove) => remove());
  });

  // And the rows of Assemble mode (F-111, F-117).
  $effect.pre(() => registerLayoutRows(actions, coreState, view));

  // A form of Assemble mode closes with what it is about, such as after an
  // undo, and with the mode.
  $effect.pre(() => {
    const form = view.layoutForm;
    const there =
      form === null ||
      (form.kind === 'parameter'
        ? coreState.parameters.some((p) => p.name === form.name)
        : form.kind === 'element'
          ? form.name === null || coreState.skeleton.some((e) => e.name === form.name)
          : form.place !== null
            ? coreState.places.some((p) => p.place === form.place)
            : form.part === null || coreState.parts.some((p) => p.id === form.part));
    if (!there || (form !== null && view.mode !== 'assemble')) view.layoutForm = null;
  });

  // Another project starts with every part in view, no form open and no joint
  // half made. A part that is gone is no longer hidden, so one that an undo
  // brings back shows.
  const folder = $derived(coreState.project?.folder ?? null);
  $effect.pre(() => {
    void folder;
    untrack(() => {
      view.hidden.clear();
      menu.bar = null;
      view.layoutForm = null;
      menu.joint = null;
      if (view.dialog === 'joint') view.closeDialog();
    });
  });
  $effect.pre(() => {
    const ids = coreState.parts.map((part) => part.id);
    untrack(() => view.keepHidden(ids));
  });

  // The tool bar and its form are Design's (spec section 7, "Modes").
  $effect.pre(() => {
    if (view.mode !== 'design') menu.bar = null;
  });

  // The parts a new plan or a waiting change points at show again when it
  // arrives (F-109), also when one fix's preview takes the place of
  // another's. The user may hide them once more meanwhile.
  const plan = $derived(coreState.chat.plans.find((p) => p.state === 'proposed')?.reply ?? null);
  const pointedAt = $derived(partsPointedAt(coreState).join(' '));
  $effect.pre(() => {
    void plan;
    void coreState.fixes?.previewing;
    void pointedAt;
    untrack(() => view.setHidden(partsPointedAt(coreState), false));
  });

  // A change that only places or moves parts shows in Assemble mode alone,
  // so the window goes there when one arrives (F-111, F-205).
  const onlyPlaces = $derived(
    coreState.pendingChange !== null &&
      coreState.pendingChange.parts.length === 0 &&
      coreState.pendingChange.meshes.length === 0 &&
      coreState.pendingChange.places.length + coreState.pendingChange.skeleton.length > 0,
  );
  $effect.pre(() => {
    if (onlyPlaces) untrack(() => (view.mode = 'assemble'));
  });

  let info = $state<AppInfo | null>(null);

  onMount(() => {
    core
      .invoke('app_info')
      .then((answer) => (info = answer))
      .catch((err: unknown) => console.error('app_info failed:', err));
    const listening = coreState.start();
    void coreState.loadTools();
    return () => void listening.then((stop) => stop());
  });

  // A recovery waiting for the user comes before every other dialog (F-115).
  $effect(() => {
    if (coreState.recovery) {
      view.dialog = 'recovery';
    } else if (view.dialog === 'recovery') {
      view.closeDialog();
    }
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.isComposing || event.repeat) {
      return;
    }
    if (runShortcut(event, { inTextField: isTextField(event.target) }, actions, view)) {
      event.preventDefault();
    }
  }

  // When an AI turn shows a preview, the assistant panel comes to the front
  // (spec section 7, F-205), with the Accept and Reject the preview needs. A
  // fix's preview has its own card over the model (F-214).
  let previewing = false;
  $effect(() => {
    const now = coreState.pendingChange !== null && coreState.chat.waiting === 'review';
    if (now && !previewing) {
      view.expand('assistant');
    }
    previewing = now;
  });

  // The page behind the app follows the theme too (scroll bars, overscroll).
  $effect(() => {
    document.documentElement.dataset.theme = view.theme;
  });

  // Screen readers and hyphenation follow the UI language.
  $effect(() => {
    document.documentElement.lang = locale();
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
      {#if view.mode === 'assemble'}<AssemblePanel />{/if}
      <ProjectTree />
    </SidePanel>
    <main class="centre">
      {#if coreState.firstRun.open && !coreState.recovery}<FirstRun />{/if}
      <Viewport theme={view.theme} />
      <ChecksPanel state={view.panels.checks} tab={view.bottomTab} />
      <!-- Over the model, between the side panels, so it never covers the
           assistant's message box or the project tree. -->
      {#if coreState.failure && view.dialog !== 'recovery'}
        <div class="notice" class:beside={menu.bar !== null}><Notice failure={coreState.failure} /></div>
      {/if}
      {#if coreState.fixes}
        <div class="fixes"><FixCard view={coreState.fixes} /></div>
      {/if}
    </main>
    <SidePanel
      panel="assistant"
      side="right"
      state={view.panels.assistant}
      title="panel.assistant"
      minimizedLabel="panel.assistant.minimized"
      icon="chat"
      flush
    >
      {#snippet extra()}{#if coreState.project}<SessionCost /><ChatMenu />{/if}{/snippet}
      <AssistantPanel />
    </SidePanel>
  </div>
  <StatusBar {info} />
  <TargetPicker />
  <ContextMenu />
  {#if view.dialog === 'recovery' && coreState.recovery}
    <RecoveryDialog recovery={coreState.recovery} />
  {:else if view.dialog === 'palette'}
    <CommandPalette />
  {:else if view.dialog === 'settings'}
    <SettingsDialog />
  {:else if view.dialog === 'tool' && menu.form}
    <ToolForm form={menu.form} />
  {:else if view.dialog === 'joint' && menu.joint?.a && menu.joint.b}
    <JointPicker a={menu.joint.a} b={menu.joint.b} />
  {:else if view.dialog === 'confirm' && menu.question}
    <ConfirmDialog question={menu.question} />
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
    position: relative;
  }
  /* Below the tool bar, which stays in reach. */
  .notice {
    position: absolute;
    top: 56px;
    left: 50%;
    transform: translateX(-50%);
    width: min(420px, calc(100% - 32px));
    z-index: 10;
  }
  /* A form of the tool bar takes the left side. */
  .notice.beside {
    left: auto;
    right: 12px;
    transform: none;
    width: min(420px, max(220px, 100% - 356px));
  }
  /* At the side, so a fix's ghost stays in view (F-214), below the view menu. */
  .fixes {
    position: absolute;
    top: 52px;
    right: 12px;
    width: min(340px, calc(100% - 24px));
    max-height: calc(100% - 64px);
    display: flex;
    flex-direction: column;
    z-index: 9;
  }
</style>
