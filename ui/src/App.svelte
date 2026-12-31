<script lang="ts">
  import { onMount, setContext, untrack } from 'svelte';
  import ActionButton from './components/ActionButton.svelte';
  import AnalyzePanel from './components/AnalyzePanel.svelte';
  import AnalyzeResults from './components/AnalyzeResults.svelte';
  import AssemblePanel from './components/AssemblePanel.svelte';
  import AssistantPanel from './components/AssistantPanel.svelte';
  import ChatMenu from './components/ChatMenu.svelte';
  import ChecksPanel from './components/ChecksPanel.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import CompareCard from './components/CompareCard.svelte';
  import ComponentLibrary from './components/ComponentLibrary.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import FirstRun from './components/FirstRun.svelte';
  import FixCard from './components/FixCard.svelte';
  import Header from './components/Header.svelte';
  import Inspector from './components/Inspector.svelte';
  import JointPicker from './components/JointPicker.svelte';
  import LastRunNotice from './components/LastRunNotice.svelte';
  import NewProject from './components/NewProject.svelte';
  import Notice from './components/Notice.svelte';
  import OptimizePanel from './components/OptimizePanel.svelte';
  import OptimizeWaits from './components/OptimizeWaits.svelte';
  import PartPrints from './components/PartPrints.svelte';
  import PrinterCard from './components/PrinterCard.svelte';
  import PrintPanel from './components/PrintPanel.svelte';
  import PrintDialog from './components/PrintDialog.svelte';
  import ProblemDialog from './components/ProblemDialog.svelte';
  import ProjectPlanPage from './components/ProjectPlanPage.svelte';
  import ProjectTree from './components/ProjectTree.svelte';
  import StartingLayout from './components/StartingLayout.svelte';
  import ReadyGallery from './components/ReadyGallery.svelte';
  import RecoveryDialog from './components/RecoveryDialog.svelte';
  import SettingsDialog from './components/SettingsDialog.svelte';
  import SessionCost from './components/SessionCost.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import SplitCard from './components/SplitCard.svelte';
  import StartPage from './components/StartPage.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import TargetPicker from './components/TargetPicker.svelte';
  import TestPiece from './components/TestPiece.svelte';
  import ToolForm from './components/ToolForm.svelte';
  import Viewport from './components/Viewport.svelte';
  import { Actions } from './lib/actions';
  import { landing } from './lib/analyze';
  import { registerAnalyzeActions, registerAnalyzeRows } from './lib/analyze-actions';
  import { core, type AppInfo, type Asked } from './lib/core';
  import { TREE_SECTIONS, type PanelId, type PanelView } from './lib/core/types';
  import { CoreState } from './lib/core-state.svelte';
  import { registerFirstRunActions } from './lib/first-run';
  import { locale, setLocale, systemLocale, t, type MessageKey } from './lib/i18n/index.svelte';
  import { isTextField, marksThePage, offersReload, runShortcut } from './lib/keyboard';
  import { registerLayoutActions, registerLayoutRows } from './lib/layout-actions';
  import { registerDesignActions } from './lib/menu/design-bar';
  import { EditMenu } from './lib/menu/edit-menu.svelte';
  import type { ModeId } from './lib/modes';
  import { registerPlanActions, registerPlanRows } from './lib/plan-actions';
  import { registerPlateActions, registerPlateRows } from './lib/plate-actions';
  import { pickedPlate, piecesKey, plateNumbered } from './lib/plates';
  import { registerOptimizeActions, registerOptimizeRows } from './lib/optimize-actions';
  import { changesSplit, followPieces } from './lib/pieces';
  import { isLaidOut } from './lib/preview';
  import { registerPrintActions, registerPrintRows } from './lib/print-actions';
  import { partShown } from './lib/print-prep';
  import { registerBoughtActions, registerTreeActions } from './lib/project-tree';
  import { registerProgramActions } from './lib/programs';
  import { registerBenchmarkActions } from './lib/benchmark';
  import { registerExportActions, registerLastRunAction, registerProjectActions } from './lib/project-actions';
  import { registerRecentActions, showsStart } from './lib/recent';
  import { registerMirrorActions } from './lib/mirror-actions';
  import { registerSwapActions } from './lib/swap-actions';
  import { registerReferenceActions } from './lib/reference-actions';
  import { registerRename } from './lib/rename';
  import { registerShellActions } from './lib/shell-actions';
  import { registerSplitActions, registerSplitCard, splitByItself, splitCard } from './lib/split-actions';
  import { registerShoppingActions, registerShoppingRows } from './lib/shopping';
  import { registerPrintDialogs } from './lib/print-dialog';
  import { registerTestPieceActions } from './lib/test-piece';
  import { registerVersionActions, registerVersionRows } from './lib/version-actions';
  import { partsPointedAt, registerPartVisibility, registerVisibilityActions } from './lib/visibility';
  import { View, systemTheme } from './lib/view.svelte';

  /** How long the panels stay as they are before the core keeps them. */
  const KEEP_PANEL_MS = 300;

  const view = new View(systemTheme());
  setLocale(systemLocale());
  const coreState = new CoreState(core);
  const actions = new Actions();
  const menu = new EditMenu();
  registerShellActions(actions, view);
  registerProjectActions(actions, coreState, view);
  registerProgramActions(actions, coreState, view);
  registerBenchmarkActions(actions, coreState, view);
  registerFirstRunActions(actions, coreState, view);
  registerVisibilityActions(actions, coreState, view);
  registerRename(actions, coreState, view);
  registerDesignActions(actions, coreState, view, menu);
  registerLayoutActions(actions, coreState, view);
  registerPrintActions(actions, coreState, view);
  registerSplitCard(actions, coreState, view);
  registerOptimizeActions(actions, coreState, view);
  registerPlateActions(actions, coreState, view);
  registerAnalyzeActions(actions, coreState, view);
  registerPlanActions(actions, coreState, view);
  registerTreeActions(actions, coreState, view);
  registerShoppingActions(actions, coreState, view);
  registerVersionActions(actions, coreState, view);
  setContext('view', view);
  setContext('actions', actions);
  setContext('core', coreState);
  setContext('menu', menu);

  // The exports of each part belong to the window, not to the project panel,
  // so the palette has them while the panel is closed (F-702, NF-20).
  $effect.pre(() => {
    const removes = coreState.parts.map((part) => registerExportActions(actions, coreState, view, menu, part.id));
    return () => removes.forEach((remove) => remove());
  });

  // So do the eyes of the parts (F-109).
  $effect.pre(() => {
    const removes = coreState.parts.map((part) => registerPartVisibility(actions, coreState, view, part.id));
    return () => removes.forEach((remove) => remove());
  });

  // And the rows of Assemble mode (F-111, F-117).
  $effect.pre(() => registerLayoutRows(actions, coreState, view));

  // And those of Print prep's lists, with "Mark as printed…" (F-903).
  $effect.pre(() => registerPrintRows(actions, coreState, view));

  // And "Optimize for printing" of each part (F-505, F-506).
  $effect.pre(() => registerOptimizeRows(actions, coreState, view));

  // And the test pieces of holes and joints (F-513).
  $effect.pre(() => registerTestPieceActions(actions, coreState, view));

  // And the print dialog of each part and build plate (F-807).
  $effect.pre(() => registerPrintDialogs(actions, coreState, view));

  // And what each build plate can do, with the rows of its list (F-511).
  $effect.pre(() => registerPlateRows(actions, coreState, view));

  // And the parts Analyze mode lists (F-600).
  $effect.pre(() => registerAnalyzeRows(actions, coreState, view));

  // And what each entry of the project plan starts (F-901).
  $effect.pre(() => registerPlanRows(actions, coreState, view, menu));

  // And the bought parts of the project (F-401, F-407).
  $effect.pre(() => registerBoughtActions(actions, coreState, view));

  // And the files the user brought in, with their blueprints (F-700).
  $effect.pre(() => registerReferenceActions(actions, coreState, view, menu));

  // And the mirrored parts, with their originals (F-101).
  $effect.pre(() => registerMirrorActions(actions, coreState, view, menu));

  // And the components that another one can take the place of (F-405).
  $effect.pre(() => registerSwapActions(actions, coreState, view, menu));

  // And the split parts, with their pieces, and those that are too big (F-803).
  $effect.pre(() => registerSplitActions(actions, coreState, view, menu));

  // And the rows of the shopping list (F-706).
  $effect.pre(() => registerShoppingRows(actions, coreState, view));

  // And the kept versions and the variants (F-114).
  $effect.pre(() => registerVersionRows(actions, coreState, view, menu));

  // And the projects opened last, for the start page and the header's menu (ACW-96).
  $effect.pre(() => registerRecentActions(actions, coreState));

  // Without a project the start page takes the place of the panels and the
  // viewport. They stay as they are, out of sight and out of reach.
  const starting = $derived(showsStart(coreState));

  // The start page of a project, its plan, takes their place too (F-901). The
  // assistant can stand beside it.
  const planning = $derived(view.planOpen && coreState.project !== null);

  // The note on the last run stands over the viewport or on the start page;
  // its button is one action for both (F-121).
  const ended = $derived(coreState.lastRun !== null);
  $effect.pre(() => (ended ? registerLastRunAction(actions, coreState) : undefined));

  // The part last in view stays open in the project tree and on Print prep's plate.
  $effect.pre(() => {
    const shown = partShown(coreState, view)?.id;
    if (shown !== undefined) view.lastPart = shown;
  });
  // A part in view that lies elsewhere ends what the user opened: a plate
  // shows again only when it is asked for (F-511). The form that records a
  // plate closes once other pieces lie there, also under the same number, so
  // its note and its marks never reach another plate.
  $effect.pre(() => {
    if (view.plate !== null && pickedPlate(coreState, view) === null) view.plate = null;
    const form = view.platePrint;
    if (form === null || form.sending) return;
    const plate = plateNumbered(coreState, form.plate);
    if (plate === null || piecesKey(plate) !== form.pieces) view.platePrint = null;
  });

  // The prints of a part show in one panel: beside the assistant in Print
  // prep, in the project tree elsewhere. Their buttons are actions, each
  // registered once, so on a change of mode they leave the one panel before
  // they show in the other.
  const printing = $derived(view.mode === 'print');
  /** How high the printer's card is, which covers the lower end of Print prep's lists. */
  let cardHeight = $state(0);
  /** How high the panel below the model is, which the card of a compared version keeps clear of. */
  let belowHeight = $state(0);
  let printsIn = $state<'tree' | 'side'>('tree');
  $effect(() => {
    printsIn = printing ? 'side' : 'tree';
  });

  // Assemble mode has an inspector beside the assistant, and Analyze mode its
  // results. While the assistant works or waits for the user, both open with
  // the conversation.
  const inspecting = $derived(view.showsInspector && coreState.project !== null);
  const resulting = $derived(view.showsResults && coreState.project !== null);
  /** The conversation is behind another tab. */
  const chatBehind = $derived(view.showsFit || view.showsOptimize || inspecting || resulting);
  $effect.pre(() => {
    const { mode } = view;
    if (mode !== 'assemble' && mode !== 'analyze') return;
    untrack(() => {
      if (coreState.chat.turn === null && coreState.chat.waiting === null) return;
      if (mode === 'assemble') view.assembleTab = 'assistant';
      else view.analyzeTab = 'assistant';
    });
  });
  /** The tabs of the panel on the right, in the modes that have more there than the assistant. */
  const SIDE_TABS: Partial<Record<ModeId, { label: MessageKey; tabs: string[] }>> = {
    assemble: { label: 'inspector.tabs', tabs: ['layout.showInspector', 'layout.showAssistant'] },
    print: { label: 'prep.tabs', tabs: ['prep.showOptimize', 'prep.showFit', 'prep.showAssistant'] },
    analyze: { label: 'analyze.tabs', tabs: ['analyze.showResults', 'analyze.showAssistant'] },
  };
  const tabbed = $derived(coreState.project === null || planning ? undefined : SIDE_TABS[view.mode]);
  // What is picked after a form was opened is what the user turned to last.
  $effect.pre(() => {
    void coreState.pickedLast;
    view.formLast = false;
  });

  // The exploded view is Assemble's, and a change that waits for the user
  // shows against the parts where they stand (F-109, F-205).
  $effect.pre(() => {
    if (view.mode !== 'assemble' || coreState.pendingChange !== null) view.apart = null;
  });

  // A joint in another position is a look too, and it ends the same way. While
  // it lasts, the parts follow every change of the model (F-111).
  $effect.pre(() => {
    const away = view.mode !== 'assemble' || coreState.pendingChange !== null;
    const there = (one: Asked) => ('joint' in one ? coreState.joints.some(({ joint }) => joint === one.joint) || coreState.places.some(({ shock }) => shock?.rod === one.joint) : coreState.places.some(({ place }) => place === one.place));
    const left = away ? [] : view.moved.filter(there);
    if (left.length !== view.moved.length) view.moved = left;
  });
  $effect(() => {
    void coreState.places;
    void coreState.joints;
    coreState.moveJoints(view.moved);
  });

  // A form of Assemble mode closes with what it is about, such as after an
  // undo, and with the mode.
  $effect.pre(() => {
    const form = view.layoutForm;
    const there =
      form === null ||
      form.kind === 'scale' ||
      (form.kind === 'parameter'
        ? coreState.parameters.some((p) => p.name === form.name)
        : form.kind === 'element'
          ? form.name === null || coreState.skeleton.some((e) => e.name === form.name)
          : form.kind === 'interface'
            ? form.name === null || coreState.interfaces.some((i) => i.name === form.name)
          : form.kind === 'joint'
            ? form.name === null || coreState.joints.some((j) => j.joint === form.name)
          : form.kind === 'steering'
            ? form.name === null || coreState.steering.some((s) => s.name === form.name)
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
      view.hiddenSheets.clear();
      view.describing = null;
      menu.bar = null;
      menu.naming = false;
      view.layoutForm = null;
      view.apart = null;
      view.moved = [];
      view.pickedPlace = null;
      view.lastPart = null;
      // Every session of a project with a plan opens with it (F-901). The
      // first-run guide stands over the model, so the plan does not cover it.
      view.openPlan();
      view.planTicks = new Set();
      view.planOpen = coreState.plan.items.length + coreState.plan.questions.length > 0 && !coreState.firstRun.open;
      view.historyFilter = { part: null, by: 'all' };
      view.naming = null;
      view.recording = null;
      view.plate = null;
      view.piece = null;
      view.platePrint = null;
      view.plateAnswer = null;
      view.analyzeTool = 'mass';
      view.compared = [null, null];
      view.pushed = null;
      view.reviewing = false;
      view.reviewed = null;
      menu.joint = null;
      view.tryFirst = null;
      if (view.dialog === 'joint' || view.dialog === 'testPiece') view.closeDialog();
    });
  });
  $effect.pre(() => {
    const ids = coreState.parts.map((part) => part.id);
    untrack(() => view.keepHidden(ids));
  });
  // A part that was split just now shows as its pieces, and so does one whose
  // piece the user picks (F-803).
  let pieces: ReturnType<typeof followPieces> | null = null;
  $effect.pre(() => {
    void [coreState.project?.folder, coreState.parts, coreState.partInView?.id];
    untrack(() => (pieces = followPieces(coreState, view, pieces)));
  });

  // The app splits a part that is too big, or asks, as the user has it set (F-804).
  $effect(() => splitByItself(coreState, view, menu));
  const tooBig = $derived(splitCard(coreState, view, menu));

  // A change that waits for the user shows in the viewport, and so do the
  // fixes of a finding, so the project plan gives way when one arrives.
  const inView = $derived(coreState.pendingChange !== null || coreState.fixes !== null);
  $effect.pre(() => {
    if (inView) untrack(() => (view.planOpen = false));
  });

  // The tool bar and its form are Design's (spec section 7, "Modes"). That of
  // a mirrored part is Assemble's too, where both parts stand (F-111), and so
  // is the one that swaps a component (F-405), until a form of the layout
  // takes its place.
  $effect.pre(() => {
    const beside = (menu.bar === 'mirrored' || menu.bar === 'swap') && view.mode === 'assemble' && view.layoutForm === null;
    if (view.mode !== 'design' && !beside) menu.bar = null;
  });

  // The parts a new plan or a waiting change points at show again when it
  // arrives (F-109), also when one fix's preview takes the place of
  // another's. The user may hide them once more meanwhile.
  const plan = $derived(coreState.chat.plans.find((p) => p.state === 'proposed')?.reply ?? null);
  const pointedAt = $derived(partsPointedAt(coreState).join(' '));
  $effect.pre(() => {
    void plan;
    void coreState.fixes?.previewing;
    void coreState.optimize?.previewing;
    void pointedAt;
    untrack(() => view.setHidden(partsPointedAt(coreState), false));
  });

  // A change that only touches the layout shows in Assemble mode alone, and
  // one that places several parts would lay them into each other anywhere
  // else, so the window goes there when one arrives (F-111, F-205). Balance
  // shows it as well, with what it does to the car (F-406).
  const balancing = () => view.mode === 'analyze' && view.analyzeTool === 'balance' && !view.reviewing;
  const showsPlaced = $derived(coreState.pendingChange !== null && isLaidOut(coreState.pendingChange));
  $effect.pre(() => {
    if (showsPlaced) untrack(() => (view.mode = balancing() ? 'analyze' : 'assemble'));
  });

  // The pieces of a part stand nowhere by themselves, so a change that cuts
  // one, or puts it together again, shows in Design mode (F-803, F-205),
  // unless it places several parts too: those lie inside each other there.
  const showsSplit = $derived(coreState.pendingChange !== null && !showsPlaced && changesSplit(coreState.pendingChange));
  $effect.pre(() => {
    if (showsSplit) untrack(() => (view.mode = 'design'));
  });

  // Print prep shows one part, so a change that alters or takes away another
  // one shows in Design, where the user sees all of it (F-205). This is
  // decided once, when the change arrives: the user may look at something
  // else while it waits.
  const altered = $derived(
    [
      ...(coreState.pendingChange?.meshes ?? []).map((m) => m.part),
      ...(coreState.pendingChange?.parts ?? []).filter((p) => p.change === 'removed').map((p) => p.part),
    ].join(' '),
  );
  $effect.pre(() => {
    const parts = altered === '' ? [] : altered.split(' ');
    untrack(() => {
      if (view.mode === 'print' && parts.some((part) => part !== view.lastPart)) view.mode = 'design';
    });
  });

  // Analyze shows a changed part before and after, a new material included.
  // What Compare does not show takes the window to the mode that does, once
  // too, when the change arrives.
  const lands = $derived(landing(coreState.pendingChange));
  const landsAt = $derived(lands === null ? '' : [lands.at, ...lands.parts].join(' '));
  $effect.pre(() => {
    void landsAt;
    untrack(() => {
      if (view.mode !== 'analyze' || lands === null) return;
      if (lands.at === 'assemble' && balancing()) return;
      if (lands.at === 'review') view.reviewing = true;
      else view.mode = lands.at;
    });
  });

  // The window starts with the sections of the project tree and the sizes of
  // the panels as the user left them, and the core keeps each change for the
  // next start.
  let keptPanel: string | null = null;
  const panelNow = (): PanelView => ({
    closed: TREE_SECTIONS.filter((section) => view.closed.has(section)),
    sizes: view.resized,
  });
  function takePanel(): void {
    for (const section of coreState.panel.closed) view.fold(section, true);
    for (const [panel, size] of Object.entries(coreState.panel.sizes)) view.resize(panel as PanelId, size);
    keptPanel = JSON.stringify(panelNow());
  }
  $effect(() => {
    const panel = panelNow();
    // Until the core has said how they were, a click is not kept.
    if (keptPanel === null || keptPanel === JSON.stringify(panel)) return;
    // A dragged edge has a new size in every frame, and the core writes a
    // file for each it hears of, so it hears of the last one.
    const timer = setTimeout(() => {
      keptPanel = JSON.stringify(panel);
      coreState.keepPanel(panel);
    }, KEEP_PANEL_MS);
    return () => clearTimeout(timer);
  });

  let info = $state<AppInfo | null>(null);

  onMount(() => {
    core
      .invoke('app_info')
      .then((answer) => (info = answer))
      .catch((err: unknown) => console.error('app_info failed:', err));
    const listening = coreState.start();
    void listening.then(takePanel);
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
    const inTextField = isTextField(event.target);
    if (runShortcut(event, { inTextField }, actions, view, coreState.picking) || marksThePage(event, inTextField)) {
      event.preventDefault();
    }
  }

  // The installed app has no reload by a key (tauri.conf.json), and none by
  // the browser's menu either: it would drop a message half written and show
  // the hidden parts again. A debug build keeps both for who works on the app.
  const debug = import.meta.env.DEV || import.meta.env.TAURI_ENV_DEBUG === 'true';
  function oncontextmenu(event: MouseEvent): void {
    if (!debug && offersReload(event.target, document.getSelection())) event.preventDefault();
  }

  // When an AI turn shows a preview, the assistant panel comes to the front
  // (spec section 7, F-205), with the Accept and Reject the preview needs. A
  // fix's preview has its own card over the model (F-214). Whatever else the
  // assistant waits for, such as an answer, takes the place of the fit
  // report in Print prep, of the inspector in Assemble mode and of the
  // results in Analyze mode. A user who is writing keeps what is there: the
  // assistant's tab says that it waits.
  const waitsFor = $derived(coreState.chat.waiting === 'review' && coreState.pendingChange === null ? null : coreState.chat.waiting);
  $effect(() => {
    const now = waitsFor;
    untrack(() => {
      if (now === null || (chatBehind && isTextField(document.activeElement))) return;
      if (now === 'review' || now === 'run') view.showAssistant();
      else view.frontAssistant();
    });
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

<svelte:window {onkeydown} {oncontextmenu} />

{#snippet sideTabs()}
  {#if tabbed}
    <div class="tabs" role="tablist" aria-label={t(tabbed.label)}>
      {#each tabbed.tabs as id (id)}<ActionButton {id} variant="text" role="tab" />{/each}
    </div>
  {/if}
{/snippet}

<div class="app" data-theme={view.theme}>
  <Header />
  <div class="body" class:starting class:planning class:beside={view.planChat}>
    {#if starting}<StartPage />{/if}
    {#if planning}<ProjectPlanPage />{/if}
    <SidePanel
      panel="project"
      side="left"
      state={view.panels.project}
      title="panel.project"
      minimizedLabel="panel.project.minimized"
      icon="cube"
      foot={printing ? cardHeight + 16 : 0}
    >
      <!-- One for both modes: what the user began in it stays when the mode changes. -->
      {#if view.mode === 'design' || view.mode === 'assemble'}<StartingLayout />{/if}
      {#if view.mode === 'assemble'}<AssemblePanel />{/if}
      {#if view.mode === 'analyze'}<AnalyzePanel />{/if}
      <div class:prep={printing}>
        {#if printing}<PrintPanel />{/if}
        <ProjectTree prints={!printing && printsIn === 'tree'} />
        {#if printing}<div class="card" bind:clientHeight={cardHeight}><PrinterCard /></div>{/if}
      </div>
    </SidePanel>
    <main class="centre">
      {#if coreState.firstRun.open && !coreState.recovery}<FirstRun />{/if}
      <Viewport theme={view.theme} />
      <div class="below" bind:clientHeight={belowHeight}><ChecksPanel state={view.panels.checks} tab={view.shownTab} /></div>
      <!-- Over the model, between the side panels, so it never covers the
           assistant's message box or the project tree. -->
      {#if (coreState.failure || coreState.lastRun) && view.dialog !== 'recovery' && !starting}
        <div class="notice" class:beside={menu.bar !== null}>
          {#if coreState.failure}<Notice failure={coreState.failure} />{/if}
          {#if coreState.lastRun}<LastRunNotice run={coreState.lastRun} />{/if}
        </div>
      {/if}
      {#if coreState.compared}
        <div class="fixes version" style:--below={`${belowHeight}px`}><CompareCard version={coreState.compared} /></div>
      {:else if coreState.fixes}
        <div class="fixes"><FixCard view={coreState.fixes} /></div>
      {:else if coreState.optimize?.previewing && !view.showsOptimize}
        <div class="fixes"><OptimizeWaits part={coreState.optimize.part} /></div>
      {:else if tooBig}
        <div class="fixes asks"><SplitCard part={tooBig.part} done={tooBig.done} /></div>
      {/if}
    </main>
    <SidePanel
      panel="assistant"
      side="right"
      state={planning && view.planChat ? 'open' : view.panels.assistant}
      title="panel.assistant"
      minimizedLabel="panel.assistant.minimized"
      icon="chat"
      flush
      tabs={tabbed ? sideTabs : undefined}
    >
      {#snippet extra()}{#if coreState.project && !chatBehind}<SessionCost /><ChatMenu />{/if}{/snippet}
      <!-- The conversation stays while another tab shows, with what the user typed. -->
      <div class="chat" hidden={chatBehind}><AssistantPanel /></div>
      {#if view.showsFit && printsIn === 'side'}<div class="fit" role="tabpanel"><PartPrints /></div>{/if}
      {#if view.showsOptimize && coreState.project}<div class="fit" role="tabpanel"><OptimizePanel /></div>{/if}
      {#if inspecting}<div class="fit" role="tabpanel"><Inspector /></div>{/if}
      {#if resulting}<div class="fit" role="tabpanel"><AnalyzeResults /></div>{/if}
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
  {:else if view.dialog === 'library'}
    <ComponentLibrary />
  {:else if view.dialog === 'ready'}
    <ReadyGallery />
  {:else if view.dialog === 'tool' && menu.form}
    <ToolForm form={menu.form} />
  {:else if view.dialog === 'joint' && menu.joint?.a && menu.joint.b}
    <JointPicker pieces={{ a: menu.joint.a, b: menu.joint.b }} />
  {:else if view.dialog === 'cutJoint' && menu.cutJoint}
    <JointPicker at={menu.cutJoint} />
  {:else if view.dialog === 'testPiece' && view.tryFirst}
    <TestPiece {...view.tryFirst} />
  {:else if view.dialog === 'print' && view.printing}
    <PrintDialog of={view.printing} />
  {:else if view.dialog === 'newProject'}
    <NewProject />
  {:else if view.dialog === 'confirm' && menu.question}
    <ConfirmDialog question={menu.question} />
  {/if}
  {#if view.problem}<ProblemDialog />{/if}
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
    position: relative;
  }
  /* What is under a start page is out of sight and out of reach, but keeps
     its size, so the view does too. A message still shows. */
  .body.starting,
  .body.planning {
    visibility: hidden;
  }
  .body.planning.beside > :global(aside.right) {
    visibility: visible;
  }
  /* The printer's card stands at the panel's foot, also while the lists scroll. */
  .prep {
    min-height: 100%;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .card {
    position: sticky;
    bottom: -4px;
    margin-top: auto;
    background: var(--well);
  }
  .chat {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .chat[hidden] {
    display: none;
  }
  .fit {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 14px;
  }
  /* As the bottom panel's tabs. */
  .tabs {
    display: flex;
    flex: none;
    gap: 2px;
    margin-left: -8px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .tabs :global(.tb) {
    padding: 4px 10px;
    white-space: nowrap;
    font-weight: 500;
    color: var(--muted);
  }
  .tabs :global(.tb[aria-selected='true']) {
    background: var(--raised);
    box-shadow: var(--elev-1);
    color: var(--text);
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
    visibility: visible;
    position: absolute;
    top: 56px;
    left: 50%;
    transform: translateX(-50%);
    width: min(420px, calc(100% - 32px));
    display: flex;
    flex-direction: column;
    gap: 8px;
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
  /* The card covers FIX_CARD_PX of the view. */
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
  /* It may stand there while the user goes on, so it leaves the tool bar free. */
  .fixes.asks {
    top: 72px;
    max-height: calc(100% - 84px);
  }
  /* It leaves the list of the versions free, so that another one can be compared. */
  .fixes.version {
    max-height: max(min(300px, calc(100% - 64px)), calc(100% - 64px - var(--below)));
  }
  .below {
    flex: none;
  }
</style>
