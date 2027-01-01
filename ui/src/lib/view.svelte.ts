// View state: which mode, panels and theme the window shows. It holds no
// model data (AD-01): the model's state comes only from the core.
import { SvelteSet } from 'svelte/reactivity';
import type { Pushed } from './balance';
import type { Piece } from './calibration';
import type { Asked, CheckName, EditResult, Failure, ModelProvider, PanelId, PieceId, PrintOf, TreeSection, WentWrong } from './core';
import type { HistoryFilter } from './history';
import type { ModeId } from './modes';
import { Player } from './play.svelte';

/** A side or bottom panel: open, minimized to a rail, or hidden. */
export type PanelState = 'open' | 'minimized' | 'hidden';
export type { PanelId };
/**
 * Each panel's size in CSS pixels: the width of the project panel and the
 * assistant, the height of the bottom panel's list. The first size, and
 * the limits a drag or a key stays within. The viewport takes what is left.
 */
export const PANEL_SIZES: Record<PanelId, { initial: number; min: number; max: number }> = {
  project: { initial: 260, min: 200, max: 560 },
  assistant: { initial: 340, min: 280, max: 720 },
  checks: { initial: 140, min: 80, max: 480 },
};
/**
 * The most a panel may take of a window of `width` by `height` CSS pixels,
 * so the viewport keeps its space: a third of the width for a side panel,
 * two fifths of the height for the bottom panel's list, and never more
 * than the panel's own limit or less than its minimum.
 */
export function panelRoom(panel: PanelId, width: number, height: number): number {
  const share = panel === 'checks' ? Math.floor(height * 0.4) : Math.floor(width / 3);
  const { min, max } = PANEL_SIZES[panel];
  return Math.max(min, Math.min(max, share));
}
/** How far one arrow key moves a panel's edge; Shift moves it four times as far. */
export const RESIZE_STEP = 16;
export const THEMES = ['light', 'dark'] as const;
export type Theme = (typeof THEMES)[number];
/** The bottom panel's tabs. The print records are Print prep's (F-903). */
export type BottomTab = 'checks' | 'history' | 'prints' | 'shopping' | 'versions';
/** The tabs of the panel on the right in Print prep (F-904, F-505). */
export type SideTab = 'assistant' | 'fit' | 'optimize';
/** The tabs of the panel on the right in Assemble mode (F-111). Design has the assistant alone. */
export type AssembleTab = 'inspector' | 'assistant';
/** The tabs of the panel on the right in Analyze mode (F-600). */
export type AnalyzeTab = 'results' | 'assistant';
/** The tools of Analyze mode (F-600), in the order of its tool bar. */
export const ANALYZE_TOOLS = ['mass', 'centre', 'balance', 'overhang', 'compare'] as const;
export type AnalyzeTool = (typeof ANALYZE_TOOLS)[number];
/**
 * What the window brings into view: the cause of a blocker (F-906), which
 * is a part's checks in the issues panel, one row of them with `check`, or
 * one of its print records; or the list of what the last change of target
 * did, above the checks (F-805), or which placed parts run into each other
 * (F-112), or the rules of the project's layout, in the project panel
 * (F-413). From the search, a feature or a parameter in the project tree.
 */
export type Reveal =
  | { part: string; check: ChecksRow | null }
  | { part: string; print: number }
  | { part: string; feature: string }
  | { parameter: string }
  | 'targetChange'
  | 'collisions'
  | 'rules';
/** A row of a part's checks: a check, how the part lies on the plate (F-506), or its fit table (F-501). */
export type ChecksRow = CheckName | 'orientation' | 'fits';
/**
 * A modal dialog over the window. One at a time. A recovery waiting for the
 * user's answer comes before every other dialog (F-115). `tool` is the form
 * of a tool from the right-click menu, `joint` the picker of a joint between
 * two pieces (F-507), `cutJoint` the same for a cut that is being moved
 * (F-803), and `confirm` the question before a tool that needs the user's OK
 * (F-120, F-209). `library` is the component library, which
 * takes almost the whole window (F-400), `ready` the gallery of ready-made
 * parts (ACW-150), `testPiece` the form of a test piece (F-513),
 * `print` the print dialog (F-807), and `newProject` what a new project starts from (F-413).
 */
export type Dialog = 'palette' | 'settings' | 'library' | 'ready' | 'recovery' | 'tool' | 'joint' | 'cutJoint' | 'testPiece' | 'print' | 'newProject' | 'confirm';

/**
 * What the forms of Assemble mode have open (F-111, F-117): an element of
 * the skeleton, a place of a part, a moving joint, a steering (F-412), a
 * parameter the layout hangs on, or the project's scale (F-103).
 * `null` as a name makes a new one. `face` is the face a new place holds
 * the part by, when the user pointed at one. `component` is one of the
 * library that a new place is for, by itself (F-404), `on` what the form has
 * the place stand on now, as `standsOn` writes it, and `then` the form that
 * comes back once a new element is there.
 */
export type LayoutForm =
  | { kind: 'element'; name: string | null; then?: LayoutForm }
  | { kind: 'interface'; name: string | null }
  | { kind: 'joint'; name: string | null }
  | { kind: 'steering'; name: string | null }
  | { kind: 'place'; place: string | null; part: string | null; face: string | null; component?: string | null; on?: string }
  | { kind: 'parameter'; name: string }
  | { kind: 'scale' };

/** A part, or a feature of it, by their ids. */
export interface Named {
  part: string;
  /** `null` for the part itself. */
  feature: string | null;
}

/** What the form of the Versions tab gives a name to (F-114): a version of the project as it is, a new variant from a version or from now, or one that is there. */
export type Naming =
  | { kind: 'keep' }
  | { kind: 'start'; from: string | null }
  | { kind: 'version'; id: string }
  | { kind: 'variant'; id: string };

/** The open form that records a print (F-903). It outlasts a change of tab or mode, so a note half written stays. */
export interface PrintForm {
  part: string;
  /** The project it is in. */
  folder: string;
  /** The print that is recorded, where the form only says what went wrong with it; `null` for a new print. */
  record: number | null;
  result: 'ok' | 'failed';
  /** What the user picked at "What went wrong?" (F-907). */
  cause: WentWrong | null;
  /** The photo's file in the project (F-907). */
  photo: string | null;
  /** The system's picker for the photo is open. */
  picking: boolean;
  /** Why the last photo cannot be taken. */
  photoFailure: Failure | null;
  /** How many pieces the print was, as typed: for a part the project needs more than one of (F-511). */
  pieces: string;
  note: string;
  sending: boolean;
  /** The core's refusal of the last Record. */
  answer: EditResult | null;
  /** Just opened: its first field takes the focus once it shows. */
  opened: boolean;
}

/** The open form that records the print of a whole plate (F-511). */
export interface PlateForm {
  plate: number;
  /** What lay on the plate as the form opened, as `piecesKey` has it. */
  pieces: string;
  /** The project it is in. */
  folder: string;
  /** The pieces that did not come out. */
  failed: PieceId[];
  note: string;
  sending: boolean;
  /** The core's refusal of the last Record. */
  answer: EditResult | null;
  /** Just opened: its first field takes the focus once it shows. */
  opened: boolean;
}

/** The sections of the settings dialog (spec section 7, "Settings"): the open project's, then the app's. */
/** The sections Assemble mode shows above the project tree, which it folds away. */
export const ABOVE_THE_TREE: readonly TreeSection[] = ['layout', 'components'];
export const SETTINGS_SECTIONS = ['project', 'general', 'providers', 'printers', 'materials', 'programs', 'privacy'] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export class View {
  mode = $state<ModeId>('design');
  theme = $state<Theme>('light');
  bottomTab = $state<BottomTab>('checks');
  /** What the History tab lists of the timeline; another project starts with all of it (F-213). */
  historyFilter = $state<HistoryFilter>({ part: null, by: 'all' });
  /** The open form of the Versions tab, if any. */
  naming = $state<Naming | null>(null);
  /** The tab Print prep shows on the right. */
  sideTab = $state<SideTab>('assistant');
  /** The tab Assemble mode shows on the right. */
  assembleTab = $state<AssembleTab>('inspector');
  /** The tab Analyze mode shows on the right. */
  analyzeTab = $state<AnalyzeTab>('results');
  /** The tool of Analyze mode the user picked (F-600). `toolNow` says which one shows. */
  analyzeTool = $state<AnalyzeTool>('mass');
  /** A battery the user pushes along the car, to see what it does to the balance (F-406). */
  pushed = $state.raw<Pushed | null>(null);
  /** The parts Compare lays side by side, by id: `null` where the user has yet to pick one. */
  compared = $state<[string | null, string | null]>([null, null]);
  /**
   * Whether Analyze mode shows a change that waits for the user, before and
   * after, in the place of the picked tool. It starts when a change arrives.
   */
  reviewing = $state(false);
  /** The part of that change it shows, or `null` for the first. */
  reviewed = $state<string | null>(null);
  panels = $state<Record<PanelId, PanelState>>({
    project: 'open',
    assistant: 'open',
    checks: 'open',
  });
  dialog = $state<Dialog | null>(null);
  /** What the form of a test piece opens with (F-513): a part, and one of its holes or joints where the user pointed at one. */
  tryFirst = $state<{ part: string; feature: string | null } | null>(null);
  /** What the print dialog is open for (F-807). */
  printing = $state<PrintOf | null>(null);
  /**
   * Whether the window shows the project's plan, its start page, and not the
   * workspace (F-901). What shows something in the view, in the project panel
   * or in the bottom panel goes to the workspace.
   */
  planOpen = $state(false);
  /** Whether the assistant stands beside the plan. The workspace keeps its own panels meanwhile. */
  planChat = $state(false);
  /** Whether the plan shows its entries and questions to be edited, in the place of the parts by status. */
  planEditing = $state(false);
  /** The entry that is open there, by its id. */
  planEntry = $state<string | null>(null);
  /** The planned parts the user ticked to have them built together, by their ids. */
  planTicks = $state.raw<ReadonlySet<string>>(new Set());
  /**
   * Whether the problem report is open (F-121). It stands over every other
   * dialog, so an error in one can be reported without closing it.
   */
  problem = $state(false);
  /**
   * The collision the viewport shows (F-112), by `clashKey`, what cannot be
   * put in, by `orderKey`, what two parts do while the joints move, by
   * `wayKey` (F-113), or `null`: the
   * two things see-through, what they share marked, and the rest faint. It
   * ends as the exploded view does: with its button, with another mode, and
   * when a change waits.
   */
  clash = $state<string | null>(null);
  /** The form Assemble mode has open in the project panel, or `null`. */
  layoutForm = $state<LayoutForm | null>(null);
  /** Whether Assemble mode draws the whole skeleton over the parts (F-117). It belongs to the window, as the labels on the model do. */
  guides = $state(true);
  /**
   * How far the parts are apart in Assemble mode's exploded view: a share of
   * their whole way from 0 to 1, or `null` while it is off (F-109). It
   * belongs to the window: no part of the model moves.
   */
  apart = $state<number | null>(null);
  /**
   * The joints and the lifted places the user looks at in another position
   * than the parts stand in, the one moved last at the end (F-111). It
   * belongs to the window: no position is part of the model, and none is an
   * undo step.
   */
  moved = $state.raw<Asked[]>([]);
  /** What goes back and forth by itself (F-113). */
  readonly player = new Player(this);
  /** The place of the body clicked last in the view, as a part may stand at several (F-111). */
  pickedPlace = $state<string | null>(null);
  /** Whether the user turned to a form of Assemble mode after the last selection: the inspector shows what came last. */
  formLast = $state(false);
  /** The part or the feature that is getting another name in the project tree, or `null` (D-03). */
  renaming = $state<Named | null>(null);
  /** The form that records a print, or `null` (F-903). */
  recording = $state<PrintForm | null>(null);
  /** The build plate the user opened in Print prep, by its number, or `null`: the plate of the part in view shows then (F-511). */
  plate = $state<number | null>(null);
  /** The piece clicked last on a plate. It counts while its part is in view. */
  piece = $state<PieceId | null>(null);
  /** The piece the pointer is on in the form that records a plate: the viewport marks it. */
  pointed = $state<PieceId | null>(null);
  /** The form that records the print of a plate, or `null` (F-511). */
  platePrint = $state<PlateForm | null>(null);
  /** What the core said of the last change of the plates, for the revision it was said at: it goes with the next one. */
  plateAnswer = $state<{ result: EditResult; revision: number } | null>(null);
  /** The part last in view: it stays open in the project tree, and on Print prep's plate, when the selection is cleared. */
  lastPart = $state<string | null>(null);
  /** Whether the modes after Design show the project tree below their own lists. Design always shows it. */
  treeOpen = $state(false);
  /**
   * The sections of the project tree the user folded away. The window
   * starts with those of the app's settings and keeps each change there
   * (see App.svelte).
   */
  readonly closed = new SvelteSet<TreeSection>();
  /** The open target picker's part, or the project for `null` (F-800); no picker without one. */
  targetPicker = $state<{ part: string | null } | null>(null);
  settingsSection = $state<SettingsSection>('general');
  /** The component the library shows, by its id; its first one for `null`. It stays while the library is closed. */
  component = $state<string | null>(null);
  /**
   * The panels' sizes in CSS pixels (see PANEL_SIZES). As with `closed`, the
   * window starts with those of the app's settings.
   */
  sizes = $state<Record<PanelId, number>>({
    project: PANEL_SIZES.project.initial,
    assistant: PANEL_SIZES.assistant.initial,
    checks: PANEL_SIZES.checks.initial,
  });

  /**
   * The parts the user hid in the viewport, by id (F-109). It belongs to the
   * window, not to the model: no undo step, nothing in the project's files.
   */
  readonly hidden = new SvelteSet<string>();
  /** The split parts that Design mode shows as their pieces, by id (F-803). It belongs to the window, as `hidden` does. */
  readonly inPieces = new SvelteSet<string>();
  /** The part that the core splits now, on the user's click, or `null` (F-803). */
  splitting = $state<string | null>(null);
  /** The part that the app tried last to split by itself, with the project and its revision then: once is enough for each (F-804). */
  splitTried = $state<string | null>(null);
  /** The part that the app split by itself, `as` it was then, with the project and its revision, until the user closes the note or goes on (F-804). */
  splitItself = $state.raw<{ part: string; as: string } | null>(null);
  /** The blueprints the user hid, by id (F-700). It belongs to the window, as `hidden` does. */
  readonly hiddenSheets = new SvelteSet<string>();
  /** The imported file whose source and license are being changed in the project panel, or `null` (F-709). */
  describing = $state<string | null>(null);
  /**
   * Faces the viewport frames next, by part and name: a click on a check's
   * finding asks for them (F-504). Without faces it frames the whole part,
   * which the search asks for. `seq` makes each click a new request.
   */
  focus = $state<{ part: string; faces: string[] | null; seq: number; card: number } | null>(null);
  /**
   * What a click asks to see: a blocker's cause (F-906), or what a new
   * target changed (F-805). The panel that holds it shows it and clears the
   * request, so a panel shown again later does not show it twice.
   */
  reveal = $state<Reveal | null>(null);
  /**
   * A request the first-run guide writes into the assistant's message box,
   * for the user to read, change and send. The assistant panel takes it and
   * clears it.
   */
  request = $state<string | null>(null);
  /**
   * The printer and material whose calibration the first-run guide or a note
   * in Checks asks to start, and the one piece of the coupon it is for when
   * the others were tried. The calibration section takes it and clears it.
   */
  calibrate = $state<{ printer: string; material: string; piece?: Piece } | null>(null);
  /** The part whose optimization was applied last, and the model's revision since then: the tab says so until the next change. */
  optimized = $state<{ part: string; revision: number } | null>(null);
  /** The material whose price Print prep asks for (F-510). The materials section takes it and clears it. */
  priceOf = $state<string | null>(null);
  /** Whose model the settings show the test of, until they do (F-312): `in_use` for the one the assistant talks to. */
  testOf = $state<ModelProvider | 'in_use' | null>(null);

  constructor(theme: Theme = 'light') {
    this.theme = theme;
  }

  /** The bottom panel's tab that shows: the print records have one in Print prep alone. */
  get shownTab(): BottomTab {
    return this.bottomTab === 'prints' && this.mode !== 'print' ? 'checks' : this.bottomTab;
  }

  /** Whether the panel on the right shows the fit report in the assistant's place. Beside the plan stands the assistant alone. */
  get showsFit(): boolean {
    return !this.planOpen && this.mode === 'print' && this.sideTab === 'fit';
  }

  /** Whether the panel on the right shows how to print a part best in the assistant's place. */
  get showsOptimize(): boolean {
    return !this.planOpen && this.mode === 'print' && this.sideTab === 'optimize';
  }

  /** Whether the panel on the right shows what is selected in the assistant's place. */
  get showsInspector(): boolean {
    return !this.planOpen && this.mode === 'assemble' && this.assembleTab === 'inspector';
  }

  /** Whether the panel on the right shows Analyze mode's results in the assistant's place. */
  get showsResults(): boolean {
    return !this.planOpen && this.mode === 'analyze' && this.analyzeTab === 'results';
  }

  /** How `panel` shows now: beside the plan stands the assistant or nothing. */
  shows(panel: PanelId): PanelState {
    if (!this.planOpen) return this.panels[panel];
    return panel === 'assistant' && this.planChat ? 'open' : 'hidden';
  }

  /** Shows the project's plan as it opens: all parts by status, without the assistant. */
  openPlan(): void {
    this.planOpen = true;
    this.planChat = false;
    this.planEditing = false;
    this.planEntry = null;
  }

  /** Opens the plan to be edited, at its entry `id` if given. */
  editPlan(id: string | null = null): void {
    this.planOpen = true;
    this.planEditing = true;
    this.planEntry = id;
  }

  /** Whether the project tree is folded away below the mode's own lists. */
  get treeFolded(): boolean {
    return this.mode !== 'design' && !this.treeOpen;
  }

  /** Hides `parts` in the viewport, or shows them again (F-109). */
  setHidden(parts: Iterable<string>, hidden: boolean): void {
    for (const part of parts) {
      if (hidden) this.hidden.add(part);
      else this.hidden.delete(part);
    }
  }

  /** Shows `parts` in the viewport and hides every other one of `all` (F-109). */
  showOnly(parts: readonly string[], all: readonly string[]): void {
    this.setHidden(all, true);
    this.setHidden(parts, false);
  }

  /** Whether the viewport shows `parts` and no other one of `all`, while there are others. */
  showsOnly(parts: readonly string[], all: readonly string[]): boolean {
    return parts.length > 0 && parts.length < all.length && all.every((id) => this.hidden.has(id) !== parts.includes(id));
  }

  /** Forgets the hidden parts that are not among `ids`, the model's parts now. */
  keepHidden(ids: readonly string[]): void {
    this.setHidden([...this.hidden].filter((id) => !ids.includes(id)), false);
  }

  /** Looks at `joint` in `position`, with the parts where the joints then put them (F-111). The exploded view and a collision end. */
  moveJoint(joint: string, position: number[]): void {
    this.apart = null;
    this.clash = null;
    this.moved = [...this.moved.filter((one) => !('joint' in one) || one.joint !== joint), { joint, position }];
  }

  /** Looks at the part at `place` lifted by `up_mm`, with all that hangs together with it (F-111). */
  lift(place: string, up_mm: number): void {
    this.apart = null;
    this.clash = null;
    this.moved = [...this.moved.filter((one) => !('place' in one) || one.place !== place), { place, up_mm }];
  }

  /** Opens a form of Assemble mode, in that mode and in the open project panel. */
  openLayout(form: LayoutForm): void {
    this.planOpen = false;
    this.mode = 'assemble';
    this.expand('project');
    this.layoutForm = form;
    this.formLast = true;
  }

  /**
   * Asks the viewport to frame the faces `faces` of `part`, or all of the
   * part, and shows the part if it was hidden. Faces stand beside a card that
   * covers `card` px of the view at the right.
   */
  frame(part: string, faces: string[] | null, card = 0): void {
    this.setHidden([part], false);
    this.planOpen = false;
    this.focus = { part, faces: faces && [...faces], seq: (this.focus?.seq ?? 0) + 1, card };
  }

  /**
   * Brings a cause into view: a part's checks, or one check of it, on the
   * open Checks tab, or one of its print records (F-906).
   * What a new target changed is on the Checks tab too (F-805). A feature
   * and a parameter are in the project tree. A hidden part shows again in
   * the viewport (F-109).
   */
  show(reveal: Reveal): void {
    if (typeof reveal !== 'string' && 'part' in reveal) this.setHidden([reveal.part], false);
    if (typeof reveal !== 'string' && 'print' in reveal) {
      this.showPrints();
    } else if (reveal === 'rules') {
      this.planOpen = false;
      if (this.mode !== 'design') this.mode = 'assemble';
      this.showTree('layout');
    } else if (typeof reveal !== 'string' && !('check' in reveal)) {
      this.showTree('parameter' in reveal ? 'parameters' : 'features');
    } else {
      this.planOpen = false;
      this.bottomTab = 'checks';
      this.expand('checks');
    }
    this.reveal = typeof reveal === 'string' ? reveal : { ...reveal };
  }

  /** Opens the shopping list below the model (F-706). */
  showShopping(): void {
    this.planOpen = false;
    this.bottomTab = 'shopping';
    this.expand('checks');
  }

  /** Opens the panel with the prints of the part in view: the fit report in Print prep, the project panel elsewhere. */
  showPrints(): void {
    this.planOpen = false;
    if (this.mode === 'print') {
      this.sideTab = 'fit';
      this.expand('assistant');
    } else {
      this.expand('project');
      this.fold('prints', false);
    }
  }

  /** Opens Print prep with how to print a part best (F-505, F-506). */
  showOptimize(): void {
    this.planOpen = false;
    this.mode = 'print';
    this.sideTab = 'optimize';
    this.expand('assistant');
  }

  /** Opens the project panel with the project tree, which every mode but Design folds away, and with `section` of it. */
  showTree(section: TreeSection): void {
    if (this.mode !== 'assemble' || !ABOVE_THE_TREE.includes(section)) this.treeOpen = true;
    this.expand('project');
    this.fold(section, false);
  }

  /** Folds `section` of the project tree away, or opens it. */
  fold(section: TreeSection, away: boolean): void {
    if (away) this.closed.add(section);
    else this.closed.delete(section);
  }

  /** Brings the conversation to the front of its panel, where the fit report, the inspector or the results stood in its place. */
  frontAssistant(): void {
    this.sideTab = 'assistant';
    this.assembleTab = 'assistant';
    this.analyzeTab = 'assistant';
  }

  /** Opens the assistant panel with the conversation. */
  showAssistant(): void {
    this.frontAssistant();
    this.expand('assistant');
  }

  /** Opens the inspector of Assemble mode, in that mode. */
  showInspector(): void {
    this.planOpen = false;
    this.mode = 'assemble';
    this.assembleTab = 'inspector';
    this.expand('assistant');
  }

  /** Opens the results of Analyze mode, in that mode. */
  showResults(): void {
    this.planOpen = false;
    this.mode = 'analyze';
    this.analyzeTab = 'results';
    this.expand('assistant');
  }

  /** The header button: shows a hidden or minimized panel, hides an open one. */
  togglePanel(panel: PanelId): void {
    if (this.shows(panel) !== 'open') this.expand(panel);
    else if (this.planOpen) this.planChat = false;
    else this.panels[panel] = 'hidden';
  }

  minimize(panel: PanelId): void {
    if (this.planOpen) this.planChat = false;
    else this.panels[panel] = 'minimized';
  }

  /** Opens `panel`: the assistant beside the plan while that shows, any other one in the workspace. */
  expand(panel: PanelId): void {
    if (this.planOpen && panel === 'assistant') {
      this.planChat = true;
      return;
    }
    this.planOpen = false;
    this.panels[panel] = 'open';
  }

  /** Opens the settings dialog, at `section` if given. */
  openSettings(section?: SettingsSection): void {
    if (section) {
      this.settingsSection = section;
    }
    this.dialog = 'settings';
  }

  /** Opens the component library (F-400), at `component` if given. */
  openLibrary(component?: string): void {
    if (component !== undefined) this.component = component;
    this.dialog = 'library';
  }

  /** Opens the form of a test piece of `part` (F-513), for its hole or joint `feature` if given. */
  openTestPiece(part: string, feature: string | null = null): void {
    this.tryFirst = { part, feature };
    this.dialog = 'testPiece';
  }

  /** Opens the print dialog for a part or a build plate (F-807). */
  openPrint(of: PrintOf): void {
    this.printing = of;
    this.dialog = 'print';
  }

  /** Writes `text` into the message box of the open assistant panel. Nothing is sent. */
  writeRequest(text: string): void {
    this.showAssistant();
    this.request = text;
  }

  /** Opens the calibration of `printer` with `material` in the settings, for one `piece` of the coupon or all (F-501). */
  openCalibration(printer: string, material: string, piece?: Piece): void {
    this.calibrate = { printer, material, piece };
    this.openSettings('printers');
  }

  /** Opens the settings at the price of `material` (F-510). */
  openPrice(material: string): void {
    this.priceOf = material;
    this.openSettings('materials');
  }

  /** Opens the settings at the test of a model (F-312). */
  openModelTest(provider: ModelProvider | 'in_use' = 'in_use'): void {
    this.testOf = provider;
    this.openSettings('providers');
  }

  /** Opens the command palette, or closes it when it is open. */
  togglePalette(): void {
    this.dialog = this.dialog === 'palette' ? null : 'palette';
  }

  closeDialog(): void {
    this.dialog = null;
  }

  /**
   * Sets a panel's size, kept within its limits and within `room`, the most
   * the window leaves it (see panelRoom).
   */
  resize(panel: PanelId, size: number, room: number = PANEL_SIZES[panel].max): void {
    const { min, max } = PANEL_SIZES[panel];
    this.sizes[panel] = Math.round(Math.min(max, room, Math.max(min, size)));
  }

  /** The size a panel shows in a window that leaves it `room`. */
  shown(panel: PanelId, room: number): number {
    return Math.min(this.sizes[panel], room);
  }

  /** The sizes that are not a panel's first one: what the app keeps of them. */
  get resized(): Partial<Record<PanelId, number>> {
    const sizes: Partial<Record<PanelId, number>> = {};
    for (const panel of Object.keys(PANEL_SIZES) as PanelId[]) {
      if (this.sizes[panel] !== PANEL_SIZES[panel].initial) sizes[panel] = this.sizes[panel];
    }
    return sizes;
  }

  /** Puts every panel back to its first size. */
  resetSizes(): void {
    for (const panel of Object.keys(PANEL_SIZES) as PanelId[]) {
      this.sizes[panel] = PANEL_SIZES[panel].initial;
    }
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
  }
}

/** The system's colour scheme, as the starting theme. */
export function systemTheme(): Theme {
  return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light';
}
