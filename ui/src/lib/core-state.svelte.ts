// The core's state as the window shows it (docs/architecture.md, "State in
// the UI"). One rune per slice, fed only by the core's `state:patch` events
// and snapshots. The UI never edits these itself (AD-01, F-107): a command
// goes to the core, and the change comes back as a patch. A patch brings a
// whole slice, so the slices are raw state: no part of one changes in place.
import type {
  Applied,
  BenchmarkOffer,
  BenchmarkView,
  SetOffer,
  BuildPlatesView,
  Analysis,
  BuildPictures,
  CapabilityName,
  ChangeCommand,
  ChatMessage,
  CheckName,
  ChatsView,
  AssemblyOrderView,
  OnTheWayView,
  CollisionsView,
  ChatView,
  ClientsLines,
  ClientsView,
  ClientsWay,
  Commands,
  CostsView,
  Core,
  CouponReport,
  EditCall,
  EditDraft,
  Edited,
  EditResult,
  ExportSize,
  ElementView,
  InterfaceView,
  Asked,
  JointsMoved,
  LiftTravel,
  JointView,
  ExportKind,
  Failure,
  FeatureView,
  FirstRunView,
  FitTableView,
  FitsView,
  Bought,
  FixesView,
  OptimizeView,
  History,
  ImportsView,
  ParameterView,
  PartChecks,
  PartMesh,
  PrivacyView,
  KeysView,
  LayoutStart,
  OfferedLayouts,
  LayoutView,
  LastRunView,
  Limits,
  ComponentDraft,
  ComponentFileCommand,
  ComponentSwaps,
  ComponentFilesView,
  ComponentsView,
  DecisionView,
  MaterialsView,
  MaterialValues,
  MenuTool,
  ModelProvider,
  ModelSize,
  ModelsView,
  PartView,
  Patch,
  PickedFile,
  TakenPhoto,
  Piece,
  OnPlate,
  PanelView,
  PlaceView,
  SteeringView,
  VehicleView,
  BalanceView,
  PlanInput,
  RunLimits,
  ChosenStage,
  WorkMode,
  PlanTried,
  PreviewView,
  Price,
  ProjectPlan,
  ProjectPlanView,
  PrintersView,
  SelectTarget,
  TargetChoices,
  Selected,
  ShoppingList,
  ProjectInfo,
  RebuildView,
  RecentView,
  RecoveryView,
  ReportView,
  SavedCoupon,
  SavedReport,
  Slicer,
  SlicerApp,
  SlicerInUse,
  SlicingView,
  SplitMode,
  SplittingView,
  SlicerView,
  Slices,
  TargetChangeView,
  TestPieceChoice,
  TestPieceView,
  TextLanguage,
  TreeSection,
  VersionsView,
  VersionView,
  WindowInfo,
  PrintDialogView,
  PrintOf,
} from './core';
import { ASSEMBLY } from './assembly';
import { NO_ORDER } from './assembly-order';
import { NO_BALANCE } from './balance';
import { NO_COLLISIONS } from './collisions';
import { NO_WAYS } from './on-the-way';
import { locale, type MessageKey } from './i18n/index.svelte';
import { learnNames } from './names.svelte';
import { Coalescer } from './edit/coalesce';
import { decisionsOf, sameList, type DecisionsChange } from './decisions';
import { plateKey } from './plates';
import { planOf, samePlan, tidy, type PlanChange } from './project-plan';
import { itemPrice, notedOf, SHOPPING_LIST, type Noted, type SheetFormat } from './prices';
import { PRINT_JOB } from './print-dialog';
import { TEST_PIECE } from './test-piece';
import { Timeline } from './timeline.svelte';

/** How often a resync asks again while patches keep overtaking it. */
const RESYNC_TRIES = 3;

/**
 * How long a command waits for its own patch before it asks for a
 * snapshot. Tauri does not promise that an event arrives before the
 * answer of the command that caused it.
 */
const PATCH_WAIT_MS = 250;

/**
 * What the user tells the assistant that starts no turn, so the selection does
 * not go with it. Each may wait for a tool call or a rebuild.
 */
const DECISIONS = new Set<string>(['chat_confirm', 'chat_accept', 'chat_reject', 'chat_run_accept']);

/** Every part in its place: no joint is moved. */
const IN_PLACE: JointsMoved = { positions: {}, poses: {} };

function isFailure(value: unknown): value is Failure {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as Failure).code === 'string' &&
    typeof (value as Failure).detail === 'string'
  );
}

export class CoreState {
  /** The revision of the window's view that the slices below show. */
  revision = $state(0);
  project = $state.raw<ProjectInfo | null>(null);
  parts = $state.raw<PartView[]>([]);
  parameters = $state.raw<ParameterView[]>([]);
  /** The bought parts of the whole project, each kind once (F-401, F-407): the core's bought slice. */
  bought = $state.raw<Bought[]>([]);
  /** The project's named planes, axes, points and spaces (F-117): the core's skeleton slice. */
  skeleton = $state.raw<ElementView[]>([]);
  /** What parts share where they meet (F-118): the core's interfaces slice. */
  interfaces = $state.raw<InterfaceView[]>([]);
  /** Where the parts stand in the project (F-111): the core's places slice. */
  places = $state.raw<PlaceView[]>([]);
  /** What turns, slides or swings between them (F-111): the core's joints slice. */
  joints = $state.raw<JointView[]>([]);
  /** The car's steerings (F-412): the core's steering slice. */
  steering = $state.raw<SteeringView[]>([]);
  /** Where the joints and the parts are while the user looks at a joint in another position: the core's answer to {@link moveJoints}. */
  jointsMoved = $state.raw<JointsMoved>(IN_PLACE);
  /** What the core was asked for when it gave {@link jointsMoved}: a fast drag is a few positions ahead of it. */
  jointsAsked: Asked[] = [];
  /** Which placed parts run into each other (F-112): the core's collisions slice. */
  collisions = $state.raw<CollisionsView>(NO_COLLISIONS);
  /** Whether the placed parts can be put together (F-112): the core's assembly_order slice. */
  assemblyOrder = $state.raw<AssemblyOrderView>(NO_ORDER);
  /** The vehicle's measures beside their limits (F-411): the core's vehicle slice. */
  vehicle = $state.raw<VehicleView>({ measures: [], left_out: [] });
  /** What the whole car weighs, where that sits, and its cables (F-406): the core's balance slice. */
  balance = $state.raw<BalanceView>(NO_BALANCE);
  /** What the parts run into while the joints move (F-113): the core's on_the_way slice. */
  onTheWay = $state.raw<OnTheWayView>(NO_WAYS);
  /** How each part lies on the plate it is made for (F-506, F-801): the core's plates slice. */
  plates = $state.raw<OnPlate[]>([]);
  /** Several parts on one plate (F-511): the core's build_plates slice. */
  buildPlates = $state.raw<BuildPlatesView>({ plates: [], parts: [], to_arrange: [] });
  /** The parts' sizes and masses, and what they are together (F-600): the core's analysis slice. */
  analysis = $state.raw<Analysis>({ parts: [], mass_g: null, mass_accuracy_pct: null, pieces: 0, centre_of_mass_mm: null, centre_mass_g: null, placed: false, adrift: [] });
  /** What to print and what to buy (F-706, F-409): the core's shopping slice. */
  shopping = $state.raw<ShoppingList>({ printed: [], filament: [], time_s: null, untimed: 0, bought: [], passing: [], currency: 'EUR', total: 0, unpriced: [] });
  /** The project plan, with where each entry stands and what comes next (F-901): the core's plan slice. */
  plan = $state.raw<ProjectPlanView>({ items: [], questions: [], next: [], unplanned: [] });
  /** What the user decided for the whole project (F-212): the core's decisions slice. */
  decisions = $state.raw<DecisionView[]>([]);
  /** The files the user brought in, the blueprints and the project's scale (F-700, F-709, F-103): the core's imports slice. */
  imports = $state.raw<ImportsView>({ one_to: 1, followed: false, files: [], blueprints: [], traces: [] });
  /** The layout the project started from, with its slots and rules (F-413): the core's layout slice. */
  layout = $state.raw<LayoutView | null>(null);
  history = $state.raw<History>({ undo: [], redo: [], stamp: 0, reading: false });
  /** Every change, print and export of the project, in all its sessions (F-213). The History tab brings it up to date. */
  readonly timeline = new Timeline((since) => this.core.invoke('history_read', { since }));
  /** The kept versions and the variants (F-114): the core's versions slice. */
  versions = $state.raw<VersionsView>({ variants: [], versions: [], comparing: null });
  recovery = $state.raw<RecoveryView | null>(null);
  /** What the viewport draws: each part's meshes, or why it has none (F-109). */
  meshes = $state.raw<PartMesh[]>([]);
  /**
   * The faces, edges and parts the user selected, as the core named them
   * (F-110): the core's selection slice. Not the picked feature above,
   * which only says what the properties panel shows.
   */
  selectedRefs = $state.raw<Selected[]>([]);
  /** Another object each time something is picked, also when it is selected already and the core has nothing new to say. */
  pickedLast = $state.raw<object>({});
  /** The assistant panel's conversation (F-200): the core's chat slice. */
  chat = $state.raw<ChatView>({
    model: null,
    program: null,
    messages: [],
    draft: [],
    turn: null,
    questions: null,
    plans: [],
    proposals: [],
    offers: [],
    runs: [],
    mode: 'auto',
    can_run: true,
    waiting: null,
    confirming: null,
    // Until the first snapshot brings the core's.
    limits: { tool_calls: 50, minutes: 15, tokens: 1_000_000, cost_usd: 2 },
    looks: true,
    priced: false,
    spent: { tokens: 0, cost_usd: null },
    session: { tokens: 0, cost_usd: 0, unpriced_tokens: 0 },
    nearing: [],
    abilities: { images: true, tools: true, thinking: false },
  });
  /** The project's conversations (D-11): the core's chats slice. */
  chats = $state.raw<ChatsView>({ items: [], current: null, save_error: null, foreign: false });
  /** Local-only mode and the connection log (F-304, NF-17): the core's privacy slice. */
  privacy = $state.raw<PrivacyView>({ local_only: false, connections: [], dropped: 0, settings_error: null });
  /** The programs from outside that may work in the app (F-310): the core's clients slice. */
  clients = $state.raw<ClientsView>({ on: false, state: 'off', error: null, address: null, unkept: null, connected: [] });
  /** What the assistant's replies cost, the budgets and the prices (F-305): the core's costs slice. */
  costs = $state.raw<CostsView>({
    month: null,
    providers: [],
    project: { tokens: 0, cost_usd: 0, unpriced_tokens: 0 },
    error: null,
  });
  /** What a test of each model takes, the one under way, and what the others gave (F-312): the core's benchmark slice. */
  benchmark = $state.raw<BenchmarkView>({ offers: [], running: null, runs: [], error: null });
  /** Which providers have an API key in the OS keychain (F-306): the core's keys slice. */
  keys = $state.raw<KeysView>({ providers: [], error: null });
  /** Each part's print checks against its target (F-504, F-802): the core's checks slice. */
  checks = $state.raw<PartChecks[]>([]);
  /** What the last change of target did, until the user closes the list (F-805): the core's target_change slice. */
  targetChange = $state.raw<TargetChangeView | null>(null);
  /** The built-in materials, the user's edits and added materials (F-502): the core's materials slice. */
  materials = $state.raw<MaterialsView>({ materials: [], editable: false, error: null });
  /** The built-in and imported printers, and the one new projects start with (F-500): the core's printers slice. */
  printers = $state.raw<PrintersView>({ printers: [], default: '', editable: false, error: null });
  /** The adapter the assistant uses and what each one reaches (F-300, F-313): the core's models slice. */
  models = $state.raw<ModelsView>({
    provider: null,
    anthropic: { model: '', capabilities: null },
    claude_code: { model: '', capabilities: null, looked: false, found: false, version: null, signed_in: null, error: null },
    openai_compatible: { base_url: '', model: '', capabilities: null, local: false, found: [] },
    claude_models: [],
    error: null,
  });
  /**
   * The change that waits for the user's Accept or Reject: what it alters,
   * and the ghost the viewport draws of it (F-205). The core's preview slice.
   */
  pendingChange = $state.raw<PreviewView | null>(null);
  /** How long the last rebuild took: the core's rebuild slice. */
  rebuild = $state.raw<RebuildView | null>(null);
  /** The last failure, or the finding the user wants fixed, and the fixes the core found for it (F-214, F-505): the core's fixes slice. */
  fixes = $state.raw<FixesView | null>(null);
  /** A fix is under preview: it holds the staged workspace, so no turn and no edit starts until the user applies it or goes back. */
  get fixPreviewed(): boolean {
    return this.fixes !== null && this.fixes.previewing !== null;
  }
  /** The best way to print a part with every change it needs, while the user looks at it (F-505, F-506): the core's optimize slice. */
  optimize = $state<OptimizeView | null>(null);
  /** The kept version that is held against the project (F-114). It holds the staged workspace as a fix does. */
  get compared(): VersionView | null {
    const at = this.versions.comparing?.id;
    return this.versions.versions.find((version) => version.id === at) ?? null;
  }
  /** What the user looks at in the view before the assistant can go on: a fix, an optimization, or a kept version. */
  get previewed(): 'fix' | 'optimize' | 'version' | null {
    if (this.versions.comparing !== null) return 'version';
    if (this.optimize?.previewing) return 'optimize';
    return this.fixPreviewed ? 'fix' : null;
  }
  /** What to do first while a change waits as a preview, which holds every other edit; `null` when none does. */
  get waits(): MessageKey | null {
    if (this.versions.comparing !== null) return 'versions.waiting';
    if (this.optimize?.previewing) return 'failure.optimize_waiting';
    return this.pendingChange !== null || this.fixPreviewed ? 'design.waiting' : null;
  }
  /** The component library (F-400, F-402): the core's components slice. */
  components = $state.raw<ComponentsView>({ components: [], editable: false, error: null });
  /** The maker's files of the component that is being added (F-403): the core's component_files slice. */
  componentFiles = $state.raw<ComponentFilesView>({ open: false, over: false, step_file: null, datasheet: null, refused: null, fields: [], loose: [] });
  /** Each printer and material's fit table, and the calibration coupon (F-501): the core's fits slice. */
  fits = $state.raw<FitsView>({ printers: [], materials: [], tables: [], coupon: { steps_mm: [], peg_mm: 0 }, error: null, library_error: null });
  /** The first-run guide (spec section 7, "First run"): the core's first_run slice. */
  firstRun = $state.raw<FirstRunView>({ open: false, printer_picked: false, printable_s: null });
  /** The slicer that opens the user's parts, and what else could (F-509): the core's slicer slice. */
  slicer = $state.raw<SlicerInUse>({ looked: false, found: [], chosen: null, in_use: null, connect: false, support_angle_deg: null });
  /** The print dialog, or `null` while it is closed (F-807): the core's print slice. */
  print = $state.raw<PrintDialogView | null>(null);
  /** What the parts take to print, as the slicer works it out, and what filament costs (F-510): the core's slicing slice. */
  slicing = $state.raw<SlicingView>({ on: true, currency: 'EUR', prices: {}, parts: [], plates: [], test_piece: null });
  /** What the app does with a part that is too big for its printer, and the one it would split now (F-804): the core's splitting slice. */
  splitting = $state.raw<SplittingView>({ mode: 'ask', offer: null });
  /** How the run before this one ended, when it did not end as it should (F-121): the core's last_run slice. */
  lastRun = $state.raw<LastRunView | null>(null);
  /** The projects opened last (ACW-96): the core's recent slice. */
  recent = $state.raw<RecentView>({ items: [], error: null });
  /** How the user left the panels, for the window's start: the core's panel slice. */
  panel = $state.raw<PanelView>({ closed: [], sizes: {} });
  /** The recent project that opens now: its drive may take some seconds to answer. */
  openingRecent = $state<string | null>(null);
  /** What the open project and its parts can be made for (F-800): the core's targets slice. */
  targets = $state.raw<TargetChoices>({ printers: [], materials: [] });
  /**
   * The pieces of the reply under way that came after the chat slice, as
   * `agent:stream` events (F-309). A piece that skips one stops it: the
   * reply then shows in full when it ends. `thinking` says the model reasons
   * now: a thinking piece starts it, and text ends it (F-302). `tools` are
   * those the reply called, while they run.
   */
  streamed = $state<{ turn: number; seq: number; text: string; gap: boolean; thinking: boolean; tools?: string[] } | null>(null);
  /** Commands sent and not answered yet. */
  pending = $state(0);
  /**
   * Set from the user's Stop until the core has answered it, so the window
   * says at once that the turn stops, also while the core ends a tool call
   * first (F-309, NF-05).
   */
  stopping = $state(false);
  /**
   * What the user last told the assistant, while the core has not taken it
   * yet, such as a message or an Accept: `queued` behind a command sent
   * before it, or `sent` to a core that is still busy. `turnWait` words what
   * it waits for (NF-05).
   */
  telling = $state<'queued' | 'sent' | null>(null);
  /** The last command that failed, until the next one works or the user dismisses it. */
  failure = $state<Failure | null>(null);
  /** Whether a component of the library is being saved or removed. The library can close and open again meanwhile. */
  changingComponent = $state(false);
  /** The settings file did not keep whether the assistant looks at pictures (F-206). */
  looksNotKept = $state(false);
  /**
   * The feature the user picked in the project tree. It is not model state:
   * it names a feature, and names nothing once the core no longer shows it.
   */
  selected = $state<{ part: string; feature: string } | null>(null);
  /** What the user picked last: a feature in the project tree, or something in the view. */
  latest = $state<'feature' | 'selection'>('selection');
  /** The selection the user made last, while the core has not answered it; else `null`. */
  picking: Promise<boolean> | null = null;
  /**
   * The core's answer to the last hand edit, with the call it answers, so
   * the panel that made it can show what changed or why it was refused.
   * It holds until the model or the project changes.
   */
  answer = $state<{ tool: string; input: unknown; result: EditResult } | null>(null);
  /**
   * The tools the right-click menu may offer (F-120), asked for once: a
   * tool's version never changes while the app runs. Empty until the core
   * has answered.
   */
  tools = $state.raw<MenuTool[]>([]);

  /** What is being exported: a part, a build plate by its {@link plateKey}, {@link TEST_PIECE}, {@link PRINT_JOB}, {@link SHOPPING_LIST} or {@link ASSEMBLY}, if any (F-702). */
  exporting = $state<string | null>(null);
  /** The core's answer to the last export, for the row of what was exported. It holds until the model or the project changes. */
  exported = $state<{ part: string; result: EditResult } | null>(null);

  private readonly core: Core;
  /** The newest revision any patch or command has named. */
  private seen = 0;
  private syncing: Promise<void> | null = null;
  /** Commands go to the core one after another (see {@link run}). */
  private queue: Promise<unknown> = Promise.resolve();
  /** What the next click waits for, beside the queue (see {@link pick}). */
  private picks: Promise<unknown> = Promise.resolve();
  /** How often the user told the assistant something: `telling` is about the last time. */
  private told = 0;
  /** What the window asked the core to keep of the panels, one after another. */
  private keeping: Promise<unknown> = Promise.resolve();
  /** The commands that open and close the form that takes a component's files, one after another. */
  private filing: Promise<unknown> = Promise.resolve();
  /** Commands waiting for the patch of their change. */
  private waiting: { revision: number; arrived: () => void }[] = [];

  constructor(core: Core) {
    this.core = core;
  }

  /** Listens for patches, then asks for the state as it is now. Resolves to a function that stops listening. */
  async start(): Promise<() => void> {
    const stop = await this.core.listen('state:patch', (patch) => this.apply(patch));
    const stopPieces = await this.core.listen('agent:stream', (piece) => this.piece(piece));
    await this.resync();
    return () => {
      stop();
      stopPieces();
    };
  }

  /** Asks the core which tools the right-click menu may offer (F-120). Without an answer the menu offers no tool. */
  async loadTools(): Promise<void> {
    try {
      this.tools = await this.core.invoke('tools_list');
    } catch (err) {
      console.error('tools_list failed:', err);
    }
  }

  /** Adds a piece of the reply under way, in order (F-309). */
  piece(piece: Piece): void {
    const held = this.streamed;
    if (!held || piece.turn !== held.turn) {
      // A new reply starts with its first piece; a window that started
      // late waits for the reply's end.
      this.streamed =
        piece.seq === 0
          ? { turn: piece.turn, seq: 1, text: piece.text, gap: false, thinking: piece.thinking, ...(piece.tools && { tools: piece.tools }) }
          : { turn: piece.turn, seq: 0, text: '', gap: true, thinking: piece.thinking, ...(piece.tools && { tools: piece.tools }) };
      return;
    }
    // A piece held already changes nothing; one that skips a piece stops
    // the reply's text until it ends, but still says whether it thinks.
    if (piece.seq < held.seq) return;
    if (piece.thinking || piece.text !== '' || piece.tools) held.thinking = piece.thinking;
    if (piece.tools) held.tools = piece.tools;
    if (held.gap) return;
    if (piece.seq > held.seq) {
      held.gap = true;
      return;
    }
    held.text += piece.text;
    held.seq += 1;
  }

  /** Whether the reply `message` streams and its model reasons now, with no text since (F-302). */
  thinkingOf(message: ChatMessage): boolean {
    const held = this.streamed;
    return message.state === 'streaming' && held?.turn === message.id && held.thinking;
  }

  /** The tools the reply `message` called, while they run (F-202): a split of a large part takes a minute. */
  runningOf(message: ChatMessage): string[] {
    const held = this.streamed;
    return message.state === 'streaming' && held?.turn === message.id ? (held.tools ?? []) : [];
  }

  /** A message's text as the window shows it: a reply under way with the pieces that came since. */
  textOf(message: ChatMessage): string {
    const held = this.streamed;
    if (message.state !== 'streaming' || held?.turn !== message.id || held.gap) {
      return message.text;
    }
    return message.text + held.text;
  }

  /**
   * Applies a patch that follows the revision held. An older one is
   * dropped; one that skips a revision asks the core for a snapshot.
   */
  apply(patch: Patch): void {
    this.seen = Math.max(this.seen, patch.revision);
    if (patch.revision <= this.revision) {
      return;
    }
    if (patch.base !== this.revision) {
      void this.resync();
      return;
    }
    this.take(patch.revision, patch.set);
  }

  /** Asks the core for everything it shows, until no newer patch has been seen. */
  resync(): Promise<void> {
    this.syncing ??= (async () => {
      try {
        for (let tries = 0; tries < RESYNC_TRIES; tries += 1) {
          const snapshot = await this.core.invoke('project_snapshot');
          if (snapshot.revision > this.revision) {
            this.take(snapshot.revision, snapshot.slices);
          }
          if (this.seen <= this.revision) {
            break;
          }
        }
      } catch (err) {
        this.failed(err);
      } finally {
        this.syncing = null;
      }
    })();
    return this.syncing;
  }

  private take(revision: number, set: Partial<Slices>): void {
    if (set.project !== undefined) {
      const before = this.project;
      // A pick names a feature of the project it was made in.
      if (set.project?.folder !== before?.folder) {
        this.selected = null;
      }
      // An answer is about the model it was given on. The patch of the edit
      // that gave it arrives before it is kept (see `edit`).
      if (set.project?.folder !== before?.folder || set.project?.revision !== before?.revision) {
        this.answer = null;
        this.exported = null;
      }
      this.project = set.project;
    }
    if (set.parts !== undefined) this.parts = set.parts;
    if (set.parameters !== undefined) this.parameters = set.parameters;
    if (set.bought !== undefined) this.bought = set.bought;
    if (set.skeleton !== undefined) this.skeleton = set.skeleton;
    if (set.interfaces !== undefined) this.interfaces = set.interfaces;
    if (set.places !== undefined) this.places = set.places;
    if (set.joints !== undefined) this.joints = set.joints;
    if (set.steering !== undefined) this.steering = set.steering;
    if (set.layout !== undefined) this.layout = set.layout;
    if (set.collisions !== undefined) this.collisions = set.collisions;
    if (set.assembly_order !== undefined) this.assemblyOrder = set.assembly_order;
    if (set.vehicle !== undefined) this.vehicle = set.vehicle;
    if (set.balance !== undefined) this.balance = set.balance;
    if (set.on_the_way !== undefined) this.onTheWay = set.on_the_way;
    if (set.plates !== undefined) this.plates = set.plates;
    if (set.build_plates !== undefined) this.buildPlates = set.build_plates;
    if (set.analysis !== undefined) this.analysis = set.analysis;
    if (set.shopping !== undefined) this.shopping = set.shopping;
    if (set.plan !== undefined) this.plan = set.plan;
    if (set.decisions !== undefined) this.decisions = set.decisions;
    if (set.imports !== undefined) this.imports = set.imports;
    if (set.history !== undefined) this.history = set.history;
    if (set.versions !== undefined) this.versions = set.versions;
    if (set.recovery !== undefined) this.recovery = set.recovery;
    if (set.meshes !== undefined) this.meshes = set.meshes;
    if (set.selection !== undefined) this.selectedRefs = set.selection;
    if (set.chat !== undefined) {
      this.chat = set.chat;
      // The core has taken what the user said: its answer follows the patch.
      if (this.telling === 'sent') this.telling = null;
    }
    if (set.selection !== undefined) this.takeSelection(set.selection);
    if (set.chat !== undefined) this.chat = set.chat;
    if (set.chats !== undefined) this.chats = set.chats;
    if (set.privacy !== undefined) this.privacy = set.privacy;
    if (set.clients !== undefined) this.clients = set.clients;
    if (set.keys !== undefined) this.keys = set.keys;
    if (set.materials !== undefined) this.materials = set.materials;
    if (set.components !== undefined) this.components = set.components;
    if (set.component_files !== undefined) this.componentFiles = set.component_files;
    if (set.printers !== undefined) this.printers = set.printers;
    if (set.models !== undefined) this.models = set.models;
    if (set.preview !== undefined) this.pendingChange = set.preview;
    if (set.parts !== undefined || set.preview !== undefined) learnNames(this.parts, this.pendingChange);
    if (set.fixes !== undefined) this.fixes = set.fixes;
    if (set.optimize !== undefined) this.optimize = set.optimize;
    if (set.fits !== undefined) this.fits = set.fits;
    if (set.costs !== undefined) this.costs = set.costs;
    if (set.benchmark !== undefined) this.benchmark = set.benchmark;
    if (set.targets !== undefined) this.targets = set.targets;
    if (set.checks !== undefined) this.checks = set.checks;
    if (set.rebuild !== undefined) this.rebuild = set.rebuild;
    if (set.target_change !== undefined) this.targetChange = set.target_change;
    if (set.first_run !== undefined) this.firstRun = set.first_run;
    if (set.slicer !== undefined) this.slicer = set.slicer;
    if (set.slicing !== undefined) this.slicing = set.slicing;
    if (set.print !== undefined) this.print = set.print;
    if (set.splitting !== undefined) this.splitting = set.splitting;
    if (set.last_run !== undefined) this.lastRun = set.last_run;
    if (set.recent !== undefined) this.recent = set.recent;
    if (set.panel !== undefined) this.panel = set.panel;
    this.revision = revision;
    const still = [];
    for (const waiter of this.waiting) {
      if (waiter.revision <= revision) {
        waiter.arrived();
      } else {
        still.push(waiter);
      }
    }
    this.waiting = still;
  }

  /** Resolves once the window holds `revision`, asking for a snapshot if its patch is late. */
  private async caughtUp(revision: number): Promise<void> {
    this.seen = Math.max(this.seen, revision);
    if (this.revision >= revision) {
      return;
    }
    const arrived = new Promise<boolean>((resolve) => this.waiting.push({ revision, arrived: () => resolve(true) }));
    const late = new Promise<boolean>((resolve) => setTimeout(() => resolve(false), PATCH_WAIT_MS));
    if (!(await Promise.race([arrived, late]))) {
      await this.resync();
    }
  }

  private failed(err: unknown): void {
    this.failure = isFailure(err) ? err : { code: 'unknown', detail: String(err) };
  }

  /**
   * Sends a command that changes the state. Commands go one after another,
   * and each waits for the patch of the one before, so its arguments (such
   * as `based_on`) are made from the state that command left. A failure
   * shows as `failure`. Resolves to whether it worked.
   */
  run<C extends ChangeCommand>(
    command: C,
    args?: Commands[C]['args'] | (() => Commands[C]['args']),
  ): Promise<boolean> {
    return this.change(command, args).then((answer) => answer !== null);
  }

  /** As {@link run}, and resolves to the core's answer, or `null` when the command failed. */
  change<C extends ChangeCommand>(
    command: C,
    args?: Commands[C]['args'] | (() => Commands[C]['args']),
  ): Promise<Commands[C]['result'] | null> {
    const sent = this.changeAfter(this.queue, command, args);
    this.queue = sent;
    return sent;
  }

  /** Sends a {@link change} once `before` is done. */
  private changeAfter<C extends ChangeCommand>(
    before: Promise<unknown>,
    command: C,
    args?: Commands[C]['args'] | (() => Commands[C]['args']),
  ): Promise<Commands[C]['result'] | null> {
    this.pending += 1;
    return before.then(async () => {
      try {
        const answer = await this.core.invoke(command, typeof args === 'function' ? args() : args);
        this.failure = null;
        await this.caughtUp(answer.revision);
        return answer;
      } catch (err) {
        this.failed(err);
        return null;
      } finally {
        this.pending -= 1;
      }
    });
  }

  /**
   * Asks for a folder with the system's picker, then opens the project
   * there. While the picker is open the user is busy, not the core, so it
   * does not count as pending.
   */
  async pickAndOpen(title: string): Promise<boolean> {
    const folder = await this.pickFolder(title);
    return folder === null ? false : this.run('project_open', { folder });
  }

  /** Asks for a folder, then makes a project there: from `layout` (F-413), or an empty one. */
  async pickAndCreate(title: string, layout: LayoutStart | null): Promise<boolean> {
    const folder = await this.pickFolder(title);
    return folder === null ? false : this.run('project_create', { folder, ...(layout && { layout }) });
  }

  /** The layouts a new project can start from, in `language` (F-413), or why the core cannot say. */
  offeredLayouts(language: TextLanguage): Promise<OfferedLayouts | Failure> {
    return this.answered(this.core.invoke('layouts_offered', { language }));
  }

  /** Lets the user pick a layout file of theirs, which the app keeps a copy of (F-413). Its id, `null` when they cancel, or why it cannot be used. */
  addLayout(title: string, filter: string): Promise<{ id: string } | Failure | null> {
    return this.answered(this.core.invoke('layout_add', { title, filter }).then((id) => (id === null ? null : { id })));
  }

  /** Removes the user's layout `file`: `null`, or why it is still there. */
  removeLayout(file: string): Promise<Failure | null> {
    return this.answered(this.core.invoke('layout_remove', { file }));
  }

  /** The folder the user picks in the system's picker, or `null`. */
  private async pickFolder(title: string): Promise<string | null> {
    try {
      return await this.core.invoke('project_pick_folder', { title });
    } catch (err) {
      this.failed(err);
      return null;
    }
  }

  /**
   * Opens the recent project in `folder` (ACW-96). It skips the queue: a
   * drive that does not answer takes some seconds to say so, and holds up
   * no other command meanwhile. Resolves to whether it opened.
   */
  async openRecent(folder: string): Promise<boolean> {
    if (this.openingRecent !== null) return false;
    this.openingRecent = folder;
    this.pending += 1;
    try {
      const applied = await this.core.invoke('recent_open', { folder });
      this.failure = null;
      await this.caughtUp(applied.revision);
      return true;
    } catch (err) {
      this.failed(err);
      return false;
    } finally {
      this.pending -= 1;
      this.openingRecent = null;
    }
  }

  /** Lets the user show where the recent project of `folder` is now, and opens it there. */
  async findRecent(folder: string, title: string): Promise<boolean> {
    const to = await this.pickFolder(title);
    return to === null ? false : this.run('recent_moved', { folder, to });
  }

  /** Takes a project off the list of recent ones; its folder stays. */
  removeRecent(folder: string): Promise<boolean> {
    return this.run('recent_remove', { folder });
  }

  /** Asks the core to look again whether the recent projects are where the list says. */
  lookForRecent(): void {
    this.core.invoke('recent_look').catch((err: unknown) => console.error('recent_look failed:', err));
  }

  /** The picture of a recent project, a PNG in base64, or `null`: without it the list still works. */
  async recentPicture(folder: string): Promise<string | null> {
    try {
      return await this.core.invoke('recent_picture', { folder });
    } catch (err) {
      console.error('recent_picture failed:', err);
      return null;
    }
  }

  /** Hands the core a picture of the open project's model. Nobody waits for it, so a failure stops nothing. */
  async keepPicture(folder: string, picture: string): Promise<void> {
    try {
      await this.core.invoke('project_picture', { folder, picture });
    } catch (err) {
      console.error('project_picture failed:', err);
    }
  }

  /**
   * Keeps which sections of the project tree are folded away and how large
   * the panels are, for the next start. No command waits for it, and a
   * failure stops nothing: the window shows them as the user left them all
   * the same.
   */
  keepPanel(panel: PanelView): void {
    this.keeping = this.keeping
      .then(() => this.core.invoke('panel_set', { ...panel }))
      .catch((err: unknown) => console.error('panel_set failed:', err));
  }

  /** Undo, based on the model revision the window shows when it is sent (F-205). */
  undo(): Promise<boolean> {
    return this.run('edit_undo', () => ({ based_on: this.project?.revision ?? 0 }));
  }

  redo(): Promise<boolean> {
    return this.run('edit_redo', () => ({ based_on: this.project?.revision ?? 0 }));
  }

  /** Goes back to before the step `entry` of the timeline: it and all after it are undone (F-205). */
  undoTo(entry: number): Promise<boolean> {
    return this.run('edit_undo', () => ({ based_on: this.project?.revision ?? 0, to: entry }));
  }

  /** Makes the undone step `entry` again, with those before it. */
  redoTo(entry: number): Promise<boolean> {
    return this.run('edit_redo', () => ({ based_on: this.project?.revision ?? 0, to: entry }));
  }

  dismissFailure(): void {
    this.failure = null;
  }

  /**
   * The bytes of a mesh the `meshes` slice names. A read, not a command:
   * it changes nothing and does not wait for other commands.
   */
  loadMesh(handle: string): Promise<ArrayBuffer> {
    return this.core.mesh(handle);
  }

  /** The image `file` of a blueprint (F-700) or of a failed print (F-907). */
  loadImage(file: string): Promise<Blob> {
    return this.core.image(file);
  }

  /**
   * The part in view: the one selected last, else the picked feature's, or
   * `null`. The viewport's "made for" line, the prints and the next step
   * are this part's (F-800, F-903, F-906).
   */
  get partInView(): PartView | null {
    const id = this.selectedRefs.at(-1)?.part ?? this.selection?.part;
    return this.parts.find((p) => p.id === id) ?? null;
  }

  /** The picked feature as the core shows it now, with its part's features, or `null`. */
  get selection(): { part: string; feature: FeatureView; index: number; features: FeatureView[] } | null {
    const picked = this.selected;
    const part = picked && this.parts.find((p) => p.id === picked.part);
    const index = part ? part.features.findIndex((f) => f.id === picked?.feature) : -1;
    const feature = part?.features[index];
    return part && feature ? { part: part.id, feature, index, features: part.features } : null;
  }

  select(part: string, feature: string): void {
    this.selected = { part, feature };
    this.latest = 'feature';
  }

  /**
   * What the core has selected now. The project tree shows the features of
   * one part, the one in view, so a feature picked in another part is let
   * go: nothing would show that an action still works on it.
   */
  private takeSelection(selection: Selected[]): void {
    this.selectedRefs = selection;
    const picked = this.selected?.part;
    if (picked !== undefined && selection.length > 0 && !selection.some((s) => s.part === picked)) this.selected = null;
  }

  /** Lets go of the picked feature: the properties panel shows none, and its part is no longer in view for it. */
  dropPick(): void {
    this.selected = null;
  }

  /**
   * A hand edit through the tool registry (F-107, F-902): one call, one undo
   * step, in the action log. It is sent like {@link run}, based on the model
   * revision the commands before it left, and waits for its patch. Resolves
   * to the tool's result, which carries a refusal as its error, or to `null`
   * when the command failed; that shows as `failure`. `confirmed` is the
   * user's click in the tool's own dialog, which a `confirm` tool needs
   * (F-209).
   */
  edit(tool: string, input: unknown, label: string, confirmed = false): Promise<EditResult | null> {
    return this.send(() =>
      this.editNow({ tool, input }, () =>
        this.core.invoke('edit_call', { tool, input, label, ...(confirmed ? { confirmed } : {}), based_on: this.project?.revision ?? 0 }),
      ),
    );
  }

  /** Sends a hand edit whose turn it is, takes its patch and keeps its answer as the one to `call`. */
  private async editNow(call: EditCall | undefined, sent: () => Promise<Edited>): Promise<EditResult | null> {
    try {
      const edited = await sent();
      this.failure = null;
      await this.caughtUp(edited.revision);
      this.answer = call ? { ...call, result: edited.result } : null;
      // The form that recorded the print has closed, so the window says it (F-114).
      const lost = edited.result.warnings.find(({ code }) => code === 'VERSION_NOT_KEPT');
      if (lost) this.failure = { code: 'print_not_kept', detail: lost.message ?? '' };
      return edited.result;
    } catch (err) {
      this.answer = null;
      this.failed(err);
      return null;
    }
  }

  /**
   * Changes the project plan by hand (F-901). `change` is made on the plan
   * as the edits before it left it, so two quick ones both count. One that
   * changes nothing is not sent, and resolves to `null`.
   */
  editPlan(change: PlanChange, label: string): Promise<EditResult | null> {
    return this.send(async () => {
      const before = planOf(this.plan);
      const input = tidy(change(before));
      if (samePlan(before, input)) return null;
      const tool = 'set_project_plan';
      return this.editNow({ tool, input }, () =>
        this.core.invoke('edit_call', { tool, input, label, based_on: this.project?.revision ?? 0 }),
      );
    });
  }

  /**
   * Changes what the project remembers by hand (F-212). `change` is made on
   * the list as the edits before it left it. One that changes nothing is not
   * sent, and resolves to `null`.
   */
  editDecisions(change: DecisionsChange, label: string): Promise<EditResult | null> {
    return this.send(async () => {
      const before = decisionsOf(this.decisions);
      const decisions = change(before);
      if (sameList(before, decisions)) return null;
      const tool = 'set_decisions';
      const input = { decisions };
      return this.editNow({ tool, input }, () =>
        this.core.invoke('edit_call', { tool, input, label, based_on: this.project?.revision ?? 0 }),
      );
    });
  }

  /**
   * Notes the price, the pack or the supplier of the thing `key` on the
   * shopping list (F-409): one undo step. `change` is made on what is noted
   * as the edits before it left it, so two quick ones both count. One that
   * changes nothing is not sent, and resolves to `null`.
   */
  notePrice(key: string, change: Partial<Noted>, label: string): Promise<EditResult | null> {
    return this.send(async () => {
      const row = this.shopping.bought.find((row) => row.key === key);
      if (!row) return null;
      const before = notedOf(row);
      const after = { ...before, ...change };
      if (after.price === before.price && after.pack === before.pack && after.supplier === before.supplier) return null;
      const input = { items: [itemPrice(key, after)] };
      return this.editNow({ tool: 'set_prices', input }, () =>
        this.core.invoke('edit_call', { tool: 'set_prices', input, label, based_on: this.project?.revision ?? 0 }),
      );
    });
  }

  /**
   * Keeps what the assistant offered to remember, as one undo step named
   * `label` (F-212). Answered as {@link edit}: a refused one leaves the card
   * as it was.
   */
  keepOffer(offer: number, label: string): Promise<EditResult | null> {
    return this.send(() =>
      this.editNow({ tool: 'chat_offer_keep', input: { offer } }, () =>
        this.core.invoke('chat_offer_keep', { offer, label, based_on: this.project?.revision ?? 0 }),
      ),
    );
  }

  /** Says no to what the assistant offered to remember. */
  declineOffer(offer: number): Promise<boolean> {
    return this.run('chat_offer_decline', { offer });
  }

  /** Says that a decision which came with the project is the user's own (NF-12). */
  confirmDecision(decision: string): Promise<boolean> {
    return this.run('decision_confirm', { decision });
  }

  /**
   * Accepts the project plan the reply `reply` proposed, as one undo step
   * named `label` (F-901). `plan` is the user's version; `null` takes it as
   * proposed. Answered as {@link edit}: a refused one leaves the card waiting.
   */
  acceptProposal(reply: number, plan: ProjectPlan | null, label: string): Promise<EditResult | null> {
    return this.send(() =>
      this.editNow({ tool: 'chat_proposal_accept', input: { reply } }, () =>
        this.core.invoke('chat_proposal_accept', { reply, plan, label, based_on: this.project?.revision ?? 0 }),
      ),
    );
  }

  /** Declines the project plan the reply `reply` proposed: nothing of it is kept. */
  declineProposal(reply: number): Promise<boolean> {
    return this.run('chat_proposal_decline', { reply });
  }

  /**
   * Corrects the fit table of `part`'s printer and material from what its
   * prints were reported to fit (F-904): the user's click, sent and answered
   * as {@link edit}. The core works the numbers out again (AD-04).
   */
  correctFitTable(part: string, label: string): Promise<EditResult | null> {
    return this.send(() =>
      this.editNow({ tool: 'fit_table_correct', input: { part } }, () =>
        this.core.invoke('fit_table_correct', { part, label, based_on: this.project?.revision ?? 0 }),
      ),
    );
  }

  /**
   * What {@link edit} would answer, committing nothing: a slider shows each
   * value of a drag this way (architecture, "Live edits"). It is sent in turn
   * with the commands. A failed preview resolves to `null` and shows nowhere:
   * the next value, or the commit, answers again.
   */
  preview(tool: string, input: unknown): Promise<EditResult | null> {
    return this.send(async () => {
      try {
        return await this.core.invoke('edit_preview', { tool, input, based_on: this.project?.revision ?? 0 });
      } catch {
        return null;
      }
    });
  }

  /**
   * Shows the parts where the joints put them once they are moved as `asked`,
   * or as they stand for an empty list (F-111). The core is asked for that
   * too: a loop of joints brings its parts together. It does not queue
   * behind the commands, as nothing changes, and a fast drag skips the
   * positions the core cannot keep up with. A failed look shows nowhere.
   */
  moveJoints(asked: Asked[]): void {
    this.looksAtJoints = this.joints.length > 0;
    if (this.looksAtJoints) {
      this.moving.push(asked);
    } else {
      this.moving.drop();
      this.jointsMoved = IN_PLACE;
    }
  }

  private looksAtJoints = false;
  private readonly moving = new Coalescer<Asked[]>(async (asked) => {
    const moved = await this.core.invoke('joint_positions', { asked });
    // Another project may be open meanwhile, without a joint.
    if (this.looksAtJoints) {
      this.jointsAsked = asked;
      this.jointsMoved = moved;
    }
  });

  /** How far down and up the part at `place` goes with the other joints as `asked` (F-111). `null` when it is on no loop, or the core cannot say. */
  async liftTravel(place: string, asked: Asked[]): Promise<LiftTravel | null> {
    try {
      return await this.core.invoke('lift_travel', { asked, place });
    } catch {
      return null;
    }
  }

  /**
   * What does not go together of the components of an edited plan (F-407),
   * or why the core cannot try it. Nothing starts and nothing changes.
   */
  tryPlan(edited: PlanInput): Promise<{ tried: PlanTried | null; refused: Failure | null }> {
    return this.send(async () => {
      try {
        return { tried: await this.core.invoke('plan_try', { edited }), refused: null };
      } catch (err) {
        return { tried: null, refused: isFailure(err) ? err : { code: 'unknown', detail: String(err) } };
      }
    });
  }

  /**
   * A hand edit that takes several tool calls, such as a sketch and its
   * extrusion: all of them are one undo step, or none is made (F-902). It is
   * sent and answered as {@link edit}.
   */
  editAll(calls: EditCall[], label: string): Promise<EditResult | null> {
    return this.send(() =>
      this.editNow(calls.at(-1), () => this.core.invoke('edit_calls', { calls, label, based_on: this.project?.revision ?? 0 })),
    );
  }

  /**
   * What {@link editAll} would answer, with the model as it would be: a form
   * shows a shape this way before it is there. It commits nothing, and a
   * failed preview resolves to `null`, as for {@link preview}.
   */
  previewAll(calls: EditCall[]): Promise<EditDraft | null> {
    return this.send(async () => {
      try {
        return await this.core.invoke('edit_calls_preview', { calls, based_on: this.project?.revision ?? 0 });
      } catch {
        return null;
      }
    });
  }

  /** Every kind of joint for `cut` of `part`, as `calls` would split it (F-803, F-507), or `null` when the core did not answer. It changes nothing. */
  splitJoints(calls: EditCall[], part: string, cut: string, comes_apart: boolean | null): Promise<EditResult | null> {
    return this.send(async () => {
      try {
        return await this.core.invoke('split_joints', { calls, based_on: this.project?.revision ?? 0, part, cut, comes_apart });
      } catch {
        return null;
      }
    });
  }

  /** Selects what the window clicked; with `add`, it joins the selection or leaves it (F-110). */
  selectTarget(target: SelectTarget, add: boolean): Promise<boolean> {
    this.latest = 'selection';
    this.pickedLast = {};
    return this.pick('selection_set', { target, add });
  }

  /** Selects nothing. */
  clearSelection(): Promise<boolean> {
    return this.pick('selection_clear');
  }

  /**
   * Sends a click. It skips the queue, since the core answers it while a
   * command runs, such as the assistant's Verify of a whole car (NF-05). It
   * waits for earlier clicks and for what the user told the assistant, which
   * goes with what was selected then (see {@link tell}). What is sent after
   * it, such as a message, waits for it and so goes with what it selects.
   */
  private pick<C extends 'selection_set' | 'selection_clear'>(command: C, args?: Commands[C]['args']): Promise<boolean> {
    const sent = this.changeAfter(this.picks, command, args).then((answer) => answer !== null);
    this.picks = sent;
    this.queue = Promise.all([this.queue, sent]);
    this.picking = sent;
    void sent.then(() => {
      if (this.picking === sent) this.picking = null;
    });
    return sent;
  }

  /** Sends a message to the assistant, with the attached images and the selection (F-200). */
  sendMessage(text: string): Promise<boolean> {
    return this.tell('chat_send', { text });
  }

  /** Answers the assistant's questions, one each in order; `null` takes the default (F-203). */
  answerQuestions(answers: (string | null)[]): Promise<boolean> {
    return this.tell('chat_answer', { answers });
  }

  /**
   * Approves the plan card of the reply `plan` and starts its build (F-204).
   * `edited` is the user's version of the plan; `null` builds it as proposed.
   */
  approvePlan(plan: number, edited: PlanInput | null): Promise<boolean> {
    return this.tell('chat_approve', { plan, edited });
  }

  /** Asks for the plan of the reply `plan` once more, with stages (F-215). */
  askForStages(plan: number): Promise<boolean> {
    return this.tell('chat_ask_stages', { plan });
  }

  /** Asks about the failed print the fixes are for, in the words `text`; its photo goes along only with `photo` (F-907). */
  askAboutPrint(text: string, photo: boolean): Promise<boolean> {
    return this.tell('chat_ask_print', { text, photo });
  }

  /** Asks the assistant to repair what the last edit left when it swapped a component, in the words `text` (F-405). */
  askAboutSwap(text: string): Promise<boolean> {
    return this.tell('chat_ask_swap', { text });
  }

  /** Approves the plan card of the reply `plan` as a run of its stages within `limits` (F-215). */
  startRun(plan: number, edited: PlanInput | null, limits: RunLimits): Promise<boolean> {
    return this.tell('chat_run', { plan, edited, limits });
  }

  /** Answers what the stage at `stage` of the run asked; `null` takes the question's default (F-215). */
  answerStage(stage: number, answers: (string | null)[]): Promise<boolean> {
    return this.tell('chat_run_answer', { stage, answers });
  }

  /** Lets what waits go on: the run (F-215), or the build that stopped before its end (F-209). */
  goOn(): Promise<boolean> {
    return this.tell('chat_go_on', {});
  }

  /** Keeps `stages` of the run that waits, each as an undo step of its own, and rejects the others (F-205, F-215). */
  acceptStages(stages: ChosenStage[]): Promise<boolean> {
    return this.tell('chat_run_accept', { stages });
  }

  /** Says how the assistant builds plans from now on (F-215). */
  setWorkMode(mode: WorkMode): Promise<boolean> {
    return this.run('chat_mode', { mode });
  }

  /**
   * Starts a new conversation; the one before stays in the list (D-11).
   * One that cannot be written is left only with `dropUnsaved`.
   */
  newChat(dropUnsaved = false): Promise<boolean> {
    return this.run('chat_new', { drop_unsaved: dropUnsaved });
  }

  /** Shows the conversation `id` of the project again, to go on with it (D-11); `dropUnsaved` as for a new one. */
  openChat(id: string, dropUnsaved = false): Promise<boolean> {
    return this.run('chat_open', { id, drop_unsaved: dropUnsaved });
  }

  /** Accepts the build's change: it commits as one undo step named `label` (F-205). */
  acceptBuild(label: string): Promise<boolean> {
    return this.tell('chat_accept', { label });
  }

  /** Rejects the build's change: nothing of it is kept (F-205). */
  rejectBuild(): Promise<boolean> {
    return this.tell('chat_reject', {});
  }

  /** Says yes to the correction of the plan's check `check`, or takes the yes back, while the build's change waits (F-204). */
  correctCheck(plan: number, check: string, yes: boolean): Promise<boolean> {
    return this.run('chat_correct', { plan, check, yes });
  }

  /** Looks for the fixes of a part that does not rebuild (F-214). */
  searchFixes(part: string): Promise<boolean> {
    return this.run('fix_search', { part });
  }

  /** Looks for the fixes of what `check` finds at `part`, and previews the first (F-505). */
  fixFinding(part: string, check: CheckName): Promise<boolean> {
    return this.run('fix_finding', { part, check });
  }

  /** Looks for the changes that answer the print `record`, which went wrong (F-907). */
  fixPrint(record: number): Promise<boolean> {
    return this.run('fix_print', { record });
  }

  /** Shows the fix at `index` as a preview (F-214). */
  previewFix(index: number): Promise<boolean> {
    return this.run('fix_preview', { index });
  }

  /** Drops the previewed fix: the model is in its last good state, and the fixes stay on offer (F-214). */
  leaveFix(): Promise<boolean> {
    return this.run('fix_back');
  }

  /** Accepts the previewed fix: it commits as one undo step named `label` (F-214). */
  acceptFix(label: string): Promise<boolean> {
    return this.run('fix_accept', { label });
  }

  /** Keeps the last good state and is done with the failure (F-214). */
  async dismissFixes(): Promise<boolean> {
    const done = await this.run('fix_dismiss');
    // The last good state is what the user chose, so its values show again.
    if (done) this.forgetRefusal();
    return done;
  }

  /** Looks for the best way to print `part` with every change it needs, and previews it (F-505, F-506). */
  startOptimizing(part: string): Promise<boolean> {
    return this.run('optimize_start', { part });
  }

  /** Previews the way to lie at `index` of the optimization, with the changes picked for it. */
  pickWay(index: number): Promise<boolean> {
    return this.run('optimize_way', { index });
  }

  /** Takes the change at `index` of the picked way into the preview, or leaves it out. */
  keepChange(index: number, keep: boolean): Promise<boolean> {
    return this.run('optimize_change', { index, keep });
  }

  /** Accepts what the optimization previews: it commits as one undo step named `label`. */
  acceptOptimization(label: string): Promise<boolean> {
    return this.run('optimize_accept', { label });
  }

  /** Ends the optimization; the model stays as it is. */
  endOptimizing(): Promise<boolean> {
    return this.run('optimize_dismiss');
  }

  /** Lets go of the answer to the last hand edit if it was refused: nothing says so any more. */
  forgetRefusal(): void {
    if (this.answer && !this.answer.result.ok) this.answer = null;
  }

  /** Closes the list of what the last change of target did (F-805). */
  dismissTargetChange(): Promise<boolean> {
    return this.run('target_change_dismiss');
  }

  /**
   * Stops the turn under way, also a tool call it runs or a click it waits
   * for; what it said stays (F-309, F-209). It skips the queue: a command
   * sent before it, such as an undo, waits in the core while the turn's
   * tool call runs, and the stop must reach the turn now to end that call.
   * It needs no revision. A second Stop while one is under way sends
   * nothing. Resolves to whether it worked.
   */
  async stopReply(): Promise<boolean> {
    if (this.stopping) return false;
    this.stopping = true;
    this.pending += 1;
    try {
      const applied = await this.core.invoke('chat_stop');
      // As after any command that worked: the last failure goes.
      this.failure = null;
      await this.caughtUp(applied.revision);
      return true;
    } catch (err) {
      this.failed(err);
      return false;
    } finally {
      this.pending -= 1;
      this.stopping = false;
    }
  }

  /** The user's click on the tool call that waits: `allow` runs it; otherwise it does not run (F-209, NF-12). */
  confirmCall(allow: boolean): Promise<boolean> {
    return this.tell('chat_confirm', { allow });
  }

  /** As {@link run}, for what the user tells the assistant: `telling` says how far it is. */
  private async tell<
    C extends
      | 'chat_send'
      | 'chat_answer'
      | 'chat_approve'
      | 'chat_ask_stages'
      | 'chat_ask_print'
      | 'chat_ask_swap'
      | 'chat_run'
      | 'chat_run_answer'
      | 'chat_go_on'
      | 'chat_run_accept'
      | 'chat_confirm'
      | 'chat_accept'
      | 'chat_reject',
  >(
    command: C,
    args: Commands[C]['args'],
  ): Promise<boolean> {
    const told = (this.told += 1);
    this.telling = 'queued';
    try {
      const sent = this.run(command, () => {
        // A later one still waits behind this one.
        if (told === this.told) this.telling = 'sent';
        return args;
      });
      // A click from here on is not part of it.
      if (!DECISIONS.has(command)) this.picks = Promise.all([this.picks, sent]);
      return await sent;
    } finally {
      if (told === this.told) this.telling = null;
    }
  }

  /** Sets the limits of the AI turns from the next one on (F-209). */
  setLimits(limits: Limits): Promise<boolean> {
    return this.run('limits_set', { limits });
  }

  /** Whether the assistant looks at pictures of what it built before it says done, from the next turn on (F-206). */
  async setLooks(on: boolean): Promise<boolean> {
    const kept = await this.run('looks_set', { on });
    this.looksNotKept = !kept && this.failure?.code === 'io';
    return kept;
  }

  /** The pictures of the build that waits (F-206), or `null` when they cannot be drawn: the user can decide without them. */
  async buildPictures(): Promise<BuildPictures | null> {
    try {
      return await this.core.invoke('build_pictures');
    } catch (err) {
      console.error('build_pictures failed:', err);
      return null;
    }
  }

  /** Sets the price of `provider`'s model `model` from the next turn on, or goes back to the built-in one with `null` (F-305). */
  setPrice(provider: ModelProvider, model: string, price: Price | null): Promise<boolean> {
    return this.run('price_set', { provider, model, price });
  }

  /** Sets what `provider`'s replies may cost in a month, or no budget with `null` (F-305). */
  setBudget(provider: ModelProvider, usd: number | null): Promise<boolean> {
    return this.run('budget_set', { provider, usd });
  }

  /** Starts a test of the model that `offer` is of, at the costs that `set` names (F-312). */
  startBenchmark(offer: BenchmarkOffer, set: SetOffer): Promise<boolean> {
    return this.run('benchmark_start', {
      provider: offer.provider,
      model: offer.model,
      set: set.set,
      about_usd: set.about_usd ?? 0,
      stop_at_usd: set.stop_at_usd,
    });
  }

  /** Stops the test under way, which keeps the tasks that ended (F-312). */
  stopBenchmark(): Promise<boolean> {
    return this.run('benchmark_stop');
  }

  /** Removes what the test `id` gave (F-312). */
  removeBenchmark(id: number): Promise<boolean> {
    return this.run('benchmark_remove', { id });
  }

  /** Lets the user pick an image in the core's file picker, for the next message. */
  attachImage(title: string, images: string): Promise<boolean> {
    return this.run('chat_attach_image', { title, images });
  }

  detachImage(id: number): Promise<boolean> {
    return this.run('chat_detach_image', { id });
  }

  /** Turns local-only mode on or off (F-304). */
  setLocalOnly(on: boolean): Promise<boolean> {
    return this.run('privacy_set_local_only', { on });
  }

  /** Lets programs from outside work in the app, or cuts off every one that is connected (F-310, NF-15). */
  setOutsidePrograms(on: boolean): Promise<boolean> {
    return this.run('clients_set_on', { on });
  }

  /** What the user copies to connect Claude Code or Claude Desktop, or why the core cannot say it. */
  clientLines(): Promise<ClientsLines | Failure> {
    return this.answered(this.core.invoke('clients_lines'));
  }

  /** The address and the token for a program over HTTP, to copy and not to keep (NF-13). */
  clientWay(): Promise<ClientsWay | Failure> {
    return this.answered(this.core.invoke('clients_way'));
  }

  /**
   * Picks the model the assistant talks to (F-300). The conversation goes
   * on with it (UC-08). `baseUrl` is the OpenAI-compatible server's address.
   */
  async setModel(provider: ModelProvider, model: string, baseUrl: string | null): Promise<boolean> {
    const ok = await this.run('model_set', { provider, model, base_url: baseUrl });
    // F-302: what the model in use can do, so the panel knows before the
    // first message. A pick the settings file did not keep is in use too.
    if (ok || this.failure?.code === 'io') void this.detectCapabilities(null, false);
    return ok;
  }

  /**
   * Detects what `provider`'s model can do, or the model in use's with
   * `null` (F-302). With `again`, a model detection answered for is asked
   * again. What it found, or why it failed, comes in the models slice.
   */
  detectCapabilities(provider: ModelProvider | null, again: boolean): Promise<boolean> {
    return this.ask('models_detect', { provider, again });
  }

  /** Sets a capability of `provider`'s model by hand, or back to detection with `null` (F-302). */
  setCapability(provider: ModelProvider, name: CapabilityName, value: boolean | number | null): Promise<boolean> {
    // JSON has no NaN or Infinity: either would arrive as null, which
    // means back to detection. The core checks every other number.
    if (typeof value === 'number' && !Number.isFinite(value)) {
      this.failure = { code: 'model_invalid', detail: `"${name}" is a number of tokens, 1 or more` };
      return Promise.resolve(false);
    }
    return this.run('model_set_capability', { provider, name, value });
  }

  /** Looks for the user's Claude Code and asks it whether it is signed in (F-313). */
  checkClaudeCode(): Promise<boolean> {
    return this.ask('claude_code_check');
  }

  /** Asks the OpenAI-compatible server at `baseUrl` which models it offers, for the model menu (F-300). */
  discoverModels(baseUrl: string): Promise<boolean> {
    return this.ask('models_discover', { base_url: baseUrl });
  }

  /**
   * Sends a command that only asks a program or a server and puts the
   * answer in a slice. It skips the queue: it needs no revision, and a
   * slow answer holds up no other command.
   */
  private async ask<C extends 'claude_code_check' | 'models_discover' | 'models_detect'>(
    command: C,
    args?: Commands[C]['args'],
  ): Promise<boolean> {
    try {
      const applied = await this.core.invoke(command, args);
      await this.caughtUp(applied.revision);
      return true;
    } catch (err) {
      this.failed(err);
      return false;
    }
  }

  /** Saves a provider's API key in the OS keychain (F-306). The key goes to the core and is not kept here. */
  saveKey(provider: string, key: string): Promise<boolean> {
    return this.run('keys_save', { provider, key });
  }

  /** Removes a provider's API key from the OS keychain (F-306). */
  removeKey(provider: string): Promise<boolean> {
    return this.run('keys_remove', { provider });
  }

  /** Saves the user's values for a material in the library (F-502). The core decides which values cite a source. */
  saveMaterial(id: string, values: MaterialValues): Promise<boolean> {
    return this.run('materials_save', { id, values });
  }

  /** Adds a copy of the material `from` under `name` (F-502). Resolves to the new material's id, or `null`. */
  async addMaterial(from: string, name: string): Promise<string | null> {
    return (await this.change('materials_add', { from, name }))?.id ?? null;
  }

  /** Removes the user's edit of a built-in material, or a material the user added (F-502). */
  removeMaterial(id: string): Promise<boolean> {
    return this.run('materials_remove', { id });
  }

  /**
   * Saves the user's spec of the component `id`, or adds one without an id
   * (F-402). `filesUrl` is where a new one's files are from, or empty
   * (F-403). Resolves to its id, or `null`.
   */
  async saveComponent(id: string | null, draft: ComponentDraft, filesUrl = ''): Promise<string | null> {
    this.changingComponent = true;
    try {
      return (await this.change('components_save', { id, draft, ...(filesUrl ? { files_url: filesUrl } : {}) }))?.id ?? null;
    } finally {
      this.changingComponent = false;
    }
  }

  /** What the component that the feature `id` of `part` places can be swapped for (F-405), or why there is no answer. */
  componentSwaps(part: string, id: string): Promise<ComponentSwaps | Failure> {
    return this.answered(this.core.invoke('component_swaps', { part, id }));
  }

  /**
   * Tells the core that the form of a new component opened or closed: an
   * open one takes the files the user drops on the window (F-403). It skips
   * the queue, where a rebuild may hold up what the user does next, and
   * keeps an order of its own.
   */
  openComponentFiles(open: boolean): void {
    this.filing = this.filing.then(() => this.fileCommand('component_files_open', { open }));
  }

  /**
   * Sends what the user does with the files of a new component (F-403), and
   * answers why the core refused it. What comes of it is in the slice. None
   * of it touches the project, so it skips the queue too.
   */
  async fileCommand<C extends ComponentFileCommand>(command: C, args?: Commands[C]['args']): Promise<Failure | null> {
    const answer = await this.answered<Applied | null>(this.core.invoke(command, args));
    return answer !== null && 'code' in answer ? answer : null;
  }

  /** Removes the user's edit of a built-in component, or a component the user added (F-402). */
  async removeComponent(id: string): Promise<boolean> {
    this.changingComponent = true;
    try {
      return await this.run('components_remove', { id });
    } finally {
      this.changingComponent = false;
    }
  }

  /**
   * The installed slicers and their printer presets (F-500), or why they
   * could not be read. It changes nothing, so it skips the queue and leaves
   * `failure` alone.
   */
  async scanSlicers(): Promise<SlicerView[] | Failure> {
    try {
      return await this.core.invoke('printers_scan', {});
    } catch (err) {
      return isFailure(err) ? err : { code: 'unknown', detail: String(err) };
    }
  }

  /** Imports the printer preset `preset` of `slicer` (F-500). Resolves to the printer's id, or `null`. */
  async importPrinter(slicer: Slicer, preset: string): Promise<string | null> {
    return (await this.change('printers_import', { slicer, preset }))?.id ?? null;
  }

  /** Removes an imported printer and its calibrated fit tables (F-500). */
  removePrinter(id: string): Promise<boolean> {
    return this.run('printers_remove', { id });
  }

  /** Makes `id` the printer new projects start with (F-500, F-800). */
  setDefaultPrinter(id: string): Promise<boolean> {
    return this.run('printers_set_default', { id });
  }

  /** Opens or closes the first-run guide (spec section 7, "First run"). */
  showFirstRun(open: boolean): Promise<boolean> {
    return this.run('first_run_set', { open });
  }

  /**
   * Saves the fit-test coupon as a 3MF where the user picks in the system's
   * save dialog (F-501). Resolves to its size, `null` when the user
   * cancels, or `false` when it failed, which `failure` says. While the
   * dialog is open the user is busy, not the core, so it does not count as
   * pending.
   */
  async saveCoupon(title: string, filter: string): Promise<SavedCoupon | null | false> {
    try {
      const saved = await this.core.invoke('calibration_save_coupon', { title, filter });
      this.failure = null;
      return saved;
    } catch (err) {
      this.failed(err);
      return false;
    }
  }

  /**
   * The fit table a coupon report gives, as the core's rules engine works
   * it out (F-501, AD-04), or why the report is refused. It changes
   * nothing, so it skips the queue and leaves `failure` alone.
   */
  async previewCalibration(printer: string, material: string, report: CouponReport): Promise<FitTableView | Failure> {
    try {
      return await this.core.invoke('calibration_preview', { printer, material, report });
    } catch (err) {
      return isFailure(err) ? err : { code: 'unknown', detail: String(err) };
    }
  }

  /** Calibrates `printer` and `material` from the coupon report; the fits slice shows the table (F-501). */
  calibrate(printer: string, material: string, report: CouponReport): Promise<boolean> {
    return this.run('calibration_save', { printer, material, report });
  }

  /**
   * Runs a read tool, such as `measure`, on the committed model (F-109).
   * It changes nothing, so it fails quietly: `null` when the core could
   * not answer, and the tool's own refusal in the result otherwise.
   */
  read(tool: string, input: unknown): Promise<EditResult | null> {
    return this.send(async () => {
      try {
        return await this.core.invoke('read_call', { tool, input });
      } catch {
        return null;
      }
    });
  }

  /**
   * The sizes the view writes on the model beside what is picked (F-107).
   * It changes nothing, so it skips the queue and fails quietly: the view
   * then shows none.
   */
  async sizesOf(part: string, reference: NonNullable<Selected['reference']>): Promise<ModelSize[]> {
    try {
      return await this.core.invoke('model_sizes', { part, reference });
    } catch {
      return [];
    }
  }

  /**
   * What the files of `part` come to at each export resolution (F-702). The
   * worker makes three meshes for it, so it skips the queue: nothing waits
   * for the answer. A code says why there are none.
   */
  async exportSizes(part: string): Promise<ExportSize[] | { code: string }> {
    try {
      return await this.core.invoke('export_sizes', { part });
    } catch (err) {
      return { code: isFailure(err) ? err.code : 'export_sizes' };
    }
  }

  /**
   * Writes `part` of the committed model to the project's `exports/`
   * (F-702), or, for `slicer`, as a 3MF on its target's plate (F-509). A
   * `dxf` or an `svg` holds the outline of `face`, a flat one (F-703).
   * `exported` holds the tool's result, which names the file or carries a
   * refusal; a command that failed shows as `failure`.
   */
  async exportPart(part: string, kind: ExportKind, label: string, face: string | null = null): Promise<void> {
    const call =
      kind === 'slicer'
        ? { tool: 'export_slicer_3mf', input: { part } }
        : { tool: 'export', input: { part, format: kind, ...(face === null ? {} : { face }) } };
    await this.sendExport(part, { ...call, label });
  }

  /** Writes every part where it stands to one glTF file in the project's `exports/`, for pictures (F-703). `exported` holds the result under {@link ASSEMBLY}. */
  async exportAssembly(label: string): Promise<void> {
    await this.sendExport(ASSEMBLY, { tool: 'export', input: { format: 'glb' }, label });
  }

  /**
   * Opens `part` in the slicer in use, on its target's plate, writing its
   * 3MF first if this version has none (F-509). The button that says so is
   * the click the tool asks for (F-209). `exported` holds the result, as
   * for {@link exportPart}: without a slicer, the file is there and a
   * warning says that nothing opened it.
   */
  async openInSlicer(part: string, label: string): Promise<void> {
    await this.sendExport(part, { tool: 'open_in_slicer', input: { part }, label, confirmed: true });
  }

  /** Writes the build plate `plate` as one 3MF for the slicer, and opens it there with `open` (F-511), as {@link openInSlicer} does with a part. */
  async exportPlate(plate: number, open: boolean, label: string): Promise<void> {
    const input = { plate, ...(open ? { open } : {}) };
    await this.sendExport(plateKey(plate), { tool: 'export_plate', input, label });
  }

  /**
   * The test piece of a hole or a joint (F-513), or `null` when the core did
   * not answer; `failure` says why. The slicer works out the print time of
   * the one asked for last: ask for `null` once its form closes.
   */
  async testPiece(choice: TestPieceChoice | null): Promise<TestPieceView | null> {
    try {
      const { piece } = await this.core.invoke('test_piece', { choice });
      return piece;
    } catch (err) {
      this.failed(err);
      return null;
    }
  }

  /** Writes a test piece as one 3MF for the slicer, and opens it there with `open` (F-513), as {@link exportPlate} does with a plate. `exported` holds the result under {@link TEST_PIECE}. */
  async exportTestPiece(choice: TestPieceChoice, open: boolean, label: string): Promise<void> {
    await this.sendExport(TEST_PIECE, { tool: 'export_test_piece', input: { ...choice, ...(open ? { open } : {}) }, label });
  }

  /** Opens the print dialog for `of` in the core, which has it sliced, or closes it with `null` (F-807). */
  printDialog(of: PrintOf | null): Promise<boolean> {
    return this.run('print_dialog', { of });
  }

  /** The plate as `job` of the print dialog prints it, or `null` when there is no picture of it. */
  async printPicture(job: string): Promise<string | null> {
    try {
      return await this.core.invoke('print_picture', { job });
    } catch {
      return null;
    }
  }

  /**
   * The print dialog's Start (F-810): hands `job`, which the dialog shows, to
   * Bambu Connect. `exported` holds the result under {@link PRINT_JOB}.
   * Where nothing opened it, the file is there and a warning says so.
   */
  async startPrint(of: PrintOf, job: string, label: string): Promise<void> {
    await this.sendExport(PRINT_JOB, { tool: 'start_print', input: { ...of, job }, label });
  }

  /** Opens Bambu Lab's page of Bambu Connect in the user's browser (F-807). */
  async showConnectPage(): Promise<void> {
    try {
      await this.core.invoke('connect_page');
      this.failure = null;
    } catch (err) {
      this.failed(err);
    }
  }

  /** Writes the shopping list to the project's `exports/`, in the window's language (F-706). `exported` holds the result under {@link SHOPPING_LIST}. */
  async exportShopping(format: SheetFormat, label: string): Promise<void> {
    await this.sendExport(SHOPPING_LIST, { tool: 'export_shopping_list', input: { format, language: locale() }, label });
  }

  private async sendExport(part: string, call: Commands['export_call']['args']): Promise<void> {
    await this.send(async () => {
      this.exporting = part;
      this.exported = null;
      try {
        const result = await this.core.invoke('export_call', call);
        this.failure = null;
        this.exported = { part, result };
      } catch (err) {
        this.failed(err);
      } finally {
        this.exporting = null;
      }
    });
  }

  /** The file the last export of `part` wrote, from the project folder, while the model is as it was then. */
  exportedFile(part: string): string | null {
    const result = this.exported?.part === part ? this.exported.result : null;
    return result?.ok && typeof result.measure.file === 'string' ? result.measure.file : null;
  }

  /** Shows a file of the project's `exports/` in the system's file manager (F-702). */
  async showExport(file: string): Promise<void> {
    try {
      await this.core.invoke('export_show', { file });
      this.failure = null;
    } catch (err) {
      this.failed(err);
    }
  }

  /** Looks again for the slicers on this computer (F-509). */
  lookForSlicers(): Promise<boolean> {
    return this.run('slicer_look');
  }

  /** Opens the user's parts in `slicer`, which the last look found, from now on (F-509). */
  useSlicer(slicer: SlicerApp): Promise<boolean> {
    return this.run('slicer_use', { slicer });
  }

  /** Whether the slicer works out what each part takes to print, in the background (F-510). */
  setSlicing(on: boolean): Promise<boolean> {
    return this.run('slicing_set', { on });
  }

  /** What the app does when a part is too big for its printer (F-804). */
  setSplitMode(mode: SplitMode): Promise<boolean> {
    return this.run('split_mode_set', { mode });
  }

  /** Leaves the part of the split offer as it is (F-804). */
  dismissSplitOffer(): Promise<boolean> {
    return this.run('split_offer_dismiss');
  }

  /** Slices every part again: the user changed something in the slicer, or it failed (F-510). */
  sliceAgain(): Promise<boolean> {
    return this.run('slicing_again');
  }

  /** What a kilogram of `material` costs, or nothing with `null`, and the currency of every price (F-510). */
  setFilamentPrice(material: string, perKg: number | null, currency: string): Promise<boolean> {
    return this.run('filament_price_set', { material, per_kg: perKg, currency });
  }

  /**
   * Lets the user point at their slicer's program in the system's file
   * picker, which opens their parts from then on (F-509). Resolves to
   * whether they picked one that can be used. While the picker is open the
   * user is busy, not the core, so it does not count as pending.
   */
  async pickSlicer(title: string, filter: string): Promise<boolean> {
    try {
      const applied = await this.core.invoke('slicer_pick', { title, filter });
      this.failure = null;
      if (applied === null) return false;
      await this.caughtUp(applied.revision);
      return true;
    } catch (err) {
      this.failed(err);
      return false;
    }
  }

  /**
   * Lets the user pick a file to bring in, which the core reads and looks at
   * (F-700). `null` when they cancel, or why it cannot come in: the form
   * says so itself. It skips the queue, as the picker stays open for as long
   * as the user likes.
   */
  pickImport(title: string, filter: string): Promise<PickedFile | null | Failure> {
    return this.answered(this.core.invoke('import_pick', { title, filter }));
  }

  /** Lets the user pick the photo of a failed print (F-907), as {@link pickImport} does a file. */
  pickPhoto(title: string, filter: string): Promise<TakenPhoto | null | Failure> {
    return this.answered(this.core.invoke('print_photo', { title, filter }));
  }

  /**
   * Makes a problem report for the window to show (F-121), or says why there
   * is none. A report is asked for when something is wrong, so it skips the
   * queue, where a command may hang, and leaves `failure` alone.
   */
  problemReport(window: WindowInfo): Promise<ReportView | Failure> {
    return this.answered(this.core.invoke('problem_report', { window }));
  }

  /** Saves the report shown last where the user picks, in the system's save dialog; `null` when they cancel (F-121). */
  saveProblemReport(title: string, filter: string, project: boolean): Promise<SavedReport | null | Failure> {
    return this.answered(this.core.invoke('problem_report_save', { title, filter, project }));
  }

  /** Shows the report saved last in the system's file manager; resolves to why it did not. */
  showProblemReport(): Promise<Failure | null> {
    return this.answered(this.core.invoke('problem_report_show'));
  }

  /** Closes the notice on how the last run ended (F-121). */
  dismissLastRun(): Promise<boolean> {
    return this.run('problem_dismiss');
  }

  /** The answer of a command, or why it failed. */
  private answered<T>(sent: Promise<T>): Promise<T | Failure> {
    return sent.catch((err: unknown) => (isFailure(err) ? err : { code: 'unknown', detail: String(err) }));
  }

  /** Queues `work` behind the commands sent before it, counting it as pending. */
  private send<T>(work: () => Promise<T>): Promise<T> {
    this.pending += 1;
    const sent = this.queue.then(work).finally(() => {
      this.pending -= 1;
    });
    this.queue = sent.catch(() => undefined);
    return sent;
  }
}
