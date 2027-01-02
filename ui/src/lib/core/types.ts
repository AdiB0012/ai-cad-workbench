// What the core answers through Tauri `invoke`, and the events it sends.
// Every name and shape here mirrors crates/acw-app/src/commands.rs and
// crates/acw-app/src/workbench.rs.

/** `app_info`: name, version and platform of the running app. */
export interface AppInfo {
  name: string;
  version: string;
  /** `windows`, `linux` or `macos`. */
  os: string;
  arch: string;
  /** Start time until the UI was usable (NF-06), once it reported ready. */
  start_ms: number | null;
}

/** The open project. */
export interface ProjectInfo {
  name: string;
  /** The project folder. */
  folder: string;
  /** The model's revision: what undo, redo and edits are based on. */
  revision: number;
  /** True when the files hold every committed edit. */
  saved: boolean;
  /** Why the last save did not work, until a save works again. */
  save_error: Failure | null;
  /** The project's default target, which every part without its own follows; `null` for none (F-800). */
  made_for: MadeFor | null;
  /** How fine its 3MF and STL exports are, and the choices (F-702). */
  resolution: ResolutionView;
}

/** How closely the triangles of an export follow the true surfaces (F-702). */
export type Resolution = 'fine' | 'standard' | 'coarse';

export interface ResolutionView {
  now: Resolution;
  /** Every resolution, the finest first. `max_error_mm`: the farthest a triangle may lie from the true surface. */
  choices: { id: Resolution; max_error_mm: number }[];
  /** The clearance hole of a common screw, from the project's own fit table; `null` while it is made for nothing. */
  hole: ScrewHole | null;
}

export interface ScrewHole {
  /** The screw's size, such as `M3`. */
  screw: string;
  screw_d_mm: number;
  /** The hole as the model has it. */
  hole_d_mm: number;
  /** The hole in a file of each resolution, as `choices` lists them: its flat sides, and the largest round pin that goes through. */
  cut: { sides: number; admits_mm: number }[];
}

/** What a part's files come to at one resolution. */
export interface ExportSize {
  id: Resolution;
  /** For this part: above what the resolution promises where the kernel cannot keep to it. */
  max_error_mm: number;
  triangles: number;
  bytes: { '3mf': number; stl: number };
}

/** A value as a tool takes it: a number in the field's unit, an expression, or a word. */
export type InputValue = string | number | boolean | null | { expr: string } | InputValue[] | { [key: string]: InputValue };

export interface FeatureView {
  id: string;
  /** What the feature is called: the name the user or the assistant gave it, or one made from the id (D-03). */
  name: string;
  /** The feature type from the feature graph, such as `extrude`. */
  kind: string;
  /** Left out of the rebuild (F-107). */
  suppressed: boolean;
  /** The inputs as the feature's add tool takes them, units in the names (`distance_mm`). */
  inputs: Record<string, InputValue>;
  /** Whether `set_feature` can change the inputs; every feature can be suppressed and moved. That of a part which follows another one is changed there. */
  settable: boolean;
  /** The inputs that are plain numbers, which `make_parameter` turns into parameters (F-102). */
  sizes: Size[];
  /** Why the feature exists (F-207); `null` when `intent.jsonl` lost its record, and the part then does not rebuild. */
  intent: IntentView | null;
  /** What it is in one line, for the project panel's list; `null` for a feature this version cannot read. */
  gist: Gist | null;
  /** The sizes the rules engine worked out for it, such as an insert's hole, which no input holds (F-503). */
  worked: WorkedSize[];
}

/** A size the rules engine worked out. Its `name` is the `field` that `explain_value` takes, with its unit: `diameter_mm`. */
export interface WorkedSize {
  name: string;
  value: number;
}

/** Whose step it was: the user's, the assistant's, a script's or another program's. */
export type SetByWhom = 'user' | 'ai' | 'script' | 'program';

/** Who set a value, and when (F-208). */
export interface SetBy {
  by: SetByWhom;
  /** RFC 3339 in UTC, the time of the step's entry in the History tab. */
  at: string;
  /** The step made a number that was there into a parameter. */
  made_parameter?: boolean;
  /** The reason given for the step. */
  reason?: string;
}

/** A reason as it was written down (F-207). */
export interface GivenReason {
  text: string;
  by: SetByWhom;
  at: string;
}

/** What a number is the sum of: `times` (1 when left out) the value of `what`. */
export interface NumberTerm {
  what: string;
  times?: number;
  value_resolved: number;
  sources?: string[];
}

/** A number that rules worked out, in the unit its name ends with. */
export interface WorkedNumber {
  name: string;
  value_resolved: number;
  from?: NumberTerm[];
}

/** A row of the fit table, as a number uses it. */
export interface UsedFit {
  value: string;
  table_mm: number;
  per_side_mm: number;
  at_mm?: number;
  /** Set when the user's calibration has not measured the value. */
  not_measured?: StandIn;
  sources?: string[];
}

/** A parameter that a value follows. */
export interface ParameterBehind {
  name: string;
  written: string;
  value_resolved?: number;
  unit?: 'mm' | 'deg' | '1';
  reason?: GivenReason;
  set_by?: SetBy;
}

/** What `explain_value` asks about: a feature's field, a check's limit or a parameter (Appendix A, 2.35). */
export type WhyQuestion = { part: string; feature: string; field?: string } | { part: string; check: CheckName } | { parameter: string };

/** Every record behind a value, as `explain_value` measures it. What does not apply is left out. */
export interface Explanation {
  written?: string;
  value_resolved?: number;
  unit?: 'mm' | 'deg' | '1';
  reason?: GivenReason;
  rule?: string;
  standard_part?: string;
  made_for?: string;
  numbers?: WorkedNumber[];
  fits?: UsedFit[];
  fit_source?: string;
  /** False: the fit is a published default, not the user's own print. */
  calibrated?: boolean;
  /** The user's own print corrected this feature alone. */
  corrected?: boolean;
  hook?: { strain_pct: number; repeated: boolean };
  /** The parameters the value follows, the nearest first. */
  parameters?: ParameterBehind[];
  /** Left out when the project's history does not tell. */
  set_by?: SetBy;
}

/** What a feature is, as the core works it out: the feature type, or what its inputs make of it. */
export const GISTS = [
  'sketch',
  'extrude',
  'cut',
  'slot',
  'revolve',
  'loft',
  'sweep',
  'fillet',
  'chamfer',
  'shell',
  'boolean',
  'pattern',
  'mirror',
  'mirror_image',
  'hole',
  'insert_hole',
  'thread',
  'nut_pocket',
  'bearing_seat',
  'standard_part',
  'component',
  'import',
  'pin',
  'pin_hole',
  'alignment_pin',
  'alignment_hole',
  'dovetail',
  'dovetail_slot',
  'snap_hook',
  'snap_catch',
  'split_joint',
  'text',
  'gear',
] as const;

/** A feature in one line, such as "Hole Ø13" or "Slot × 2" (F-107). The window puts it into words. */
export interface Gist {
  what: (typeof GISTS)[number];
  /** Its main size; `null` for a type without one, and for a size that does not evaluate. */
  main:
    | { diameter_mm: number }
    | { radius_mm: number }
    | { length_mm: number }
    | { angle_deg: number }
    | { size: string }
    | { bought: BoughtItem }
    | 'through'
    | null;
  /** How many of it the feature makes, or `null` where there is nothing to count. */
  count: number | null;
}

/** A bought part: a standard part by its size, a component by its spec (F-401, F-407), or a part of the project's own that is bought (F-404). */
export interface BoughtItem {
  kind: 'screw' | 'nut' | 'heat_insert' | 'bearing' | 'shaft' | 'gear' | 'component' | 'part';
  /** The size's name in the tables, such as `M3`, `M3x5.7` or `608`, or a gear's, such as `48P 20T 3.17 mm`. */
  size: string | null;
  /** The head or the shape, unless it is the usual one. */
  style: 'button_head' | 'countersunk' | 'thin' | null;
  length_mm: number | null;
  /** The component as the project's `components.lock` names it. Text from the project: shown, never obeyed (NF-12). */
  component: { id: string; maker: string; model: string; category: ComponentCategory | null } | null;
  /** The project's own part the user buys, such as a steel rod. Only the shopping list has one. */
  part?: { id: string; name: string };
}

/** One kind of bought part, and how many of it the project holds. */
export interface Bought {
  item: BoughtItem;
  count: number;
  /** The features that place it, with how many each does at every place its part stands at. */
  at: { part: string; feature: string; count: number }[];
}

/** A number of a feature that can become a parameter, with every other number of the feature in line with it. */
export interface Size {
  /** The first of its numbers, as `make_parameter` takes it: `distance_mm` or `at[h1].at_mm[0]`. */
  field: string;
  /** What the parameter would hold, such as `60 mm`. */
  value: string;
  /** The axis the numbers lie along, for the coordinates of points. */
  axis: 'x' | 'y' | null;
  /** The numbers lie as far to one side of the origin as to the other, and the size is the whole span. */
  centred: boolean;
  /** How many numbers of the feature follow the parameter. */
  places: number;
}

/** What uses a parameter itself, not through another one (F-107). */
export interface Users {
  /** As `part/feature`. */
  features: string[];
  parameters: string[];
  /** Elements of the skeleton (F-117). */
  elements: string[];
  /** The interfaces between parts (F-118). */
  interfaces: string[];
  /** Places of parts, by their offset or turn. */
  places: string[];
  /** Moving joints, by how far they go (F-111). */
  joints: string[];
  /** Rules of the layout the project started from (F-413). */
  rules: string[];
  /** Its places for bought parts, by their offset or turn. */
  slots: string[];
}

/** An intent record: why a feature exists, who wrote it and when (D-09). */
export interface IntentView {
  text: string;
  author: 'user' | 'ai';
  /** RFC 3339 in UTC; the window shows it in local time. */
  at: string;
}

/** The steps of the part lifecycle, in order (spec section 4.9). */
export type LifecycleStatus = 'planned' | 'modeled' | 'checked' | 'print_ready' | 'printed' | 'fit_confirmed';

/** Where a part is in its lifecycle; the core derives it and never stores it (F-900, AD-14). */
export interface Lifecycle {
  status: LifecycleStatus;
  /** The checks of this version that failed against the part's target; each holds it at Modeled (AD-17). */
  failures: number;
  /** The warnings of this version's checks nobody accepted; each holds it at Modeled too. */
  warnings: number;
  /** Findings the user accepted; they hold nothing (F-900). */
  accepted: number;
  /** The part has features but does not rebuild, so it is Planned. */
  failed: boolean;
  /** An earlier version was printed and this one was not (F-903). */
  outdated: boolean;
  /** The step after the status, and what blocks it (F-906). */
  next: NextStep;
}

/** A part's next step in the lifecycle, and what blocks it; the core derives both (F-906). */
export interface NextStep {
  /** The status the part reaches next; `null` once its fit is confirmed. */
  step: LifecycleStatus | null;
  /** What keeps the part from the step now, each by its cause. None: the step waits only for the user to take it. */
  blockers: Blocker[];
}

/** What keeps a part from its next step, by the cause the window jumps to (F-906). */
export type Blocker =
  /** The part does not rebuild; its fixes are the way on (F-214). */
  | { kind: 'does_not_rebuild' }
  /** The rebuild of this version has not come back; the checks wait for it. */
  | { kind: 'building' }
  /** The rebuild stopped without a result, and runs again only once the part changes; the part's checks say why. */
  | { kind: 'rebuild_stopped' }
  /** No target the checks can use (F-800). */
  | { kind: 'no_target' }
  /** A check found something on this version (AD-17). */
  | { kind: 'finding'; check: CheckName; outcome: 'warn' | 'fail' }
  /** A check has no result for this version yet: it waits, or could not measure. */
  | { kind: 'unchecked'; check: CheckName }
  /** The newest print of this version failed, and none came out (F-903). */
  | { kind: 'print_failed'; print: number }
  /** This version's print came out; its fit is not confirmed yet (F-904). */
  | { kind: 'fit_unconfirmed'; print: number }
  /** One of the pieces the part is printed in is not as far yet (F-803). */
  | { kind: 'piece'; part: string };

export interface PartView {
  id: string;
  /** What the part is called: the name the user or the assistant gave it, or one made from the id (D-03). */
  name: string;
  /** It is a component that stands in the project by itself: bought, and never printed, checked or planned (F-404). */
  bought: boolean;
  /** The user said that they buy this part of the project's own, such as a steel rod (F-404): it is changed like any other, and never printed or checked. */
  not_printed?: boolean;
  /** What the part is made for: its own target, or the project's default (F-800). */
  made_for: MadeFor | null;
  /** The saved model's estimated mass for that target (F-600); `null` until the rebuild is known, and without a target or a body. */
  weight: Weight | null;
  /** Where the part is in its lifecycle (F-900). */
  lifecycle: Lifecycle;
  /** The part's short names for faces, such as `top`, and the face name each stands for. */
  aliases: Record<string, string>;
  features: FeatureView[];
  /** The part's print records, newest first (F-903). */
  prints: PrintView[];
  /** The holes, seats and joints that do not fit by the newest print that shows them: a correction is due (F-904). */
  fits_off: string[];
  /** The part whose mirror image it is and which it follows: its features are that one's, and are changed there (F-101). */
  follows?: string;
  /**
   * The part it is printed as a piece of (F-803). A numbered piece takes its
   * shape from there and lists only the features of its own. Without a number
   * it is a loose pin or key that joins two pieces.
   */
  piece?: { of: string; number?: number };
  /** The pieces it is printed in, in the order of their numbers. Left out for a part that prints whole (F-803). */
  printed_as?: string[];
  /** Where it is cut then, as `split_part` takes it. */
  cuts?: CutAt[];
  /** Whether somebody picked one of them or a joint, which new cuts of the app's own would not keep. */
  cuts_picked?: boolean;
}

/** What the app does when a part is too big for its printer: nothing, ask, or split it by itself (F-804). */
export type SplitMode = 'off' | 'ask' | 'auto';

/** What the app does with a part that is too big for its printer (F-804): the core's splitting slice. */
export interface SplittingView {
  mode: SplitMode;
  /**
   * The part to split now, or `null` while none is too big, while something waits for the user, and for one they said
   * no to. `by_itself` says that the window splits it without a question.
   */
  offer: { part: string; by_itself: boolean } | null;
}

/** An axis of a part, as the tools name it. */
export type Axis3 = 'X' | 'Y' | 'Z';

/** One side of an earlier cut. */
export interface CutWithin {
  cut: string;
  side: 'before' | 'after';
}

/** A cut through a part that prints in pieces, as `split_part` takes it (Appendix A, 2.52). */
export interface CutAt {
  id: string;
  across: Axis3;
  at_mm: InputValue;
  /** Where it cuts, when that is not all the plane meets. */
  within?: CutWithin[];
  /** The joint somebody named for it, and what they asked of it. Left out while the app picks it. */
  joint?: JointKind;
  count?: number;
  screw?: string;
  flip?: boolean;
}

/** What `split_part` measured (Appendix A, 2.52). */
export interface SplitMeasure {
  part: string;
  /** None once the part is whole again. */
  pieces: { part: string; number: number; fits: boolean }[];
  cuts: { id: string; across: Axis3; at_mm: number; within?: CutWithin[] }[];
  joints: { cut: string; between: [string, string]; kind: JointKind; count: number }[];
  buy?: { what: 'screw' | 'heat_insert'; size: string; count: number }[];
  print?: { part: string; count: number }[];
}

/** A photo that waits for the record of its print (F-907): its file in the project and its size in pixels. */
export interface TakenPhoto {
  file: string;
  size_px: [number, number];
}

/** What the user sees of a print that went wrong (F-907). */
export type FailureCause = 'came_off' | 'corner_lifted' | 'sagged' | 'strings' | 'broke_along_layer' | 'broke_elsewhere';

/** The same as the user picks it: a part that does not fit did come out, so its record holds no failure. */
export type WentWrong = FailureCause | 'does_not_fit';

/** The photo of a failed print: its file in the project, and whether the folder lacks it, as after a clone. */
export interface PhotoView {
  file: string;
  missing: boolean;
}

/** A print of a part version that the user recorded (F-903). */
export interface PrintView {
  id: number;
  /** What the part was called when the print was recorded (D-03). */
  name: string;
  /** The part version it was printed from, by its first 8 digits, as exported file names show it. */
  version: string;
  /** When the user recorded it, in UTC as the core stamped it. */
  at: string;
  result: 'ok' | 'failed';
  /** The holes, seats and joints that were on the test piece it was (F-513); `null` for a print of the part. */
  test_piece: string[] | null;
  /** How many pieces of the part it was, where the user said so (F-511). */
  pieces: number | null;
  note: string | null;
  /** The target's name in `targets.lock` when it was recorded. */
  target: string;
  /** What it was printed with, or `null` when the record's values do not read as a target. */
  printed_with: TargetView | null;
  /** The part has changed since: its version now is another one (AD-14). A test piece is outdated once nothing it shows is drawn at that size any more. */
  outdated: boolean;
  /** The edit that made it so, by its name in the history (F-905); `null` while it is not outdated, or where no edit is known. */
  outdated_by: string | null;
  /** The print the user is asked to report on (F-904): one of the part's version now before a newer one of another. At most one print of the part, and the newest test piece of each hole or joint. */
  asks: boolean;
  /** Made on another printer or in another material than the part is made for now, so its fits are not the part's. */
  other_target: boolean;
  /** The holes, seats and joints the print shows as the part is drawn now (F-904). Empty for a failed print. */
  fits: FitRow[];
  /** What the user reported on features that have changed since. */
  past: PastFit[];
  /** The part has no hole by kind and no joint, so the user can say that it fits as a whole. */
  whole: boolean;
  /** The part is Fit confirmed by this print (F-900). */
  confirmed: boolean;
  /** What went wrong, where the user said so (F-907). */
  failure: { cause: FailureCause; photo: PhotoView | null } | null;
  /** The failed print of the part it was the next try after; `cause` is `null` where nobody said what went wrong. */
  answers: { id: number; at: string; cause: FailureCause | null } | null;
}

/** A hole, a seat or one side of a joint. */
export interface SideId {
  part: string;
  feature: string;
}

/** What a test piece is asked for (F-513). */
export interface TestPieceChoice extends SideId {
  /** Which hole or place of the feature; its first one without it. */
  point?: string | null;
  /** The other side of the joint, for one that could go into several; the likeliest without it. */
  with?: SideId | null;
}

/** A small block round a hole or a joint, to print before the part (F-513). Everything but `error` is empty where there is none. */
export interface TestPieceView {
  /** What goes onto the plate: the blocks, and the loose pin or key that goes with them. */
  blocks: {
    part: string;
    /** What it is cut round; `null` for a pin or a key, which prints whole. */
    feature: string | null;
    size_mm: [number, number, number];
    /** It hangs over, so it prints with supports. */
    supports: boolean;
    /** The block as it lies on the plate: a PNG file in base64 with nothing behind it. `null` when it cannot be drawn. */
    png: string | null;
  }[];
  /** What a print of it is reported on. `kind` is a hole's kind, such as `bearing_seat`, or a joint's feature type, such as `pin`. */
  tries: (SideId & { kind: string; size: string | null; drawn_mm: number })[];
  /** Every feature that could be the other side of the joint, the likeliest first. */
  others: SideId[];
  /** The other side, where it is made for another printer or material and so prints on a plate of its own. */
  left_out: SideId | null;
  /** Printer, nozzle, material and plate. */
  made_for: string | null;
  /** Why there is none. */
  error: ToolError | null;
}

/** How a hole, a seat or a joint of a print fits (F-904). */
export type FitVerdict = 'fits' | 'too_tight' | 'too_loose';

/** One hole, seat or joint of a print, and what the user said of it. */
export interface FitRow {
  feature: string;
  /** A hole's kind, such as `heat_insert` or `plain`, or a joint's feature type, such as `pin`. */
  kind: string;
  /** The standard size a hole by kind names, such as `M3`. */
  size: string | null;
  /** The size the user can measure, as it was drawn. */
  drawn_mm: number;
  /** Whether a measured size says how it fits: a lap's or a scarf's socket has one wall only. */
  measurable: boolean;
  /** Sized by the rules engine. A plain hole is not, and need not be reported. */
  sized: boolean;
  fit: FitVerdict | null;
  measured_mm: number | null;
}

/** What the user said of a feature that is no longer drawn as printed. */
export interface PastFit {
  feature: string;
  fit: FitVerdict;
  measured_mm: number | null;
}

export interface ParameterView {
  name: string;
  /** The expression as written (F-102). */
  expression: string;
  /** The value with its unit, when the expression evaluates. */
  value: string | null;
  /** Why it does not evaluate. */
  error: string | null;
  /** What its slider moves, and what stands in the way of deleting it. */
  used_by: Users;
  /** How long it is on the real thing, for a length of a project that is not as large (F-103). */
  full_size?: string;
  /** Whether it follows the project's scale. One that does not say so never does by itself. */
  to_scale?: ToScale;
}

/** A parameter `follows` the project's scale, or `can`. The vehicle's own measures are `proposed` to (F-103). */
export type ToScale = 'follows' | 'can' | 'proposed';

export interface History {
  /** What undo would take back, newest first. */
  undo: string[];
  /** What redo would make again, next first. */
  redo: string[];
  /** The timeline's stamp: another one says that it changed (architecture, "Timeline"). 0 without a project. */
  stamp: number;
  /** The project's earlier sessions are still being read. */
  reading: boolean;
}

/** Who made a change: the user, the assistant, a script, another program, or a fix the user picked (AC-05). */
export type ChangeSource = 'hand' | 'ai_turn' | 'script' | 'mcp_client' | 'recovery';

/** What an entry of the timeline changed of a part; no features when it was about the part as a whole. */
export interface Touched {
  part: string;
  features: string[];
}

/** What came of a part on a build plate that was printed (F-511). */
export interface PlatePrint {
  part: string;
  result: 'ok' | 'failed';
  pieces: number;
  version: string;
}

/** What an entry of the timeline is: a step of the undo history, the user's word on a print or a whole plate, or a file that was written. */
export type HistoryWhat =
  | { kind: 'change' }
  | { kind: 'print'; result: 'ok' | 'failed'; note: string | null; version: string; pieces: number | null }
  | { kind: 'plate'; plate: number; prints: PlatePrint[]; note: string | null }
  | { kind: 'test_piece'; note: string | null }
  /** The user kept a version (F-114): its id, and what it was called then. */
  | { kind: 'version'; version: string; name: string }
  | {
      kind: 'export';
      tool: string;
      /** For a plain export: an {@link ExportFormat}. */
      format: string | null;
      /** Its path in the project folder. */
      file: string | null;
      /** The slicer that opened it, or the program that took a print to the printer, if one did. */
      slicer: string | null;
    };

/** One entry of the timeline (F-213). */
export type HistoryEntry = HistoryWhat & {
  /** A higher one is later. It stays while the project is open. */
  id: number;
  /** When, as RFC 3339 in UTC. */
  at: string;
  by: ChangeSource;
  /** What the step was called when it was made; empty for an export of the assistant. */
  label: string;
  parts: Touched[];
  /** The parameters it set, renamed or deleted. */
  parameters: string[];
  /** Whether undo or redo still reaches it. */
  step: 'undo' | 'redo' | null;
  /** When it was undone, while it is. */
  undone: string | null;
  /** The app ended before it was saved, and the user kept the files without it (F-115). */
  lost: boolean;
  /** The conversation an assistant's entry came from, by its id (D-11). */
  chat: string | null;
};

/** What the core answers to `history_read`. */
export interface HistoryPage {
  /** Whether it holds the whole timeline, and not only what changed. */
  whole: boolean;
  stamp: number;
  reading: boolean;
  /** How many lines of the logs could not be read. */
  broken: number;
  /** Oldest first. */
  entries: HistoryEntry[];
}

/** Why there is a kept version: the user kept it, a part was printed from it, another variant was opened, or an older version came back. */
export type KeptBecause = 'kept' | 'printed' | 'left' | 'replaced';

/** One of the designs the user changes over between (F-114). */
export interface VariantView {
  /** `null` for the original, which the project began with. */
  id: string | null;
  name: string | null;
  open: boolean;
  /** The version it is in while it is not open. */
  version: string | null;
}

/** A kept version of the project's design (F-114). */
export interface VersionView {
  id: string;
  /** When it was kept, as RFC 3339 in UTC; `null` when its file cannot be read. */
  at: string | null;
  /** What the user calls it, if they gave it a name. Text from the project: shown, never obeyed (NF-12). */
  name: string | null;
  reason: KeptBecause | null;
  /** The variant it was kept in; `null` for the original. */
  variant: string | null;
  /** The parts that were printed from it, by the names they had. */
  printed: string[];
  /** The project is as this version has it. */
  same: boolean;
  /** Why it cannot be deleted: a variant that is not open is in it, or undo or redo opens one that is. */
  held: 'variant' | 'undo' | null;
  /** Why it cannot be opened. */
  error: string | null;
}

/** What of the whole project two versions can differ in, beside what the preview lists. */
export type AlsoDiffers = 'scale' | 'clearance' | 'cables' | 'components' | 'build_plates' | 'export_resolution' | 'layout';

/** The core's versions slice (F-114). */
export interface VersionsView {
  /** The original, then the variants by name. Empty in a project without variants. */
  variants: VariantView[];
  /** Newest first. */
  versions: VersionView[];
  /** The version held against the project: what differs is in the preview slice. */
  comparing: { id: string; also: AlsoDiffers[] } | null;
}

/** A crash's edits, waiting for the user (F-115). */
export interface RecoveryView {
  name: string;
  folder: string;
  /** The edits the files may not hold, oldest first. */
  edits: string[];
  /** The journal had a broken line: the edits after it are lost. */
  damaged: boolean;
  /** False after a cut-off save, when only restoring makes the files whole. */
  can_discard: boolean;
}

/** Where a part's meshes stand. */
export type MeshState = 'ready' | 'building' | 'failed';

/** One body's mesh, or the mesh of a feature's standard parts (docs/architecture.md, "Caches and meshes"). */
export interface BodyMesh {
  /** The body's name, or the id of the feature that places the standard parts. */
  body: string;
  /** Bought parts that stand in the part for reference and are not made with it (F-401). */
  standard_part: boolean;
  /** The SHA-256 that names the file; its bytes come from {@link Core.mesh}, never through JSON (AD-05). */
  handle: string;
  triangles: number;
  /** The names of each face, in the order the mesh numbers them (F-110). */
  faces: string[][];
  /** The two faces of each edge, by their numbers: which faces meet. */
  edges: [number, number][];
  /** An imported file whose surface ends somewhere: a cut through it has no inside to fill (F-109, F-704). */
  open?: true;
}

/** What the viewport shows of one part (F-109). */
export interface PartMesh {
  part: string;
  /** `building` while the part waits for its rebuild, still with the meshes it had. */
  state: MeshState;
  bodies: BodyMesh[];
  /** Why the part failed, or why a body has no mesh. */
  error: string | null;
}

/** What a selected thing is. */
export type SelectedKind = 'face' | 'edge' | 'part' | 'feature';

/** One selected thing, as the AI gets it (F-110). */
export interface Selected {
  part: string;
  kind: SelectedKind;
  /** `{face, expect?}` or `{edge: [face, face]}` as tools take them (Appendix B, 5), or a feature by its id; `null` for a part. */
  reference: { face: string; expect?: 'all' } | { edge: [string, string] } | { feature: string } | null;
}

/**
 * What the window clicked, for the core to name (F-110). Parts of one shape
 * share a mesh, so `part` says which of them the window shows there (F-109);
 * without it, the core takes the first.
 */
export type SelectTarget =
  | { face: { handle: string; face: number; part?: string } }
  | { edge: { handle: string; faces: [number, number]; part?: string } }
  | { part: { part: string } }
  /** All that these features made, together: those that place one kind of bought part. */
  | { features: { part: string; feature: string }[] }
  /** What an entry of the history changed: these features, or the whole part where they show nothing. */
  | { changed: Touched[] };

/** The languages of the texts a layout or a ready-made part brings into the project. */
export type TextLanguage = 'en' | 'de';

/** A layout a new project can start from (F-413), as `crates/acw-tools/src/layouts.rs` offers it. */
export interface LayoutOffer {
  id: string;
  name: string;
  about: string;
  /** The bought components it has a place for. */
  components: { slot: string; name: string; kinds: ComponentCategory[]; /** The one it proposes, by its name; `null` for none. */ proposed: string | null }[];
  /** What else the build needs. */
  needs: string[];
  /** The layout from above, in mm: X points forward and Y to the left. */
  picture: LayoutShape[];
  sources: Published[];
}

/** What a new project can start from, as `crates/acw-app/src/own_layouts.rs` answers it. */
export interface OfferedLayouts {
  /** The app's, then the user's, each of those with the name of its `file`. */
  layouts: (LayoutOffer & { file: string | null })[];
  /** The user's files that no project can start from, and why. */
  unusable: { file: string; why: string }[];
}

/** One thing of a layout's picture, as the box it takes up from above. */
export interface LayoutShape {
  kind: 'plate' | 'axle' | 'tyre' | 'gear' | 'slot';
  /** The slot it stands for. */
  slot: string | null;
  /** Its middle. */
  at_mm: [number, number];
  size_mm: [number, number];
}

/** A page something was published on. */
export interface Published {
  title: string;
  url: string;
}

/** The layout a new project starts from: what `start_layout@1` takes, and what the step is called in the history. */
export interface LayoutStart {
  input: { layout: string; language: TextLanguage };
  label: string;
}

/** The layout the open project started from (F-413). */
export interface LayoutView {
  name: string;
  slots: SlotView[];
  rules: RuleView[];
  /** Where its proportions were published. */
  sources: Published[];
}

/** A place for a bought component. */
export interface SlotView {
  id: string;
  name: string;
  kinds: ComponentCategory[];
  /** The component in it, by its id; `null` while it waits for one. */
  component: string | null;
  /** The part that brings it along, as a housing does; `null` for one that stands there by itself. */
  brought_by: string | null;
  /** While it waits: what a part holds that would do for it, and why that is not in it. */
  beside: BesideView | null;
  /** Why the component that was put into it by itself is not in its place any more: moved in Balance, for one. */
  moved: Pick<BesideView, 'why' | 'off_mm'> | null;
  /** The component of the library the layout proposes, by its id. */
  proposed: string | null;
  /** Its place as `place_part@1` takes it, without the component. */
  input: Record<string, InputValue>;
}

/** A component in a part that does not stand in the slot it could fill. */
export interface BesideView {
  component: string;
  part: string;
  /** `unseen`: it lies on a face, or a face holds the part, whose place only a built part shows. */
  why: 'off' | 'turned' | 'unseen';
  /** With `off`: how far from the slot it stands. */
  off_mm?: number;
}

/** A rule of the layout, such as that the wheels stay within the width. */
export interface RuleView {
  id: string;
  text: string;
  /** What is wrong, while it does not hold. */
  miss: RuleMiss | null;
  /** Why the user let go of it. It is checked no more. */
  left: string | null;
}

/** Why a rule does not hold. */
export type RuleMiss =
  /** A size or a distance is out of its bounds. */
  | { why: 'out'; is_mm: number; least_mm?: number; most_mm?: number }
  /** The component stands elsewhere than in its slot. */
  | { why: 'elsewhere'; slot: string }
  /** It cannot be worked out: something it names is gone or does not evaluate. */
  | { why: 'unreadable'; message: string };

/** A rule that a waiting change lets go of or takes up again. */
export interface RuleChange {
  rule: string;
  text: string;
  /** Why it goes; `null` when it is taken up again. */
  why: string | null;
}

/** What the window shows. Each slice has its own store in the UI. */
export interface Slices {
  project: ProjectInfo | null;
  parts: PartView[];
  parameters: ParameterView[];
  /** The bought parts of the whole project, each kind once (F-401, F-407). */
  bought: Bought[];
  /** The project's named planes, axes, points and spaces, by name (F-117). */
  skeleton: ElementView[];
  /** What parts share where they meet, by name (F-118). */
  interfaces: InterfaceView[];
  /** The places the parts stand at, by name (F-111). A part in no place is not in it. */
  places: PlaceView[];
  /** What turns, slides or swings between them, by name (F-111). */
  joints: JointView[];
  /** The car's steerings, by name (F-412). */
  steering: SteeringView[];
  /** The layout the project started from, with its slots and rules (F-413); `null` in one that started empty. */
  layout: LayoutView | null;
  /** Which placed parts run into each other or come too near (F-112). */
  collisions: CollisionsView;
  /** Whether the placed parts can be put together, and in which order (F-112, F-708). */
  assembly_order: AssemblyOrderView;
  /** The vehicle's wheelbase, tracks and ground clearance beside their limits (F-411). */
  vehicle: VehicleView;
  /** What the whole car weighs, where that sits, and its cables (F-406). */
  balance: BalanceView;
  /** What the parts run into while the joints move (F-113). */
  on_the_way: OnTheWayView;
  /** How each part lies on its target's plate (F-506, F-801). A part without a target that can be used is not in it. */
  plates: OnPlate[];
  /** Several parts on one plate: the project's build plates, and what is to be laid out on them (F-511). */
  build_plates: BuildPlatesView;
  /** The parts' sizes and masses, and what they are together (F-600). */
  analysis: Analysis;
  /** What to print and what to buy, with the user's prices (F-706, F-409). */
  shopping: ShoppingList;
  /** The project plan: what is to be built, in which order, and what to work on next (F-901). */
  plan: ProjectPlanView;
  /** What the user decided for the whole project, oldest first (F-212). */
  decisions: DecisionView[];
  /** The files the user brought in, the blueprints and the project's scale (F-700, F-709, F-103). */
  imports: ImportsView;
  history: History;
  /** The kept versions and the variants (F-114). */
  versions: VersionsView;
  recovery: RecoveryView | null;
  /** Each part in the model's order, as the viewport shows it. */
  meshes: PartMesh[];
  /** The selected faces, edges and parts, as named references (F-110). */
  selection: Selected[];
  /** The assistant panel's conversation (F-200). */
  chat: ChatView;
  /** The project's conversations, for the menu of earlier ones (D-11). */
  chats: ChatsView;
  /** Local-only mode and the connection log (F-304, NF-17). */
  privacy: PrivacyView;
  /** The programs from outside that may work in the app, such as the user's own Claude Code (F-310). */
  clients: ClientsView;
  /** Which providers have an API key in the OS keychain (F-306). */
  keys: KeysView;
  /** The adapter the assistant uses and what each adapter reaches (F-300). */
  models: ModelsView;
  /** The change that waits for the user's Accept or Reject, or `null` (F-205). */
  preview: PreviewView | null;
  /** The last failure, or the finding the user wants fixed, and the fixes the core found for it, or `null` (F-214, F-505). */
  fixes: FixesView | null;
  /** The best way to print a part with every change it needs, while the user looks at it, or `null` (F-505, F-506). */
  optimize: OptimizeView | null;
  /** Each printer and material's fit table, and the calibration coupon (F-501). */
  fits: FitsView;
  /** What the assistant's replies cost, the budgets and the prices (F-305). */
  costs: CostsView;
  /** What a test of each model takes, the one under way, and what the others gave (F-312). */
  benchmark: BenchmarkView;
  /** The built-in materials, the user's edits and the materials the user added (F-502). */
  materials: MaterialsView;
  /** The built-in printers, the ones imported from a slicer, and the one new projects start with (F-500). */
  printers: PrintersView;
  /** The component library: the built-in components, the user's edits and added ones (F-400). */
  components: ComponentsView;
  /** The maker's files of the component that is being added (F-403). */
  component_files: ComponentFilesView;
  /** What the open project and its parts can be made for (F-800). */
  targets: TargetChoices;
  /** Each part's print checks against its target, in the model's order (F-504, F-802). */
  checks: PartChecks[];
  /** How long the last rebuild took, or `null` until the project has rebuilt a part (NF-02). */
  rebuild: RebuildView | null;
  /** What the last change of target did, until the user closes the list, or `null` (F-805). */
  target_change: TargetChangeView | null;
  /** The first-run guide (spec section 7, "First run"). */
  first_run: FirstRunView;
  /** The slicer that opens the user's parts, and what else could (F-509). */
  slicer: SlicerInUse;
  /** What each part takes to print, as the slicer works it out, and what filament costs (F-510). */
  slicing: SlicingView;
  /** The print dialog, or `null` while it is closed (F-807). */
  print: PrintDialogView | null;
  /** What the app does with a part that is too big for its printer, and the one it would split now (F-804). */
  splitting: SplittingView;
  /** How the run of the app before this one ended, when it did not end as it should, until the user closes the notice (F-121). */
  last_run: LastRunView | null;
  /** The projects opened last, for the start page and the project menu (ACW-96). */
  recent: RecentView;
  /** How the user left the panels, for the next start. */
  panel: PanelView;
}

/** The project plan as `plan.json` keeps it and `set_project_plan` takes it: every entry, in the order to work in (F-901). */
export interface ProjectPlan {
  items?: PlannedItem[];
  questions?: PlannedQuestion[];
}

/** A part to build, or a task such as a test print. */
export interface PlannedItem {
  /** The part's id, also while the part does not exist. A task has one of its own. */
  id: string;
  /** What it is called, while no part with this id says so. */
  name?: string;
  task?: boolean;
  /** The entries it needs first. */
  needs?: string[];
  note?: string;
  /** The user ticked the task off. */
  done?: boolean;
}

/** A question the build has to answer, with the answer proposed for it. It is open while it has no answer. */
export interface PlannedQuestion {
  id: string;
  question: string;
  proposal: string;
  /** The entries that wait for the answer. */
  blocks?: string[];
  answer?: string;
}

/** The project plan with where each entry stands, worked out by the core (F-901, F-906, AD-14). Empty while there is none. */
export interface ProjectPlanView {
  items: PlanItemView[];
  questions: PlanQuestionView[];
  /** The entries to work on now, the first one first: not finished, and nothing holds them. */
  next: string[];
  /** The project's parts that the plan does not name. */
  unplanned: string[];
}

export interface PlanItemView {
  id: string;
  /** What it is called: a part of the project by its own name (D-03). */
  name: string;
  /** The name the plan holds, as `set_project_plan` takes it back. */
  planned_name: string | null;
  task: boolean;
  needs: string[];
  note: string | null;
  done: boolean;
  /** The part's status, `planned` while it does not exist; `null` for a task (F-900). */
  status: LifecycleStatus | null;
  /** The part exists in the project. */
  exists: boolean;
  /** Nothing is left to do. */
  finished: boolean;
  /** The entries it waits for. */
  waits_for: string[];
  /** The open questions it waits for. */
  asks: string[];
}

export interface PlanQuestionView {
  id: string;
  question: string;
  proposal: string;
  blocks: string[];
  answer: string | null;
}

/** Something the user decided for the whole project, such as "always M3" (F-212, D-17). */
export interface DecisionView {
  decision: string;
  why: string | null;
  /** When it was made or last reworded, in UTC; empty when the file does not say. */
  made: string;
  /** The user made it on this computer, or confirmed it here. One that is not theirs came with the project, and the assistant does not know it (NF-12). */
  own: boolean;
}

/** A decision as `set_decisions` takes it, which gets the whole list. */
export interface DecisionInput {
  decision: string;
  why?: string;
}

/** What the project brought in (F-700, F-704). Names, sources and licenses are text from outside (NF-12). */
export interface ImportsView {
  /** How large the project is beside the real thing: 7 for 1:7 (F-103). */
  one_to: number;
  /** A size of the model follows it, so another one moves more than what was brought in. */
  followed: boolean;
  files: ReferenceFile[];
  blueprints: BlueprintView[];
  /** The lines the user traced on them, by part. */
  traces: TraceView[];
}

/** A file the project holds, by what its owner said of it (F-709). */
export interface ReferenceFile {
  /** Its name in the project: the hash of its bytes and what it is. */
  file: string;
  /** What it was called on the user's disk. */
  name: string;
  bytes: number;
  /** An image's width and height. */
  size_px: [number, number] | null;
  source: string | null;
  license: string | null;
  /** Whether its license lets the user pass it on. */
  may_share: boolean;
  /** The project's folder lacks it. */
  missing: boolean;
  /** The parts that hold an import of it. */
  parts: string[];
}

/** An image on a plane, as `set_blueprint` takes it. What it can leave out is left out where it says nothing. */
export interface Blueprint {
  file: string;
  plane: BasePlane;
  offset_mm?: number;
  /** Read from behind the plane. */
  reverse?: boolean;
  turn_deg?: number;
  from_px: [number, number];
  to_px: [number, number];
  apart_mm: number;
  /** `apart_mm` is that of the real thing, so the project's scale applies. */
  full_size?: boolean;
  at_mm?: [number, number];
  opacity_pct: number;
  locked?: boolean;
}

export type BasePlane = 'XY' | 'XZ' | 'YZ';

/** Where an image lies: its corner at the left and top, and the ways its two edges run from there. */
export interface Sheet {
  corner_mm: Vec3;
  right: Vec3;
  down: Vec3;
  mm_per_px: number;
}

export interface BlueprintView {
  id: string;
  blueprint: Blueprint;
  sheet: Sheet;
}

/** The edge of a body that a line on a blueprint traces: the upper and the lower one on a side view, a side on a top view, and half the outline on a front view. */
export type TraceEdge = 'top' | 'bottom' | 'side' | 'other_side' | 'front';

/** A line the user traced on a blueprint (F-700, F-101). */
export interface TraceView {
  part: string;
  /** Its sketch. */
  feature: string;
  edge: TraceEdge;
  /** The blueprint to draw it anew on, or `null` once that is gone. */
  blueprint: string | null;
  /** The places it runs through, in pixels of that image. */
  points_px: [number, number][];
  /** Places all along it, in the part, to draw it by. */
  curve_mm: Vec3[];
  /** The bodies that follow it, by their lofts: the largest distance between the two, and where on the line that is. */
  bodies: { feature: string; off_mm: number; at_mm: Vec3 }[];
  /** Whether a body has its shape from it. A line in the front view gives the sections their outline, so no distance belongs to it. */
  followed: boolean;
}

/** A file the user picked to bring in, as the core read it (F-700). */
export interface PickedFile {
  file: string;
  name: string;
  bytes: number;
  size_px: [number, number] | null;
  model: PickedModel | null;
  drawing: PickedDrawing | null;
  /** The project listed it and lacked it, and has it again: there is nothing to ask. */
  restored: boolean;
}

/** What a STEP, 3MF, STL or OBJ file holds. The numbers of the last two are taken for millimetres. */
export interface PickedModel {
  size_mm: Vec3;
  solids: number;
  faces: number;
  triangles: number;
}

/** The outlines an SVG or DXF file holds, in its own units and about the middle of the box round them (F-701). */
export interface PickedDrawing {
  size: [number, number];
  /** The same without the outline round all others, the first of `loops`, or `null` without one. */
  inside: [number, number] | null;
  /** How long a unit of the file is, or `null` where it does not say. */
  unit_mm: number | null;
  curves: number;
  /** Each outline as a sketch keeps it (Appendix B, "Drawings"). */
  loops: string[];
  /** What cannot be used and still has a place, for the picture. */
  left: string[];
  /** How many things of each kind cannot be used, such as `text`. */
  left_out: Record<string, number>;
}

/** The sections of the project tree that fold (spec section 7, "Layout"), in their order. */
export const TREE_SECTIONS = ['layout', 'parts', 'components', 'features', 'prints', 'parameters', 'imports', 'decisions'] as const;
export type TreeSection = (typeof TREE_SECTIONS)[number];

/** The panels the user can resize (spec section 7, "Layout"). */
export type PanelId = 'project' | 'assistant' | 'checks';

/** How the user left the panels. The window takes it once, at its start, and tells the core of each change. */
export interface PanelView {
  /** The sections of the project panel that are folded away. */
  closed: TreeSection[];
  /** The size of each panel the user resized, in CSS pixels. */
  sizes: Partial<Record<PanelId, number>>;
}

/** What the last change that rebuilt something took (NF-02). A change that needs no rebuild, such as most undos, leaves it. */
export interface RebuildView {
  ms: number;
  /** How many parts were rebuilt. */
  parts: number;
  /** The geometry kernel started for it, which takes longer than most rebuilds. */
  with_start: boolean;
}

/** A run of the app that did not end as it should (F-121). */
export interface LastRunView {
  /** When it started, as RFC 3339 in UTC. */
  started: string;
  /** The app noted a crash. Without one, something else ended it, such as the computer going off. */
  crashed: boolean;
}

/** What only the window knows about itself, for a problem report (F-121). */
export interface WindowInfo {
  language: string;
  width: number;
  height: number;
  /** How many of the screen's pixels one of the window's has. */
  scale: number;
  /** The graphics card, as the browser engine names it; empty without one. */
  graphics: string;
}

/** A problem report before it is saved: the core saves exactly these texts (F-121). */
export interface ReportView {
  /** The report's texts, whole, by their path in the zip file. */
  files: { name: string; text: string }[];
  /** What comes along when the user wants the project in it too; `null` while none is open. */
  project: ReportProject | null;
  /** Whether the saved API keys were looked for word for word; the keychain may not answer. */
  keys_checked: boolean;
}

/** The project's part of a problem report. */
export interface ReportProject {
  name: string;
  /** The files that come along, from the project folder. */
  files: string[];
  bytes: number;
  /** The project's other files, which stay out: pictures and models, and what is over the limit. */
  left_out: string[];
}

/** A saved problem report. */
export interface SavedReport {
  bytes: number;
}

/** The projects opened last, as this computer's library keeps them (ACW-96). */
export interface RecentView {
  /** The last opened first. */
  items: RecentItem[];
  /** Why the list is not kept, while it is not. */
  error: string | null;
}

export interface RecentItem {
  /** The project's folder, which names the entry in commands. */
  folder: string;
  name: string;
  /** When it was last opened, as RFC 3339 in UTC. */
  opened_at: string;
  /** When it was opened the time before; `null` for one not opened since the app started, or opened the first time (F-901). */
  opened_before: string | null;
  /** Names its picture's content, which `recent_picture` answers; `null` while it has none. */
  picture: string | null;
  /** The folder holds no project, or cannot be reached. */
  missing: boolean;
}

/** A slicer that opens a part with one click, as the settings name it (F-509). */
export type SlicerApp = 'bambustudio' | 'orcaslicer' | 'prusaslicer';

/** What opens the user's parts, as the core's last look at this computer found it (F-509). */
export interface SlicerInUse {
  /** Whether the app has looked for slicers yet; it does so at its start. */
  looked: boolean;
  /** The slicers found on this computer. */
  found: { app: SlicerApp; name: string }[];
  /** What the user picked in Settings; `null` until then, when the first one found is in use. */
  chosen: ChosenSlicer | null;
  /** The name of the slicer that opens the parts; `null` when there is none. */
  in_use: string | null;
  /** Whether Bambu Connect is there, which takes a sliced plate to the printer (F-807). */
  connect: boolean;
  /** The threshold angle to set there for a part that prints with supports, in degrees from the level; `null` before the first look. */
  support_angle_deg: number | null;
}

/** The slicer the user picked: one the app found, or a program they pointed at. */
export interface ChosenSlicer {
  /** `null` for a program the user pointed at. */
  app: SlicerApp | null;
  /** Its name; empty for a program that cannot be used. */
  name: string;
  /** The path of the program the user pointed at. */
  program: string | null;
  /** Why it cannot be used now; the first slicer found stands in for it. */
  problem: 'missing' | 'not_a_program' | 'not_executable' | null;
}

/** What the core keeps of the first-run guide; its steps show the other slices. */
export interface FirstRunView {
  /** Whether the guide is open: from the app's first start until the user closes it, and when they open it again. */
  open: boolean;
  /** Whether the user picked the printer new projects start with (F-500). */
  printer_picked: boolean;
  /** Seconds from the first start to the first Print-ready part (NF-18, AC-16); `null` until then. */
  printable_s: number | null;
}

/** A print check, as `check_printability@1` names it (F-504, F-802). */
export type CheckName =
  | 'overhang'
  | 'horizontal_hole'
  | 'bridge'
  | 'island'
  | 'trapped_volume'
  | 'min_wall'
  | 'smallest_feature'
  | 'text_size'
  | 'tooth_size'
  | 'sharp_corner'
  | 'build_volume';

/** How a print check came out: the issues panel's green, yellow and red. A note is no finding and holds nothing. */
export type PrintCheckStatus = 'pass' | 'note' | 'warn' | 'fail';

/** One check's result, with what was measured and the limit it was measured against. */
export interface CheckResult {
  check: CheckName;
  status: PrintCheckStatus;
  value_mm?: number;
  limit_mm?: number;
  /** How many there are: islands, closed hollows that need support, or sharp corners. */
  count?: number;
  /** The overhang check's steepest overhang, from the vertical. */
  angle_deg?: number;
  /** The overhang check's limit, from the vertical. */
  limit_deg?: number;
  /** The faces past the limit, by name, sorted. Shown as text (F-810). */
  faces?: string[];
  /** How many more faces are past the limit that no feature named; left out for none. */
  unnamed_count?: number;
  /** build_volume, on a fail: how far the part's box reaches past the usable volume along X, Y and Z, as the part lies on the plate. */
  excess_mm?: number[];
  /** build_volume: the part's bounding box as it lies on the plate, along X, Y and Z. */
  size_mm?: number[];
  /** build_volume: the usable volume of the target's printer along X, Y and Z. */
  usable_mm?: number[];
  /** build_volume, on a warning: the exclusion zones that leave the box no place on the plate. Shown as text (F-810). */
  zones?: string[];
  /** build_volume: how far the part is turned about Z for it to fit, in degrees, counter-clockwise from above; left out when it is not. */
  turn_deg?: number;
}

/** How far a part's checks have come. */
export type ChecksState = 'checked' | 'checking' | 'unchecked';

/** A check that could not run because the target lacks what it measures against, such as a line width. */
export interface NotChecked {
  check: CheckName;
  /** The core's own words. */
  reason: string;
}

/** A finding the user answered for, as the part has it now (F-900). */
export interface AcceptedWarning {
  check: CheckName;
  /** Why, in the user's own words. Shown as text (F-810). */
  reason: string | null;
  /** The part prints that way only with support, so the slicer must have it turned on. */
  supports: boolean;
  /** It is covered since the user prints the whole part with supports, and not since they accepted this warning. */
  whole_part: boolean;
}

/** One part's checks (D-10). */
export interface PartChecks {
  part: string;
  state: ChecksState;
  /** What the checks measure against; `null` while the part is made for no printer. */
  made_for: MadeFor | null;
  results: CheckResult[];
  /** The checks that could not run, each with why. */
  not_checked: NotChecked[];
  /** The findings among the results that the user answered for (F-900): the warnings they accepted, and what supports hold on a part they print with them. */
  accepted: AcceptedWarning[];
  /** Whether the user prints the part with supports. */
  with_supports: boolean;
  /** The worst status, with a finding the user answered for no worse than a note. */
  worst: PrintCheckStatus | null;
  /**
   * Why a check has no result: `no_target`, `target_unusable`, `not_built`,
   * `rebuild_stopped`, `check_failed`, `worker_failed` or `orientation_lost`, with the core's own wording.
   */
  error: Failure | null;
  /** A note, not a check: the part's fit-table numbers come from a default table or an older calibration (F-501). */
  fits: FitFlag | null;
  /** Notes too: the features whose correction from a print does not hold at the size they have now (F-904). */
  waiting_corrections: WaitingCorrection[];
  /** Notes too: the bought components in the part whose sizes nobody has measured, or which the library holds otherwise by now (F-402, F-414). */
  components: ComponentNote[];
  /** How the part lies on the plate, and the ways to lay it down (F-506). */
  orientation: OrientationView;
}

/** An axis of the model. */
export type Axis = 'X' | 'Y' | 'Z';

/** How a part lies on the plate, and how it could (F-506). */
export interface OrientationView {
  /** The face it was laid on. */
  face: string | null;
  /** The direction of the model that points up, for a part that lies on no named face: `+Z` as modeled. */
  up: string | null;
  /** The axis the user named as the main load; `null` while the part's shape says it. */
  load: Axis | null;
  /** Why it cannot lie on `face`, in the core's words. */
  lost: string | null;
  /** The best few ways, the best first, with the part as modeled and the way it lies now. Empty while they are not scored. */
  ways: OrientationWay[];
  /** Whether the first of `ways` is worth turning the part for. */
  better: boolean;
  /** Whether the ways wait for the worker. */
  scoring: boolean;
}

/** One way to lay a part on the plate, with its points out of 100, as `score_orientations@1` gives it. */
export interface OrientationWay {
  /** The flat face that lies on the plate. */
  face?: string;
  /** The direction of the model that points up, when it is along an axis. */
  up?: string;
  /** The weighted sum of the four points below, and less for a way that does not hold. */
  score: number;
  support_score: number;
  strength_score: number;
  surface_score: number;
  bed_score: number;
  /** The steepest overhang, from the vertical. */
  overhang_deg: number;
  support_mm3: number;
  /** What lies flat on the plate. */
  contact_mm2: number;
  /** Whether it stays on the plate by itself: not with nothing flat on it, and not when it stands too tall on too small a foot. */
  holds: boolean;
  /** The part's box as it prints: X and Y on the plate, Z up. */
  size_mm: [number, number, number];
  /** Whether it fits the target's usable volume. */
  fits: boolean;
  /** Whether the part lies this way now. */
  chosen: boolean;
}

/** Why a part's fit-table numbers are flagged (F-501). */
export interface FitFlag {
  /** The features whose numbers came from the fit table, by id, in the part's order. */
  features: string[];
  /**
   * Where they came from, such as `default:bambu-lab-p1s/pla`, `corrected:…`
   * for a default table corrected from the user's prints (F-904), or
   * `estimated:…` for a calibration that has not measured `open` yet.
   */
  fit_source: string;
  /** The values of the calibration that the features use and the coupon has not measured. Empty on any other table. */
  open: FitValue[];
  /** The material the table is for, by name: for a material the user added, the built-in one to calibrate. */
  material: string;
  /** The table was measured on the user's printer: the flag then says that the library holds another calibration. */
  calibrated: boolean;
  /**
   * The targets to name to `apply_calibration`: the part's, and each other
   * one that takes the same calibration. Empty while the library holds none
   * for the part, or its target breaks a rule.
   */
  ready: string[];
  /** What they move to is a default table corrected from the user's prints, not a calibration (F-904). */
  ready_corrected: boolean;
}

/** A feature whose correction from the user's print was made at another size than it has now, so it takes none (F-904). */
export interface WaitingCorrection {
  /** The feature, by id. Shown as text (F-810). */
  feature: string;
  /** The size the correction was made at, and the one the design gives the feature now, in mm. */
  made_at_mm: number;
  now_mm: number;
  /** It takes the fit table's value meanwhile; a plain hole takes none and is drawn as designed. */
  from_table: boolean;
}

/** What to know about one component of a part (F-402, F-414). */
export interface ComponentNote {
  /** Its id in the library. */
  component: string;
  /** Its maker and name. Shown as text (F-810). */
  name: string;
  /** The features that place it, in the part's order. */
  features: string[];
  /** The sizes nobody has measured, as the project keeps them. */
  unmeasured: Unmeasured[];
  /** The library holds other sizes for it: setting a feature's `component` again takes them. */
  newer: boolean;
}

/** One number `apply_calibration` changed, in mm (F-501). */
export interface CalibrationSize {
  part: string;
  feature: string;
  /** Such as `diameter_mm` or `neck_mm`. */
  size: string;
  was_mm: number;
  now_mm: number;
}

/** A target `apply_calibration` moved, and the table it took. */
export interface MovedTarget {
  target: string;
  /** The printer and material, as a person reads them. */
  made_for: string;
  was: string;
  fit_source: string;
}

/** What `apply_calibration` measures: the targets it moved, the parts and the numbers it changed. */
export interface CalibrationMeasure {
  targets: MovedTarget[];
  parts: string[];
  sizes: CalibrationSize[];
}

/** What the last change of target did, by what the parts were and are made for (F-805). */
export interface TargetChangeView {
  /** The model's revision that made it. */
  revision: number;
  groups: TargetGroup[];
}

export interface TargetGroup {
  /** Other choices, the same ones on another fit table, or the same ones with other values. */
  kind: 'target' | 'fit_table' | 'values';
  was: MadeFor | null;
  now: MadeFor | null;
  /** Where the fit tables came from, such as `default:bambu-lab-p1s/pla`, for the kind `fit_table`. */
  fits: { was: string; now: string } | null;
  parts: RetargetedPart[];
}

/** What a change of target did to one part. */
export interface RetargetedPart {
  part: string;
  /** `null` when its checks had not ended before the change. */
  before: Standing | null;
  /** `null` while its checks run. */
  after: Standing | null;
  status_changed: boolean;
  /** The checks that came out otherwise than before. */
  checks: CheckChange[];
  /** Why a check has no result now, unless that is how it was before. */
  error: Failure | null;
  /** Its geometry changed too, so its status and checks are not the target's doing alone. */
  edited: boolean;
  sizes: CalibrationSize[];
  /** The way the part prints best, as the old and the new target score it, when the new one makes it another (F-506). */
  best: { was: OrientationWay; now: OrientationWay } | null;
}

/** A part's lifecycle status with its notes, as the project tree words it (F-900). */
export type Standing = Pick<Lifecycle, 'status' | 'failures' | 'warnings' | 'accepted' | 'failed' | 'outdated'>;

export interface CheckChange {
  check: CheckName;
  /** `null` when it had no result before. */
  was: PrintCheckStatus | null;
  /** `null` when the new target lacks what it measures against. */
  now: CheckResult | null;
}

/** One hole, seat or joint that `propose_fit_correction` corrects for its part alone (F-904). */
export interface FeatureCorrection {
  feature: string;
  fit: FitVerdict;
  measured_mm?: number;
  /** The print it was reported on. */
  record: number;
  /** The fit value that decides its size: `press`, `sliding`, `loose` or `hole_shrink`. */
  value: string;
  was_per_side_mm: number;
  now_per_side_mm: number;
  was_mm: number;
  now_mm: number;
}

/** The same correction in the fit table, which the user makes for every part that uses it. */
export interface FitTableCorrection {
  fit_source: string;
  values: { value: string; was_mm: number; now_mm: number }[];
  /** The part's reported features the corrected table makes right. */
  corrects: string[];
  /** Those it does not, each with why. */
  leaves: { feature: string; why: string }[];
  targets: string[];
  parts: string[];
  sizes: CalibrationSize[];
}

/** What `propose_fit_correction` measures. */
export interface CorrectionMeasure {
  part: string;
  made_for: string;
  this_part: FeatureCorrection[];
  fit_table?: FitTableCorrection;
  /** Why the fit table cannot take it, in the core's words. */
  no_fit_table?: string;
  recommended: 'this_part' | 'fit_table';
}

/** A feature, by its part and id. */
export interface FeaturePlace {
  part: string;
  feature: string;
}

/** A size a fix changes: a feature's own, or the parameter it is. */
export interface FixSize {
  part?: string;
  feature?: string;
  parameter?: string;
  /** `radius`, `distance`, `distance2` or `thickness`, or of a sketch's shape `width`, `length`, `d`, `across_flats` or `corner_radius`; `value` for a parameter. */
  field: string;
  was_mm: number;
  value_mm: number;
  /** The expression the number takes the place of, such as `wall / 2`: the size no longer follows it. */
  expression?: string;
}

/** What a fix does, as data: the window words it in the user's language (NF-19). */
export type FixAction =
  | { kind: 'smaller'; sizes: FixSize[] }
  /** The parameter that was changed goes only a part of the way; no unit for a plain number, such as a count. */
  | { kind: 'nearer'; parameter: string; was: number; value: number; unit?: 'mm' | 'deg' }
  | { kind: 'repick'; features: string[]; reference: string; face: string }
  | { kind: 'all_pieces'; feature: string; reference: string }
  | { kind: 'order'; feature: string; place: 'before' | 'after'; other: string }
  | { kind: 'remove'; features: FeaturePlace[] }
  // For two sides of a part that meet only along an edge (F-101): other sizes, or more material at one side of a drawn rectangle.
  | { kind: 'join'; sizes: FixSize[] }
  | { kind: 'grow'; face: string; by_mm: number }
  // For a smooth loft that runs through itself (F-101).
  | { kind: 'straighten'; feature: string }
  // For what a print check finds (F-505).
  | { kind: 'roof'; holes: string[]; shape: 'teardrop' | 'flat' }
  | { kind: 'chamfer'; fillets: string[] }
  | { kind: 'thicker'; sizes: FixSize[] }
  /** `holes` get a layer to drill out, `seats` a shoulder in steps; one of the two may be left out. */
  | { kind: 'bridge'; holes?: string[]; seats?: string[] }
  | { kind: 'turn'; face?: string; up?: string }
  // What "Optimize for printing" adds: a radius in sharp inside corners across the main load, or a chamfer where one would hang over, and the chamfer at the plate.
  | { kind: 'round'; corners: number; mm: number; bevel: boolean }
  | { kind: 'foot'; edges: number; mm: number }
  // For a print that went wrong (F-907): another material, with the heat each stands and what each holds across its layers, or several changes of one kind.
  | { kind: 'material'; id: string; was: string; name: string; was_heat_c: number | null; heat_c: number | null; was_z_mpa: number; z_mpa: number; care: FilamentCare[] }
  | { kind: 'together'; actions: FixAction[] };

/** Why a change of the design answers a failed print (F-907). */
export type PrintRemedy = 'wider_foot' | 'foot_chamfer' | 'less_warp' | 'shape' | 'no_overhang' | 'along_layers' | 'round_corners' | 'thicker_walls' | 'stronger';

/** A cause of a failed print that no change of the design cures (F-907). */
export type OutsideCause =
  | 'dirty_plate'
  | 'first_layer'
  | 'wrong_plate'
  | 'cold_bed'
  | 'no_brim'
  | 'draught'
  | 'strong_fan'
  | 'no_supports'
  | 'weak_fan'
  | 'too_fast'
  | 'too_hot'
  | 'too_cold'
  | 'wet_filament'
  | 'retraction'
  | 'worn_nozzle'
  | 'clogged_nozzle'
  | 'few_walls';

/** A print that went wrong, and what is not the design (F-907). */
export interface FailedPrintView {
  part: string;
  record: number;
  /** When it was recorded, in UTC. */
  at: string;
  cause: FailureCause;
  note: string | null;
  photo: PhotoView | null;
  /** The part has changed since: the changes are tried on it as it is now. */
  changed: boolean;
  /** The rules know a change of the design for this at all. */
  may_be_the_design: boolean;
  /** The main load the changes go by, where the failure is about one; `named` by the user, or the part's longest side, which takes the most of it. */
  load: { axis: 'X' | 'Y' | 'Z'; named: boolean } | null;
  /** The causes outside the design, the likeliest first. */
  outside: { what: OutsideCause; at: 'slicer' | 'printer' | 'filament'; sources: Source[] }[];
  /** What the changes leave alone, and why. */
  left: LeftAlone[];
}

/**
 * A fix the core tried and that rebuilds (F-214). `change` says what becomes
 * of the refused change: made with a better value or face, made after the
 * fix, or left out. Without a change there is none. `result` is what the
 * print check that found something says after the fix (F-505).
 */
export type Fix = FixAction & {
  change?: 'corrected' | 'kept' | 'dropped' | null;
  result?: CheckResult;
  /** Why it answers a failed print, the warning it brings to the part, and where the rule was published (F-907); left out for anything else. */
  remedy?: PrintRemedy;
  brings?: CheckResult;
  sources?: Source[];
};

/** The fixes slice: what failed, what a print check found or which print went wrong, and what the core offers for it (F-214, F-505, F-907). */
export interface FixesView {
  /** What failed, and where; `null` for a finding. */
  error: ToolError | null;
  /** The finding of a print check the user wants fixed; `null` for a failure. */
  finding: { part: string; result: CheckResult } | null;
  /** The print that went wrong; `null` for anything else (F-907). */
  print: FailedPrintView | null;
  /** The hand edit that was not made, as the history would have named it; `null` for a finding, and for a part that was broken when its project opened. */
  change: string | null;
  /** The fixes found so far: three at most, and for a print one of each kind. */
  fixes: Fix[];
  /** Whether the core still looks for more. */
  searching: boolean;
  /** Why not every fix of a finding was tried or shown, in the core's words; left out when all was well. */
  stopped?: string;
  /** The fix whose preview the viewport shows, by its place in `fixes`. */
  previewing: number | null;
}

/** A change of an optimization, which the user may leave out. */
export type OptimizeChange = FixAction & {
  /** The same in one plain English sentence. */
  label: string;
  /** The print check whose finding it is for; left out for the chamfer at the plate, which no check asks for. */
  check?: CheckName;
  /** Which of the changes before it, by place, it cannot do without. */
  needs: number[];
};

/** What an optimization leaves alone, and why. */
export type LeftAlone =
  /** A size that other parts, or their places, go by. */
  | { kind: 'shared'; feature: string; field: string; mm: number; expression: string; parts: string[]; layout: boolean }
  /** A change that would change or move other parts. */
  | { kind: 'moves'; change: FixAction; parts: string[] }
  /** A change that would put the part in the way of another. */
  | { kind: 'clashes'; change: FixAction }
  /** The corners and the edges on the plate of features whose size is a fit. */
  | { kind: 'fitted'; features: string[] }
  /** An inside corner between two faces: a screw's washer needs the room, or no rounding fits. */
  | { kind: 'corner'; faces: [string, string]; washer: boolean }
  /** The edges on the plate: a chamfer would leave too little of the part there. */
  | { kind: 'foot' };

/** One way to lay a part down, with every change it needs there. */
export interface OptimizeChoice {
  /** How the part scores laid so, as it is, and with every change. */
  way: OrientationWay;
  after: OrientationWay;
  /** Whether the part has to be turned for it. */
  turned: boolean;
  /** Whether anything here is needed; else its changes are only good practice. */
  needed: boolean;
  changes: OptimizeChange[];
  left: LeftAlone[];
  /** What the checks still find with every change. */
  open: CheckResult[];
}

/** The optimize slice: the ways to lie the core tried for a part, each with its changes, and what the user picked of them (F-505, F-506). */
export interface OptimizeView {
  part: string;
  searching: boolean;
  /** How many ways were tried with their changes, and how many are to be; the second is 0 until that is known. */
  tried: number;
  to_try: number;
  /** How many ways to lie were compared by their score. */
  compared: number;
  /** How the part lies now; `null` for one that cannot lie as it was laid. */
  now: OrientationWay | null;
  /** What the checks find of the part as it is, but what the user accepted; `null` until they said so. */
  findings: CheckResult[] | null;
  choices: OptimizeChoice[];
  /** The place in `choices` of the one the core would take, and of the one that is picked. */
  best: number;
  picked: number;
  /** The changes of the picked one that go with it, by place. */
  kept: number[];
  /** Whether what is picked shows as a preview; without a change there is none. */
  previewing: boolean;
  /** Why the search ended early, or its result does not show, in the core's words; left out when all was well. */
  stopped?: string;
}

/** What a change does to an item (F-205). */
export type ChangeKind = 'added' | 'removed' | 'changed';

/** A parameter's expression, and its value with its unit when it evaluates. */
export interface Valued {
  expression: string;
  value: string | null;
}

/** A named parameter before and after the change. */
export interface ParameterChange {
  name: string;
  /** `null` when the change adds it. */
  before: Valued | null;
  /** `null` when the change removes it. */
  after: Valued | null;
}

/** One field before and after the change: an input as the add tool takes it, `suppressed`, or a part's own field. */
export interface FieldChange {
  /** `distance_mm`, `linear.count` for a group's field, `aliases.top`, or `suppressed`. */
  field: string;
  /** `null` when the field is new. */
  before: InputValue;
  /** `null` when the field is gone. */
  after: InputValue;
}

/** A feature the change adds, removes, alters or moves. */
export interface FeatureChange {
  id: string;
  /** What the feature is called: in the change, or before one that removes it. */
  name: string;
  kind: string;
  change: ChangeKind;
  /** It stands elsewhere among the part's other features than before. */
  moved: boolean;
  fields: FieldChange[];
}

/** What the kernel's rebuild measured of a part: its bodies together. */
export interface Measured {
  /** The box around the bodies along X, Y and Z, in mm. */
  size_mm: [number, number, number];
  /** Where that box begins along X, Y and Z, as modeled. */
  min_mm: [number, number, number];
  volume_mm3: number;
  /** The estimated mass for the part's target in that model (F-600); `null` without a target or a body. */
  weight: Weight | null;
}

/**
 * A part's mass properties for its target (F-600): an estimate, with what
 * it assumed. Standard parts are references and weigh nothing.
 */
export interface Weight {
  /** The volume of the bodies as modeled, solid. */
  volume_mm3: number;
  mass_g: number;
  centre_of_mass_mm: [number, number, number];
  /** Ixx, Iyy, Izz, Ixy, Ixz, Iyz about the centre of mass. */
  inertia_g_mm2: [number, number, number, number, number, number];
  /** The material's name, such as `PETG`. */
  material: string;
  /** What the material weighs, in g/cm³. */
  density_g_per_cm3: number;
  /** `default:<id>` for a published density, `edited:<id>` for one the user entered. */
  material_source: string;
  wall_count: number;
  line_width_mm: number;
  infill_pct: number;
  /** How far a slicer's answer may lie from `mass_g`, to each side, in % (F-608). */
  accuracy_pct: number;
}

/** A part the change adds, removes or alters. */
export interface PartChange {
  part: string;
  /** What the part is called: in the change, or before one that removes it. */
  name: string;
  change: ChangeKind;
  /** The part file's own fields that changed, such as `aliases.top`. */
  fields: FieldChange[];
  features: FeatureChange[];
  /** What the rebuild measured before the change, once known. */
  before: Measured | null;
  /** What the staged rebuild measured, once known. */
  after: Measured | null;
}

/** A target that a waiting change alters, or a call that waits for the user's click would (F-800, F-209). */
export interface TargetChange {
  /** The part, or `null` for the project's default. */
  part: string | null;
  before: MadeFor | null;
  /** The same choices as before mean that the target takes newer values. */
  after: MadeFor | null;
  /** Whether nobody prints the part any more, since it is bought (F-404), or somebody does again. Left out when the change does not say. */
  bought?: boolean;
}

/** A loft whose surface swings out too far between two of its profiles (F-101). */
export interface LoftSwing {
  part: string;
  feature: string;
  /** How far its surface strays from the calm shape there. */
  stray_mm: number;
  /** The ids of the two profiles. */
  between: [string, string];
}

/** A size a waiting change alters, which the viewport writes beside the model (F-109). */
export interface SizeChange {
  part: string;
  feature: string;
  /** The size as the rebuild names it, such as `distance_mm` or `outline.width_mm`. */
  size: string;
  /** How much larger it gets, below zero when it gets smaller. */
  change: number;
  unit: 'mm' | 'deg';
  /** The names of the ghost's faces it acts at. */
  faces: string[];
}

/** A size of the saved model beside what the user picked, for a click to change it there (F-107, F-109). */
export interface ModelSize {
  /** The feature that holds it: the picked one, or the sketch it is made from. */
  feature: string;
  /** The size as the rebuild names it, such as `distance_mm` or `outline.width_mm`. */
  name: string;
  value: number;
  unit: 'mm' | 'deg';
  /** The names of the faces it acts at, the picked one first. */
  faces: string[];
  /** Where the feature's inputs hold it, such as `entities[outline].rect.width_mm`; `null` for one the rules engine worked out (F-503). */
  field: string | null;
  /** How far a flat face of these moves along its own normal for each millimetre the size grows; `null` where none moves straight. */
  moves: number | null;
}

/** Why a part has no mass (F-600). */
export type MissingMass =
  /** Its rebuild is still to come. */
  | 'waits'
  /** It does not rebuild. */
  | 'not_built'
  /** It has no body yet, or bought parts only. */
  | 'empty'
  /** It is made for no printer and material that can be used. */
  | 'no_target'
  /** Its target gives no walls to count with. */
  | 'refused';

/** One part as Analyze mode reads it (F-600). */
export interface Analysed {
  part: string;
  /** How many pieces of it the project holds: one for each place, and one without any. */
  count: number;
  /** The box around its bodies along X, Y and Z as modeled, in mm; `null` until its rebuild is known. */
  size_mm: [number, number, number] | null;
  /** Where that box begins. */
  min_mm: [number, number, number] | null;
  volume_mm3: number | null;
  /** The mass of all its pieces; one piece's is the part's `weight`. */
  mass_g: number | null;
  missing: MissingMass | null;
}

/** The analysis slice: the parts one by one, and together (F-600). Only printed parts weigh: bought ones are left out. */
export interface Analysis {
  /** Each part, in the model's order. */
  parts: Analysed[];
  /** The mass of all pieces together; `null` while no part has one. */
  mass_g: number | null;
  /** How far a slicer's answer may lie from that sum, to each side, in % (F-608); `null` without one. */
  mass_accuracy_pct: number | null;
  /** How many pieces that is. */
  pieces: number;
  /** The centre of mass of the pieces together; `null` while none of them weighs or stands anywhere. */
  centre_of_mass_mm: [number, number, number] | null;
  /** The mass of the pieces that centre is of: without the pieces that stand nowhere yet. */
  centre_mass_g: number | null;
  /** Whether the centre is that of the parts at their places, and not as modeled. */
  placed: boolean;
  /** The parts that count in the sum and not in the centre, since a piece of them stands nowhere yet. */
  adrift: string[];
}

/** A part to print, as the shopping list has it (F-706). */
export interface PrintedRow {
  part: string;
  name: string;
  /** How many pieces the project holds: one for each place, and one without any. */
  count: number;
  /** The material's name, once the part is made for a printer. */
  material: string | null;
  /** The estimated grams of one piece. */
  mass_g: number | null;
  /** Those of all of them. */
  total_g: number | null;
  /** Why there are none. */
  missing: MissingMass | null;
  /** How long one piece prints, in seconds, once the user's slicer worked it out (F-510). */
  time_s: number | null;
  /** How long all of them print, one after the other. */
  total_time_s: number | null;
}

/** Something to buy, with what the user noted about its price (F-706, F-409). */
export interface ShoppingRow extends Bought {
  /** What its price is kept under, as `set_prices` takes it. */
  key: string;
  /** Such as `ISO 4762`, or who makes a heat insert. */
  standard: string | null;
  /** What one pack costs. */
  price: number | null;
  /** How many pieces a pack holds. */
  pack: number;
  supplier: string | null;
  /** How many packs it takes, and what they cost. */
  packs: number;
  cost: number | null;
  /** The price the component library gives. While `counts` holds, it is the row's `price`: the user typed none in. */
  library: { amount: number; currency: string; counts: boolean } | null;
}

/** The shopping slice: what to print and what to buy (F-706). The core counts and adds up (AD-04). */
export interface ShoppingList {
  printed: PrintedRow[];
  /** What the printed parts take of each material, and how many of them have no mass yet. */
  filament: { material: string; mass_g: number; unweighed: number }[];
  /** How long everything with a print time prints, in seconds, and how many parts have none. */
  time_s: number | null;
  untimed: number;
  /** Everything to buy: the screws, inserts, nuts, bearings and shafts, then the components. */
  bought: ShoppingRow[];
  /** The threads with more clearance holes than screws on the list. */
  passing: { thread: string; holes: number; screws: number; at: Bought['at'] }[];
  /** The currency of every price: three letters, such as `EUR`. */
  currency: string;
  /** What everything with a price costs. */
  total: number;
  /** The keys of what has none. */
  unpriced: string[];
}

/** What the user notes about one thing on the list, as `set_prices` takes it (F-409). */
export interface ItemPrice {
  item: string;
  price?: number;
  pack_count?: number;
  supplier?: string;
}

/** The preview slice: what a waiting change alters, and its ghost (F-205). */
export interface PreviewView {
  /** Each named parameter whose expression or value changes, by name. */
  parameters: ParameterChange[];
  /** What the change does to the project's target and the parts' own. */
  targets: TargetChange[];
  /** Each part the change adds, removes or alters. */
  parts: PartChange[];
  /** Each loft the change makes swing out too far. */
  swings: LoftSwing[];
  /** Each size the change alters, by part and feature. */
  sizes: SizeChange[];
  /** The ghost: each part the change adds or alters, as the staged model builds it. */
  meshes: PartMesh[];
  /** Each element of the skeleton the change adds, removes, alters or moves. */
  skeleton: ElementChange[];
  /** Each interface between parts the change adds, removes or alters (F-118). */
  interfaces: InterfaceChange[];
  /** Each place the change adds, removes, alters or moves. */
  places: PlaceChange[];
  /** Each moving joint the change adds, removes or alters (F-111). */
  joints: JointChange[];
  /** Each rule of the project's layout the change lets go of or takes up again (F-413). */
  rules: RuleChange[];
  /** All blueprints as the change leaves them, or `null` when it moves none (F-700). */
  blueprints: BlueprintView[] | null;
  /** All lines traced on them as the change leaves them, or `null` when it changes none, nor how near a body stays to one. */
  traces: TraceView[] | null;
  /** How the change lays each part of its model on the plate. */
  plates: OnPlate[];
  /** The print checks of each part of `parts` that the change adds or alters, as it leaves the part (F-504). */
  checks: PartChecks[];
  /** What each part of `parts` that the change adds or alters takes to print then (F-510). */
  slicing: PartSlicing[];
  /** The car's balance as the change leaves it, or `null` when it stays the same (F-406). */
  balance: BalanceView | null;
}

/** What the parts take to print (F-510). */
export interface SlicingView {
  /** Whether the app has the slicer work it out in the background, as the user set it. */
  on: boolean;
  /** The currency of the prices, as an ISO 4217 code. */
  currency: string;
  /** What a kilogram of each material costs, by the material's id, where the user entered it. */
  prices: Record<string, number>;
  /** The parts that are sliced. None without a slicer, and none that is made for nothing or does not rebuild. */
  parts: PartSlicing[];
  /** The build plates that are sliced (F-511). One that cannot be printed as it is is not among them. */
  plates: PlateSlicing[];
  /** The test piece whose form is open (F-513); `null` without one, or without a slicer. */
  test_piece: TestPieceSlicing | null;
}

/** What the user prints at once: a part, or a build plate by its number. */
export type PrintOf = { part: string } | { plate: number };

/** The print dialog (F-807). While neither `held`, `job` nor `not_sliced` is there, it waits for the checks and the slicer. */
export interface PrintDialogView {
  of: PrintOf;
  /** Why it cannot be printed now, whatever a slicer says. */
  held: 'gone' | 'not_checked' | 'in_the_way' | 'other_printer' | null;
  /** It is sliced with support, since a part needs some. */
  supports: boolean;
  /** The sliced job that Start hands over. */
  job: PrintJob | null;
  not_sliced: NotSliced | null;
}

export interface PrintJob extends SlicedPart {
  /** The job's name, which its picture and Start take: 16 hex digits. */
  id: string;
  /** What the slicer warns of, by its own names for that. */
  warnings: string[];
  /** The slicer laid a brim round a part. */
  brim: boolean;
}

/** What a slicer says of a test piece, as {@link PartSlicing} of a part. */
export interface TestPieceSlicing {
  /** It is sliced with support, since a block hangs over. */
  supports: boolean;
  sliced: SlicedPart | null;
  not_sliced: NotSliced | null;
}

/** What a slicer says of a build plate, as {@link PartSlicing} of a part. */
export interface PlateSlicing {
  plate: number;
  /** It is sliced with support, since a part on it needs some. */
  supports: boolean;
  sliced: SlicedPart | null;
  not_sliced: NotSliced | null;
}

/** What a slicer says of one part. While neither `sliced` nor `not_sliced` is there, the part waits for it. */
export interface PartSlicing {
  part: string;
  /** It is sliced with support, since a print check says that it needs some. */
  supports: boolean;
  sliced: SlicedPart | null;
  not_sliced: NotSliced | null;
}

export interface SlicedPart {
  /** The whole print, with what the printer does before and after it. */
  time_s: number;
  /** All the filament it takes, support included. */
  grams: number;
  support_grams: number;
  support_cm3: number;
  profile: SliceProfile;
  /** `null` while the user entered no price for the material. */
  cost: PriceOf | null;
}

/** The slicer's own presets a part was sliced with. The user can pick others in the slicer. */
export interface SliceProfile {
  slicer: SlicerApp;
  printer: string;
  process: string;
  filament: string;
  layer_height_mm: number;
  /** The print settings of the part's target took the place of some of the preset's. */
  adjusted: boolean;
  /** The threshold angle its supports are made with, in degrees from the level; `null` when it is sliced without supports. */
  support_angle_deg: number | null;
}

export interface PriceOf {
  amount: number;
  /** An ISO 4217 code. */
  currency: string;
}

export type NotSlicedCode =
  | 'too_big'
  | 'no_file'
  | 'unknown_slicer'
  | 'no_presets'
  | 'no_printer'
  | 'no_filament'
  | 'presets_unreadable'
  | 'not_started'
  | 'failed'
  | 'too_slow'
  // Of the print dialog alone: nothing here slices for Bambu Connect.
  | 'no_slicer'
  | 'not_for_connect';

/** Why a part has no print time. */
export interface NotSliced {
  code: NotSlicedCode;
  /** The slicer's name. */
  slicer: string | null;
  /** What went wrong, where the code does not say it: in English, and without a path (NF-13). */
  detail: string | null;
}

/** One connection the core asked for: sent, or refused by the guard. */
export interface ConnectionView {
  at: string;
  /** What it was for, such as a provider's name. */
  purpose: string;
  host: string;
  port: number;
  allowed: boolean;
  /** Whether local-only mode was on. */
  local_only: boolean;
  /** Whether it is under way: its reply is not read to the end yet. */
  open: boolean;
}

export type Vec3 = [number, number, number];

/** A plane, an axis, a point or a space as numbers, in the project's millimetres (F-117, F-407). */
export interface Frame {
  kind: 'plane' | 'axis' | 'point' | 'space';
  /** Where it is. Of a space, the middle of its floor. */
  point: Vec3;
  /** The way a plane faces or an axis runs, of length 1. A point of the skeleton and a space have none. */
  direction?: Vec3;
  /** How long a space is along X, Y and Z. Nothing else has a size. */
  size?: Vec3;
}

/** Where a part stands: its point `p` is at `rotation * p + move_mm` in the project (F-111). */
export interface Pose {
  /** The rows of the rotation matrix. */
  rotation: [Vec3, Vec3, Vec3];
  move_mm: Vec3;
}

/** One element of the project's skeleton (F-117). */
export interface ElementView {
  name: string;
  kind: Frame['kind'];
  /** Its values as `set_skeleton@1` takes them, without the name. */
  input: Record<string, InputValue>;
  /** Where it is, or `null` with `error` when its values do not evaluate. */
  frame: Frame | null;
  error: string | null;
  intent: IntentView | null;
}

/** The two sides of an interface: the screws come through the base, and the attached part holds them (F-118). */
export type InterfaceSide = 'base' | 'attached';

/** What two parts share where they meet (F-118). */
export interface InterfaceView {
  name: string;
  /** Its values as `set_interface@1` takes them, without the name. */
  input: Record<string, InputValue>;
  /**
   * Where each of its holes lies in the project, and the way a hook, a tail
   * or a guide points there. None while its values do not evaluate.
   */
  holes: { id: string; at_mm: Vec3; toward?: Vec3 }[];
  /** Each feature that takes a side of it, or draws its outline, which has no side. */
  taken: { part: string; feature: string; side: InterfaceSide | null }[];
  /** Why it lies nowhere. */
  error: string | null;
  intent: IntentView | null;
}

/** One place a part stands at (F-111). */
export interface PlaceView {
  place: string;
  part: string;
  /** The placement as `place_part@1` takes it, without the place's name. */
  input: Record<string, InputValue>;
  /** Where the part stands: where it stood before, while the place waits. */
  pose: Pose | null;
  /** A face holds the part, and the part's rebuild is still to come. */
  waits: boolean;
  /** Why the part stands nowhere: a tool's error code, or `rebuild_stopped`. */
  error: Failure | null;
  intent: IntentView | null;
  /** How long the shock is that stands there, when the part is one. */
  shock?: ShockView;
  /** The place whose mirror image it is, across which plane, and in which plane of the part's own: `input` then says of nothing it stands on (F-111). */
  mirrors?: { mirrored: string; across: string; plane: 'XY' | 'XZ' | 'YZ' };
}

/** How a joint moves: not at all, about an axis, along one, or about a point to any side. */
export type MotionKind = 'fixed' | 'revolute' | 'slider' | 'ball';

/** One moving joint between placed parts (F-111). */
export interface JointView {
  joint: string;
  kind: MotionKind;
  /** The place that moves. */
  moves: string;
  /** The place it hangs on, or `null` for the project itself. */
  on: string | null;
  /** The places that go along when it moves, beside the one it moves. */
  carries: string[];
  /** The joints it closes a loop with: whoever moves one moves them all. */
  in_loop_with: string[];
  /** The joint as `set_moving_joint@1` takes it, without its name. */
  input: Record<string, InputValue>;
  /** Where it is on the part it hangs on, while every part stands in its place: a point, and the way it turns about or slides along. */
  axle: { point: Vec3; direction: Vec3 } | null;
  /** How far it goes from there, in degrees or, for a slider, in millimetres. `free` is all the way round. */
  range: { lowest: number; highest: number; free: boolean } | null;
  /** A rebuild says where it is, and that is still to come. */
  waits: boolean;
  /** Why nothing moves by it: a tool's error code, or `rebuild_stopped`. */
  error: Failure | null;
  intent: IntentView | null;
}

/** A joint in another position than the parts stand in: one number, and for a ball how far it tilts, to which side, and how far it spins. */
export interface JointPosition {
  joint: string;
  position: number[];
}

/** A shock at a place: its rod goes in and out of the housing (F-111). */
export interface ShockView {
  /** What the joints call its rod, and the joint by which it slides. */
  rod: string;
  /** From eye to eye, as it stands in its place, and how far that goes. */
  length_mm: number;
  shortest_mm: number;
  longest_mm: number;
  /** The faces that go along with the rod, and those of the spring, which gets shorter with it: what follows the feature's name in each. */
  rod_faces: string[];
  spring_faces: string[];
}

/** A place on a loop of joints that is lifted by so much from where its part stands, or let down. */
export interface Lift {
  place: string;
  up_mm: number;
}

/** What the user looks at in another position. */
export type Asked = JointPosition | Lift;

/** What ends the travel: a joint at its own end, or parts that reach no further. */
export type Stopped = { joint: { joint: string; highest: boolean } } | 'reach';

/** A loop of joints whose parts do not meet, however they are turned. */
export interface OpenLoop {
  /** The joint whose two sides stay furthest apart, and by how much. */
  joint: string;
  gap_mm: number;
  gap_deg: number;
  places: string[];
}

/** What the core makes of joints that are moved in the view: where each joint is, and each place that stands elsewhere. */
export interface JointsMoved {
  positions: Record<string, number[]>;
  poses: Record<string, Pose>;
  /** How far up each place went that can be lifted. */
  lifts?: Record<string, number>;
  /** The joints of a loop that only go along: nothing can be asked of them. */
  follows?: string[];
  /** Why what was moved last did not go all the way. */
  stopped?: Stopped;
  open?: OpenLoop[];
  /** How each wheel stands, by its place (F-412). */
  wheels?: Record<string, WheelAngles>;
}

/** How a wheel stands, with the signs of the trade: camber above zero leans out at its top, toe above zero points in at its front, and the steering axis leans back and in at its top. */
export interface WheelAngles {
  camber_deg: number;
  toe_deg: number;
  /** Only of a wheel that is steered. */
  caster_deg?: number;
  kingpin_deg?: number;
}

/** A steering of the project: the parameters and points that `set_steering@1` wrote under one name (F-412). */
export interface SteeringView {
  name: string;
  /** The call that makes it, as far as its parameters and points say it. */
  input: Record<string, InputValue>;
  /** Whether that call makes it as it is now: not once somebody changed something of it by hand. */
  as_made: boolean;
  /** `null` while its lengths do not come out, such as after a change of the car. */
  measure: SteeringMeasure | null;
}

/** The lengths and turns of a steering, as `set_steering@1` reports them. */
export interface SteeringMeasure {
  drive: 'rack' | 'rocker';
  /** How far the inner wheel turns, and how far the outer one turns with it. */
  lock_deg: number;
  outer_deg: number;
  /** The most the outer wheel is off on the way there. */
  off_deg: number;
  arm_mm: number;
  /** How far the arms lean inward. */
  arm_deg: number;
  rod_mm: number;
  /** Between the two joints of a rack, and how far it slides each way. */
  rack_mm?: number;
  travel_mm?: number;
  /** The servo's horn, or how far from its axis a rocker's holes are. */
  horn_mm?: number;
  turn_deg: number;
  parameters: string[];
  points: string[];
  top_view: TopView;
}

/** A point seen from above: forward of the front axle, and to the left of its middle, in mm. */
export type Seen = [number, number];

/** A steering at full lock to the left, seen from above. */
export interface TopView {
  /** The left wheel, which is the inner one, and the right one. */
  wheels: [WheelSeen, WheelSeen];
  /** The pin of a rocker; `null` for a rack. */
  pin: Seen | null;
  rear: Seen;
  /** The point the car turns about, and how far from it the outer king pin runs. */
  centre: Seen;
  radius_mm: number;
}

export interface WheelSeen {
  kingpin: Seen;
  turned_deg: number;
  /** The end of its arm, and the other end of its rod. */
  arm: Seen;
  drive: Seen;
  /** Where its own axis meets the line of the rear axle. */
  about: Seen;
}

/** How far a place goes down and up in its loop, and what ends it there. */
export interface LiftTravel {
  lowest: number;
  highest: number;
  ends: [Stopped | null, Stopped | null];
  /** How the wheel on it stands from the lowest to the highest point. */
  wheel?: { place: string; at: ({ up_mm: number } & WheelAngles)[] };
}

/** One of two things that meet: a placed part's body, or a bought part in it (F-112). */
export interface CollisionSide {
  place: string;
  part: string;
  /** The bought part, such as `screws[a]`, or `null` for the part's body. */
  item: string | null;
  /** The body, by its id, since a part may hold several; `null` for a bought part. */
  body: string | null;
  /** Its faces there, the one with the most to do with it first. */
  faces: string[];
}

/**
 * Two things that do not go together: they share room, or stand nearer to
 * each other than the clearance. With one place on both sides, it is a
 * bought part in the way of its own part, at every place of that. Every
 * point is in the project's space.
 */
export type Collision = { a: CollisionSide; b: CollisionSide } & (
  | {
      kind: 'overlap';
      /** How much they share in all, which may be several pieces. */
      volume_mm3: number;
      /** The largest piece, the longest side first, how deep the one is in the other there, and its middle. */
      size_mm: Vec3;
      deep_mm: number;
      at_mm: Vec3;
      /** The display mesh of all pieces, by handle, and where that stands. */
      shape: { mesh: string; pose: Pose } | null;
      /** What would make room for a component that runs into a body (F-407). */
      remedy: Remedy | null;
    }
  | {
      /** `b` lies in the room that `a`, a component, keeps free (F-404). */
      kind: 'keep_out';
      zone: ZoneKind;
      /** The zone by its place in the component's spec: two may be for the same thing. */
      number: number;
      /** As for an overlap: what lies in the zone. */
      volume_mm3: number;
      size_mm: Vec3;
      deep_mm: number;
      at_mm: Vec3;
      shape: { mesh: string; pose: Pose } | null;
    }
  | { kind: 'close'; gap_mm: number; from_mm: Vec3; to_mm: Vec3 }
);

/** What would make room for a component: it is longer than what is free, or it is free once it goes this far in the project's space. */
export type Remedy = { kind: 'too_long'; needs_mm: number; has_mm: number } | { kind: 'move'; by_mm: Vec3 };

/** A component that does not fit the space it stands on (F-407). */
export interface NoRoom {
  place: string;
  part: string;
  space: string;
  /** The room it keeps free that has no place there, when the component itself is not too long. */
  zone: ZoneKind | null;
  /** The component itself sticks out, and not only the room it keeps free. */
  sticks_out: boolean;
  /** How far it sticks out below and above along X, Y and Z. */
  out_mm: [[number, number], [number, number], [number, number]];
  /** Where it is longer than the space, the worst first. The axis is 0 for X, 1 for Y and 2 for Z. */
  too_long: { axis: 0 | 1 | 2; needs_mm: number; has_mm: number }[];
  /** How far to move it, when it is not too long. */
  move_mm: Vec3 | null;
  /** One that is too long fits after a quarter turn about Z. */
  fits_turned: boolean;
}

/** How the placed parts go together, as far as they were compared (F-112). */
export interface CollisionsView {
  /** `nothing`: no part has a place. */
  state: 'nothing' | 'checking' | 'checked';
  /** The air the user wants between two parts, or `null` when only overlaps count. */
  clearance_mm: number | null;
  /** The overlaps, the largest first, then what lies in a keep-out zone, then the gaps, the smallest first. */
  findings: Collision[];
  /** The components that do not fit the space they stand on, by place (F-407). */
  no_room: NoRoom[];
  /** What touches: that is as it should be. */
  touching: { a: CollisionSide; b: CollisionSide }[];
  not_compared: { places: string[]; message: string }[];
  /** How many pairs are near enough to be compared, and how many of them wait. */
  pair_count: number;
  waiting_count: number;
  /** The placed parts that wait for their rebuild. */
  waiting_parts: string[];
}

/**
 * What two placed parts do while a joint goes through its range, or two joints
 * together (F-113): they run into each other, first at `at_mm`, or come this
 * near and no nearer. Every point is in the project's space, with the joints
 * moved as `asked`, the one that goes through its range last at the end.
 */
export type OnTheWay = { a: CollisionSide; b: CollisionSide; asked: Asked[] } & (
  | { kind: 'hit'; at_mm: Vec3 }
  | { kind: 'close'; gap_mm: number; from_mm: Vec3; to_mm: Vec3 }
);

/** How the parts go past each other, as far as it was looked at (F-113). */
export interface OnTheWayView {
  /** `nothing`: no joint moves a part. */
  state: 'nothing' | 'checking' | 'checked';
  clearance_mm: number | null;
  /** Where parts run into each other, the soonest first, then where they come nearer than the clearance. */
  findings: OnTheWay[];
  /** The smallest gap of all that a joint brings nearer to each other and that does not collide, when it is a small one. */
  nearest: OnTheWay | null;
  not_compared: { places: string[]; message: string }[];
  /** How many joints and lifted parts were moved. */
  moving_count: number;
  /** How many ways of two parts there are, and how many of them wait. */
  pair_count: number;
  waiting_count: number;
  /** The placed parts that wait for their rebuild. */
  waiting_parts: string[];
}

/** Something that cannot be put in where it stands, and what is in its way (F-112). Every point is in the project's space. */
export interface Unreachable {
  /** `screw`: no key reaches it. `insert`: no soldering iron does. `bought` and `part`: no straight way in. */
  kind: 'screw' | 'insert' | 'bought' | 'part';
  /** What it is. When its own part is in the way, it is so at every place of that part. */
  what: CollisionSide;
  by: CollisionSide[];
  /** The way with the least in it, for a bought part and a part. */
  way: Vec3 | null;
  /** How far a key or an iron gets, from where to what stops it, and how long it is. */
  tool: { from_mm: Vec3; at_mm: Vec3; free_mm: number; needs_mm: number } | null;
}

/** One step of taking the assembly apart (F-708). */
export type OrderStep =
  | { kind: 'screws'; screws: CollisionSide[] }
  | { kind: 'parts'; parts: { place: string; part: string }[]; way: Vec3 }
  | { kind: 'bought'; item: CollisionSide; way: Vec3 };

/** Whether the placed parts can be put together, and in which order (F-112, F-708). */
export interface AssemblyOrderView {
  /** `nothing`: no part has a place. */
  state: 'nothing' | 'checking' | 'checked';
  findings: Unreachable[];
  /** How it comes apart. To put it together is the same backwards. */
  steps: OrderStep[];
  /** Whether each battery comes out with nothing else taken off: the straight way with the least in it, and what is in that (F-406). */
  batteries: { what: CollisionSide; way: Vec3 | null; by: CollisionSide[] }[];
  /** How many screws, heat inserts and parts were looked at, at every place. */
  screw_count: number;
  insert_count: number;
  part_count: number;
  not_looked_at: { places: string[]; message: string }[];
  /** The rest is not known yet, and how many questions to the geometry worker are open. */
  waits: boolean;
  open_count: number;
}

/** What the core measures of a vehicle's placed parts (F-411). */
export type VehicleMeasure = 'wheelbase' | 'front_track' | 'rear_track' | 'ground_clearance';

/** The vehicle's measures that a parameter gives a limit. */
export interface VehicleView {
  measures: VehicleSize[];
  /** The places that count in none, since their part does not rebuild or stands nowhere. */
  left_out: string[];
}

/** One of them, beside the parameter that holds its limit. */
export type VehicleSize = { measure: VehicleMeasure; parameter: string; limit_mm: number } & MeasuredIs;

export type MeasuredIs =
  /** `off_mm` is how far it is outside its limit, above zero for too much. `item` is the bought part at the place that reaches lowest. */
  | { state: 'known'; mm: number; off_mm: number | null; places: string[]; item: string | null }
  /** `no_wheels`: the wheels it is measured between do not stand there yet. `nothing`: no part has a place. */
  | { state: 'checking' | 'no_wheels' | 'nothing' };

/** What the whole car weighs, where that sits and what its axles carry (F-406). Every point is in the project's space. */
export interface BalanceView {
  /** Something has a place, so there is something to weigh. */
  placed: boolean;
  /** A rebuild is waited for, and what is here is without it. */
  waits: boolean;
  /** All that weighs, where it stands. `off_g` is how far the real mass may be off. */
  all: { mass_g: number; centre_mm: Vec3; off_g: number } | null;
  printed: BalanceSum;
  components: BalanceSum;
  /** Screws, nuts, heat inserts, bearings and shafts. */
  standard: BalanceSum;
  /** What is not in the sum. */
  missing: Uncounted[];
  axles: AxleLoads;
  /** The share the front axle is wanted to carry, in %: the parameter `front_weight_pct`. */
  wanted_pct: number | null;
  /** How far the front axle is above it, in points, below zero for too little. `null` while it holds, or while nothing is wanted. */
  off_points: number | null;
  batteries: BatteryView[];
  cables: CableView[];
  /** The components a cable can go to. */
  ends: CableEndView[];
}

export interface BalanceSum {
  mass_g: number;
  count: number;
}

/** Why something is not in the sum. */
export type NoWeight = 'unknown' | 'no_target' | 'not_built' | 'waits' | 'empty' | 'refused' | 'nowhere' | 'not_drawn';

/** Something that is not in the sum. */
export interface Uncounted {
  why: NoWeight;
  /** The part itself, or the one that holds `item`. `null` for something to buy that no part holds. */
  part: string | null;
  item: BoughtItem | null;
  count: number;
  /** What all of them weigh, where that is known all the same. */
  mass_g: number | null;
}

/** The two axles and what they carry. */
export type AxleLoads =
  /** `none`: no two wheels stand behind each other, and the skeleton has no axles either. `more`: there are more than two. */
  | { state: 'none' | 'more' }
  | {
      state: 'two';
      /** The axis the car is long along: 0 is X, 1 is Y. Ahead is towards the front axle. */
      along: 0 | 1;
      rear_mm: number;
      front_mm: number;
      /** Where each axle's load goes into the ground, in the middle of the car. */
      rear_at_mm: Vec3;
      front_at_mm: Vec3;
      /** Taken from the wheels, and not from the skeleton. */
      from_wheels: boolean;
      /** `null` while nothing weighs. `off_points` is how far the real split may be off. */
      split: { front_g: number; rear_g: number; front_pct: number; off_points: number } | null;
      /** How far the centre of mass is ahead of the rear axle, to the left of the middle, and above the ground. */
      centre: { ahead_mm: number; left_mm: number; above_mm: number } | null;
    };

/** A battery in the car: the one heavy thing that can still go somewhere else. */
export interface BatteryView {
  place: string;
  part: string;
  /** The feature that holds it, for one that sits in a part. */
  item: string | null;
  mass_g: number | null;
  /** Its middle. */
  at_mm: Vec3;
  /** By how many points the front axle gains when it goes 10 mm ahead. */
  points_per_10_mm: number | null;
  /** How far ahead it goes to meet the wanted split, below zero for back. `null` where it would have to go past an axle, or nothing is wanted. */
  to_wanted_mm: number | null;
  /** It stands on the skeleton by itself, so it can be pushed. */
  moves: boolean;
}

/** One end of a cable: a component at a place, or `item` in the part there. */
export interface CableEnd {
  place: string;
  item?: string;
}

/** A component a cable can go to. */
export interface CableEndView {
  place: string;
  item: string | null;
  component: BoughtItem;
  /** Its spec says where a cable leaves it. Else it is taken to be its middle. */
  plug_known: boolean;
}

/** A cable, and how long it has to be. */
export interface CableView {
  name: string;
  from: CableEnd;
  to: CableEnd;
  margin_pct: number;
  /** `null` while one of its ends stands nowhere. `cut_mm` is the way with its margin, rounded up. */
  run: { way_mm: number; cut_mm: number; corners: Vec3[]; plugs_known: boolean } | null;
}

/** A part on the plate it is made for (F-506, F-801, F-802). */
export interface OnPlate {
  part: string;
  plate: PlateArea;
  /**
   * Where the part's own mesh lies: X and Y from the front-left corner of
   * the plate, Z up from it. `null` until the part is rebuilt, and for one
   * that has no body or cannot lie as it was laid.
   */
  pose: Pose | null;
  /** The steepest overhang that prints there without support, from the vertical (F-504): the overhang map's limit. */
  overhang_max_deg: number | null;
}

/** The area of a plate that the printer prints on, in mm. */
export interface PlateArea {
  /** Along X and Y. */
  size_mm: [number, number];
  /** How high the printer prints. */
  height_mm: number;
  /** Kept free on every side. */
  edge_margin_mm: number;
  /** What must stay free, such as the corner of a filament cutter: a rectangle by two corners. */
  zones: { name: string; min_mm: [number, number]; max_mm: [number, number] }[];
}

/** The project's build plates (F-511): the core's build_plates slice. */
export interface BuildPlatesView {
  /** By number. */
  plates: BuildPlateView[];
  /** How many pieces of each part there are to print, in the model's order. A part that is made for nothing has none. */
  parts: PartPieces[];
  /** What `arrange_plates` is to lay out: the parts that are ready, without what is printed or on a locked plate. */
  to_arrange: { part: string; count: number }[];
}

/** One build plate. Everything on it is made for one printer and material. */
export interface BuildPlateView {
  number: number;
  /** It stays as it is: nothing goes on it or off it, and arranging leaves it alone. */
  locked: boolean;
  target: TargetView;
  plate: PlateArea;
  pieces: PieceView[];
  /** A piece needs support, so the plate prints with it. `null` while the print checks of a part on it wait. */
  supports: boolean | null;
  /** It can be printed as it is. `null` while a part on it rebuilds. */
  printable: boolean | null;
  /** Its file for the slicer is written, as the plate is now. */
  prepared: boolean;
  /** Where a slicer that opens its file moves everything on it, or `null` when it leaves it as it is. */
  in_slicer: InSlicer | null;
}

/** What a slicer does with a plate it opens: it moves everything on it to the middle, as one. */
export interface InSlicer {
  /** To the right along X and to the back along Y. */
  move_mm: [number, number];
  /** The pieces that then lie where the printer cannot print. */
  in_the_way: PieceId[];
}

/** Names a piece on a plate: `copy` tells those of one part apart, from 1. */
export interface PieceId {
  part: string;
  copy: number;
}

export interface PieceView extends PieceId {
  /** The middle of its box, from the plate's front-left corner. */
  at_mm: [number, number];
  /** Its box as it lies there, or `null` for a part that does not rebuild or has no body. */
  size_mm: [number, number] | null;
  /** 0, 90, 180 or 270, counter-clockwise from above. */
  turn_deg: number;
  /** Where the part's own mesh lies, as {@link OnPlate.pose}. */
  pose: Pose | null;
  /** It prints with supports. `null` while its part's print checks wait, and for one that has no body. */
  supports: boolean | null;
  /** What keeps it from lying there: past the plate's edge, in another piece, or nearer to one than a slicer puts them, which prints all the same. */
  in_the_way: { what: 'plate' | 'piece' | 'too_near'; piece: PieceId | null }[];
}

/** How many pieces of a part there are to print. */
export interface PartPieces {
  part: string;
  /** One for each place the part stands at in the project. */
  needed: number;
  /** How many of them came out of the printer, as the part is now. */
  printed: number;
  on_plates: number;
}

/** An element a waiting change adds, removes, alters or moves (F-205). */
export interface ElementChange {
  name: string;
  change: 'added' | 'changed' | 'removed';
  /** Each value written otherwise. Empty when only a parameter moves the element. */
  fields: FieldChange[];
  before: Frame | null;
  after: Frame | null;
}

/** An interface a waiting change adds, removes or alters (F-205). */
export interface InterfaceChange {
  name: string;
  change: 'added' | 'changed' | 'removed';
  /** Each value written otherwise, each hole as `holes.<id>` and the way it points as `toward_deg.<id>`. */
  fields: FieldChange[];
}

/** A moving joint a waiting change adds, removes or alters (F-111, F-205). */
export interface JointChange {
  joint: string;
  kind: MotionKind;
  /** The place that moves by it. */
  moves: string;
  change: 'added' | 'changed' | 'removed';
  /** Each value written otherwise. */
  fields: FieldChange[];
}

/** A place a waiting change adds, removes, alters or moves (F-119, F-205). */
export interface PlaceChange {
  place: string;
  part: string;
  change: 'added' | 'changed' | 'removed';
  /** Each value written otherwise. Empty when the skeleton or the part moves the place. */
  fields: FieldChange[];
  /** The part stands elsewhere than before. */
  moves: boolean;
  before: Pose | null;
  after: Pose | null;
}

/** What a part or the project is made for (F-800, D-12): the values `targets.lock` pins. */
export interface MadeFor {
  /** The target's name in `targets.lock`. */
  name: string;
  /** False for a part that follows the project's default, and for the default. */
  own: boolean;
  /** `null` when the target cannot be used; `error` then says why. */
  target: TargetView | null;
  error: string | null;
  /** The ids a target that cannot be used still names: the picker starts from them. */
  kept: {
    printer: string;
    nozzle: { diameter_mm: number; material: NozzleMaterial };
    plate: string;
    material: string;
  } | null;
}

export type NozzleMaterial = 'stainless_steel' | 'hardened_steel' | 'brass' | 'tungsten_carbide' | 'unknown';

/** A target's choices, by id and by name. */
export interface TargetView {
  printer: Named;
  nozzle_mm: number;
  nozzle_material: NozzleMaterial;
  plate: Named;
  material: Named;
  /** Whether the fit table was measured on the user's printer (F-501). */
  calibrated: boolean;
}

/** A printer, plate or material: its id and the name a person reads. */
export interface Named {
  id: string;
  name: string;
}

/** What the target picker offers (F-800). `set_target` takes the same. */
export interface TargetChoices {
  printers: PrinterChoice[];
  materials: Named[];
}

export interface PrinterChoice extends Named {
  nozzles: NozzleChoice[];
  plates: PlateChoice[];
}

/** A nozzle the printer takes. `included`: it ships with the printer. */
export interface NozzleChoice {
  diameter_mm: number;
  material: NozzleMaterial;
  included: boolean;
}

/** A plate the printer takes. `included`: it ships with the printer. */
export interface PlateChoice extends Named {
  included: boolean;
}

/** A source a default fit table's values come from. Shown as text (F-810). */
export interface SourceView {
  title: string;
  url: string;
}

/** A value of the fit table. */
export type FitValue = 'press' | 'sliding' | 'loose' | 'hole_shrink';

/**
 * What a calibrated table holds for a value the coupon has not measured: the
 * middle between two holes that were, the room the printed peg moves in
 * while the steel pin was not tried, or still the default.
 */
export type StandIn = 'between_holes' | 'peg_room' | 'default';

/** One printer and material's fit table, in mm per side (F-501). */
export interface FitTableView {
  printer: string;
  material: string;
  /** False while the table is the printer's default. */
  calibrated: boolean;
  /** A default table corrected from the user's prints (F-904): the values no print showed are still the default's. */
  corrected: boolean;
  /** The built-in printer whose default this is, by name, where it is not the printer's own: an imported one has none (F-500). */
  default_of: string | null;
  press_mm: number;
  sliding_mm: number;
  loose_mm: number;
  hole_shrink_mm: number;
  /** The values of a calibrated table the coupon has not measured, and what stands in for each. */
  not_measured: Partial<Record<FitValue, StandIn>>;
  /** Where the default values among the table's come from; empty once the user's print decides them all. */
  sources: SourceView[];
  /** Why the library's calibration of this pair cannot be read, while the default stands in. */
  unreadable: string | null;
}

/** The fits slice: what the calibration settings list, and each pair's table (F-501). */
export interface FitsView {
  printers: Named[];
  materials: Named[];
  /** One per printer and material. */
  tables: FitTableView[];
  /** The coupon's clearance steps in mm per side, and its peg's diameter. */
  coupon: { steps_mm: number[]; peg_mm: number };
  /** Why the built-in data could not be read. */
  error: Failure | null;
  /** Why the library's calibrations could not be read; the defaults show all the same. */
  library_error: Failure | null;
}

/** How the printed peg or the steel pin fit one hole of the coupon. */
export type StepFit = 'no_fit' | 'press' | 'sliding' | 'loose';

/** The user's report of the coupon: one fit per hole, for each piece that was tried, at least one (F-501). */
export interface CouponReport {
  peg?: StepFit[];
  steel?: StepFit[];
}

/** A coupon the core saved where the user picked: only its size. */
export interface SavedCoupon {
  bytes: number;
}

/** The privacy slice. */
export interface PrivacyView {
  /** No network traffic except to this computer (F-304). */
  local_only: boolean;
  /** The newest connections of this session, oldest first (NF-17). */
  connections: ConnectionView[];
  /** How many older connections the log dropped. */
  dropped: number;
  /** Why the app's settings file could not be read or written. */
  settings_error: string | null;
}

/** The clients slice: the MCP server for the user's own Claude Code and other programs (F-310, NF-15). */
export interface ClientsView {
  /** The user's switch. */
  on: boolean;
  /** `local_only`: the switch is on, and local-only mode keeps the server closed all the same (F-304). */
  state: 'off' | 'starting' | 'on' | 'local_only' | 'failed';
  /** Why the server does not run, for `failed`. */
  error: string | null;
  /** The address for programs that connect over HTTP. */
  address: string | null;
  /** Why the OS keychain does not hold the way in: only a program that is given the address and the token connects then. */
  unkept: string | null;
  /** The programs that are connected, the first to come first. */
  connected: ClientView[];
}

/** A program that is connected. It gave its name itself. */
export interface ClientView {
  id: number;
  name: string;
  /** Whether a piece of work of it is open in the app. */
  works: boolean;
}

/** What the user copies to connect Claude Code or Claude Desktop. */
export interface ClientsLines {
  /** The command that adds the app to Claude Code. */
  claude_code: string;
  /** The entry for Claude Desktop's settings file. */
  claude_desktop: string;
}

/** What a program that connects over HTTP needs. The token goes to the clipboard and nowhere else (NF-13). */
export interface ClientsWay {
  address: string;
  token: string;
}

/** One provider's API key: never the key, only whether the keychain holds one. */
export interface KeyView {
  provider: string;
  /** `null` while that is not known, such as when the keychain did not answer. */
  saved: boolean | null;
}

/** The keys slice (F-306). */
export interface KeysView {
  providers: KeyView[];
  /** Why the keychain did not answer the last time it was asked, until it does. */
  error: Failure | null;
}

/** Where a material comes from (F-502): built in, a built-in material the user edited, or one the user added. */
export type MaterialOrigin = 'built_in' | 'edited' | 'added';

/** Every value of a material the user can set, without its sources (F-502). Units are in the names. */
export interface MaterialValues {
  name: string;
  /** The filament whose values the material carries. */
  based_on: string;
  density_g_per_cm3: number;
  /** Tensile strength of printed test bars along the layers. */
  tensile_xy_mpa: number;
  /** Tensile strength across the layers, where printed parts are weakest. */
  tensile_z_mpa: number;
  /** How the strength's test bars were treated. */
  strength_condition: string;
  /** The heat deflection temperature under a load of ISO 75; `null` while not known. */
  heat_limit: { hdt_c: number; load_mpa: number; condition: string } | null;
  /** How much a part shrinks, in percent of its length; `null` while not known. */
  shrinkage: { min_pct: number; max_pct: number } | null;
  min_wall_perimeters: number;
}

/** Where values were published. */
export interface Source {
  title: string;
  url: string;
  /** The day the values were last compared with it, `YYYY-MM-DD`. */
  checked: string;
}

/** The sources of each group of a material's values; an empty list means the user entered them. */
export interface GroupSources {
  density: Source[];
  strength: Source[];
  heat_limit: Source[];
  shrinkage: Source[];
  min_wall: Source[];
}

/** One material (F-502). */
export interface MaterialView {
  id: string;
  origin: MaterialOrigin;
  /** `null` when the library's row cannot be read. */
  values: MaterialValues | null;
  sources: GroupSources | null;
  /** For a material the user added: the id of the built-in material whose fit tables it builds with, the one it was copied from. `null` for the others, and with `values`. */
  fit_material: string | null;
  /** Why the library's row cannot be read. */
  error: string | null;
}

/** The materials slice (F-502). */
export interface MaterialsView {
  /** The built-in materials in the order of F-502, then the user's, by name. */
  materials: MaterialView[];
  /** Whether the library database is open, so edits can be kept. */
  editable: boolean;
  /** Why the library database could not be opened or read, until it can. */
  error: Failure | null;
}

/** What a component is (F-400). Screws, nuts, inserts, bearings and shafts are standard parts instead. */
export type ComponentCategory =
  | 'motor_brushless'
  | 'motor_brushed'
  | 'esc'
  | 'servo'
  | 'receiver'
  | 'battery'
  | 'wheel'
  | 'gear'
  | 'spring'
  | 'shock'
  | 'ball_joint'
  | 'differential'
  | 'drive_shaft'
  | 'other';

/** What a component can have beside its body. Its size may be unknown. */
export type ComponentFeature = 'flange' | 'boss' | 'shaft' | 'bore' | 'rim' | 'hex' | 'bearings' | 'span' | 'eyes' | 'rod' | 'mount';

/** A group of a component's sizes. */
export type ComponentSize = 'envelope' | ComponentFeature;

/** What every group of a spec's values says of itself. */
export interface Provenance {
  /** The user measured it on the real component. */
  measured?: boolean;
  /** Keys into the spec's `sources`. The core decides them, whatever the window sends. */
  cite?: string[];
}

/** Mounting holes on a circle (`pitch_circle_mm`, `count`) or in a rectangle (`spacing_x_mm`, `spacing_y_mm`), threaded (`depth_mm`) or plain (`diameter_mm`). */
export interface ComponentHoles {
  /** The screw, such as `M3`. */
  thread: string;
  pitch_circle_mm?: number;
  count?: number;
  first_deg?: number;
  spacing_x_mm?: number;
  spacing_y_mm?: number;
  depth_mm?: number;
  diameter_mm?: number;
}

/** What a component keeps free for (F-404). */
export type ZoneKind = 'cooling' | 'cables' | 'connector' | 'moving';

/** The room next to one side of a component that other parts leave free. */
export interface ComponentZone {
  zone: ZoneKind;
  side: 'mount' | 'away' | 'around' | 'east' | 'west' | 'north' | 'south';
  reach_mm: number;
  /** Beside the body: where it begins and ends, from the mounting face. The body's whole height without them. */
  from_mm?: number;
  to_mm?: number;
}

/** A component's spec without its id and sources: what the user can set (F-402). Every length is in millimetres and counts from the mounting face. */
export interface ComponentDraft {
  maker?: string;
  model: string;
  category: ComponentCategory;
  note?: string | null;
  license?: string | null;
  /** What it has, though nobody knows its size yet. */
  unknown?: ComponentFeature[];
  envelope: Provenance & {
    shape: 'cylinder' | 'box';
    diameter_mm?: number;
    length_mm: number;
    width_mm?: number;
    height_mm?: number;
    /** How far the body reaches below the mounting face. */
    sinks_mm?: number;
  };
  flange?: (Provenance & { length_mm: number; width_mm: number; thickness_mm: number }) | null;
  boss?: (Provenance & { diameter_mm: number; height_mm: number }) | null;
  shaft?:
    | (Provenance & {
        diameter_mm: number;
        length_mm: number;
        side: 'mount' | 'away' | 'both';
        offset_mm?: number;
        flat_mm?: number;
        flat_length_mm?: number;
      })
    | null;
  bore?: (Provenance & { diameter_mm: number }) | null;
  /** The room inside a wheel's rim, down to its hub. */
  rim?: (Provenance & { diameter_mm: number }) | null;
  /** The hex a wheel is turned by: its nut on the axle goes in. */
  hex?: (Provenance & { across_mm: number; depth_mm?: number }) | null;
  /** The ball bearing it turns in, one on each side, by its size, such as `6800`. */
  bearings?: (Provenance & { size: string }) | null;
  /** From the middle of one end to the middle of the other; `shortest_mm` where it can be pushed together. */
  span?: (Provenance & { longest_mm: number; shortest_mm?: number }) | null;
  /** The balls at the ends of a shock or a ball joint, which a screw goes through. */
  eyes?: (Provenance & { hole_mm: number; width_mm: number; thread: string; tilt_deg?: number }) | null;
  /** The round bar between the ends; a shock's slides into its housing, and a ball joint's may have a thread. */
  rod?: (Provenance & { diameter_mm: number; housing_mm?: number; thread?: string; depth_mm?: number }) | null;
  mount?: (Provenance & { holes: ComponentHoles[] }) | null;
  keep_out?: (Provenance & { zones: ComponentZone[] }) | null;
  mass?: (Provenance & { g: number }) | null;
  electrical?:
    | (Provenance & {
        kv?: number;
        min_voltage_v?: number;
        max_voltage_v?: number;
        nominal_voltage_v?: number;
        current_a?: number;
        capacity_mah?: number;
        /** How far a servo turns each way from its middle. */
        turn_deg?: number;
      })
    | null;
  price?: { amount: number; currency: string } | null;
}

/** A component's spec as the core keeps it (F-402, D-06). */
export interface ComponentSpec extends ComponentDraft {
  schema_version: number;
  id: string;
  /** Where the values come from, by the key a group cites. */
  sources?: Record<string, Source>;
}

/** A size nobody has measured on the real component, and what it rests on: a source, the user's word, or nothing. */
export interface Unmeasured {
  size: ComponentSize;
  basis: 'published' | 'typed' | 'unknown';
}

/** A component that may take another one's place, or the one that has it (F-405). */
export interface SwapKind {
  id: string;
  spec: ComponentSpec;
  /** For one piece: what the user noted for it in this project, else what the library has. */
  price: { amount: number; currency: string } | null;
}

/** What a component has otherwise than the one it may take the place of: a group of its spec, or its price. */
export type SwapDifference = ComponentSize | 'mass' | 'price';

/** `component_swaps`: the component a feature places, with the sizes the project keeps of it, and the others of its kind in the library, the likest first (F-405). */
export interface ComponentSwaps {
  was: SwapKind;
  others: (SwapKind & { differs: SwapDifference[] })[];
}

/** One component of the library (F-400). */
export interface ComponentView {
  id: string;
  origin: MaterialOrigin;
  /** `null` when the library's row cannot be read. */
  spec: ComponentSpec | null;
  /** The sizes nobody has measured; empty once each one is. */
  unmeasured: Unmeasured[];
  /** Why the library's row cannot be read. */
  error: string | null;
}

/** The components slice (F-400, F-402). */
export interface ComponentsView {
  /** The built-in components, then the user's, by name. */
  components: ComponentView[];
  /** Whether the library database is open, so changes can be kept. */
  editable: boolean;
  /** Why it could not be opened or read, until it can. */
  error: Failure | null;
}

/** A value of a component that a datasheet can hold, as the assistant names it (F-403). */
export type ComponentFact =
  | 'maker'
  | 'model'
  | 'category'
  | 'body_diameter'
  | 'body_length'
  | 'body_width'
  | 'body_height'
  | 'body_below_mount'
  | 'ears_length'
  | 'ears_width'
  | 'ears_thickness'
  | 'boss_diameter'
  | 'boss_height'
  | 'shaft_diameter'
  | 'shaft_length'
  | 'shaft_offset'
  | 'shaft_flat'
  | 'shaft_flat_length'
  | 'bore_diameter'
  | 'holes_thread'
  | 'holes_count'
  | 'holes_circle'
  | 'holes_spacing_x'
  | 'holes_spacing_y'
  | 'holes_depth'
  | 'holes_diameter'
  | 'weight'
  | 'kv'
  | 'voltage_min'
  | 'voltage_max'
  | 'voltage_nominal'
  | 'current'
  | 'capacity';

/** Where a datasheet says a value: the words round it on that page. `from_picture`: the page has no text that holds them, so only the user can compare them. */
export interface DatasheetPlace {
  page: number;
  quote: string;
  from_picture?: boolean;
}

/** One value a field could have. One that was neither measured nor read is what such a component usually has. */
export interface FileOffer {
  value: number | string;
  /** It was measured in the STEP file. */
  measured: boolean;
  /** Where the datasheet says it. */
  places: DatasheetPlace[];
}

/**
 * A field of a new component's form as its maker's files fill it in (F-403).
 * `ready`: there is one value. `differs`: there are several, and the user
 * picks. `check`: a model read the only one from a picture. `open`: neither
 * file says it.
 */
export interface FileField {
  /** As the form names it, such as `shaft.length_mm`. A row of holes is named by where it is from, such as `mount.s1-0-2.thread`. */
  name: string;
  state: 'ready' | 'differs' | 'check' | 'open';
  offers: FileOffer[];
  /** The hole a screw is asked for, while its size alone does not say which. */
  hole_mm?: number;
}

/** One side a component could be mounted by, as measured in its STEP file: what tells the sides apart. */
export interface MeasuredSide {
  shaft?: { side: 'mount' | 'away' };
  /** It has a shaft beside the line a spec can have one on. */
  shaft_aside?: boolean;
  holes: { count?: number; spacing_x_mm?: number; spacing_y_mm?: number }[];
  /** Holes that lie in no pattern a spec can have. */
  odd_holes?: number;
}

/** The slice of the maker's files of the component that is being added (F-403). The files stay where the user has them (F-709). */
export interface ComponentFilesView {
  /** The form of a new component is open and takes files. */
  open: boolean;
  /** The user holds files over the window. */
  over: boolean;
  step_file: {
    name: string;
    state: 'reading' | 'read' | 'failed';
    error: Failure | null;
    /** The likeliest first. */
    sides: MeasuredSide[];
    /** Which of them the fields are measured from. */
    side: number;
  } | null;
  datasheet: {
    name: string;
    /** `closed`: it cannot be opened. `waiting`: for the user to have it read. */
    state: 'opening' | 'closed' | 'waiting' | 'reading' | 'read' | 'stopped' | 'limit' | 'failed';
    error: Failure | null;
    pages: number;
    /** The model that reads it, or read it last. */
    read_by: string | null;
    /** How many values were found in it. */
    found: number;
    limit: ChatReached | null;
  } | null;
  /** The last file that could not be taken. */
  refused: { name: string; error: Failure } | null;
  fields: FileField[];
  /** What the datasheet says and no field takes. */
  loose: { fact: ComponentFact; holes?: number; value: number | string; place: DatasheetPlace }[];
}

/** What `components_save` answers: the component's id and the revision that shows it. */
export interface ComponentSaved extends Applied {
  id: string;
}

/** A slicer the app imports printers from (F-500). */
export type Slicer = 'orcaslicer' | 'prusaslicer';

/** What a printer is, as the core holds it (F-500, F-801, D-07). Built-in ones also cite the sources of each group. */
export interface PrinterProfile {
  id: string;
  name: string;
  vendor: string;
  /** The built-in printer whose default fit tables an imported one builds with. */
  fit_printer?: string;
  build_volume: { x_mm: number; y_mm: number; z_mm: number };
  /** The plate and height parts may use (D-07, F-802): the plate less `edge_margin_mm` on each side, and its exclusion zones. */
  usable: { x_mm: number; y_mm: number; height_mm: number; edge_margin_mm: number; exclusion_zones: ExclusionZone[] };
  /** Left out when the slicer does not say. */
  enclosure?: { enclosed: boolean };
  nozzles: {
    diameter_mm: number;
    material: NozzleMaterial;
    min_layer_mm: number;
    max_layer_mm: number;
    /** The one the printer ships with, or the imported preset prints with. */
    included: boolean;
  }[];
  plates: { id: string; name: string; included: boolean }[];
  /** The preset an imported printer comes from. */
  imported?: { slicer: Slicer; preset: string };
}

/** A rectangle of the plate the tool head must not print on, from the printable area's front-left corner. */
export interface ExclusionZone {
  name: string;
  x_min_mm: number;
  y_min_mm: number;
  x_max_mm: number;
  y_max_mm: number;
}

/** One printer (F-500). */
export interface PrinterView {
  id: string;
  origin: 'built_in' | 'imported';
  /** `null` when the library's row cannot be read. */
  profile: PrinterProfile | null;
  /** Why the library's row cannot be read. */
  error: string | null;
}

/** The printers slice (F-500). */
export interface PrintersView {
  /** The built-in printers, then the imported ones, by name. */
  printers: PrinterView[];
  /** The id of the printer new projects start with (F-800). */
  default: string;
  /** Whether the library database is open, so an import can be kept. */
  editable: boolean;
  /** Why the library database could not be opened or read, until it can. */
  error: Failure | null;
}

/** Why a slicer's preset cannot be imported (F-500). */
export type PresetRefusal =
  | { kind: 'resin' }
  | { kind: 'bed_shape' }
  | { kind: 'missing_parent'; parent: string }
  | { kind: 'unreadable'; detail: string };

/** One printer preset of a slicer: either the profile an import would keep, or why there is none. */
export interface PresetView {
  preset: string;
  /** Whether the user saved it; if not, it came with the slicer. */
  own: boolean;
  vendor: string;
  profile: PrinterProfile | null;
  refusal: PresetRefusal | null;
}

/** An installed slicer and its printer presets (F-500). */
export interface SlicerView {
  slicer: Slicer;
  /** Its own name, such as `OrcaSlicer`. */
  name: string;
  presets: PresetView[];
  /** Files that could not be read, from the slicer's settings folder. */
  problems: { file: string; detail: string }[];
}

/** What `printers_import` answers: the printer's id and the revision that shows it. */
export interface PrinterImported extends Applied {
  id: string;
}

/** What `materials_add` answers: the new material's id and the revision that shows it. */
export interface MaterialAdded extends Applied {
  id: string;
}

/**
 * The adapters the app has (F-300, F-313): Claude with an API key, Claude
 * on the user's own plan through their Claude Code (AD-22), and any server
 * that speaks the OpenAI chat API, such as Ollama.
 */
export type ModelProvider = 'anthropic' | 'claude_code' | 'openai_compatible';

/** A model the model menu offers: its id and the name it shows. */
export interface ModelChoice {
  id: string;
  label: string;
  /** Anthropic keeps its requests and replies for 30 days, unless it approved the organization to use the model without that. */
  retained: boolean;
}

/** A capability of a model, in the order the settings show them (F-302). */
export type CapabilityName =
  | 'tools'
  | 'images'
  | 'structured_output'
  | 'streaming'
  | 'thinking'
  | 'context_tokens'
  | 'output_tokens';

/**
 * Where a capability's value comes from: the adapter decides it (`fixed`),
 * the user set it by hand (`set`), detection found it (`detected`), or the
 * app goes by what it did before detection (`assumed`).
 */
export type CapabilityOrigin = 'fixed' | 'set' | 'detected' | 'assumed';

/** One capability of a model: yes or no, or a number of tokens. */
export interface CapabilityView {
  name: CapabilityName;
  /** What the app goes by; `null` for a token count nobody knows. */
  value: boolean | number | null;
  origin: CapabilityOrigin;
  /** What detection found, also when a value set by hand covers it. */
  detected: boolean | number | null;
}

/** What an adapter's model can do, value by value (F-302). */
export interface CapabilitiesView {
  /** The model the values are for. */
  model: string;
  values: CapabilityView[];
  /** Whether detection answered for this model in this session. */
  detected: boolean;
  /** Who detection asked, such as `ollama`; `null` until it answered, or when nobody knew the model. */
  source: 'anthropic_api' | 'claude_list' | 'model_list' | 'ollama' | 'lm_studio' | 'llama_cpp' | null;
  /** Why detection failed. */
  error: Failure | null;
}

/** What the app knows of the user's Claude Code (F-313). */
export interface ClaudeCodeView {
  model: string;
  capabilities: CapabilitiesView | null;
  /** Whether the core has looked for Claude Code yet; it looks off the main thread at start. */
  looked: boolean;
  /** Whether Claude Code is on this computer. */
  found: boolean;
  /** The version it said when last asked. */
  version: string | null;
  /** Whether it said it is signed in; `null` until asked, or when it did not say. */
  signed_in: boolean | null;
  /** Why the last question to it failed. */
  error: Failure | null;
}

/** The models the server at `base_url` offered when last asked, or why it did not answer. */
export interface FoundModels {
  base_url: string;
  /** The first models by name, at most 100. */
  models: string[];
  /** How many models the server offers in all. */
  total: number;
  error: Failure | null;
}

/** The models slice (F-300, F-313). The chat slice names the connected model. */
export interface ModelsView {
  /** The adapter in use; `null` until the user picks one. */
  provider: ModelProvider | null;
  anthropic: { model: string; capabilities: CapabilitiesView | null };
  claude_code: ClaudeCodeView;
  /**
   * `base_url` is the server's address up to `/chat/completions`, such as
   * `http://localhost:11434/v1`. `local` says it is on this computer, so
   * local-only mode lets the app reach it (F-304). `found` holds what the
   * servers last asked offered, newest first, one entry for each address.
   * `capabilities` is `null` until a model is named.
   */
  openai_compatible: {
    base_url: string;
    model: string;
    capabilities: CapabilitiesView | null;
    local: boolean;
    found: FoundModels[];
  };
  /** The Claude models the menu offers, for both Claude adapters. */
  claude_models: ModelChoice[];
  /** Why the picked model is not connected, until it is. */
  error: Failure | null;
}

/** An image attached to a message: the window shows its name, not its pixels. */
export interface ChatImage {
  id: number;
  name: string;
  media_type: string;
  bytes: number;
  /** Whether the image still goes with the conversation: one of a conversation read back from its file is only named there (D-11). */
  kept: boolean;
}

/**
 * Where a message stands: a reply streams, then ends done, cut off, stopped
 * or failed. `limit`: the turn reached one of its limits and stopped there
 * (F-209); `limit` on the message says which. `retried`: it failed, and the
 * app asked for it again; `retry` says which try that was. `interrupted`: the
 * project closed before the reply ended (D-11).
 */
export type ChatState = 'done' | 'streaming' | 'cut_off' | 'stopped' | 'failed' | 'retried' | 'limit' | 'interrupted';

/** The try of a reply that followed a failed one: `number` of at most `of`, `wait_s` seconds later (F-309). */
export interface ChatRetry {
  number: number;
  of: number;
  wait_s: number;
}

/** A limit of an AI turn (F-209). `run_cost`: what the user allows all stages of a run together (F-215). `stalled`: tool calls that changed nothing new. `repeated`: replies with a call refused for the same reason. `budget`: its provider's budget for the month (F-305). `context`: the model's context window, in tokens (F-307). `window`: that window again, for a turn whose first request it cannot hold. */
export type LimitName = 'tool_calls' | 'stalled' | 'repeated' | 'time' | 'tokens' | 'cost' | 'run_cost' | 'budget' | 'context' | 'window';

/** The limit a turn reached: what it allowed, and what the turn had used. Time is in minutes, cost in US dollars. */
export interface ChatReached {
  limit: LimitName;
  allowed: number;
  used: number;
}

/** The limits of an AI turn (F-209). */
export interface Limits {
  tool_calls: number;
  minutes: number;
  tokens: number;
  cost_usd: number;
}

/** A tool call that waits for the user's click before it runs (F-209, NF-12). */
export interface ChatConfirming {
  /** The reply that made the call. */
  reply: number;
  /** The call's id, as the model named it. */
  id: string;
  tool: string;
  /** The call's input, as the model gave it: shown as text. */
  input: unknown;
  /** `risky`: the tool deletes, overwrites or leaves the project. `after_outside_text`: the turn read outside content, such as an image, and the tool acts outside the model. */
  why: 'risky' | 'after_outside_text';
  /** What the call would do to targets, in a build to those the build has by now (F-800). Empty for a call that moves none, and for one its tool refuses. */
  targets: TargetChange[];
}

/** A tool call of a reply, and what came of it (F-202). */
export interface ChatCall {
  /** The call's id, as the model named it. */
  id: string;
  /** The tool, as the model called it. */
  tool: string;
  input: unknown;
  /** `not_run`: the reply was cut off, so the call did not run. */
  state: 'ok' | 'failed' | 'not_run';
  /** The tool's error code, such as `DENIED`, for a call that failed. */
  code: string | null;
  /** Why the call failed or did not run. */
  detail: string | null;
  /** Where a failed call failed, as far as the core knows. */
  place: { part: string | null; feature: string | null; reference: string | null } | null;
  /** The fixes the core offered the model for a failed call (F-214). */
  fixes: Fix[];
}

/** One message of the conversation. */
export interface ChatMessage {
  id: number;
  role: 'user' | 'assistant';
  /** For a reply under way, the text it had when the slice was sent; the pieces since come as `agent:stream`. */
  text: string;
  images: ChatImage[];
  /** What was selected when the message was sent, as the model got it (F-110). */
  selection: Selected[];
  state: ChatState;
  /** Why a reply failed. */
  error: Failure | null;
  /** The try that followed, for state `retried`. */
  retry: ChatRetry | null;
  /** A reply's tool calls, in order. */
  calls: ChatCall[];
  /** The user's answers to the assistant's questions (F-203). */
  answers: ChatAnswer[];
  /** The plan card this message approved, and whether the user edited it first (F-204). */
  approval: ChatApproval | null;
  /** What Verify measured after this reply ended the build (AD-18). */
  verdict: Verdict | null;
  /** The limit the turn reached at this reply, for state `limit` (F-209). */
  limit: ChatReached | null;
  /** The model reasoned for this reply; a reply cut off with no text spent its tokens on that. */
  thought: boolean;
  /** The parts the app showed the assistant pictures of after this reply, to check its build (F-206). */
  looked: string[];
  /** What the assistant changed after it looked was taken back at this reply: the build is what Verify passed. */
  taken_back: boolean;
  /** The id of the model that gave the reply, which the user can switch in mid-conversation (UC-08); `null` for the user's message. */
  model: string | null;
  /** The program from outside that wrote the message where the user's would stand (F-310). */
  by: string | null;
  /** The stage of a run it belongs to (F-215); the app wrote the user's messages of a stage. */
  stage: { run: number; stage: number } | null;
  /** The user wanted the plan before it in stages (F-215). */
  asks_stages: boolean;
  /** What the app told the assistant with the message, such as the changes it tried after a failed print (F-907). */
  facts: string | null;
  /** The user let the build of this plan go on with it, by the reply that proposed the plan (F-209); the app wrote the text. */
  goes_on: number | null;
}

/** The user's approval of a plan card. */
export interface ChatApproval {
  /** The reply that proposed the plan. */
  plan: number;
  edited: boolean;
}

/** What a plan says it builds and how success is measured: `submit_plan`'s input (Appendix A). */
export interface PlanInput {
  summary?: string;
  /** The key sizes: parameters the user can change later with a slider (F-102). */
  parameters?: PlanParameter[];
  /** What is bought and built around, each at its place (F-404). */
  components?: PlanComponent[];
  /** The rooms the components have to fit in (F-407). */
  spaces?: PlanSpace[];
  steps: string[];
  /** The tools the steps need, for a build in a small context window (F-307). */
  tools?: string[];
  /** About how many tool calls the build takes (F-209). */
  call_count?: number;
  /** The parts of a longer piece of work, in their order (F-215). */
  stages?: PlanStage[];
  assertions: PlanAssertion[];
}

/** A stage of a plan: a part, or a few that belong together (F-215). */
export interface PlanStage {
  id: string;
  /** What it builds, in the assistant's words. */
  builds: string;
  parts?: string[];
  /** The earlier stages it builds on, by id. */
  needs?: string[];
  call_count: number;
}

/** How the user wants plans built (F-215): in one piece, alone in stages, or by the plan. */
export type WorkMode = 'auto' | 'assistant' | 'agent';

/** What a run may take until it needs the user again (F-209, F-215). */
export interface RunLimits {
  minutes: number;
  cost_usd: number;
}

/** How a plan card proposes to build the plan (F-215). */
export interface PlanPick {
  mode: Exclude<WorkMode, 'auto'>;
  /** `chosen`: the user picked it on the switch. Auto picks for `long`, `short` or `one_piece`, a plan without stages. `model`: the model in use can do no run. */
  why: 'chosen' | 'long' | 'short' | 'one_piece' | 'model';
  /** How many stages the plan has; with less than two, the assistant is asked for them first. */
  stages: number;
  limits: RunLimits;
}

/** Where a stage of a run stands. `asked`: it waits for the user's answer. `left_out`: it needs a stage that is not there. */
/** `paused`: it stopped before its end, and waits for the user with what it built, if anything (F-209). */
export type StageState = 'waiting' | 'working' | 'asked' | 'built' | 'paused' | 'failed' | 'left_out' | 'accepted' | 'rejected';

/** A stage of a run, as the assistant works through it (F-215). */
export interface RunStage {
  id: string;
  builds: string;
  parts: string[];
  state: StageState;
  /** The reply that proposed its own plan. */
  plan: number | null;
  /** Its checks hold, but for those `to_confirm` is about. */
  sound: boolean;
  /** A check of it fails until the user says yes to its correction, on the card of its own plan (AD-18). */
  to_confirm: boolean;
  questions: ChatQuestion[];
  answers: ChatAnswer[];
  /** Why it could not be built, or not to its end: also of one the user kept as it was. */
  failure: 'limit' | 'cut_off' | 'no_plan' | 'stopped' | null;
  /** The user can keep it: it is built, or stopped with something built. */
  can_keep: boolean;
  /** The stages it cannot stay without, by their places, while the run waits. */
  rests_on: number[];
}

/** Why a build or a run stopped before its end: at the user's word, without an answer from the provider, at a limit, since a reply was cut off, or since the project closed (F-209). */
export type PauseReason = 'stopped' | 'failed' | 'limit' | 'cut_off' | 'closed';

/** A plan the assistant works through alone, stage by stage (F-215). */
export interface ChatRun {
  /** The reply that proposed the plan. */
  plan: number;
  /** `lost`: the project closed before the user decided. `outdated`: and its files are other ones now than its stages were built on. */
  state: 'working' | 'waiting' | 'decided' | 'lost' | 'outdated';
  /** Why it waits though stages are left. `failed`: the provider did. `closed`: the project closed while a stage was under way. */
  pause: Exclude<PauseReason, 'cut_off'> | null;
  limit: ChatReached | null;
  limits: RunLimits;
  tokens: number;
  /** `null` when the model's price is unknown. */
  cost_usd: number | null;
  can_go_on: boolean;
  stages: RunStage[];
  /** How the checks of the whole plan stood once nothing was left to do. */
  verdict: Verdict | null;
}

/** A stage the user accepts, and the name of its undo step. */
export interface ChosenStage {
  stage: number;
  label: string;
}

/** A key size of a plan. Verify checks it as `parameters.<name>`. */
export interface PlanParameter {
  name: string;
  value: string;
}

/** A component of a plan at its place. Verify checks it as `layout.<part>`. */
export interface PlanComponent {
  /** Its part, and its place. */
  part: string;
  component: string;
  /** The space it stands on and has to fit in. */
  space?: string;
  /** The middle of its mounting face, in the project or from the middle of its space's floor. */
  at_mm?: InputValue[];
  /** About X, then Y, then Z. */
  turn_deg?: InputValue[];
  /** How long a shock is there, eye to eye: as long as it goes without it. */
  length_mm?: InputValue;
  /** The part it is screwed to. */
  held_by?: string;
}

/** A room of a plan's skeleton. Verify checks it as `spaces.<name>`. */
export interface PlanSpace {
  name: string;
  from_mm: InputValue[];
  to_mm: InputValue[];
}

/** What does not go together of the components of a plan, where it puts them, and what may not, since it could not be compared (F-407). */
export type PlanTried = { collisions: Collision[]; no_room: NoRoom[] } & Pick<CollisionsView, 'not_compared'>;

/** One check the core measures in Verify (F-204, AD-18). The fields beyond `id`, `kind` and `part` depend on the kind. */
export interface PlanAssertion {
  id: string;
  kind: 'size' | 'hole' | 'clearance' | 'axis_distance' | 'position' | 'checks_pass' | 'fits_target' | 'no_collisions' | 'can_be_assembled' | 'moves_freely';
  part?: string;
  /** size: of the part's box. position: of the project. */
  axis?: 'X' | 'Y' | 'Z';
  /** hole: the feature that makes the holes. */
  feature?: string;
  /** hole: one hole of the feature. */
  point?: string;
  /** clearance: the face measured from, by its Appendix B name. axis_distance: the wall of the hole measured from the middle of. */
  ref?: string;
  /** clearance and axis_distance: the face measured to. */
  to?: string;
  /** clearance and axis_distance: the part `to` is of, when it is another. */
  to_part?: string;
  /** position: the place, for a part that stands in several. */
  place?: string;
  min_mm?: number;
  max_mm?: number;
  hole_kind?: string;
  size?: string;
  /** fits_target: the id of what the part is printed in. Approving the plan allows the assistant to set it (F-209). */
  material?: string;
}

/**
 * How one assertion stood when the core measured it. `warned`: it does not
 * hold and fails nothing, such as a screw that no key reaches (F-112).
 * `pending`: it is measured once the build is done, or a later stage has to use the size (F-215). `unchecked`: not checked,
 * for the reason `detail` gives, such as a check this version does not have.
 */
export type CheckStatus = 'passed' | 'failed' | 'warned' | 'pending' | 'unchecked';

export interface PlanCheck {
  /** The assertion's id. */
  id: string;
  status: CheckStatus;
  measured_mm: number | null;
  /** What was measured and wanted, or why it was not checked. */
  detail: string | null;
}

/** What the core measured of a plan's assertions: not what the assistant said (AD-18). */
export interface Verdict {
  checks: PlanCheck[];
}

/**
 * Where a plan card stands: it waits for approval, was set aside by another
 * message, is being built, waits for the user's Accept or Reject, or ended.
 * `unchanged`: the build left the model as it was, such as one that only
 * exports a part, so nothing waited for the user (F-205).
 * `review`: the change waits for the user, also what a build made that
 * stopped before its end: then `pause` says why (F-209).
 * `lost`: the project closed before the user accepted the change (D-11).
 * `running`: its stages are built one after the other (F-215).
 */
export type PlanState =
  | 'proposed'
  | 'set_aside'
  | 'building'
  | 'running'
  | 'review'
  | 'accepted'
  | 'rejected'
  | 'unchanged'
  | 'stopped'
  | 'lost';

/** The limits per request a plan raises for its own build once approved, each `null` when the user's own is enough (F-209). */
export interface PlanRaises {
  /** About how many tool calls the plan takes. */
  calls: number;
  tool_calls: number | null;
  tokens: number | null;
}

/** A check of the plan and what the assistant would have instead, each with what the core measured for it (F-204, AD-18). */
export interface ChatCorrection {
  /** The check as the user approved it. */
  planned: PlanAssertion;
  was: PlanCheck;
  corrected: PlanAssertion;
  now: PlanCheck;
  /** What was wrong with it, in the assistant's words. */
  reason: string;
  /** The user said yes. Without it the check stays failed. */
  accepted: boolean;
}

/** A plan card under the reply that proposed it (F-204). */
export interface ChatPlan {
  /** The reply that proposed it. */
  reply: number;
  state: PlanState;
  /** The plan as the assistant submitted it. */
  proposed: PlanInput;
  /** The plan the user approved, with their edits: the one built and measured. */
  approved: PlanInput | null;
  /** What its build may use beyond the user's limits per request, while the plan waits for approval; `null` when it fits them (F-209). */
  raises: PlanRaises | null;
  /** How the card proposes to build it, while it waits for approval (F-215). */
  picks: PlanPick | null;
  /** The last Verify of the build, with the corrections the user said yes to. Of one that stopped before its end: how the checks stood then. */
  verdict: Verdict | null;
  /** Why the build stopped before its end, also once the user decided on what it made; `null` for one that came to it (F-209). */
  pause: PauseReason | null;
  /** The limit it stopped at, if it was one. */
  limit: ChatReached | null;
  /** The checks of the plan the assistant says were wrong, once the build waits for the user, who decides on each (F-204). */
  corrections: ChatCorrection[];
  /** How many times Verify measured the build. */
  rounds: number;
  /** The reply the build ended with. */
  ended: number | null;
  /** Whether the assistant looked at pictures of the build as it stands (F-206), not before its last change; `null` when it looked at none. */
  seen: boolean | null;
}

/** Where a proposed project plan stands: it waits for the user, a message set it aside, or they decided. */
export type ProposalState = 'proposed' | 'set_aside' | 'accepted' | 'declined';

/** A project plan the assistant proposed, under the reply that did (F-901, UC-10). Nothing of it is in the project until the user accepts it. */
export interface ChatProposal {
  reply: number;
  state: ProposalState;
  /** The user changed it before they accepted it. */
  edited: boolean;
  /** How many entries and questions it names. */
  entries: number;
  questions: number;
  /** The whole project plan as it would be, while the proposal waits. */
  plan: ProjectPlan | null;
}

/** What the assistant offered to remember, under the reply that did (F-212). Nothing of it is kept until the user clicks. */
export interface ChatOffer {
  /** Its place among the conversation's offers, which names it. */
  at: number;
  reply: number;
  state: 'offered' | 'kept' | 'declined';
  decision: string;
  why: string | null;
  /** The words of the decision it changes. */
  replaces: string | null;
  /** It may come from a picture or a file, so the card asks whether the user decided it (NF-12). */
  outside: boolean;
}

/** The pictures of the build that waits for the user's decision, as the assistant gets them (F-205, F-206). */
export interface BuildPictures {
  parts: PicturedPart[];
  /** The other parts the build changed. */
  others: string[];
}

export interface PicturedPart {
  part: string;
  pictures: PartPicture[];
}

export interface PartPicture {
  view: 'front' | 'right' | 'top' | 'isometric' | 'section';
  /** Where a section cuts: the axis it is square to, and the place on it. */
  cut: { axis: 'X' | 'Y'; at_mm: number } | null;
  /** The PNG file in base64. */
  png: string;
}

/** A question the assistant asked, with the answer it proposes (F-203). */
export interface ChatQuestion {
  question: string;
  default: string;
  /** Answers to pick from; empty when the assistant named none. */
  options: string[];
  /** It is one of the project plan, which takes the answer with the stage that is kept (F-901). */
  planned: boolean;
}

/** The questions a reply asked, while they wait for the user's answers. */
export interface ChatQuestions {
  /** The reply that asked them. */
  reply: number;
  items: ChatQuestion[];
}

/** The user's answer to one question. */
export interface ChatAnswer {
  question: string;
  answer: string;
  /** The user took the assistant's default. */
  default: boolean;
}

/** The conversation slice. */
export interface ChatView {
  /** The connected model's name, or `null` while none is connected. */
  model: string | null;
  /** The program from outside whose turn runs, or that waits for the user: what they answer now goes to it, not to the model (F-310). */
  program: string | null;
  messages: ChatMessage[];
  /** The images attached to the next message. */
  draft: ChatImage[];
  /** The reply under way: its message's id. */
  turn: number | null;
  /** The assistant's questions, while they wait for answers (F-203). */
  questions: ChatQuestions | null;
  /** The plan cards, oldest first (F-204). */
  plans: ChatPlan[];
  /** The project plans the assistant proposed, oldest first (F-901). */
  proposals: ChatProposal[];
  /** What the assistant offered to remember, oldest first (F-212). Nothing waits for the answer. */
  offers: ChatOffer[];
  /** The runs of several stages, oldest first (F-215). */
  runs: ChatRun[];
  /** How the user wants plans built (F-215). */
  mode: WorkMode;
  /** The model in use can build in stages alone. */
  can_run: boolean;
  /** What the conversation waits for from the user. `run`: the stages of a run. */
  waiting: 'answers' | 'approval' | 'review' | 'confirmation' | 'project_plan' | 'run' | null;
  /** The tool call that waits for the user's click, while it waits (F-209, NF-12). */
  confirming: ChatConfirming | null;
  /** The limits the next turn takes (F-209). */
  limits: Limits;
  /** Whether the assistant looks at pictures of what it built, from the next turn on (F-206). */
  looks: boolean;
  /** Whether the cost limit counts the connected model: its price is known. A model without one is held to the other limits only. */
  priced: boolean;
  /** What the turn under way has used, or the last one (F-305). */
  spent: ChatSpent;
  /** What this conversation's replies cost, from its first message on (F-305). */
  session: CostTotal;
  /** The limits the turn under way comes near: it has used 80% of each (F-305). */
  nearing: ChatReached[];
  /** What the model in use can do, as the panel needs it (F-302). */
  abilities: ChatAbilities;
}

/** The project's conversations (D-11): each is a file in its folder, and the last one is shown when it opens. */
export interface ChatsView {
  /** The last used first. */
  items: ChatItem[];
  /** The one the panel shows; `null` for a new one without a message. */
  current: string | null;
  /** Why the conversation is not kept, while it is not. */
  save_error: string | null;
  /** The conversation came from a file this app did not write, or cannot tell: it counts as outside text (NF-12). */
  foreign: boolean;
}

/** A conversation in the list. */
export interface ChatItem {
  id: string;
  /** When it was last used, in UTC; empty when nothing says. */
  at: string;
  /** The start of its first message, on one line. Shown as text (F-810). */
  first: string;
  /** How many images that message carried: it may have no text. */
  images: number;
  /** Why it cannot be read. */
  error: string | null;
}

/** What a turn has used (F-305). */
export interface ChatSpent {
  tokens: number;
  /** In US dollars; `null` while the price of the turn's model is unknown. */
  cost_usd: number | null;
}

/** Tokens, and what they cost in US dollars (F-305). */
export interface CostTotal {
  tokens: number;
  /** The cost of the replies with a known price. */
  cost_usd: number;
  /** The tokens of replies without a known price: `cost_usd` leaves them out. */
  unpriced_tokens: number;
}

/** A provider's budget for the month, in US dollars (F-305). `near`: 80% of it is used. */
export interface BudgetView {
  allowed_usd: number;
  used_usd: number;
  state: 'ok' | 'near' | 'reached';
}

/** What a model costs, in US dollars per million tokens (F-305). */
export interface Price {
  input_usd_per_mtok: number;
  output_usd_per_mtok: number;
}

/** The price of the model an adapter's settings name (F-305). */
export interface PriceView {
  model: string;
  /** Set by the user, built into the app, free, or unknown. */
  state: 'set' | 'built_in' | 'free' | 'unknown';
  /** `null` when the price is unknown. */
  input_usd_per_mtok: number | null;
  output_usd_per_mtok: number | null;
  /** The higher built-in price of a request with a long prompt, if the model has one. */
  long_prompt: ({ over_tokens: number } & Price) | null;
  /** Where a built-in price comes from, and when it was read. */
  source: string | null;
}

/** What one adapter's replies cost, and what they may (F-305). */
export interface ProviderCosts {
  provider: ModelProvider;
  month: CostTotal;
  /** Since the app started. */
  since_start: CostTotal;
  budget: BudgetView | null;
  price: PriceView;
}

/** The costs slice (F-305): the ledger's totals, the budgets and the prices. */
export interface CostsView {
  /** The month of the providers' totals, such as `2026-12`, in UTC; `null` until they are added up. */
  month: string | null;
  providers: ProviderCosts[];
  /** The open project over all its sessions on this computer. */
  project: CostTotal;
  /** Why the library cannot keep or read the ledger. The totals then hold only what the app counted since it started. */
  error: Failure | null;
}

/** Which evaluation tasks a test of a model runs (F-312): five that take minutes, or all of them. */
export type TaskSet = 'short' | 'whole';

/** The groups of the evaluation tasks. */
export type TaskGroup =
  | 'simple'
  | 'fits'
  | 'print_fix'
  | 'parametric'
  | 'shapes'
  | 'assembly'
  | 'pictures'
  | 'measuring'
  | 'components'
  | 'planning'
  | 'exports'
  | 'memory'
  | 'reasons'
  | 'materials'
  | 'optimizing'
  | 'recovery'
  | 'runs'
  | 'car';

/** What a test with one set of tasks takes. */
export interface SetOffer {
  set: TaskSet;
  tasks: number;
  /** What it costs in US dollars, to plan with; `null` while the model's price is unknown. */
  about_usd: number | null;
  /** The cost it stops at; `null` for a model that costs nothing. */
  stop_at_usd: number | null;
  seconds: number;
  /** The time is a guess: no test of this model is kept. */
  guess: boolean;
}

/** What a test of one provider's model takes. */
export interface BenchmarkOffer {
  provider: ModelProvider;
  model: string;
  /** Why no test of it can start now. */
  blocked: Failure | null;
  /** The short set first; empty when the tasks cannot be read. */
  sets: SetOffer[];
}

/** The test of a model that is under way. */
export interface BenchmarkRunning {
  provider: ModelProvider;
  model: string;
  set: TaskSet;
  /** How many tasks ended, and how many of them passed. */
  done: number;
  passed: number;
  of: number;
  /** The English title of the task it works on; `null` while the model gets ready. */
  task: string | null;
  cost_usd: number;
  stop_at_usd: number | null;
  seconds_left: number;
  stopping: boolean;
}

/** One task of a test that ended. */
export interface BenchmarkTask {
  id: string;
  /** In English. */
  title: string;
  group: TaskGroup;
  /** Why it did not pass; `null` for one that did. */
  why: 'wrong' | 'way' | 'unfinished' | 'no_reply' | 'not_run' | null;
  seconds: number;
}

/** What a test of a model gave. */
export interface BenchmarkRun {
  id: number;
  /** RFC 3339 in UTC. */
  started: string;
  provider: ModelProvider;
  model: string;
  set: TaskSet;
  /** The app's version. */
  app: string;
  passed: number;
  /** How many tasks the set has for the model: the test is whole when all of them ran. */
  of: number;
  tasks: BenchmarkTask[];
  groups: { group: TaskGroup; passed: number; tasks: number }[];
  /** What its tasks used together. */
  usage: { tool_calls: number; failed_calls: number; seconds: number };
  spent_usd: number;
  /** Why it is not whole. */
  stopped: 'user' | 'cost' | 'budget' | 'no_reply' | 'app_closed' | 'failed' | null;
}

/** The benchmark slice (F-312). */
export interface BenchmarkView {
  /** Empty until the app has read the tasks. */
  offers: BenchmarkOffer[];
  running: BenchmarkRunning | null;
  /** The newest first. */
  runs: BenchmarkRun[];
  /** Why the last test gave nothing, or why the library cannot keep one. */
  error: Failure | null;
}

/** What the model in use can do (F-302). */
export interface ChatAbilities {
  /** It reads images: the paperclip takes them, and earlier messages' images go with the conversation. */
  images: boolean;
  /** It calls tools: without, it only talks and changes nothing. */
  tools: boolean;
  /** It reasons before it answers. */
  thinking: boolean;
}

/**
 * `agent:stream`: one piece of a reply, or word that the model has started
 * to reason (`thinking`) or that the calls of the reply run now (`tools`),
 * with no text. `seq` counts the turn's pieces from 0.
 */
export interface Piece {
  turn: number;
  seq: number;
  text: string;
  thinking: boolean;
  /** The tools the reply called, in order. Absent before that. */
  tools?: string[];
}

export type SliceName = keyof Slices;

/** Everything the window shows, at one revision. */
export interface Snapshot {
  revision: number;
  slices: Slices;
}

/** `state:patch`: the slices that changed from `base` to `revision`. */
export interface Patch {
  base: number;
  revision: number;
  set: Partial<Slices>;
}

/** A command that worked: the view revision its patch reaches. */
export interface Applied {
  revision: number;
}

/** A warning on a tool's result, such as `REF_MOVED`. */
export interface ToolWarning {
  code: string;
  part?: string;
  feature?: string;
  reference?: string;
  /** How far something is off, in mm, where one length says it, such as how much too long a screw is. */
  mm?: number;
  message?: string;
}

/** Why a tool refused a call (F-214): one of the fixed codes, and where. */
export interface ToolError {
  code: string;
  message: string;
  tool?: string;
  part?: string;
  feature?: string;
  reference?: string;
  /** For `INVALID_INPUT`: the input field at fault. */
  field?: string;
  /** For a failed call of an AI turn: the fixes the model was offered (F-214). */
  fixes: Fix[];
  /** For a hand edit: the message without the ids of the place before it, where it has some. */
  bare?: string;
  /** For a hand edit: what is wrong with a value, for the window to word (NF-19). */
  why?: Why;
}

/** What is wrong with a value (`acw_core::Why`). Numbers come as the core reads them, in mm or degrees. */
export type Why =
  | { kind: 'not_above_zero' | 'not_a_turn' | 'not_a_count'; value: string }
  | { kind: 'not_sides'; least: number; most: number }
  | { kind: 'out_of_range' | 'angle_out_of_range'; least: string; most: string }
  | { kind: 'leans_too_far'; angle: 'camber' | 'toe' | 'caster' | 'kingpin_angle'; least: string; most: string }
  | { kind: 'radius_too_large' | 'lock_too_large'; largest: string }
  | { kind: 'lock_too_small'; smallest: string }
  | { kind: 'wrong_unit'; needs: 'length' | 'angle' | 'number' }
  | { kind: 'no_parameter' | 'taken' | 'upstream'; name: string }
  | { kind: 'loop'; names: string[] }
  | { kind: 'not_a_choice'; choices: string[] }
  | { kind: 'bad_arguments'; function: string }
  | { kind: 'plate_full' | 'plate_locked'; plate: number }
  | { kind: 'nothing_there'; along: string; at: string; detail: string }
  | { kind: 'no_underside'; along: string; at: string; level: string }
  | { kind: 'too_tight'; along: string; at: string; wall: string; detail: string }
  | { kind: 'follows'; original: string }
  | { kind: 'has_image'; image: string }
  | { kind: 'both_sides'; first: string; second: string }
  | { kind: 'still_mirrored'; place: string; other: string }
  | { kind: 'mirrored_across'; place: string }
  | { kind: 'lies_with'; other: string }
  | { kind: 'other_view'; needs: 'side' | 'top' | 'front' }
  | { kind: 'turns_round'; first: number; second: number }
  | { kind: 'no_line'; edge: TraceEdge }
  | { kind: 'several_lines'; edge: TraceEdge; lines: string }
  | { kind: 'lines_too_close'; along: string; at: string; least: string }
  | { kind: 'same_side'; first: string; second: string }
  | { kind: 'section_beyond'; section: string }
  | { kind: 'not_from_the_middle' | 'no_shared_stretch' }
  | { kind: 'piece_of'; whole: string }
  | { kind: 'in_pieces'; pieces: string[] }
  | { kind: 'cuts_no_more'; piece: string }
  | { kind: 'not_readable' | 'mixed_units' | 'no_number' | 'no_steering' | 'fits_no_plate' | 'not_a_profile' | 'fits_whole' | 'no_cut' | 'cut_misses' | 'cut_loose' };

/** What a hand edit or its preview answers (Appendix A, 2.2). */
export interface EditResult {
  ok: boolean;
  measure: Record<string, unknown>;
  warnings: ToolWarning[];
  affected: string[];
  /** Those of `affected` that get another shape: the change rebuilds them (F-119). */
  rebuilt: string[];
  /** The places the change moves, each with its part (F-119). */
  moves: { place: string; part: string }[];
  error: ToolError | null;
}

/** `edit_call`: the view revision its patch reaches, and the tool's result. */
export interface Edited {
  revision: number;
  result: EditResult;
}

/** One of the calls that a hand edit makes together: a tool and its input. */
export interface EditCall {
  tool: string;
  input: unknown;
}

/** What `edit_calls` would answer, and its ghost: `null` when a call is refused. */
export interface EditDraft {
  result: EditResult;
  preview: PreviewView | null;
}

/**
 * A tool the right-click menu may offer (F-120): one a model may call too,
 * that changes or reads the model, with its input schema (Appendix A).
 */
export interface MenuTool {
  /** The versioned id, such as `add_fillet@1`. */
  id: string;
  name: string;
  version: number;
  group: string;
  effect: 'propose' | 'read';
  /** `confirm`: the user's click on its own dialog comes first (F-209). */
  risk: 'safe' | 'confirm';
  summary: string;
  input: Record<string, unknown>;
}

/** The kinds of joint between two printed pieces, in the order `suggest_joints@1` lists them (F-507). */
export type JointKind =
  | 'screw_flange'
  | 'pins'
  | 'glue_tabs'
  | 'lap'
  | 'scarf'
  | 'finger'
  | 'puzzle'
  | 'bow_tie'
  | 'dovetail'
  | 'slide_catch'
  | 'v_guide'
  | 'tongue_groove';

/** One of the two pieces of a joint, by its place in the call. */
export type JointSide = 'a' | 'b';

/**
 * A piece that needs support for a joint as it lies on the plate now (F-504), and why: the joint
 * reaches below the piece, part of it hangs in the air, its holes lie on their side and are too
 * wide, or an end has no room to slope by 45 degrees.
 */
export interface NeedsSupport {
  piece: JointSide;
  why: 'below' | 'over' | 'wide_hole' | 'no_slope';
  /** Laid on the plate the other way up, the piece needs none. */
  turn_over?: boolean;
}

/** One kind of joint on a cut, as `suggest_joints@1` lists it (Appendix A, 2.23). */
export interface JointOption {
  kind: JointKind;
  /** Whether it can be built on this cut. */
  fits: boolean;
  recommended: boolean;
  why_not?: 'too_thin' | 'too_thick' | 'not_a_strip' | 'no_room' | 'no_depth' | 'no_access';
  /** The thinnest cut it takes, with `too_thin`, and the thickest, with `too_thick`. */
  least_mm?: number;
  most_mm?: number;
  /** 1 to 3 against the other kinds; it is no load. */
  strength: number;
  /** Whether the pieces come apart again, unless they are glued. */
  comes_apart: boolean;
  glue: 'none' | 'for_strength' | 'needed';
  screws: boolean;
  /** Published practice asks to avoid it on printed parts. */
  avoid: boolean;
  /** How many pins, lugs, tabs or keys it would get. */
  count?: number;
  /** How much longer each piece gets past the cut; `b` only where it is not zero. */
  adds_mm?: number;
  adds_b_mm?: number;
  /** The pieces that need support for it as they lie on the plate now, where it fits. */
  needs_support?: NeedsSupport[];
  /** The same on the other side of the cut, for a kind that has one here. */
  needs_support_flipped?: NeedsSupport[];
  /** The holes for a larger screw than this need support. */
  widest_screw?: string;
}

/** What `suggest_joints@1` measures: the cut, and every kind of joint on it. */
export interface SuggestedJoints {
  thickness_mm: number;
  length_mm: number;
  /** The two faces lie on each other as drawn; otherwise the joint lays their middles together. */
  in_place: boolean;
  joints: JointOption[];
  /** The two pieces that meet at a cut, by their faces: only `split_joints` names them. */
  between?: [{ part: string; face: string }, { part: string; face: string }];
}

/** Something a part has to stand, as `suggest_material@1` takes it (F-502). */
export type FilamentNeed = 'heat' | 'knocks' | 'load' | 'stiff' | 'flexible' | 'rubbing' | 'sun' | 'lightweight';

/** How a filament stands one need, with the value that says so. */
export interface NeedReason {
  need: FilamentNeed;
  /** `unknown`: no maker publishes the value. */
  grade: 'good' | 'fair' | 'poor' | 'unknown';
  softens_at_c?: number;
  impact_kj_per_m2?: number;
  strength_mpa?: number;
  stiffness_mpa?: number;
  density_g_per_cm3?: number;
  /** The strength or stiffness once it took up water, where that costs it a grade. */
  wet_mpa?: number;
}

/** What to see to before a filament prints well. */
export type FilamentCare = 'closed_chamber' | 'dry' | 'hard_nozzle';

/** Why the printer cannot print a filament. */
export type FilamentObstacle = 'hard_nozzle' | 'wider_nozzle' | 'closed_chamber';

export interface SuitedMaterial {
  material: string;
  name: string;
  recommended: boolean;
  reasons: NeedReason[];
  /** It bends like rubber, which nobody asked for. */
  flexes?: boolean;
  care?: FilamentCare[];
}

export interface UnprintableMaterial {
  material: string;
  name: string;
  why: FilamentObstacle[];
  least_nozzle_mm?: number;
}

/** What `suggest_material@1` measures: the library's filaments, the best one first, and those the printer cannot print. */
export interface SuggestedMaterials {
  materials: SuitedMaterial[];
  left_out: UnprintableMaterial[];
}

/** What `add_joint@1` built, and what it takes besides the two pieces. */
export interface AddedJoint {
  kind: JointKind;
  count: number;
  in_place: boolean;
  adds_mm: number;
  adds_b_mm?: number;
  /** The pieces that need support for it as they lie on the plate now. */
  needs_support: NeedsSupport[];
  glue: JointOption['glue'];
  added: { part: string; features: string[] }[];
  buy: { what: 'screw' | 'heat_insert'; size: string; count: number }[];
  /** Parts of their own, such as a bow-tie key or a pin. */
  print: { part: string; count: number }[];
  fit_sources: string[];
}

/** The formats `export@1` writes: a part (F-702), the outline of a flat face as `dxf` or `svg`, and glTF as `glb` (F-703). */
export type ExportFormat = 'step' | 'stl' | '3mf' | 'glb' | 'dxf' | 'svg';

/** What the DXF or the SVG of a flat face holds (F-703). The thickness is there when the part is the same all the way through. */
export interface ExportedOutline {
  size_mm: [number, number];
  holes: number;
  thickness_mm?: number;
}

/** What the export menu offers: a format of `export@1`, or the 3MF for the slicer of `export_slicer_3mf@1` (F-509). */
export type ExportKind = ExportFormat | 'slicer';

/** The settings `export_slicer_3mf@1` suggests for the part's target (F-509). */
export interface SlicerSettings {
  layer_height_mm: number;
  line_width_mm: number;
  wall_count: number;
  top_layer_count: number;
  bottom_layer_count: number;
  sparse_infill_pct: number;
}

/** Why a command did not work. `code` picks the message the UI shows. */
export interface Failure {
  code: string;
  /** The core's own wording, such as a path. */
  detail: string;
}

type NoArgs = Record<string, never>;

/** Every command, with its arguments and result. */
export interface Commands {
  app_info: { args: NoArgs; result: AppInfo };
  ui_ready: { args: NoArgs; result: number };
  project_snapshot: { args: NoArgs; result: Snapshot };
  /** Where the parts stand with the joints moved as `asked`, the last one moved at the end (F-111). It changes nothing. */
  joint_positions: { args: { asked: Asked[] }; result: JointsMoved };
  /** How far down and up the part at `place` goes with the other joints as `asked` (F-111); `null` for one on no loop. It changes nothing. */
  lift_travel: { args: { asked: Asked[]; place: string }; result: LiftTravel | null };
  /** The system's folder picker; `null` when the user cancels. */
  project_pick_folder: { args: { title: string }; result: string | null };
  project_create: { args: { folder: string; layout?: LayoutStart }; result: Applied };
  layouts_offered: { args: { language: TextLanguage }; result: OfferedLayouts };
  /** The system's file picker for a layout of the user's, which the core reads and keeps a copy of (F-413): its id, or `null` when the user cancels. */
  layout_add: { args: { title: string; filter: string }; result: string | null };
  /** Removes a file of the user's, by the name `layouts_offered` gives it. */
  layout_remove: { args: { file: string }; result: null };
  project_open: { args: { folder: string }; result: Applied };
  project_recover: { args: { restore: boolean }; result: Applied };
  project_close: { args: NoArgs; result: Applied };
  /** Keeps a picture of the open project's model, a PNG in base64, for the list of recent projects (ACW-96). */
  project_picture: { args: { folder: string; picture: string }; result: Applied };
  /** Looks again whether the recent projects are still in their folders. It answers at once; what it finds comes as patches. */
  recent_look: { args: NoArgs; result: null };
  /** Opens a project of the list. One that is not there fails with `recent_missing`, after some seconds when its drive does not answer. */
  recent_open: { args: { folder: string }; result: Applied };
  /** Opens the project in `to`, where the user found the one the list has in `folder`. */
  recent_moved: { args: { folder: string; to: string }; result: Applied };
  /** Takes a project off the list; its folder stays. */
  recent_remove: { args: { folder: string }; result: Applied };
  /** A project's picture, a PNG in base64, or `null` while it has none. */
  recent_picture: { args: { folder: string }; result: string | null };
  /** Takes back the last step; with `to`, every step down to that entry of the timeline, itself included. */
  edit_undo: { args: { based_on: number; to?: number }; result: Applied };
  /** Makes the last undone step again; with `to`, every one up to that entry. */
  edit_redo: { args: { based_on: number; to?: number }; result: Applied };
  /** What changed in the timeline since the stamp `since`, or all of it. It waits for no other command. */
  history_read: { args: { since: number | null }; result: HistoryPage };
  /** The tools the right-click menu may offer, with their input schemas (F-120). */
  tools_list: { args: NoArgs; result: MenuTool[] };
  /**
   * A hand edit through the tool registry (F-107, F-902). `label` names it in
   * the history. `confirmed` says the user clicked OK in the tool's own
   * dialog; without it, a `confirm` tool answers `DENIED` (F-209).
   */
  edit_call: {
    args: { tool: string; input: unknown; label: string; confirmed?: boolean; based_on: number };
    result: Edited;
  };
  /** What `edit_call` would answer, committing nothing (architecture, "Live edits"). */
  edit_preview: { args: { tool: string; input: unknown; based_on: number }; result: EditResult };
  /**
   * Several calls as one hand edit, such as a sketch and its extrusion: they
   * commit together as one undo step named `label`, or not at all (F-902).
   */
  edit_calls: { args: { calls: EditCall[]; label: string; based_on: number }; result: Edited };
  /** What `edit_calls` would answer, with the model as it would be; it commits nothing. */
  edit_calls_preview: { args: { calls: EditCall[]; based_on: number }; result: EditDraft };
  /** Every kind of joint for a cut as `calls` would make it (F-803, F-507): `suggest_joints`' answer, with the two pieces in `between`. */
  split_joints: { args: { calls: EditCall[]; based_on: number; part: string; cut: string; comes_apart: boolean | null }; result: EditResult };
  /**
   * Corrects the fit table of a part's printer and material from what the
   * user reported on its prints (F-904): the library keeps the corrected
   * table and the project moves to it, in one undo step. The core works the
   * numbers out; the result measures what `apply_calibration` does.
   */
  fit_table_correct: { args: { part: string; label: string; based_on: number }; result: Edited };
  /** Selects what the window clicked; with `add`, it joins the selection or leaves it (F-110). */
  selection_set: { args: { target: SelectTarget; add: boolean }; result: Applied };
  selection_clear: { args: NoArgs; result: Applied };
  /** A read tool on the committed model, such as `measure` (F-109); it changes nothing. */
  read_call: { args: { tool: string; input: unknown }; result: EditResult };
  /** The sizes of what `reference` names in `part` of the committed model, as the selection names it (F-107, F-109). It waits for no other command. */
  model_sizes: { args: { part: string; reference: NonNullable<Selected['reference']> }; result: ModelSize[] };
  /** What the committed `part` comes to at each export resolution: its largest error, its triangles and the bytes of its files (F-702). It waits for no other command. */
  export_sizes: { args: { part: string }; result: ExportSize[] };
  /**
   * An export tool, such as `export`, on the committed model: it writes a
   * file to the project's `exports/` and names it (F-702). `label` names the
   * call in the action log. `confirmed` is the user's click for a `confirm`
   * tool, as for `edit_call`: `open_in_slicer` starts their slicer (F-509).
   */
  export_call: { args: { tool: string; input: unknown; label: string; confirmed?: boolean }; result: EditResult };
  /** Shows a file of the project's `exports/`, as the export's answer named it, in the system's file manager (F-702). */
  export_show: { args: { file: string }; result: null };
  /** Sends a message with the attached images and the selection (F-200); the reply streams as `agent:stream`. */
  chat_send: { args: { text: string }; result: Applied };
  /** Answers the assistant's questions, one each in order; `null` takes the default. The turn plans from them (F-203). */
  chat_answer: { args: { answers: (string | null)[] }; result: Applied };
  /** Approves the plan card of the reply `plan` and starts its build (F-204). `edited` is the user's version; the core checks it with `submit_plan`'s rules (`plan_invalid`). */
  chat_approve: { args: { plan: number; edited: PlanInput | null }; result: Applied };
  /** Asks the assistant for the plan once more, with stages (F-215). */
  chat_ask_stages: { args: { plan: number }; result: Applied };
  /** Asks the assistant about the failed print the fixes slice is about, with what the app found; the photo goes along only with `photo` (F-907). */
  chat_ask_print: { args: { text: string; photo: boolean }; result: Applied };
  /** Asks the assistant to repair what the last edit left when it swapped a component, with what the app found (F-405). */
  chat_ask_swap: { args: { text: string }; result: Applied };
  /** Approves the plan as a run: the assistant builds its stages alone within `limits` (F-215). */
  chat_run: { args: { plan: number; edited: PlanInput | null; limits: RunLimits }; result: Applied };
  /** Answers what a stage of the run asked, one answer each; `null` takes the default (F-203, F-215). */
  chat_run_answer: { args: { stage: number; answers: (string | null)[] }; result: Applied };
  /** Lets what waits go on: the run (F-215), or the build that stopped before its end (F-209). */
  chat_go_on: { args: NoArgs; result: Applied };
  /** Keeps the stages of the run that waits, each as an undo step, and rejects the others (F-205, F-215). `chat_reject` rejects them all. */
  chat_run_accept: { args: { stages: ChosenStage[] }; result: Applied };
  /** Says how the assistant builds plans from now on, and keeps it in the settings (F-215). */
  chat_mode: { args: { mode: WorkMode }; result: Applied };
  /** Tries the components of an edited plan where it puts them, before its approval (F-407). Answers `plan_invalid` for one that breaks `submit_plan`'s rules. */
  plan_try: { args: { edited: PlanInput }; result: PlanTried };
  /** Starts a new conversation; the one before stays in the list (D-11). Refused while a turn runs or its change or a call waits for the user; as `chat_unsaved` while the conversation cannot be written, unless the user lets it go with `drop_unsaved`. */
  chat_new: { args: { drop_unsaved: boolean }; result: Applied };
  /** Shows the conversation `id` of the list again, to go on with it (D-11); refused as `chat_new` is. */
  chat_open: { args: { id: string; drop_unsaved: boolean }; result: Applied };
  /** Accepts the build's change: it commits as one undo step named `label` (F-205). */
  chat_accept: { args: { label: string }; result: Applied };
  /** Rejects the build's change: nothing of it is kept (F-205). */
  chat_reject: { args: NoArgs; result: Applied };
  /** Says yes to the correction of the check `check` of the plan of the reply `plan`, or takes the yes back, while the change waits (F-204, AD-18). */
  chat_correct: { args: { plan: number; check: string; yes: boolean }; result: Applied };
  /**
   * Accepts the project plan the reply `reply` proposed: it is the user's edit, one undo step named `label` (F-901).
   * `plan` is their version of it, or `null` as proposed. A refused one is an answer, as for `edit_call`, and the card waits.
   */
  chat_proposal_accept: { args: { reply: number; plan: ProjectPlan | null; label: string; based_on: number }; result: Edited };
  /** Declines the project plan the reply `reply` proposed: nothing of it is kept. */
  chat_proposal_decline: { args: { reply: number }; result: Applied };
  /**
   * Keeps what the assistant offered to remember, the offer at place `offer`: it is the user's edit, one undo step named
   * `label` (F-212). A refused one is an answer, as for `edit_call`, and the card stays. `no_offer` once it was decided.
   */
  chat_offer_keep: { args: { offer: number; label: string; based_on: number }; result: Edited };
  /** Says no to the offer at place `offer`: the assistant does not offer it again in this conversation. */
  chat_offer_decline: { args: { offer: number }; result: Applied };
  /** Says that a decision which came with the project is the user's too (NF-12). The project stays as it is; `no_decision` when it has none of these words. */
  decision_confirm: { args: { decision: string }; result: Applied };
  /** Looks for the fixes of a part that does not rebuild; the fixes slice shows them as they are found (F-214). */
  fix_search: { args: { part: string }; result: Applied };
  /** Looks for the fixes of what a print check finds at a part; the first one found shows as a preview by itself (F-505). */
  fix_finding: { args: { part: string; check: CheckName }; result: Applied };
  /** Looks for the changes that answer the print `record`, which went wrong as the user said (F-907). */
  fix_print: { args: { record: number }; result: Applied };
  /** Shows the fix at `index` of the fixes slice as a preview, in place of the one shown before (F-214, F-205). */
  fix_preview: { args: { index: number }; result: Applied };
  /** Drops the previewed fix; the fixes stay on offer (F-214). */
  fix_back: { args: NoArgs; result: Applied };
  /** Accepts the previewed fix: it commits as one undo step named `label` (F-214). */
  fix_accept: { args: { label: string }; result: Applied };
  /** Keeps the last good state and clears the fixes slice (F-214). */
  fix_dismiss: { args: NoArgs; result: Applied };
  /** Looks for the best way to print a part, with every change it needs; once found it shows as a preview by itself (F-505, F-506). */
  optimize_start: { args: { part: string }; result: Applied };
  /** Previews the way to lie at `index` of the optimize slice, with the changes picked for it. `no_optimization` when there is none. */
  optimize_way: { args: { index: number }; result: Applied };
  /** Takes the change at `index` of the picked way into the preview with what it needs, or leaves it out with what needs it. */
  optimize_change: { args: { index: number; keep: boolean }; result: Applied };
  /** Accepts what the optimization previews: it commits as one undo step named `label`. */
  optimize_accept: { args: { label: string }; result: Applied };
  /** Ends the optimization: its preview goes, and the model stays as it is. */
  optimize_dismiss: { args: NoArgs; result: Applied };
  /** Keeps the project's design as a version called `name` (F-114). It is no step of the undo history. */
  version_keep: { args: { name: string }; result: Applied };
  version_rename: { args: { id: string; name: string }; result: Applied };
  /** Deletes a kept version for good; `version_held` while a variant needs it (F-114, F-209). */
  version_delete: { args: { id: string }; result: Applied };
  /** Holds a kept version against the project as a preview, in place of the one before (F-114, F-205). */
  version_compare: { args: { id: string }; result: Applied };
  /** Closes the comparison: the project is as it was. */
  version_back: { args: NoArgs; result: Applied };
  /** Goes back to the version of the comparison: it commits as one undo step named `label`. What it takes the place of is kept first. */
  version_accept: { args: { label: string }; result: Applied };
  /** Closes the list of what the last change of target did (F-805). Its checks go on. */
  target_change_dismiss: { args: NoArgs; result: Applied };
  /** Stops the turn under way, also a tool call it runs or a click it waits for; what it said stays (F-309, F-209). */
  chat_stop: { args: NoArgs; result: Applied };
  /** The user's click on the call that waits: `allow` runs it, otherwise the model hears that the user declined (F-209, NF-12). */
  chat_confirm: { args: { allow: boolean }; result: Applied };
  /** Sets the limits of the AI turns from the next one on; the core keeps them in the app's settings (`limits_invalid` outside their ranges, F-209). */
  limits_set: { args: { limits: Limits }; result: Applied };
  /** Whether the assistant looks at pictures of what it built before it says done, from the next turn on; the core keeps it in the app's settings (F-206). */
  looks_set: { args: { on: boolean }; result: Applied };
  /** Keeps which sections of the project tree are folded away, in the app's settings. */
  panel_set: { args: { closed: TreeSection[]; sizes: Partial<Record<PanelId, number>> }; result: Applied };
  /** The test piece of a hole or a joint (F-513). The slicer works its print time out until another choice, or `null` once its form closes. */
  test_piece: { args: { choice: TestPieceChoice | null }; result: { revision: number; piece: TestPieceView | null } };
  /** Opens the print dialog for a part or a plate, which is sliced for it from then on, after a look for the slicers and Bambu Connect; closes it with `null` (F-807). */
  print_dialog: { args: { of: PrintOf | null }; result: Applied };
  /** The plate as the job of the print dialog prints it, a PNG in base64; `null` when it cannot be drawn, or the dialog shows another job by now. */
  print_picture: { args: { job: string }; result: string | null };
  /** Opens Bambu Lab's page of Bambu Connect in the user's browser (F-807). */
  connect_page: { args: NoArgs; result: null };
  /** The pictures of the build that waits for the user's Accept or Reject (`no_review`, F-205, F-206). */
  build_pictures: { args: NoArgs; result: BuildPictures };
  /** Sets the price of an adapter's model, or goes back to the built-in one with `null` (F-305). */
  price_set: { args: { provider: ModelProvider; model: string; price: Price | null }; result: Applied };
  /** Sets what a provider's replies may cost in a month, in US dollars, or no budget with `null` (F-305). */
  budget_set: { args: { provider: ModelProvider; usd: number | null }; result: Applied };
  /** Starts a test of a model at the costs that the window named: the core starts nothing that costs more (`benchmark_changed`, F-312). */
  benchmark_start: {
    args: { provider: ModelProvider; model: string; set: TaskSet; about_usd: number; stop_at_usd: number | null };
    result: Applied;
  };
  /** Stops the test under way. It keeps the tasks that ended. */
  benchmark_stop: { args: NoArgs; result: Applied };
  /** Removes what the test `id` gave. */
  benchmark_remove: { args: { id: number }; result: Applied };
  /** The core's own file picker for an image; `images` names its file filter. Nothing changes when the user cancels. */
  chat_attach_image: { args: { title: string; images: string }; result: Applied };
  chat_detach_image: { args: { id: number }; result: Applied };
  /** Turns local-only mode on or off; the core keeps it in the app's settings (F-304). */
  privacy_set_local_only: { args: { on: boolean }; result: Applied };
  /** Lets programs from outside work in the app, or cuts off every one that is connected; the core keeps the switch in the app's settings (F-310, NF-15). */
  clients_set_on: { args: { on: boolean }; result: Applied };
  /** What the user copies to connect Claude Code or Claude Desktop. */
  clients_lines: { args: NoArgs; result: ClientsLines };
  /** The server's address and token, for the user to copy; `clients_off` while no program can connect. */
  clients_way: { args: NoArgs; result: ClientsWay };
  /** Picks the model the assistant talks to; the core keeps it in the app's settings and the conversation goes on with it (F-300, UC-08). `base_url` is for the OpenAI-compatible adapter. */
  model_set: { args: { provider: ModelProvider; model: string; base_url: string | null }; result: Applied };
  /** Looks for the user's Claude Code and asks it whether it is signed in (F-313). Local-only mode leaves it unasked. */
  claude_code_check: { args: NoArgs; result: Applied };
  /** Asks the OpenAI-compatible server at `base_url` which models it offers, for the model menu; the settings do not change. */
  models_discover: { args: { base_url: string }; result: Applied };
  /** Detects what `provider`'s model can do, or the model in use's with `null` (F-302). With `again`, a model detection answered for is asked again. */
  models_detect: { args: { provider: ModelProvider | null; again: boolean }; result: Applied };
  /** Sets a capability of `provider`'s model by hand, or back to detection with `null`; the core keeps it in the app's settings (F-302). */
  model_set_capability: {
    args: { provider: ModelProvider; name: CapabilityName; value: boolean | number | null };
    result: Applied;
  };
  /** Saves a provider's API key in the OS keychain; the window learns only that it is there (F-306). */
  keys_save: { args: { provider: string; key: string }; result: Applied };
  /** Removes a provider's API key from the OS keychain (F-306). */
  keys_remove: { args: { provider: string }; result: Applied };
  /** Saves the fit-test coupon as a 3MF in the system's save dialog; `null` when the user cancels (F-501). */
  calibration_save_coupon: { args: { title: string; filter: string }; result: SavedCoupon | null };
  /**
   * The table a coupon report gives, from the rules engine, with what the
   * pair's calibration measured before where the report says nothing. It
   * changes nothing; a code that starts with `calibration_` says why a
   * report is refused (F-501).
   */
  calibration_preview: { args: { printer: string; material: string; report: CouponReport }; result: FitTableView };
  /** Calibrates a printer and material from a coupon report; the fits slice shows the table (F-501). */
  calibration_save: { args: { printer: string; material: string; report: CouponReport }; result: Applied };
  /** Saves the user's values for a material; the core decides which values still cite a source (F-502). */
  materials_save: { args: { id: string; values: MaterialValues }; result: Applied };
  /** Adds a copy of the material `from` under `name` (F-502). */
  materials_add: { args: { from: string; name: string }; result: MaterialAdded };
  /** Removes the user's edit of a built-in material, or a material the user added (F-502). */
  materials_remove: { args: { id: string }; result: Applied };
  /**
   * Saves the user's spec of a component, or adds one with the id `null`; the core decides which values still cite a
   * source (F-402). `files_url` is where the files of a new component can be had, or empty (F-403).
   */
  components_save: { args: { id: string | null; draft: ComponentDraft; files_url?: string }; result: ComponentSaved };
  /** What the component that the feature `id` of `part` places can be swapped for (F-405); it changes nothing. */
  component_swaps: { args: { part: string; id: string }; result: ComponentSwaps };
  /** The form of a new component opened, or closed: only an open one takes files, and a closed one forgets them (F-403). */
  component_files_open: { args: { open: boolean }; result: Applied };
  /** The system's file picker for a component's STEP file, its datasheet or both. The core reads them, and the slice says what they hold (F-403). */
  component_files_pick: { args: { title: string; filter: string }; result: null };
  /** Takes one of the files out of the form (F-403). */
  component_files_remove: { args: { which: 'step_file' | 'datasheet' }; result: Applied };
  /** The user says by which side of the STEP file's component it is mounted (F-403). */
  component_files_side: { args: { side: number }; result: Applied };
  /** Has the assistant read the datasheet: its pages go to the model (F-403). The values come with the slice. */
  component_datasheet_read: { args: NoArgs; result: Applied };
  /** Stops the assistant at the datasheet. What it found stays (F-309). */
  component_datasheet_stop: { args: NoArgs; result: Applied };
  /** Removes the user's edit of a built-in component, or a component the user added (F-402). */
  components_remove: { args: { id: string }; result: Applied };
  /** The installed slicers and their printer presets; it changes nothing (F-500). */
  printers_scan: { args: Record<string, never>; result: SlicerView[] };
  /** Imports a slicer's printer preset, which the core reads again; one imported before is brought up to date (F-500). */
  printers_import: { args: { slicer: Slicer; preset: string }; result: PrinterImported };
  /** Removes an imported printer and its calibrated fit tables (F-500). */
  printers_remove: { args: { id: string }; result: Applied };
  /** Picks the printer new projects start with (F-500, F-800). */
  printers_set_default: { args: { id: string }; result: Applied };
  /** Opens or closes the first-run guide (spec section 7, "First run"). */
  first_run_set: { args: { open: boolean }; result: Applied };
  /** Looks again for the slicers on this computer (F-509). */
  slicer_look: { args: NoArgs; result: Applied };
  /** Opens the user's parts in `slicer`, one the last look found, from now on (F-509). */
  slicer_use: { args: { slicer: SlicerApp }; result: Applied };
  /** The system's file picker for a slicer's program, which opens the parts from then on; `null` when the user cancels (F-509). */
  slicer_pick: { args: { title: string; filter: string }; result: Applied | null };
  /**
   * The system's file picker for a file to bring into the project, which the core reads and looks at; `null` when the
   * user cancels. Only a file the project lists and lacks changes something: it goes back to its place (F-700, F-709).
   */
  import_pick: { args: { title: string; filter: string }; result: PickedFile | null };
  /** Opens the system's file picker for the photo of a failed print, which the core makes smaller and keeps without where it was taken (F-907); `null` when the user cancels. */
  print_photo: { args: { title: string; filter: string }; result: TakenPhoto | null };
  /** Whether the slicer works out what each part takes to print, in the background; the core keeps it in the app's settings (F-510). */
  slicing_set: { args: { on: boolean }; result: Applied };
  /** What the app does when a part is too big for its printer; the core keeps it in the app's settings (F-804). */
  split_mode_set: { args: { mode: SplitMode }; result: Applied };
  /** Leaves the part of the split offer as it is (F-804). */
  split_offer_dismiss: { args: NoArgs; result: Applied };
  /** Slices every part again, after a look for the slicers (F-510). */
  slicing_again: { args: NoArgs; result: Applied };
  /** Keeps what a kilogram of `material` costs, or nothing with `null`, and the currency of every price (`material_unknown`, `price_invalid`, F-510). */
  filament_price_set: { args: { material: string; per_kg: number | null; currency: string }; result: Applied };
  /** Keeps an error of the window in the app's error log (F-121). */
  problem_note: { args: { text: string }; result: null };
  /** Makes a problem report and shows it: nothing is saved, and nothing is sent (F-121). */
  problem_report: { args: { window: WindowInfo }; result: ReportView };
  /** Saves the report shown last as one zip file in the system's save dialog, with the project's files if the user wants them in it; `null` when the user cancels (F-121). */
  problem_report_save: { args: { title: string; filter: string; project: boolean }; result: SavedReport | null };
  /** Shows the report saved last in the system's file manager. */
  problem_report_show: { args: NoArgs; result: null };
  /** Closes the notice on how the last run ended (F-121). */
  problem_dismiss: { args: NoArgs; result: Applied };
}

/** The commands that change what the window shows; each answers with {@link Applied}. */
export type ChangeCommand =
  | 'project_create'
  | 'project_open'
  | 'project_recover'
  | 'project_close'
  | 'recent_moved'
  | 'recent_remove'
  | 'edit_undo'
  | 'edit_redo'
  | 'selection_set'
  | 'selection_clear'
  | 'chat_send'
  | 'chat_answer'
  | 'chat_approve'
  | 'chat_ask_print'
  | 'chat_ask_swap'
  | 'chat_ask_stages'
  | 'chat_run'
  | 'chat_run_answer'
  | 'chat_go_on'
  | 'chat_run_accept'
  | 'chat_mode'
  | 'chat_new'
  | 'chat_open'
  | 'chat_accept'
  | 'chat_reject'
  | 'chat_correct'
  | 'chat_proposal_decline'
  | 'chat_offer_decline'
  | 'decision_confirm'
  | 'fix_search'
  | 'fix_finding'
  | 'fix_print'
  | 'fix_preview'
  | 'fix_back'
  | 'fix_accept'
  | 'fix_dismiss'
  | 'optimize_start'
  | 'optimize_way'
  | 'optimize_change'
  | 'optimize_accept'
  | 'optimize_dismiss'
  | 'version_keep'
  | 'version_rename'
  | 'version_delete'
  | 'version_compare'
  | 'version_back'
  | 'version_accept'
  | 'target_change_dismiss'
  | 'chat_stop'
  | 'chat_confirm'
  | 'limits_set'
  | 'looks_set'
  | 'price_set'
  | 'budget_set'
  | 'benchmark_start'
  | 'benchmark_stop'
  | 'benchmark_remove'
  | 'chat_attach_image'
  | 'chat_detach_image'
  | 'privacy_set_local_only'
  | 'clients_set_on'
  | 'model_set'
  | 'claude_code_check'
  | 'models_discover'
  | 'models_detect'
  | 'model_set_capability'
  | 'keys_save'
  | 'keys_remove'
  | 'calibration_save'
  | 'materials_save'
  | 'materials_add'
  | 'materials_remove'
  | 'components_save'
  | 'components_remove'
  | 'printers_import'
  | 'printers_remove'
  | 'printers_set_default'
  | 'first_run_set'
  | 'slicer_look'
  | 'slicer_use'
  | 'slicing_set'
  | 'slicing_again'
  | 'print_dialog'
  | 'split_mode_set'
  | 'split_offer_dismiss'
  | 'filament_price_set'
  | 'problem_dismiss';

/** The commands on the files of the component that is being added (F-403). */
export type ComponentFileCommand =
  | 'component_files_open'
  | 'component_files_pick'
  | 'component_files_remove'
  | 'component_files_side'
  | 'component_datasheet_read'
  | 'component_datasheet_stop';

export type CommandName = keyof Commands;

/** Every event the core sends, with its payload. */
export interface Events {
  'state:patch': Patch;
  'agent:stream': Piece;
}

export type EventName = keyof Events;

/** The UI's only way to the core (docs/architecture.md, "Talking to the core"). */
export interface Core {
  invoke<C extends CommandName>(command: C, args?: Commands[C]['args']): Promise<Commands[C]['result']>;
  /** Calls `handler` for each event; resolves to a function that stops it. */
  listen<E extends EventName>(event: E, handler: (payload: Events[E]) => void): Promise<() => void>;
  /** The bytes of the mesh named `handle`, from the `mesh://` scheme (AD-05). */
  mesh(handle: string): Promise<ArrayBuffer>;
  /** The image named `file` that the user brought in, from the same scheme (F-700). */
  image(file: string): Promise<Blob>;
}
