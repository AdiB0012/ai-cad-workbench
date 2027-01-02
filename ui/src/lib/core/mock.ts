import type {
  CollisionsView,
  AlsoDiffers,
  ChangeSource,
  BodyMesh,
  BuildPictures,
  FoundModels,
  AppInfo,
  Applied,
  CapabilityName,
  ComponentView,
  DecisionInput,
  ChatAbilities,
  ChatCall,
  ChatConfirming,
  ChatCorrection,
  ChatPlan,
  ChatProposal,
  CheckResult,
  NotChecked,
  NotSliced,
  ChatReached,
  ChatRetry,
  ChatRun,
  ChatQuestion,
  ChatImage,
  ChatMessage,
  ConnectionView,
  CouponReport,
  CommandName,
  Commands,
  Core,
  EditCall,
  EditResult,
  ElementView,
  InterfaceView,
  JointView,
  FixesView,
  EventName,
  Events,
  Failure,
  FeatureView,
  FitTableView,
  IntentView,
  History,
  InputValue,
  JointKind,
  LastRunView,
  LeftAlone,
  Limits,
  MadeFor,
  MenuTool,
  PickedFile,
  ParameterView,
  PartChecks,
  PartMesh,
  PartView,
  PrintOf,
  PrintView,
  Patch,
  ModelProvider,
  ModelsView,
  OnTheWayView,
  Piece,
  PlanCheck,
  PlaceView,
  BalanceView,
  AssemblyOrderView,
  Vec3,
  PlanInput,
  PlanTried,
  PlanRaises,
  PreviewView,
  ProjectPlan,
  RebuildView,
  RecentItem,
  RecoveryView,
  Resolution,
  RunStage,
  SavedCoupon,
  SavedReport,
  SliceName,
  SlicerApp,
  SlicerView,
  Selected,
  Slices,
  SplitMeasure,
  Snapshot,
  SteeringView,
  TargetChange,
  TargetChoices,
  TakenPhoto,
  TargetView,
  TestPieceChoice,
  TestPieceView,
  ToolWarning,
  ToolError,
  Unreachable,
  Verdict,
  WorkMode,
  Why,
  WhyQuestion,
} from './types';
import { NO_ORDER } from '../assembly-order';
import { NO_COLLISIONS } from '../collisions';
import { NO_WAYS } from '../on-the-way';
import { literal } from '../edit/slider';
import { nameTaken, readable, tidied } from '../names.svelte';
import { mockPictures } from './mock-pictures';
import { mockHandle, mockMeasure, mockSelect, mockSide, partMeshes, refreshSelected, type MockBox } from './mock-mesh';
import { mockAdded, mockJointFeatures, mockLoosePart, mockSuggested, mockWhyNot } from './mock-joints';
import {
  mockElementChanges,
  mockMoves,
  mockPlaceChanges,
  mockPlacePart,
  mockPlaces,
  mockSetSkeleton,
  mockSkeleton,
  NO_LAYOUT,
  type MockLayout,
  type Refused,
} from './mock-assembly';
import { mockJointChanges, mockJointPositions, mockJoints, mockLiftTravel, mockSetMovingJoint } from './mock-moving';
import { mockInterfaceChanges, mockInterfaces, mockSetInterface, mockTakeSide, seatedParts } from './mock-interfaces';
import { mockCollisions } from './mock-collisions';
import { MOCK_MODELED, mockLifecycle, mockPartVersion, mockPrint, mockVersion, noLifecycleFacts, openingPrints, prepare } from './mock-lifecycle';
import MENU_TOOLS from './mock-tools.json';
import { supportFor } from '../analyze';
import { brokenInput, evaluated, namesIn, settled, valueOf, volume } from './mock-model';
import { brokenRules, type MockStart, type MockLayoutFile, mockLayoutView, MockOwnLayouts, mockRuleChanges, mockSetRule, mockStarted } from './mock-layouts';
import { deleteParameter, makeParameter, NO_USERS, renameParameter, withSizes } from './mock-parameters';
import { mockMachine, mockSuggestMaterial, type FilamentQuestion } from './mock-filament';
import { mockCalibrate, mockFits } from './mock-fits';
import { MockBenchmark, type MockFacts } from './mock-benchmark';
import { MockCosts, noCost, type MockUsage } from './mock-costs';
import { MockChats } from './mock-chats';
import { MockClients } from './mock-clients';
import { mockChanged, MockHistory, type MockPast } from './mock-history';
import { MockVersions, NO_VARIANTS, type MockVariants } from './mock-versions';
import { mockExplain, mockWorked } from './mock-explain';
import { mockSizes } from './mock-sizes';
import { mockGearMesh } from './mock-gears';
import { mockFollowed, mockLeavesAlone, mockMirror, type MockLinks } from './mock-mirror';
import { MockSplitting, mockAsFar, mockChecksInPieces, mockJointsAt, mockOfThePieces, mockSplit } from './mock-split';
import { mockSetSteering, mockSteerings } from './mock-steering';
import { mockOver, type OverRefusal } from './mock-over';
import { mockTrace, mockTracedBody, mockTraces } from './mock-trace';
import { mockBought, mockGist } from './mock-gist';
import { MockComponentFiles, type MockFiles, type MockReading } from './mock-component-files';
import { keptFor, MockComponents, mockComponentNotes, unmeasuredWords, type KeptComponents } from './mock-components';
import { MockMaterials } from './mock-materials';
import { mockFindingFixes, mockFixes, uses, type MockFix, type MockRefused } from './mock-fixes';
import { MockOptimization } from './mock-optimize';
import { mockSwapFacts, mockSwapped, mockSwaps } from './mock-swaps';
import { mockAnswers, mockFacts, mockFailedPrint, mockFailure, mockPrintFixes, mockReportFailure } from './mock-print-failures';
import { mockWeight } from './mock-mass';
import { mockTargetChange, retargeted, type ShownModel } from './mock-target-change';
import { mockOutline } from './mock-outline';
import { MockPrinters } from './mock-printers';
import { MockProblems } from './mock-problems';
import { mockReadyCalls, mockReadyParts, type ReadyRefusal } from './mock-ready';
import { MockRecent } from './mock-recent';
import { mockResolution, mockResolutionTag, mockSetResolution, MOCK_EXPORT_SIZES } from './mock-resolution';
import { askedOf, askPlan, endStage, newRun, nextStage, pickWay, waits, type MockRunOf, type MockStageEnd } from './mock-runs';
import { MockSlicer, type MockProgram } from './mock-slicer';
import { mockArrange, mockBuildPlates, mockChangePlates, mockPlateKey, standing, type ChangePlates, type Laying, type MockBuildPlate } from './mock-build-plates';
import { MOCK_PLATE_PICTURE, mockPrintDialog } from './mock-print-dialog';
import { MockSlicing } from './mock-slicing';
import { mockBlockMass, mockTestPiece, mockTrial } from './mock-test-piece';
import { mockPlates } from './mock-plate';
import { mockAnalysis, noAnalysis } from './mock-analysis';
import { mockPreview } from './mock-preview';
import { mockSetPrices, mockShopping, mockTimed, NO_PRICES, noShopping, type MockPrices } from './mock-shopping';
import { mockDefaultTarget, mockSaysBought, mockSetTarget, mockTargetChanges, mockTargets } from './mock-targets';
import { mockChecks, type Found, type MockAccepted } from './mock-checks';
import { flatFace, liesKey, type Laid, type WayChange } from './mock-orientation';
import {
  fitKey,
  fitSource,
  mockApplyCalibration,
  mockFitFlag,
  mockPoints,
  pinnedNew,
  takesFits,
  type DefaultOf,
  type Library,
  type MockPoint,
  type Pins,
} from './mock-calibration';
import {
  drawnSizes,
  mockCorrection,
  mockReport,
  mockWaiting,
  mockWaitsNow,
  noFeedback,
  tableOf,
  withFits,
  type MockFeedback,
} from './mock-feedback';
import { CAR_PLAN, F1_PLAN, mockAnswered, mockMerged, mockPlanProblem, mockPlanView, mockWithoutPart, NO_PLAN } from './mock-plan';
import {
  BROUGHT,
  importBoxes,
  MOCK_FILES,
  mockBlueprints,
  mockDrawing,
  mockImage,
  mockImports,
  mockKeep,
  mockLay,
  mockReads,
  NOTHING_BROUGHT,
  withoutUnused,
  type Brought,
  type BroughtChange,
} from './mock-imports';
import { mockScale, mockVehicle, type MockMeasured } from './mock-scale';
import { mockBalance, mockNudge, mockSetCable, noBalance } from './mock-balance';
import { decisionOf } from '../decisions';
import { DECIDED, mockDecided, mockKept, mockOffer, MockOwn, type MockDecision } from './mock-decisions';
import { samePlan, whole, type Plan } from '../project-plan';
import {
  CAPABILITY_NAMES,
  fixedFor,
  mockAbilities,
  mockCapabilities,
  type CapabilityValues,
  type MockDetection,
} from './mock-capabilities';

/** A call the mocked core received. */
export interface MockCall {
  command: CommandName;
  args: unknown;
}

/** A project folder the mocked core knows. */
export interface MockProject {
  name: string;
  parts: PartView[];
  /** The project's default target (F-800). */
  made_for: MadeFor | null;
  parameters: ParameterView[];
  /** The steps undo and redo reach as the project opens, as if the session went on. */
  history: Pick<History, 'undo' | 'redo'>;
  /** What the project's earlier sessions did (F-213). */
  past?: MockPast;
  /**
   * Each parameter as it was before the history step `Set <name>`. Undo and
   * redo swap it in and out. Values are not evaluated again.
   */
  before?: Record<string, ParameterView>;
  /** Set when a crash left edits that wait for the user (F-115). */
  recovery?: Pick<RecoveryView, 'edits' | 'damaged' | 'can_discard'>;
  /** The parts with a print of the version they open with (F-903). */
  printed?: string[];
  /** Those of them that an edit has changed since, with the name of that edit (F-905). */
  outdated?: Record<string, string>;
  /** Those of them whose fit the user confirmed (F-904). */
  confirmed?: string[];
  /** The parts with a file for the slicer of the version they open with (F-509). */
  prepared?: string[];
  /** What each part's checks find as the project opens (F-504). */
  checks?: Record<string, CheckResult[]>;
  /** The calibrated fit table each target pins as the project opens (AD-13). */
  pins?: Pins;
  /** The skeleton and the places of the parts (F-111, F-117). */
  layout?: MockLayout;
  /** Whether each part is drawn where it was sketched, as an assembly needs it. */
  asSketched?: boolean;
  /** How each part was laid on the plate as the project opens (F-506). */
  laid?: Record<string, Laid>;
  /** The project plan (F-901). */
  plan?: ProjectPlan;
  /** What the user decided for the whole project (F-212). */
  decisions?: MockDecision[];
  /** The decisions, by their place, that came with the project and that the user has not confirmed (NF-12). */
  unconfirmed?: number[];
  /** The files the project brought in, its blueprints and its scale (F-700, F-103). */
  brought?: Brought;
  /** Those of the files its folder lacks (F-709). */
  lacks?: string[];
  /** What the user noted about prices (F-409). */
  prices?: MockPrices;
  /** How fine its 3MF and STL exports are, when not at the finest (F-702). */
  resolution?: Resolution;
  /** What lies on which build plate (F-511). */
  plates?: MockBuildPlate[];
}

/** The model as the mocked core keeps it: what an edit changes and undo puts back. */
interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  /** The project's default target. */
  made_for: MadeFor | null;
  /** The calibrated fit table each target pins, as targets.lock holds it (AD-13). */
  pins?: Pins;
  /** What the prints were reported to fit, and the features' own corrections (F-904). */
  feedback?: MockFeedback;
  /** The skeleton and the places of the parts (F-111, F-117). */
  layout?: MockLayout;
  /** The layout the project started from, as layout.json holds it (F-413). */
  start?: MockStart | null;
  /** Whose mirror image a part is, as its file keeps it (F-101). */
  links?: MockLinks;
  /** Whether each part is drawn where it was sketched (see {@link partMeshes}). */
  asSketched?: boolean;
  /** How each part was laid on the plate (F-506). */
  laid?: Record<string, Laid>;
  /** The warnings the user accepted on each part (F-900). */
  accepted?: Record<string, MockAccepted[]>;
  /** The parts the user prints with supports (F-900). */
  supported?: string[];
  /** The components the project holds, as components.lock keeps them (F-402). */
  kept?: KeptComponents;
  /** The project plan (F-901). */
  plan?: Plan;
  /** What the user decided for the whole project (F-212). */
  decided?: MockDecision[];
  /** The files the project brought in, its blueprints and its scale (F-700, F-103). */
  brought?: Brought;
  /** What the user noted about prices, as prices.json holds it (F-409). */
  prices?: MockPrices;
  /** How fine its 3MF and STL exports are, when not at the finest (F-702). */
  resolution?: Resolution;
  /** What lies on which build plate, as plates.json holds it (F-511). */
  plates?: MockBuildPlate[];
  /** The variants, as variants.json holds them (F-114). */
  variants?: MockVariants;
  /** The build plate whose print this change records. */
  recorded?: { plate: number; note: string | null };
}

/** What tells two designs apart (F-114): all of the model but the prints, the plan, the decisions, the prices and the variants. */
function designKey({ parts, parameters, made_for, pins = {}, feedback, layout = NO_LAYOUT, links = {}, start = null, laid = {}, accepted = {}, supported = [], kept = {}, brought = NOTHING_BROUGHT, resolution = 'fine', plates = [] }: Model): string {
  const written = parts.map(({ id, name, aliases, made_for: own, not_printed, features }) => [id, name, aliases, own, not_printed ?? false, features.map((f) => [f.id, f.name, f.kind, f.suppressed, f.inputs])]);
  const values = parameters.map(({ name, expression }) => [name, expression]);
  return JSON.stringify([written, values, made_for, pins, feedback?.corrections ?? {}, layout, links, start, laid, accepted, supported, kept, brought, resolution, plates]);
}

/** `now` with the design of `then`. Prints, the plan, decisions and prices stay, as in the core. */
function withDesign(now: Model, then: Model): Model {
  const prints = (id: string) => now.parts.find((part) => part.id === id)?.prints ?? [];
  return {
    ...then,
    parts: then.parts.map((part) => ({ ...part, prints: prints(part.id) })),
    feedback: { corrections: then.feedback?.corrections ?? {}, prints: now.feedback?.prints ?? {} },
    plan: now.plan,
    decided: now.decided,
    prices: now.prices,
    variants: now.variants,
  };
}

/** What of the whole project differs, beside what a preview lists. */
function alsoDiffers(now: Model, then: Model): AlsoDiffers[] {
  const differs = (of: (model: Model) => unknown) => JSON.stringify(of(now)) !== JSON.stringify(of(then));
  const all: [boolean, AlsoDiffers][] = [
    [differs((m) => (m.brought ?? NOTHING_BROUGHT).one_to), 'scale'],
    [differs((m) => m.kept ?? {}), 'components'],
    [differs((m) => m.plates ?? []), 'build_plates'],
    [differs((m) => m.resolution ?? 'fine'), 'export_resolution'],
    [differs((m) => m.start ?? null), 'layout'],
  ];
  return all.flatMap(([is, also]) => (is ? [also] : []));
}

/** The tools of the variants (F-114). */
const VARIANTS = ['start_variant', 'open_variant', 'change_variant'];

/** Where the parts of `model` stand, with the elements they stand on (F-111). */
function laidOut(model: Model): { skeleton: ElementView[]; interfaces: InterfaceView[]; places: PlaceView[]; joints: JointView[]; steering: SteeringView[] } {
  const { parts, parameters, layout = NO_LAYOUT } = model;
  if (layout === NO_LAYOUT) return { skeleton: [], interfaces: [], places: [], joints: [], steering: [] };
  return {
    skeleton: mockSkeleton(layout, parameters),
    interfaces: mockInterfaces(layout, parts, parameters),
    places: mockPlaces(layout, around(model)),
    joints: mockJoints(layout, around(model)),
    steering: mockSteerings(layout, parameters),
  };
}

/** The model as its layout is worked out in it, with the boxes of its parts. */
function around({ parts, parameters, asSketched }: Model): { parts: PartView[]; parameters: ParameterView[]; boxes: Map<string, MockBox> } {
  const boxes = new Map<string, MockBox>();
  partMeshes(parts, parameters, new Map(), boxes, asSketched);
  return { parts, parameters, boxes };
}

/** The parts of `model`, each with the points of the interfaces it takes a side of (F-118). */
function seated(model: Model): PartView[] {
  return model.layout?.interfaces ? seatedParts(model.parts, model.layout, around(model)) : model.parts;
}

/** What a hand edit makes of `model`: the new model, or none when the tool refuses. */
type Proposed =
  | { model: Model; result: EditResult }
  /** `failed` is the model the change would have made, when a part of it did not rebuild. */
  | { model: null; result: EditResult; failed?: Model };

/** The reason the core gives as data for the messages of the mock that have one (`acw_core::Why`). */
function whyOf(message: string): Why | undefined {
  const [, value] = /must be more than 0 mm, not (\S+) mm$/.exec(message) ?? [];
  if (value !== undefined) return { kind: 'not_above_zero', value };
  const [, name] = /unknown parameter (\w+)$/.exec(message) ?? /takes a number in mm or an expression, not "(\w+)"$/.exec(message) ?? [];
  if (name !== undefined) return { kind: 'no_parameter', name };
  const [, full] = /^plate (\d+) has no room for/.exec(message) ?? [];
  if (full !== undefined) return { kind: 'plate_full', plate: Number(full) };
  const [, locked] = /^plate (\d+) is locked/.exec(message) ?? [];
  if (locked !== undefined) return { kind: 'plate_locked', plate: Number(locked) };
  if (message.endsWith('fits no plate of its printer as it lies')) return { kind: 'fits_no_plate' };
  const [, lock] = /the largest lock is ([\d.]+)°$/.exec(message) ?? [];
  if (lock !== undefined) return { kind: 'lock_too_large', largest: lock };
  const [, loop] = /^(\w+) depends on itself$/.exec(message) ?? [];
  return loop === undefined ? undefined : { kind: 'loop', names: [loop, loop] };
}

function refusal(
  tool: string,
  code: string,
  message: string,
  where: { part?: string; feature?: string; field?: string; reference?: string } = {},
): Proposed {
  const why = whyOf(message);
  return {
    model: null,
    result: { ok: false, measure: {}, warnings: [], affected: [], rebuilt: [], moves: [], error: { code, message, tool, fixes: [], ...where, ...(why ? { why } : {}) } },
  };
}

/** A {@link refusal} as the tools of `mock-parameters.ts` answer it: it changes nothing. */
const refused = (...args: Parameters<typeof refusal>) => ({ model: null, result: refusal(...args).result });

/** The tools that add a feature the mocked core makes, as the forms of the menu and the tool bar call them (F-120, F-902). */
const ADDS = ['add_fillet', 'add_chamfer', 'add_hole', 'add_pin', 'add_alignment_pin', 'add_snap_fit', 'add_standard_part', 'add_component', 'add_import', 'add_text', 'add_shell', 'add_mirror', 'add_revolve', 'add_extrude', 'add_loft', 'add_pattern', 'add_sketch', 'add_gear'];

/** The tools the mocked core runs for a hand edit. */
const EDITS = [
  'set_parameter',
  'rename_parameter',
  'delete_parameter',
  'make_parameter',
  'set_feature',
  'set_target',
  'apply_calibration',
  'set_alias',
  'set_orientation',
  'accept_warning',
  'print_with_supports',
  'delete_feature',
  'delete_part',
  'record_print',
  'arrange_plates',
  'change_plates',
  'record_plate',
  'record_test_piece',
  'report_failure',
  'report_fit',
  'propose_fit_correction',
  'add_joint',
  'gear_mesh',
  'set_steering',
  'set_skeleton',
  'set_interface',
  'set_moving_joint',
  'apply_interface',
  'place_part',
  'set_clearance',
  'nudge_part',
  'set_cable',
  'set_layout_rule',
  'create_part',
  'add_ready_part',
  'add_body_over',
  'trace_line',
  'add_traced_body',
  'add_drawing',
  'mirror_part',
  'split_part',
  'set_name',
  'set_project_plan',
  'set_decisions',
  'keep_reference',
  'set_blueprint',
  'set_scale',
  'set_prices',
  'set_export_resolution',
  ...VARIANTS,
  ...ADDS,
];

/** What a hand edit reads beside the model: the picker's choices, and the library's fit tables (F-501, F-800). */
interface EditContext {
  targets: TargetChoices;
  library: Library;
  defaultOf: DefaultOf;
  /** What the checks found on each part, to accept a warning of (F-900). */
  checks: PartChecks[];
  /** What the viewport shows, to look a face up in. */
  meshes: PartMesh[];
  boxes: Map<string, MockBox>;
  /** The component library (F-400). */
  components: ComponentView[];
  /** The keys of what is on the shopping list (F-706). */
  toBuy: string[];
  /** How the parts lie on a plate of their own (F-511). */
  laying: Laying;
  /** The files the project's folder lacks. */
  lacking: ReadonlySet<string>;
  /** What no longer fits once a component is swapped, as a test says (F-405). */
  misfits: ToolWarning[];
}

/** `proposed` with the components its parts hold, or the refusal of one that is nowhere (F-402). */
function withComponents(tool: string, input: unknown, proposed: Proposed, model: Model, { components, misfits }: EditContext): Proposed {
  if (!proposed.model) return proposed;
  const { component, part, id, set } = (input ?? {}) as { component?: string; part?: string; id?: string; set?: { component?: string } };
  const kept = keptFor(proposed.model.parts, model.kept ?? {}, components, tool === 'set_feature' ? (set?.component ?? null) : null);
  if (typeof kept === 'string') {
    return refusal(tool, 'INVALID_INPUT', `the library has no component "${kept}"`, { field: 'component' });
  }
  // F-405: what was made for the old one follows the new one.
  const parts = set?.component === undefined ? null : mockSwapped(model.parts, proposed.model.parts, part!, id!, kept);
  if (parts) return { ...proposed, model: { ...proposed.model, kept, parts }, result: { ...proposed.result, warnings: [...proposed.result.warnings, ...misfits] } };
  const open = tool === 'add_component' ? unmeasuredWords(kept[component!]!) : null;
  const warnings = [...proposed.result.warnings, ...(open === null ? [] : [{ code: 'COMPONENT_UNMEASURED', part, feature: id, message: open }])];
  return { ...proposed, model: { ...proposed.model, kept }, result: { ...proposed.result, warnings } };
}

/** The tools that say where parts stand and what they share, and change no shape by themselves (F-111, F-117, F-118). */
const LAYOUT_TOOLS = ['set_skeleton', 'set_interface', 'place_part', 'nudge_part', 'set_moving_joint'];

/** Runs a tool of `EDITS` on `model` the way the core answers it, with the places it moves (Appendix A, F-119). */
function proposeEdit(tool: string, input: unknown, model: Model, context: EditContext): Proposed {
  // A mirrored part takes no change of its features, and what changes its original changes it too (F-101).
  const left = mockLeavesAlone(tool, (input ?? {}) as Record<string, unknown>, model.parts);
  if (left) return outRefusal(tool, left);
  // Neither does a piece of what it takes from its part, and a split part does not go to the plate (F-803).
  const aside = mockOfThePieces(tool, (input ?? {}) as Record<string, unknown>, model.parts);
  if (aside) return outRefusal(tool, aside);
  const made = withComponents(tool, input, runEdit(tool, input, model, context), model, context);
  if (!made.model) return made;
  const proposed = { ...made, model: { ...made.model, parts: mockFollowed(made.model.parts, made.model.links) } };
  const images = proposed.model.parts.filter(({ follows }) => follows !== undefined && made.result.affected.includes(follows)).map(({ id }) => id);
  // So do the pieces of a split part.
  const pieces = proposed.model.parts.filter(({ piece }) => piece !== undefined && made.result.affected.includes(piece.of)).map(({ id }) => id);
  const result = { ...made.result, affected: [...new Set([...made.result.affected, ...images, ...pieces])] };
  // A part follows its interface wherever a parameter or the skeleton takes it (F-118).
  const [was, now] = [seated(model), seated(proposed.model)];
  const follows = now === proposed.model.parts ? [] : now.filter((part) => JSON.stringify(part) !== JSON.stringify(was.find((p) => p.id === part.id)));
  const affected = [...new Set([...result.affected, ...follows.map((part) => part.id)])];
  // A tool of the layout names each part that takes a side; only the ones that get another shape rebuild.
  const rebuilt = LAYOUT_TOOLS.includes(tool) ? follows.map((part) => part.id) : affected;
  const moves = mockMoves(laidOut(model).places, laidOut(proposed.model).places);
  // F-413: what the user changes goes through, and says which rule of the layout it breaks.
  const broken = brokenRules(model, proposed.model);
  const rules = broken.map((rule) => ({ code: 'LAYOUT_RULE', reference: rule, message: `the layout's rule "${rule}" no longer holds` }));
  const warnings = [...result.warnings, ...correctionsWait(model, proposed.model, context.defaultOf), ...rules];
  return { ...proposed, result: { ...result, affected, rebuilt, moves, warnings } };
}

/** Runs the calls of one hand edit, each on what the ones before it made: refused by the first refusal (F-902). */
function proposeAll(calls: EditCall[], model: Model, context: EditContext): Proposed {
  let now = model;
  const all: EditResult = { ok: true, measure: {}, warnings: [], affected: [], rebuilt: [], moves: [], error: null };
  for (const { tool, input } of calls) {
    const { model: made, result, ...failed } = proposeEdit(tool, input, now, context);
    if (!made) return { model: null, result, ...failed };
    now = made;
    all.measure = result.measure;
    all.moves = result.moves;
    all.warnings.push(...result.warnings);
    all.affected = [...new Set([...all.affected, ...result.affected])].sort();
    all.rebuilt = [...new Set([...all.rebuilt, ...result.rebuilt])].sort();
  }
  return { model: now, result: all };
}

/** `place_part` with a component: a part that is this component and nothing else comes to the place (F-404). */
function placeComponent({ component, length_mm, ...args }: Record<string, unknown>, model: Model): Proposed {
  const id = String(args.part);
  const was = model.parts.find((p) => p.id === id)?.features[0]?.inputs;
  // It keeps the length it has, unless the call gives another.
  const length = (length_mm as InputValue | undefined) ?? (was?.component === component ? was?.length_mm : undefined);
  const made = model.parts.some((p) => p.id === id) ? { model, result: null } : createPart({ part: id }, model);
  if (!made.model) return made;
  const intent = { text: String(args.intent ?? 'Bought, and built around'), author: 'user' as const, at: WRITTEN_AT };
  const held: FeatureView = { id, name: readable(id), kind: 'component', suppressed: false, inputs: { id, on: { plane: 'XY' }, component: String(component), ...(length === undefined ? {} : { length_mm: length }) }, settable: true, sizes: [], gist: null, worked: [], intent };
  const parts = made.model.parts.map((p) => (p.id === id ? { ...p, bought: true, features: [held] } : p));
  return layOut('place_part', args, { ...made.model, parts });
}

/** `set_layout_rule` (F-413): the user lets go of a rule, or keeps it again. */
function setRule(args: Record<string, unknown>, model: Model): Proposed {
  const made = mockSetRule(args, model.start ?? null);
  if ('message' in made) return refusal('set_layout_rule', 'INVALID_INPUT', made.message, { field: made.field });
  return { model: { ...model, start: made.start }, result: { ok: true, measure: made.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `set_skeleton`, `set_interface`, `set_moving_joint` and `place_part` (F-111, F-117, F-118). */
function layOut(tool: string, args: Record<string, unknown>, model: Model): Proposed {
  const { parameters, layout = NO_LAYOUT } = model;
  const input = args as Record<string, InputValue>;
  const made =
    tool === 'set_skeleton'
      ? mockSetSkeleton(input, layout, parameters, WRITTEN_AT)
      : tool === 'set_interface'
        ? mockSetInterface(input, layout, around(model), WRITTEN_AT)
        : tool === 'set_moving_joint'
          ? mockSetMovingJoint(input, layout, around(model), WRITTEN_AT)
        : mockPlacePart(input, layout, around(model), WRITTEN_AT);
  if ('code' in made) {
    const { code, message, ...where } = made;
    // As the core says it: a value that names no parameter says which.
    const unknown = message.endsWith('does not evaluate') && namesIn(input).find((name) => !parameters.some((p) => p.name === name));
    return refusal(tool, code, unknown ? `unknown parameter ${unknown}` : message, where);
  }
  return {
    model: { ...model, parts: made.parts ?? model.parts, layout: made.layout },
    result: { ok: true, measure: made.measure, warnings: [], affected: made.affected, rebuilt: [], moves: [], error: null },
  };
}

/** `apply_interface`: a hole, a pin or a sketch of the part that follows the interface, and its place when it has none (F-118). */
function applyInterface(args: Record<string, unknown>, model: Model): Proposed {
  const made = mockTakeSide(args as Record<string, InputValue>, model.layout ?? NO_LAYOUT);
  if ('code' in made) return refusal('apply_interface', made.code, made.message, { part: String(args.part), field: made.field });
  return addFeature(made.tool, made.input, { ...model, layout: made.layout });
}

/** `nudge_part` (F-406): a part on the skeleton moves by so much. */
function nudgePart(args: Record<string, unknown>, model: Model): Proposed {
  const made = mockNudge(args, model.layout ?? NO_LAYOUT);
  if ('code' in made) {
    const { code, message, ...where } = made as Refused;
    return refusal('nudge_part', code, message, where);
  }
  return layOut('nudge_part', made, model);
}

/** `set_cable` (F-406): what is connected, with the margin of its length. */
function setCable(args: Record<string, unknown>, model: Model): Proposed {
  const made = mockSetCable(args, model.layout ?? NO_LAYOUT);
  if ('code' in made) return refusal('set_cable', made.code, made.message, { field: made.field });
  return { model: { ...model, layout: made }, result: { ok: true, measure: { name: args.name }, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `set_clearance` (F-112): from above 0 to 100 mm, or none. */
function setClearance({ clearance_mm }: Record<string, unknown>, model: Model): Proposed {
  if (clearance_mm !== undefined && !(typeof clearance_mm === 'number' && clearance_mm > 0 && clearance_mm <= 100)) {
    return refusal('set_clearance', 'INVALID_INPUT', 'a clearance is above 0 and at most 100 mm', { field: 'clearance_mm' });
  }
  const { clearance_mm: _was, ...layout } = model.layout ?? NO_LAYOUT;
  return {
    model: { ...model, layout: { ...layout, ...(clearance_mm !== undefined && { clearance_mm }) } },
    result: { ok: true, measure: clearance_mm === undefined ? {} : { clearance_mm }, warnings: [], affected: [], rebuilt: [], moves: [], error: null },
  };
}

/** `keep_reference` and `set_blueprint` (F-700, F-709). */
function bring(tool: string, change: BroughtChange, model: Model): Proposed {
  if ('why' in change) return refusal(tool, 'INVALID_INPUT', change.why, { field: change.field });
  // What brings a file in stands before what uses it.
  const brought = tool === 'set_blueprint' ? withoutUnused(change.brought, model.parts) : change.brought;
  return { model: { ...model, brought }, result: { ok: true, measure: change.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `set_scale` (F-103). It rebuilds what is as large as the real thing, and what uses a size that follows. */
function setScale(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'set_scale';
  const change = mockScale(args, model.brought ?? NOTHING_BROUGHT, model);
  if ('why' in change) return refusal(tool, 'INVALID_INPUT', change.why, { field: change.field });
  const { brought, parameters, moved, measure } = change;
  const next = { ...model, brought, parameters };
  const uses = (f: FeatureView) => f.inputs.full_size === true || namesIn(f.inputs).some((name) => moved.includes(name));
  const affected = model.parts.filter((p) => p.features.some(uses)).map((p) => p.id);
  return rebuilds(tool, next) ?? { model: next, result: { ok: true, measure, warnings: [], affected, rebuilt: [], moves: [], error: null } };
}

/** `set_prices` (F-409). */
function setPrices(args: Record<string, unknown>, model: Model, { toBuy }: EditContext): Proposed {
  const prices = mockSetPrices(args, model.prices ?? NO_PRICES, toBuy);
  if ('field' in prices) return refusal('set_prices', 'INVALID_INPUT', prices.message, { field: prices.field });
  return { model: { ...model, prices }, result: { ok: true, measure: {}, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `set_export_resolution` (F-702): no part is another for it. */
function setResolution(args: Record<string, unknown>, model: Model): Proposed {
  const resolution = mockSetResolution(args);
  if (!resolution) return refusal('set_export_resolution', 'INVALID_INPUT', 'a resolution is fine, standard or coarse', { field: 'resolution' });
  return { model: { ...model, resolution }, result: { ok: true, measure: { resolution }, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** Runs a tool of `EDITS` on `model` (Appendix A, 2.1, 2.2, 2.9, 2.22, 2.32, 2.34, 2.35, 2.37, 2.38 and 2.39). */
function runEdit(tool: string, input: unknown, model: Model, context: EditContext): Proposed {
  const args = (typeof input === 'object' && input !== null ? input : {}) as Record<string, unknown>;
  switch (tool) {
    case 'set_parameter':
      return setParameter(args, model);
    case 'rename_parameter':
      return renameParameter(args, model, refused);
    case 'delete_parameter':
      return deleteParameter(args, model, refused);
    case 'make_parameter':
      return makeParameter(args, model, refused);
    case 'set_target':
      return setTarget(args, model, context);
    case 'apply_calibration':
      return applyCalibration(args, model, context);
    case 'delete_feature':
      return deleteFeature(args, model);
    case 'delete_part':
      return deletePart(args, model);
    case 'set_alias':
      return setAlias(args, model);
    case 'set_orientation':
      return setOrientation(args, model, context);
    case 'accept_warning':
      return acceptWarning(args, model, context);
    case 'print_with_supports':
      return printWithSupports(args, model);
    case 'record_print':
      return recordPrint(args, model, context);
    case 'arrange_plates':
    case 'change_plates':
      return changePlates(tool, args, model, context);
    case 'record_plate':
      return recordPlate(args, model, context);
    case 'record_test_piece':
      return recordTestPiece(args, model, context);
    case 'report_failure':
      return reportFailure(args, model, context);
    case 'report_fit':
      return reportFit(args, model);
    case 'propose_fit_correction':
      return correctPart(args, model, context);
    case 'create_part':
      return createPart(args, model);
    case 'add_ready_part':
      return addReadyPart(args, model, context);
    case 'add_body_over':
      return addBodyOver(args, model);
    case 'trace_line':
      return traced(tool, args, model, mockTrace);
    case 'add_traced_body':
      return traced(tool, args, model, mockTracedBody);
    case 'add_drawing':
      return addDrawing(args, model);
    case 'mirror_part':
      return mirrorPart(args, model);
    case 'split_part':
      return splitPart(args, model, context);
    case 'set_name':
      return setName(args, model);
    case 'set_project_plan':
      return setPlan(args, model);
    case 'set_decisions':
      return setDecisions(args, model);
    case 'keep_reference':
      return bring(tool, mockKeep(args, model.brought ?? NOTHING_BROUGHT), model);
    case 'set_blueprint':
      return bring(tool, mockLay(args, model.brought ?? NOTHING_BROUGHT), model);
    case 'set_scale':
      return setScale(args, model);
    case 'set_prices':
      return setPrices(args, model, context);
    case 'set_export_resolution':
      return setResolution(args, model);
    case 'add_joint':
      return addJoint(args, model);
    case 'gear_mesh':
      return gearMesh(args, model);
    case 'set_steering':
      return setSteering(args, model);
    case 'set_skeleton':
    case 'set_interface':
    case 'set_moving_joint':
      return layOut(tool, args, model);
    case 'place_part':
      return args.component === undefined ? layOut(tool, args, model) : placeComponent(args, model);
    case 'nudge_part':
      return nudgePart(args, model);
    case 'set_cable':
      return setCable(args, model);
    case 'set_layout_rule':
      return setRule(args, model);
    case 'apply_interface':
      return applyInterface(args, model);
    case 'set_clearance':
      return setClearance(args, model);
    default:
      return ADDS.includes(tool) ? addFeature(tool, args, model) : setFeature(args, model);
  }
}

/** What changing `part` to have `features` gives: the new model with its volume, or why it does not rebuild. */
function withFeatures(tool: string, part: PartView, features: FeatureView[], model: Model): Proposed {
  const changed = { ...part, features };
  const next = { ...model, parts: model.parts.map((p) => (p.id === part.id ? changed : p)) };
  const failed = rebuilds(tool, next);
  if (failed) {
    return failed;
  }
  const after = volume(changed, model.parameters);
  const change = Math.round((after - volume(part, model.parameters)) * 10) / 10;
  // A feature that is new or changed says when a default table sized it, as in the core (F-501).
  const sized = part.made_for?.target?.calibrated === false ? features.filter((f) => takesFits(f) && !part.features.includes(f)) : [];
  // A sketch on a face looks out of the part, so a cut that runs forward from it misses (F-101).
  const onFace = (id: unknown) => 'face' in Object(features.find((f) => f.id === id)?.inputs.on);
  const misses = features.filter((f) => f.kind === 'extrude' && !part.features.includes(f) && f.inputs.operation === 'cut' && f.inputs.direction !== 'reverse' && onFace(f.inputs.profile));
  const brought = features.find((f) => f.kind === 'import' && !part.features.includes(f));
  return {
    model: next,
    result: {
      ok: true,
      measure: brought ? importMeasure(brought, changed, next) : { volume_mm3: after, volume_change_mm3: change, faces_made: [] },
      warnings: [
        ...misses.map((f) => ({ code: 'CUTS_NOTHING', part: part.id, feature: f.id, message: 'the cut takes nothing away' })),
        ...sized.map((f) => ({ code: 'FIT_UNCALIBRATED', part: part.id, feature: f.id, message: `"${f.id}" is sized by a default fit table` })),
      ],
      affected: [part.id],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** What the core measures of a file that comes into a part: it adds no volume, but it has a size (F-700). */
function importMeasure({ id }: FeatureView, part: PartView, { brought, parameters }: Model): Record<string, unknown> {
  const box = importBoxes(part, brought?.one_to ?? 1, [0, 0, 0], parameters).find((made) => made.id === id);
  return box ? { bbox_mm: { min: box.low, max: box.high, size: box.high.map((v, i) => v - box.low[i]!) }, solid_count: 1, face_count: box.faces.length } : {};
}

/** Every face name in a tool's input: `{face}`, and the two of an `{edge}`. */
function facesIn(value: unknown): string[] {
  if (Array.isArray(value)) return value.flatMap(facesIn);
  if (typeof value !== 'object' || value === null) return [];
  const { face, edge, ...others } = value as { face?: string; edge?: string[] };
  return [...(face === undefined ? [] : [face]), ...(edge ?? []), ...Object.values(others).flatMap(facesIn)];
}

/**
 * Adds a feature. The mocked part is a box, so `knows` leaves out the
 * question whether it has the faces the call names: a call of the core's
 * own, such as one of a ready-made part, names those of the real part.
 */
function addFeature(tool: string, args: Record<string, unknown>, model: Model, knows = false): Proposed {
  const { part: partId, id, intent, body: _body, ...rest } = args as Record<string, InputValue>;
  const part = model.parts.find((p) => p.id === partId);
  if (!part) {
    return refusal(tool, 'INVALID_INPUT', `no part ${String(partId)}`, { field: 'part' });
  }
  const where = { part: part.id, feature: String(id) };
  if (typeof id !== 'string' || !/^[a-z][a-z0-9_]*$/.test(id)) {
    return refusal(tool, 'INVALID_INPUT', 'an id is lower case letters, digits and _', { part: part.id, field: 'id' });
  }
  if (part.features.some((f) => f.id === id)) {
    return refusal(tool, 'INVALID_INPUT', `${part.id} has a feature ${id} already`, { ...where, field: 'id' });
  }
  for (const [field, value] of Object.entries(rest)) {
    if (field.endsWith('_mm') && typeof value === 'string' && value !== 'through') {
      return refusal(tool, 'INVALID_INPUT', `${field} takes a number in mm or an expression, not "${value}"`, { ...where, field });
    }
  }
  const boxes = new Map<string, MockBox>();
  partMeshes(model.parts, model.parameters, new Map(), boxes);
  const box = boxes.get(part.id);
  const lost = knows ? undefined : facesIn(rest).find((name) => !box || !mockSide(box, name));
  if (lost !== undefined) {
    return refusal(tool, 'REF_NOT_FOUND', `no feature made a face named ${lost}`, where);
  }
  const added: FeatureView = {
    id,
    name: readable(id),
    kind: tool.replace(/^add_/, ''),
    suppressed: false,
    inputs: { id, ...rest },
    settable: true,
    sizes: [],
    gist: null,
    worked: [],
    intent: { text: String(intent), author: 'user', at: WRITTEN_AT },
  };
  return withFeatures(tool, part, [...part.features, added], model);
}

/** Why a part cannot be called `name`, in the core's words: another one is (D-03). */
function nameRefusal(tool: string, model: Model, id: string, name: string): Proposed | null {
  const other = nameTaken(model.parts, id, name);
  return other && refusal(tool, 'INVALID_INPUT', `part "${other.id}" has this name already; pick another one`, { field: 'name' });
}

/** `gear_mesh` (F-410): the numbers as parameters, which an earlier call of the name left too. */
function gearMesh(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'gear_mesh';
  const made = mockGearMesh(args, model.parts, model.parameters);
  if ('message' in made) return refusal(tool, 'INVALID_INPUT', made.message, { field: made.field });
  const others = model.parameters.filter((p) => !(p.name in made.writes));
  const written = Object.entries(made.writes).map(([name, expression]) => ({ name, expression, value: null, error: null, used_by: NO_USERS }));
  return {
    model: { ...model, parameters: evaluated([...others, ...written], model.brought?.one_to) },
    result: { ok: true, measure: made.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null },
  };
}

/** `set_steering` (F-412): its lengths as parameters, and the ends of its rods as points of the skeleton. */
function setSteering(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'set_steering';
  const made = mockSetSteering(args as Record<string, InputValue>, model.layout ?? NO_LAYOUT, model.parameters, WRITTEN_AT);
  if ('code' in made) return refusal(tool, made.code, made.message, { field: made.field });
  const others = model.parameters.filter(({ name }) => !(name in made.writes) && !made.had.includes(name));
  const written = Object.entries(made.writes).map(([name, expression]) => ({ name, expression, value: null, error: null, used_by: NO_USERS }));
  return {
    model: { ...model, layout: made.layout, parameters: evaluated([...others, ...written], model.brought?.one_to) },
    result: { ok: true, measure: made.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null },
  };
}

/** `set_name`: what a part or a feature is called. Without a name it is called after its id again (D-03). */
function setName(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'set_name';
  const { part: partId, id } = args as { part?: string; id?: string };
  const part = model.parts.find((p) => p.id === partId);
  if (!part) return refusal(tool, 'INVALID_INPUT', `there is no part "${String(partId)}"`, { field: 'part' });
  const feature = part.features.find((f) => f.id === id);
  if (id !== undefined && !feature) return refusal(tool, 'INVALID_INPUT', `part "${part.id}" has no feature "${id}"`, { field: 'id' });
  const name = args.name === undefined ? readable(id ?? part.id) : tidied(String(args.name));
  const refused = feature ? null : nameRefusal(tool, model, part.id, name);
  if (refused) return refused;
  const renamed = feature ? { ...part, features: part.features.map((f) => (f === feature ? { ...f, name } : f)) } : { ...part, name };
  return {
    model: { ...model, parts: model.parts.map((p) => (p === part ? renamed : p)) },
    result: { ok: true, measure: { name, was: (feature ?? part).name }, warnings: [], affected: [part.id], rebuilt: [], moves: [], error: null },
  };
}

/** `set_project_plan`: the whole plan as it is to be (F-901). */
function setPlan(args: Record<string, unknown>, model: Model): Proposed {
  const plan = whole(structuredClone(args) as ProjectPlan);
  const problem = mockPlanProblem(plan);
  if (problem) return refusal('set_project_plan', 'INVALID_INPUT', problem, { field: 'items' });
  const task_count = plan.items.filter((item) => item.task).length;
  const measure = {
    part_count: plan.items.length - task_count,
    task_count,
    open_question_count: plan.questions.filter((q) => !q.answer).length,
  };
  return { model: { ...model, plan }, result: { ok: true, measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `set_decisions`: what the project remembers, as it is to be (F-212). */
function setDecisions(args: Record<string, unknown>, model: Model): Proposed {
  const decided = mockDecided(args.decisions as DecisionInput[], model.decided ?? [], new Date().toISOString());
  if (typeof decided === 'string') return refusal('set_decisions', 'INVALID_INPUT', decided, { field: 'decisions' });
  const measure = { decision_count: decided.length };
  return { model: { ...model, decided }, result: { ok: true, measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null } };
}

/** `create_part`: a part without features, made for the project's target. The plan names one it has (F-901). */
function createPart(args: Record<string, unknown>, model: Model): Proposed {
  const id = String(args.part);
  const planned = model.plan?.items.find((item) => item.id === id && !item.task)?.name;
  if (args.name === undefined && planned && !nameTaken(model.parts, id, planned)) args = { ...args, name: planned };
  if (model.parts.some((p) => p.id === id)) {
    return refusal('create_part', 'INVALID_INPUT', `there is a part "${id}" already`, { field: 'part' });
  }
  const name = args.name === undefined ? readable(id) : tidied(String(args.name));
  const taken = nameRefusal('create_part', model, id, name);
  if (taken) return taken;
  const { made_for } = model;
  const part: PartView = { id, name, bought: false, made_for, weight: null, lifecycle: MOCK_MODELED, aliases: {}, features: [], prints: [], fits_off: [] };
  return {
    model: { ...model, parts: [...model.parts, part] },
    result: { ok: true, measure: { part: id }, warnings: [], affected: [id], rebuilt: [], moves: [], error: null },
  };
}

/** `add_ready_part`: all the calls that make the part, as one (ACW-150). */
function addReadyPart(args: Record<string, unknown>, model: Model, context: EditContext): Proposed {
  const tool = 'add_ready_part';
  const input = args as { ready_part: string; part: string; name?: string };
  const made = mockReadyCalls(input, input.name ?? readable(input.part), model);
  if ('message' in made) return readyRefusal(tool, made);
  let now = model;
  const all: EditResult = { ok: true, measure: made.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null };
  for (const call of made.calls) {
    // The mocked box has no face to lie on by that name.
    if (call.tool === 'set_orientation') continue;
    const args = call.input as Record<string, unknown>;
    const step = ADDS.includes(call.tool) ? addFeature(call.tool, args, now, true) : runEdit(call.tool, args, now, context);
    const { model: after, result } = withComponents(call.tool, args, step, now, context);
    if (!after) return { model: null, result: { ...result, error: { ...result.error!, tool } } };
    now = after;
    all.warnings.push(...result.warnings);
    all.affected = [...new Set([...all.affected, ...result.affected])].sort();
  }
  return { model: now, result: all };
}

/** `add_body_over`: its sections, the loft through them and the shell, in one step (F-704). */
function addBodyOver(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'add_body_over';
  const [id, intent] = [String(args.id), String(args.intent)];
  const part = model.parts.find((p) => p.id === args.part);
  if (!part) return refusal(tool, 'INVALID_INPUT', `there is no part "${String(args.part)}"`, { field: 'part' });
  const brought = model.brought ?? NOTHING_BROUGHT;
  const made = mockOver(args, part, brought.one_to, model.parameters);
  if ('message' in made) return readyRefusal(tool, made, { part: part.id, feature: id });
  const taken = made.features.find((one) => part.features.some((f) => f.id === one.id));
  if (taken) return refusal(tool, 'INVALID_INPUT', `${part.id} has a feature ${taken.id} already`, { part: part.id, feature: id, field: 'id' });
  const added = made.features.map((one) => feature(one.id, one.kind, one.inputs, intent, 'user'));
  const sketches = made.features.flatMap((one) => (one.kind === 'sketch' ? [one.id] : []));
  const over = [...(brought.over ?? []), { part: part.id, sketches, file: made.file }];
  const done = withFeatures(tool, part, [...part.features, ...added], { ...model, brought: { ...brought, over } });
  return done.model ? { ...done, result: { ...done.result, measure: { ...done.result.measure, ...made.measure } } } : done;
}

/** `add_drawing`: the sketch of the outlines, which remembers its file (F-701). */
function addDrawing(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'add_drawing';
  const { part, id, intent, ...rest } = args as Record<string, InputValue>;
  const brought = model.brought ?? NOTHING_BROUGHT;
  const made = mockDrawing(rest, brought, model.parameters);
  if ('why' in made) return refusal(tool, 'INVALID_INPUT', made.why, { field: made.field });
  const over = [...(brought.over ?? []), { part: String(part), sketches: [String(id)], file: made.file }];
  const done = addFeature('add_sketch', { part, id, intent, ...made.inputs }, { ...model, brought: { ...brought, over } });
  return done.model ? { ...done, result: { ...done.result, measure: made.measure } } : done;
}

/** `trace_line` and `add_traced_body`: what `make` gives the part, in one step. A line it has by that name is drawn anew (F-101). */
function traced(tool: string, args: Record<string, unknown>, model: Model, make: typeof mockTrace | typeof mockTracedBody): Proposed {
  const [id, intent] = [String(args.id), String(args.intent)];
  const part = model.parts.find((p) => p.id === args.part);
  if (!part) return refusal(tool, 'INVALID_INPUT', `there is no part "${String(args.part)}"`, { field: 'part' });
  const made = make(args, part, model.brought ?? NOTHING_BROUGHT, model.parameters);
  if ('message' in made) return readyRefusal(tool, made, { part: part.id, feature: id });
  const fresh = made.features.map((one) => feature(one.id, one.kind, one.inputs, intent, 'user'));
  const kept = part.features.map((f) => fresh.find((one) => one.id === f.id) ?? f);
  const added = fresh.filter((one) => !part.features.some((f) => f.id === one.id));
  const done = withFeatures(tool, part, [...kept, ...added], { ...model, brought: made.brought });
  return done.model ? { ...done, result: { ...done.result, measure: { ...done.result.measure, ...made.measure } } } : done;
}

/** `mirror_part`: a part that follows another one, or one that goes its own way (F-101). */
function mirrorPart(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'mirror_part';
  let refused: Proposed | null = null;
  const make = (): PartView => {
    const made = createPart({ part: args.part, name: args.name }, model);
    if (!made.model) refused = made;
    return made.model?.parts.at(-1) ?? model.parts[0]!;
  };
  const done = mockMirror(args, { parts: model.parts, links: model.links ?? {}, layout: model.layout ?? NO_LAYOUT, parameters: model.parameters }, make);
  if (refused) return refused;
  if ('code' in done) return outRefusal(tool, done);
  const { parts, links, layout, measure, warnings } = done;
  const part = String(args.part);
  return { model: { ...model, parts, links, layout }, result: { ok: true, measure, warnings, affected: [part], rebuilt: [part], moves: [], error: null } };
}

/** `split_part`: a part that is too big for its printer in pieces, or whole again (F-803). */
function splitPart(args: Record<string, unknown>, model: Model, { boxes, laying }: EditContext): Proposed {
  const tool = 'split_part';
  const plate = laying.alone.find(({ part }) => part === args.part)?.plate;
  const most = plate ? Math.min(...plate.size_mm) - 2 * plate.edge_margin_mm : null;
  const done = mockSplit(args, model.parts, boxes.get(String(args.part)), most, model.parameters);
  if ('code' in done) return outRefusal(tool, done);
  const { parts, measure, warnings } = done;
  const affected = [String(args.part), ...parts.filter(({ piece }) => piece?.of === args.part).map(({ id }) => id)];
  // The pieces that go leave their build plates.
  const plates = model.plates?.map((plate) => ({ ...plate, pieces: plate.pieces.filter(({ part }) => parts.some(({ id }) => id === part)) })).filter((plate) => plate.pieces.length > 0);
  return { model: { ...model, parts, ...(plates && { plates }) }, result: { ok: true, measure, warnings, affected, rebuilt: affected.slice(1), moves: [], error: null } };
}

/** A refusal that says why as data. */
function outRefusal(tool: string, { code, message, why, ...where }: Refused & { why?: Why }): Proposed {
  const refused = refusal(tool, code, message, where);
  return { ...refused, result: { ...refused.result, error: { ...refused.result.error!, ...(why && { why }) } } };
}

/** `why` as the core refuses an answer of a ready-made part's form, or a number of a body over a model. */
function readyRefusal(tool: string, { field, message, why }: ReadyRefusal | OverRefusal, where: { part?: string; feature?: string } = {}): Proposed {
  const refused = refusal(tool, 'INVALID_INPUT', message, { ...where, field });
  return { ...refused, result: { ...refused.result, error: { ...refused.result.error!, ...(why && { why }) } } };
}

/** The part and the face a joint's `a` or `b` names, or why the mocked core has none (F-507). */
function pieceOf(model: Model, value: unknown, field: string): { part: PartView; feature: string } | { why: string; code: string; field: string } {
  const { part: id, face } = (value ?? {}) as { part?: string; face?: string };
  const part = model.parts.find((p) => p.id === id);
  if (!part) return { code: 'INVALID_INPUT', why: `there is no part "${String(id)}"`, field: `${field}.part` };
  if (!part.made_for) {
    return { code: 'INVALID_INPUT', why: "a joint takes its clearance from the part's fit table: the part has no target", field: `${field}.part` };
  }
  const boxes = new Map<string, MockBox>();
  partMeshes(model.parts, model.parameters, new Map(), boxes);
  const box = boxes.get(part.id);
  return box && mockSide(box, String(face)) ? { part, feature: box.feature } : { code: 'REF_NOT_FOUND', why: `no feature made a face named ${String(face)}`, field: `${field}.face` };
}

/** The two parts a joint connects, or the refusal: `suggest_joints` and `add_joint` check them alike. */
function jointParts(tool: string, args: Record<string, unknown>, model: Model): { a: PartView; b: PartView } | Proposed {
  const [a, b] = [pieceOf(model, args.a, 'a'), pieceOf(model, args.b, 'b')];
  for (const piece of [a, b]) {
    if ('why' in piece) return refusal(tool, piece.code, piece.why, { field: piece.field });
  }
  const [one, other] = [a, b].map((piece) => (piece as { part: PartView }).part) as [PartView, PartView];
  if (one.id === other.id) {
    const why = `a joint connects two pieces, and both faces lie on body "main" of part "${one.id}": name a face of another part, or of another body`;
    return refusal(tool, 'INVALID_INPUT', why, { part: one.id, field: 'b.face' });
  }
  return { a: one, b: other };
}

/** `suggest_joints` (F-507). */
function suggestJoints(args: Record<string, unknown>, model: Model): EditResult {
  const pieces = jointParts('suggest_joints', args, model);
  if ('result' in pieces) return pieces.result;
  return { ok: true, measure: { ...mockSuggested(args.comes_apart) }, warnings: [], affected: [pieces.a.id, pieces.b.id], rebuilt: [], moves: [], error: null };
}

/** `add_joint` (F-507): the features of both pieces in one change, and a key or a pin as a part of its own. */
function addJoint(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'add_joint';
  const pieces = jointParts(tool, args, model);
  if ('result' in pieces) return pieces;
  const id = String(args.id);
  const kind = args.kind as JointKind;
  const wrong = mockWhyNot(kind);
  if (wrong !== null) return refusal(tool, 'INVALID_INPUT', wrong, { field: 'kind' });
  if (!/^[a-z][a-z0-9_]*$/.test(id)) return refusal(tool, 'INVALID_INPUT', 'an id is lower case letters, digits and _', { field: 'id' });
  const made = mockJointFeatures(kind, id);
  const parts = [pieces.a, pieces.b];
  for (const [i, part] of parts.entries()) {
    const taken = made[i]?.find(([name]) => part.features.some((f) => f.id === name));
    if (taken) return refusal(tool, 'INVALID_INPUT', `${part.id} has a feature ${taken[0]} already`, { part: part.id, field: 'id' });
  }
  const added = parts.map((part, i) => ({ part: part.id, features: (made[i] ?? []).map(([name]) => name) }));
  const loose = mockLoosePart[kind] ? `${id}_${mockLoosePart[kind]}` : null;
  const joined = model.parts.map((part) => {
    const i = parts.indexOf(part);
    const more = i < 0 ? [] : (made[i] ?? []).map(([name, type]) => feature(name, type, {}, String(args.intent), 'user'));
    return more.length > 0 ? { ...part, features: [...part.features, ...more] } : part;
  });
  const loosePart: PartView[] =
    loose === null
      ? []
      : [{ id: loose, name: readable(loose), bought: false, made_for: pieces.a.made_for, weight: null, lifecycle: MOCK_MODELED, aliases: {}, features: [], prints: [], fits_off: [] }];
  const count = typeof args.count === 'number' ? args.count : undefined;
  const calibrated = pieces.a.made_for?.target?.calibrated ?? false;
  return {
    model: { ...model, parts: [...joined, ...loosePart] },
    result: {
      ok: true,
      measure: { ...mockAdded(kind, { count, screw: String(args.screw ?? 'M3'), flip: args.flip === true }, added, loose) },
      warnings: calibrated ? [] : added.map(({ part, features }) => ({ code: 'FIT_UNCALIBRATED', part, feature: features[0]!, message: 'the fit table is a default' })),
      affected: [...parts.map((part) => part.id), ...(loose === null ? [] : [loose])],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** When the mocked core stamps a print record; the core stamps its clock's time. */
const RECORDED_AT = '2026-12-22T10:00:00Z';

/** The longest note `record_print` takes (Appendix A, 2.16). */
const NOTE_MAX = 300;

/** The holes, seats and joints of `part` as `model` draws them (F-904). */
function pointsOf(part: PartView, model: Pick<Model, 'pins' | 'feedback' | 'parameters'>, defaultOf: DefaultOf): MockPoint[] {
  const { pins = {}, feedback = noFeedback(), parameters } = model;
  return mockPoints(settled(part, parameters), tableOf(part.made_for, pins, defaultOf), feedback.corrections);
}

/** A warning for each correction from a print that a change from `was` to `now` makes wait (F-904). */
function correctionsWait(was: Model, now: Model, defaultOf: DefaultOf): ToolWarning[] {
  if (Object.keys(now.feedback?.corrections ?? {}).length === 0) return [];
  return withPrints(now, defaultOf).flatMap((part) => {
    const before = was.parts.find((p) => p.id === part.id);
    return before ? mockWaitsNow(part, pointsOf(before, was, defaultOf), pointsOf(part, now, defaultOf)) : [];
  });
}

/** The model's parts with each print marked outdated where its part's version is another one now (AD-14), and what it says of the fits (F-904). */
function withPrints(model: Model, defaultOf: DefaultOf): PartView[] {
  return model.parts.map((part) => {
    if (part.prints.length === 0) return part;
    const points = pointsOf(part, model, defaultOf);
    const now = mockPartVersion(part, model.parameters, drawnSizes(points));
    const prints = part.prints.map((print) => {
      // F-513: a test piece shows a hole for as long as the hole is drawn at that size.
      const drawn = model.feedback?.prints[print.id]?.drawn ?? {};
      const outdated = print.test_piece === null ? print.version !== now : !points.some((p) => drawn[p.feature] === p.drawn_mm);
      return { ...print, outdated, outdated_by: outdated ? print.outdated_by : null };
    });
    return withFits({ ...part, prints }, points, model.feedback ?? noFeedback());
  });
}

/**
 * `now` with the edit `label` named on each print it makes outdated (F-905),
 * as `acw_core::prints::causes` finds them: the first edit away from the
 * printed version counts, until the part is back at it.
 */
function withCauses(was: Model, now: Model, label: string, defaultOf: DefaultOf): Model {
  const before = new Set(withPrints(was, defaultOf).flatMap((part) => part.prints.filter((p) => p.outdated).map((p) => p.id)));
  const parts = withPrints(now, defaultOf).map((part) => ({
    ...part,
    prints: part.prints.map((print) => (print.outdated && !before.has(print.id) ? { ...print, outdated_by: label } : print)),
  }));
  return { ...now, parts };
}

/** `record_print` (F-903): the user's record that the part as it is now was printed. */
function recordPrint(args: Record<string, unknown>, model: Model, { defaultOf, lacking }: EditContext): Proposed {
  const tool = 'record_print';
  const id = typeof args.part === 'string' ? args.part : '';
  const part = model.parts.find((p) => p.id === id);
  if (!part) {
    return refusal(tool, 'INVALID_INPUT', `there is no part "${id}"`, { field: 'part' });
  }
  const result = args.result;
  if (result !== 'ok' && result !== 'failed') {
    return refusal(tool, 'INVALID_INPUT', 'the result is ok or failed', { field: 'result' });
  }
  const note = typeof args.note === 'string' ? args.note : null;
  if (note !== null && (note.length === 0 || note.length > NOTE_MAX)) {
    return refusal(tool, 'INVALID_INPUT', `a note has 1 to ${NOTE_MAX} characters`, { field: 'note' });
  }
  const made = part.made_for;
  if (!made) {
    const why = 'the part is made for no printer and material yet; set a target first (F-800)';
    return refusal(tool, 'INVALID_INPUT', why, { part: id, field: 'part' });
  }
  if (!made.target) {
    const why = `its target "${made.name}" cannot be used (${made.error ?? 'it does not read'}); set the target again first (F-800)`;
    return refusal(tool, 'INVALID_INPUT', why, { part: id, field: 'part' });
  }
  const record = Math.max(0, ...model.parts.flatMap((p) => p.prints.map((r) => r.id))) + 1;
  const drawn = drawnSizes(pointsOf(part, model, defaultOf));
  const stands = Object.values(model.layout?.places ?? {}).filter((place) => place.part === id).length;
  const pieces = typeof args.piece_count === 'number' ? args.piece_count : Math.max(1, stands);
  const failure = mockFailure(args.failure, result, lacking);
  if (typeof failure === 'string') return refusal(tool, 'INVALID_INPUT', failure, { field: 'failure' });
  const answers = mockAnswers(part);
  const print: PrintView = { ...mockPrint(part, made, model.parameters, record, RECORDED_AT, drawn), result, pieces, note, failure, answers };
  const version = print.version;
  const changed = { ...part, prints: [print, ...part.prints] };
  const before = model.feedback ?? noFeedback();
  const feedback = { ...before, prints: { ...before.prints, [record]: { drawn, said: null } } };
  return {
    model: { ...model, feedback, parts: model.parts.map((p) => (p.id === id ? changed : p)) },
    result: {
      ok: true,
      measure: { record, part: id, version, target: made.name, result, piece_count: pieces, ...(answers ? { answers: answers.id } : {}) },
      warnings: [],
      affected: [id],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** `report_failure` (F-907): what went wrong with a print that is recorded. */
function reportFailure(args: Record<string, unknown>, model: Model, { lacking }: EditContext): Proposed {
  const said = mockReportFailure(args, model.parts, lacking);
  if ('why' in said) return refusal('report_failure', 'INVALID_INPUT', said.why, { field: said.field });
  const { parts, part, measure } = said;
  return { model: { ...model, parts }, result: { ok: true, measure, warnings: [], affected: [part], rebuilt: [], moves: [], error: null } };
}

/** `arrange_plates` and `change_plates` (F-511). */
function changePlates(tool: string, args: Record<string, unknown>, model: Model, { laying }: EditContext): Proposed {
  const now = { ...laying, parts: model.parts };
  const before = model.plates ?? [];
  const made = tool === 'arrange_plates' ? mockArrange(args as Parameters<typeof mockArrange>[0], before, now) : mockChangePlates(args as ChangePlates, before, now);
  if ('field' in made) return refusal(tool, 'INVALID_INPUT', made.message, { field: made.field, ...(made.part ? { part: made.part } : {}) });
  const { plates, measure } = made;
  const left = (measure.left ?? []) as { part: string }[];
  const warnings = left.map(({ part }) => ({ code: 'DOES_NOT_FIT', part, message: 'it fits no plate of its printer as it lies' }));
  return { model: { ...model, plates }, result: { ok: true, measure, warnings, affected: [], rebuilt: [], moves: [], error: null } };
}

/** `record_plate` (F-511, F-903): a record for what came out of each part, and one for what failed. */
function recordPlate(args: Record<string, unknown>, model: Model, context: EditContext): Proposed {
  const { plate: number, failed = [], note } = args as { plate: number; failed?: { part: string; copy: number }[]; note?: string };
  const plate = standing(model.plates ?? [], { ...context.laying, parts: model.parts }).find((p) => p.number === number);
  if (!plate) return refusal('record_plate', 'INVALID_INPUT', `there is no plate ${number}`, { field: 'plate' });
  const fails = (piece: { part: string; copy: number }) => failed.some((f) => f.part === piece.part && f.copy === piece.copy);
  let now = model;
  const prints: unknown[] = [];
  for (const part of [...new Set(plate.pieces.map((p) => p.part))]) {
    for (const result of ['failed', 'ok']) {
      const piece_count = plate.pieces.filter((p) => p.part === part && fails(p) === (result === 'failed')).length;
      if (piece_count === 0) continue;
      const noted = note !== undefined && (result === 'failed' || failed.length === 0);
      const made = recordPrint({ part, result, piece_count, ...(noted ? { note } : {}) }, now, context);
      if (!made.model) return made;
      now = made.model;
      prints.push(made.result.measure);
    }
  }
  const plates = (model.plates ?? []).map((p) => (p.number === number ? { ...p, pieces: p.pieces.filter(fails) } : p)).filter((p) => p.pieces.length > 0);
  const affected = [...new Set(plate.pieces.map((p) => p.part))];
  return {
    model: { ...now, plates, recorded: { plate: number, note: note ?? null } },
    result: { ok: true, measure: { plate: number, prints }, warnings: [], affected, rebuilt: [], moves: [], error: null },
  };
}

/** `record_test_piece` (F-513): a record for each part with a hole or a joint on the test piece, all in one undo step. */
function recordTestPiece(args: Record<string, unknown>, model: Model, context: EditContext): Proposed {
  const tool = 'record_test_piece';
  const trial = mockTrial(args as unknown as TestPieceChoice, model.parts, (part) => pointsOf(part, model, context.defaultOf));
  if ('why' in trial) return refusal(tool, 'INVALID_INPUT', trial.why, { field: trial.field });
  let now = model;
  const records: unknown[] = [];
  for (const part of [...new Set(trial.tried.map((one) => one.part))]) {
    const made = recordPrint({ part, result: 'ok', ...(args.note === undefined ? {} : { note: args.note }) }, now, context);
    if (!made.model) return made;
    const record = Number(made.result.measure.record);
    const drawn = drawnSizes(trial.tried.filter((one) => one.part === part).map(({ point }) => point));
    const features = Object.keys(drawn);
    const parts = made.model.parts.map((p) => ({ ...p, prints: p.prints.map((print) => (print.id === record ? { ...print, test_piece: features, pieces: null } : print)) }));
    const feedback = made.model.feedback ?? noFeedback();
    now = { ...made.model, parts, feedback: { ...feedback, prints: { ...feedback.prints, [record]: { drawn, said: null } } } };
    records.push({ record, part, features, version: made.result.measure.version, target: made.result.measure.target });
  }
  const affected = [...new Set(trial.tried.map((one) => one.part))];
  return { model: now, result: { ok: true, measure: { records }, warnings: [], affected, rebuilt: [], moves: [], error: null } };
}

/** `report_fit` (F-904): what the user says of a print's holes, seats and joints. */
function reportFit(args: Record<string, unknown>, model: Model): Proposed {
  const said = mockReport(args, model.parts, model.feedback ?? noFeedback());
  if ('why' in said) return refusal('report_fit', 'INVALID_INPUT', said.why, { field: said.field });
  const { part, print, feedback } = said;
  const measure = { record: print.id, part: part.id, version: print.version };
  return {
    model: { ...model, feedback },
    result: { ok: true, measure, warnings: [], affected: [part.id], rebuilt: [], moves: [], error: null },
  };
}

/** `propose_fit_correction` (F-904): the correction of this part alone, and the same in the fit table. */
function correctPart(args: Record<string, unknown>, model: Model, context: EditContext): Proposed {
  const id = String(args.part);
  const feedback = model.feedback ?? noFeedback();
  const parts = model.parts.map((part) => settled(part, model.parameters));
  const found = mockCorrection(id, { ...context, parts, pins: model.pins ?? {}, feedback });
  if ('why' in found) return refusal('propose_fit_correction', 'INVALID_INPUT', found.why, { part: id, field: 'part' });
  return {
    model: { ...model, feedback: { ...feedback, corrections: found.corrections } },
    result: { ok: true, measure: { ...found.measure }, warnings: [], affected: [id], rebuilt: [], moves: [], error: null },
  };
}

/** `set_orientation` (F-506): lays a part on a flat face or with a direction up, or names its main load. */
function setOrientation(args: Record<string, unknown>, model: Model, { meshes, boxes }: EditContext): Proposed {
  const tool = 'set_orientation';
  const id = String(args.part);
  const part = model.parts.find((p) => p.id === id);
  if (!part) {
    return refusal(tool, 'INVALID_INPUT', `there is no part "${id}"`, { field: 'part' });
  }
  const was = model.laid?.[id] ?? {};
  const now: Laid = { ...was };
  if (typeof args.face === 'string') {
    const face = flatFace(meshes.find((m) => m.part === id), boxes.get(id), part.aliases, args.face);
    if (!face) {
      const [code, why] = face === null ? ['INVALID_INPUT', 'it is not flat'] : ['REF_NOT_FOUND', 'no feature of the part makes it'];
      return refusal(tool, code, `the part cannot lie on ${args.face}: ${why}`, { part: id, field: 'face' });
    }
    now.face = face;
    delete now.up;
  }
  if (typeof args.up === 'string') {
    delete now.face;
    now.up = args.up;
  }
  if (args.load === 'auto') delete now.load;
  else if (typeof args.load === 'string') now.load = args.load as Laid['load'];
  const lies = (laid: Laid) => laid.face ?? laid.up ?? '+Z';
  return {
    model: { ...model, laid: { ...model.laid, [id]: now } },
    result: {
      ok: true,
      measure: { lies: lies(now), was: lies(was), ...(now.load ? { load: now.load } : {}) },
      warnings: [],
      affected: [id],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** `accept_warning` (F-900): the user accepts what a check warns of on the part's target now, or takes that back. */
function acceptWarning(args: Record<string, unknown>, model: Model, { checks }: EditContext): Proposed {
  const tool = 'accept_warning';
  const [id, check] = [String(args.part), String(args.check)];
  const part = model.parts.find((p) => p.id === id);
  if (!part) {
    return refusal(tool, 'INVALID_INPUT', `there is no part "${id}"`, { field: 'part' });
  }
  const refuse = (why: string) => refusal(tool, 'INVALID_INPUT', why, { part: id, field: 'check' });
  const target = part.made_for?.name ?? '';
  const was = model.accepted?.[id] ?? [];
  // One entry for each check and target: a new one takes the old one's place.
  const others = was.filter((entry) => !(entry.found.check === check && entry.target === target));
  const found = checks.find((c) => c.part === id)?.results.find((r) => r.check === check);
  if (args.withdraw === true) {
    if (others.length === was.length) {
      return refuse(`no ${check} warning of ${id} is accepted for its target, so there is nothing to take back`);
    }
  } else if (found?.status === 'fail') {
    return refuse(
      `the ${check} check fails: the part does not print as it is, so only a change of the part or its target helps. Only a warning can be accepted`,
    );
  } else if (found?.status === 'warn') {
    others.push({ target, reason: typeof args.reason === 'string' ? args.reason : null, found: structuredClone(found) });
  } else {
    return refuse(`the ${check} check has no warning to accept on ${id}`);
  }
  return {
    model: { ...model, accepted: { ...model.accepted, [id]: others } },
    result: { ok: true, measure: { check, target, accepted: args.withdraw !== true }, warnings: [], affected: [id], rebuilt: [], moves: [], error: null },
  };
}

/** `print_with_supports` (F-900): the user prints a part with supports, or takes that back. */
function printWithSupports(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'print_with_supports';
  const [id, supports] = [String(args.part), args.supports === true];
  const was = model.supported ?? [];
  const part = model.parts.find((p) => p.id === id);
  if (!part) return refusal(tool, 'INVALID_INPUT', `there is no part "${id}"`, { field: 'part' });
  if (part.not_printed) return refusal(tool, 'INVALID_INPUT', `${id} is bought, so nobody prints it`, { part: id, field: 'part' });
  if (was.includes(id) === supports) {
    const why = supports ? `${id} prints with supports already` : `nobody said that ${id} prints with supports`;
    return refusal(tool, 'INVALID_INPUT', why, { part: id, field: 'supports' });
  }
  const parts = [id, ...model.parts.filter((p) => p.follows === id).map((p) => p.id)];
  return {
    model: { ...model, supported: supports ? [...was, id] : was.filter((one) => one !== id) },
    result: { ok: true, measure: { supports, parts }, warnings: [], affected: parts, rebuilt: [], moves: [], error: null },
  };
}

function setAlias(args: Record<string, unknown>, model: Model): Proposed {
  const part = model.parts.find((p) => p.id === args.part);
  const [alias, face] = [String(args.alias), String(args.face)];
  if (!part) {
    return refusal('set_alias', 'INVALID_INPUT', `no part ${String(args.part)}`, { field: 'part' });
  }
  const { [alias]: was, ...others } = part.aliases;
  const named = { ...part, aliases: { ...others, [alias]: face } };
  return {
    model: { ...model, parts: model.parts.map((p) => (p === part ? named : p)) },
    result: { ok: true, measure: { alias, face, ...(was ? { was } : {}) }, warnings: [], affected: [part.id], rebuilt: [], moves: [], error: null },
  };
}

function deleteFeature(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'delete_feature';
  const part = model.parts.find((p) => p.id === args.part);
  const old = part?.features.find((f) => f.id === args.id);
  if (!part || !old) {
    return refusal(tool, 'INVALID_INPUT', `no feature ${String(args.id)} in ${String(args.part)}`, { field: 'id' });
  }
  const left = part.features.filter((f) => f !== old);
  const user = left.find((f) => uses(f, old.id));
  if (user) {
    return refusal(tool, 'REF_NOT_FOUND', `${user.id} uses ${old.id}`, { part: part.id, feature: user.id });
  }
  return dropped(withFeatures(tool, part, left, model));
}

/** `made` without the files nothing of it uses any more: they go with their last import. */
function dropped(made: Proposed): Proposed {
  if (!made.model?.brought) return made;
  return { ...made, model: { ...made.model, brought: withoutUnused(made.model.brought, made.model.parts) } };
}

function deletePart(args: Record<string, unknown>, model: Model): Proposed {
  const part = model.parts.find((p) => p.id === args.part);
  if (!part) {
    return refusal('delete_part', 'INVALID_INPUT', `no part ${String(args.part)}`, { field: 'part' });
  }
  const image = model.parts.find(({ follows }) => follows === part.id);
  if (image) {
    const message = `${image.id} is the mirror image of ${part.id} and would have nothing to follow`;
    return outRefusal('delete_part', { code: 'INVALID_INPUT', message, field: 'part', part: part.id, reference: image.id, why: { kind: 'has_image', image: image.id } });
  }
  // Its places go with it (F-111), and its pieces on build plates (F-511).
  const plates = (model.plates ?? []).map((p) => ({ ...p, pieces: p.pieces.filter((piece) => piece.part !== part.id) }));
  const places = Object.entries(model.layout?.places ?? {}).filter(([, place]) => place.part !== part.id);
  // And what moves it or hangs on it (F-111).
  const stays = (place: unknown) => place === undefined || places.some(([name]) => name === place);
  const joints = Object.entries(model.layout?.joints ?? {}).filter(([, { input }]) => stays(input.moves) && stays(input.on));
  return dropped({
    model: {
      ...model,
      parts: model.parts.filter((p) => p !== part && p.piece?.of !== part.id),
      ...(model.links && { links: Object.fromEntries(Object.entries(model.links).filter(([id]) => id !== part.id)) }),
      ...(model.plates && { plates: plates.filter((p) => p.pieces.length > 0) }),
      ...(model.plan && { plan: mockWithoutPart(model.plan, part) }),
      ...(model.layout && { layout: { ...model.layout, places: Object.fromEntries(places), ...(model.layout.joints && { joints: Object.fromEntries(joints) }) } }),
    },
    result: {
      ok: true,
      measure: { part: part.id, features_removed: part.features.map((f) => f.id) },
      warnings: [],
      affected: [part.id],
      rebuilt: [],
      moves: [],
      error: null,
    },
  });
}

function setTarget(args: Record<string, unknown>, was: Model, { targets, library }: EditContext): Proposed {
  const said = mockSaysBought(args, was.parts);
  if (said && 'why' in said) return refusal('set_target', 'INVALID_INPUT', said.why, { field: said.field });
  const model = said ? { ...was, parts: said.parts } : was;
  if (said?.alone) {
    const [part, bought] = [String(args.part), args.bought === true];
    return { model, result: { ok: true, measure: { bought, parts: [part] }, warnings: [], affected: [part], rebuilt: [], moves: [], error: null } };
  }
  const pins = { ...model.pins };
  const set = mockSetTarget(args, model, targets, (made) => {
    const pinned = pinnedNew(made, library);
    if (pinned.table) pins[made.name] = pinned.table;
    return pinned.made;
  });
  if ('why' in set) return refusal('set_target', 'INVALID_INPUT', set.why, { field: set.field });
  return {
    model: { ...model, ...set.model, pins },
    result: {
      ok: true,
      measure: { target: set.made.name },
      // As the core says of every default fit table (F-501).
      warnings: set.made.target?.calibrated ? [] : [{ code: 'FIT_UNCALIBRATED', message: 'the fit table is a default' }],
      affected: [],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** `apply_calibration` (F-501): the project moves to the library's calibrations. */
function applyCalibration(args: Record<string, unknown>, model: Model, context: EditContext): Proposed {
  const moved = mockApplyCalibration(args, model, context.library, context.defaultOf, model.feedback?.corrections);
  if ('why' in moved) return refusal('apply_calibration', 'INVALID_INPUT', moved.why, { field: moved.field });
  const { measure, affected, warnings } = moved;
  return {
    model: { ...model, ...moved.model },
    result: { ok: true, measure: { ...measure }, warnings, affected, rebuilt: [], moves: [], error: null },
  };
}

function rebuilds(tool: string, model: Model): Proposed | null {
  for (const part of model.parts) {
    const broken = brokenInput(part, model.parameters);
    if (broken) {
      const [feature, field, message, code] = broken;
      const why = refusal(tool, code, message, { part: part.id, feature, field });
      // A value that can be none starts no search for fixes, as in the core (F-107).
      return code === 'INVALID_INPUT' ? why : { ...why, model: null, failed: model };
    }
  }
  return null;
}

function setParameter(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'set_parameter';
  const { name, value } = args;
  if (typeof name !== 'string' || !/^[a-z_][a-z0-9_]*$/.test(name)) {
    return refusal(tool, 'INVALID_INPUT', 'a parameter name is lower case letters, digits and _', { field: 'name' });
  }
  if (typeof value !== 'string' || value.trim() === '') {
    return refusal(tool, 'INVALID_INPUT', 'the value is an expression', { field: 'value' });
  }
  const known = model.parameters.some((p) => p.name === name);
  const before = model.parameters;
  // A number without a unit is in the parameter's own, as in the core.
  const unit = valueOf(name, before)?.unit ?? '1';
  const typed = value.trim();
  const plain = unit !== '1' && namesIn({ expr: typed }).length === 0 && !/mm|deg/.test(typed);
  const expression = !plain ? typed : literal(typed) ? `${typed} ${unit}` : `(${typed}) * 1 ${unit}`;
  const written = known
    ? before.map((p) => (p.name === name ? { ...p, expression } : p))
    : [...before, { name, expression, value: null, error: null, used_by: NO_USERS }];
  const parameters = evaluated(written, model.brought?.one_to);
  const own = parameters.find((p) => p.name === name);
  if (own?.error) {
    return refusal(tool, 'INVALID_INPUT', own.error, { field: 'value' });
  }
  // A change that breaks a parameter that worked is refused, naming it.
  for (const p of parameters) {
    if (p.error && !before.find((b) => b.name === p.name)?.error) {
      return refusal(tool, 'INVALID_INPUT', `${p.name} would fail: ${p.error}`, { field: 'value' });
    }
  }
  const next = { ...model, parameters };
  const failed = rebuilds(tool, next);
  if (failed) {
    return failed;
  }
  const used = model.parts.flatMap((part) =>
    part.features
      .filter((f) => Object.values(f.inputs).some((v) => namesIn(v).includes(name)))
      .map((f) => `${part.id}/${f.id}`),
  );
  const resolved = valueOf(name, parameters);
  return {
    model: next,
    result: {
      ok: true,
      measure: { value_resolved: resolved?.n ?? null, unit: resolved?.unit ?? '1', used_by: used },
      warnings: [],
      affected: [...new Set(used.map((u) => u.split('/')[0] as string))],
      rebuilt: [],
      moves: [],
      error: null,
    },
  };
}

/** The fields that say what a hole, a seat or a joint fits: an edit of one takes the feature's correction away (F-904). */
const FIT_DECIDED_BY = ['kind', 'shape', 'end', 'fit'];

/** Fields `set` never takes: they name the feature, or say why it exists. */
const FIXED_FIELDS = ['part', 'id', 'intent', 'type'];

function setFeature(args: Record<string, unknown>, model: Model): Proposed {
  const tool = 'set_feature';
  const part = model.parts.find((p) => p.id === args.part);
  if (!part) {
    return refusal(tool, 'INVALID_INPUT', `no part ${String(args.part)}`, { field: 'part' });
  }
  const index = part.features.findIndex((f) => f.id === args.id);
  const old = part.features[index];
  if (!old) {
    return refusal(tool, 'INVALID_INPUT', `no feature ${String(args.id)} in ${part.id}`, { part: part.id, field: 'id' });
  }
  const where = { part: part.id, feature: old.id };
  let changed: FeatureView = { ...old, inputs: { ...old.inputs } };
  if (typeof args.suppressed === 'boolean') {
    changed.suppressed = args.suppressed;
  }
  if (args.set !== undefined) {
    if (!old.settable) {
      return refusal(tool, 'INVALID_INPUT', `a ${old.kind} cannot be changed in this version`, { ...where, field: 'set' });
    }
    for (const [field, value] of Object.entries(args.set as Record<string, InputValue>)) {
      if (FIXED_FIELDS.includes(field)) {
        return refusal(tool, 'INVALID_INPUT', `${field} cannot be set`, { ...where, field: `set.${field}` });
      }
      if (!(field in old.inputs)) {
        return refusal(tool, 'INVALID_INPUT', `a ${old.kind} has no field ${field}`, { ...where, field: `set.${field}` });
      }
      // A length takes a word only where the tool knows one, such as a through hole.
      if (field.endsWith('_mm') && typeof value === 'string' && typeof old.inputs[field] !== 'string') {
        return refusal(tool, 'INVALID_INPUT', `${field} takes a number in mm or an expression, not "${value}"`, {
          ...where,
          field: `set.${field}`,
        });
      }
      const unknown = namesIn(value).find((n) => !model.parameters.some((p) => p.name === n));
      if (unknown) {
        return refusal(tool, 'INVALID_INPUT', `unknown parameter ${unknown}`, { ...where, field: `set.${field}` });
      }
      if (value === null) {
        const { [field]: _gone, ...kept } = changed.inputs;
        changed = { ...changed, inputs: kept };
      } else {
        changed.inputs[field] = value;
      }
    }
  }
  let features = part.features.map((f, i) => (i === index ? changed : f));
  if (typeof args.move_after === 'string') {
    const others = features.filter((f) => f.id !== old.id);
    const after = args.move_after === 'start' ? -1 : others.findIndex((f) => f.id === args.move_after);
    if (after < -1 || (args.move_after !== 'start' && after === -1)) {
      return refusal(tool, 'INVALID_INPUT', `no feature ${args.move_after} in ${part.id}`, { ...where, field: 'move_after' });
    }
    features = [...others.slice(0, after + 1), changed, ...others.slice(after + 1)];
    // A feature comes after the ones it names (Appendix A, 2.1).
    for (const [i, f] of features.entries()) {
      const later = features.slice(i + 1).find((other) => uses(f, other.id));
      if (later) {
        return refusal(tool, 'INVALID_INPUT', `${f.id} uses ${later.id}, which comes later`, {
          ...where,
          field: 'move_after',
        });
      }
    }
  }
  const { feedback } = model;
  if (feedback && FIT_DECIDED_BY.some((field) => changed.inputs[field] !== old.inputs[field])) {
    const { [`${part.id}/${old.id}`]: _gone, ...corrections } = feedback.corrections;
    return withFeatures(tool, part, features, { ...model, feedback: { ...feedback, corrections } });
  }
  return withFeatures(tool, part, features, model);
}

/** A mocked core that records every call and that tests can steer. */
export interface MockCore extends Core {
  /** Makes the project folder one that takes no new version, or one that does again (F-114). */
  fullFolder(full: boolean): void;
  /** Makes the file of the kept version `id` one that nobody can read. */
  breakVersion(id: string, error: string): void;
  readonly calls: readonly MockCall[];
  /** The folder the next folder picker returns; `null` cancels it. */
  pickFolder(folder: string | null): void;
  /**
   * Starts with these projects opened before, the last opened first (ACW-96);
   * the folders in `gone` are no longer there, which the next look finds out.
   */
  recent(items: RecentItem[], gone?: string[]): void;
  /** Takes a project's folder away, or brings it back; the next look finds out. */
  folderGone(folder: string, gone: boolean): void;
  /** Makes the list of recent projects one that is not kept, or a kept one again with `null`. */
  failRecent(why: string | null): void;
  /** Makes `command` take `ms` milliseconds, like a busy core. */
  slow(command: CommandName, ms: number): void;
  /**
   * Keeps every answer of `command` back until the returned function is called,
   * so a test can look at the wait however slow its machine is.
   */
  hold(command: CommandName): () => void;
  /** Keeps the project's earlier sessions unread until the returned function is called (F-213). */
  holdHistory(): () => void;
  /** Makes `count` lines of the project's logs ones that cannot be read. */
  breakHistory(count: number): void;
  /** Leaves up to `count` pairs of placed parts uncompared, as while the core compares them, or none with 0 (F-112). */
  comparing(count: number): void;
  /** What cannot be put in where it stands, of the open project (F-112). */
  unreachable(findings: Unreachable[]): void;
  /** What the parts of the open project run into while its joints move, and the smallest gap (F-113). */
  onTheWay(found: Partial<Pick<OnTheWayView, 'findings' | 'nearest' | 'not_compared'>>): void;
  /** What lies in a keep-out zone of the open project, and which components do not fit their space (F-404, F-407). */
  roomless(found: Pick<CollisionsView, 'findings' | 'no_room'>): void;
  /** What no longer fits once a component is swapped (F-405). */
  misfits(found: ToolWarning[]): void;
  /** What the core measures of the open project's vehicle; a measure left out is as its limit says (F-411). */
  measured(said: MockMeasured): void;
  /** What the core says of the car's balance in the place of what the mock works out, and whether its batteries come out (F-406). */
  balance(said: Partial<BalanceView>, batteries?: AssemblyOrderView['batteries']): void;
  /** What an edit of a plan card comes to (F-407). */
  planTried(tried: PlanTried): void;
  /** Loses the next `count` patches on the way, so the UI sees a gap. */
  dropPatches(count: number): void;
  /** Makes the open project's autosave fail with `failure`, or work again with `null`. */
  failSaves(failure: Failure | null): void;
  /** Makes every read tool, such as `suggest_joints`, fail with `failure`, or work again with `null`. */
  failReads(failure: Failure | null): void;
  /** Every form of a ready-made part is refused so, until `null`. */
  refuseForms(refusal: ReadyRefusal | null): void;
  /** Makes the slicer's 3MF of every part come with `DOES_NOT_FIT` and `reason`, or fit again with `null` (F-802). */
  misfit(reason: string | null): void;
  /** Makes the slicer move every part it opens alone by this much, to where the printer cannot print all of it (F-509). */
  slicerMoves(by_mm: [number, number] | null): void;
  /** Breaks the search for the fixes of a finding off after what it finds, for `reason`, or lets it end again with `null` (F-505). */
  breakSearch(reason: string | null): void;
  /** What the next optimizations leave alone of a part as it lies, and why one breaks off once it tried `ways` of them, one if not said; it ends by itself with `null` (F-505). */
  optimizeAs(left: LeftAlone[], reason?: string | null, ways?: number): void;
  /** Connects the model the assistant talks to, or none with `null` (F-300). */
  connectModel(model: string | null): void;
  /** The next reply: its pieces, then how it ends. Without a script, a reply repeats the message. */
  scriptReply(script: MockReply): void;
  /** The image the next image picker returns; `null` cancels it. */
  pickImage(image: MockImage | null): void;
  /** The pictures the next builds have, or why they cannot be drawn; `null` for a plate's in place of each part's (F-206). */
  drawPictures(pictures: BuildPictures | Failure | null): void;
  /** A program from outside connects, by the name the app shows it with (F-310). */
  connectProgram(name: string): void;
  /** It disconnects: a turn of it that runs fails, and a plan it leaves stays for the app's own model. */
  leaveProgram(name: string): void;
  /** It begins a piece of work in a conversation of its own: the next scripted reply is its first, and without one its turn waits for its next call. */
  programBegins(name: string, task: string): void;
  /** Why programs cannot connect, or why the keychain did not take the way in; neither with `{}`. */
  failPrograms(why: { error?: string | null; unkept?: string | null }): void;
  /** Adds a connection to the log, as a request through the guard would (NF-17). */
  logConnection(connection: Omit<ConnectionView, 'open'> & { open?: boolean }): void;
  /** Ends the connections under way, as when their replies are read to the end. */
  endConnections(): void;
  /** Counts `count` older connections as dropped from the core's log. */
  dropConnections(count: number): void;
  /** Makes every keychain call fail with `failure`, or work again with `null` (F-306). */
  failKeychain(failure: Failure | null): void;
  /** Makes every save of the app's settings file fail with `failure`, or work again with `null`. */
  failSettings(failure: Failure | null): void;
  /** Closes the library database with `failure`, as when its file does not open, or opens it with `null` (F-502). */
  closeLibrary(failure: Failure | null): void;
  /** The slicers on this computer and their printer presets, from the next scan on (F-500). */
  installSlicers(slicers: SlicerView[]): void;
  /** The slicers that can open a part on this computer, from the next look on; it has Bambu Studio at first (F-509). */
  installApps(apps: SlicerApp[]): void;
  /** Whether Bambu Connect is installed on this computer, from the next look on; it is at first (F-807). */
  installConnect(installed: boolean): void;
  /** Whether the slicer in use starts when a part is opened in it (F-509). */
  startSlicer(starts: boolean): void;
  /**
   * What the slicer says of each part from now on: its numbers, nothing yet
   * while it still slices, or why it gives none (F-510).
   */
  sliceAs(says: 'numbers' | 'bare' | 'waits' | NotSliced): void;
  /** What the next picks and drops of a component's files hold, and what becomes of the next readings of its datasheet (F-403). */
  componentFiles(picks: MockFiles, reading?: MockReading): void;
  /** The user drags files over the window, takes them away, or drops them (F-403). */
  drag(step: 'over' | 'away' | 'drop'): void;
  /** A reading of a datasheet that waits ends (F-403). */
  endDatasheet(how: MockReading): void;
  /** What the next picks of a file to import answer: the file as the core read it, `null` for a cancelled dialog, or why it cannot come in (F-700). */
  pickImport(file: PickedFile | null | Failure): void;
  /** What the next picks of a photo of a failed print answer (F-907), as {@link pickImport}. */
  pickPhoto(photo: TakenPhoto | null | Failure): void;
  /** The program the next pick of a slicer returns; `null` cancels it (F-509). */
  pickProgram(program: MockProgram | null): void;
  /** The file the next pick of a layout returns; `null` cancels it, and a failure says why it is none (F-413). */
  pickLayout(file: MockLayoutFile | Failure | null): void;
  /** Puts a file in the folder of the user's layouts that no project can start from. */
  putLayoutFile(file: string, why: string): void;
  /** The app starts after a run that did not end as it should (F-121). */
  startAfter(run: LastRunView): void;
  /** What the next save of a problem report answers: its size, `null` for a cancelled dialog, or a failure (F-121). */
  saveReportAs(answer: SavedReport | null | Failure): void;
  /** Whether a problem report could look for the saved keys word for word (F-121). */
  checkReportKeys(checked: boolean): void;
  /** Puts an imported printer in the library whose row cannot be read (F-500). */
  breakPrinter(id: string, error: string): void;
  /** Puts replies of earlier sessions in the ledger: their tokens, and their cost in US dollars, `null` when unpriced (F-305). */
  addCosts(provider: ModelProvider, folder: string, tokens: number, cost: number | null): void;
  /** Tells the mocked test of a model what happens to it (F-312). */
  testModel(tell: (test: MockBenchmark) => void): void;
  /** Puts Claude Code on this computer or takes it away, signed in or not; the next check finds it so (F-313). */
  setClaudeCode(found: boolean, signedIn: boolean | null): void;
  /** The models the local server offers; `null` when nobody answers there. */
  serveModels(models: string[] | null): void;
  /**
   * What detection finds for `provider`'s `model` from now on, and who it
   * asked, or why it fails (F-302). Without, it finds nothing.
   */
  detectAs(provider: ModelProvider, model: string, found: MockDetection | Failure): void;
  /** What the next save of the coupon answers: its size, `null` for a cancelled dialog, or a failure (F-501). */
  saveCouponAs(answer: SavedCoupon | null | Failure): void;
  /**
   * What the checks of `part` find from now on, and which could not run;
   * `null` goes back to a box that passes them (F-504).
   */
  checkAs(part: string, results: CheckResult[] | null, notChecked?: NotChecked[]): void;
  /** The thinnest wall of `part`, in mm, which the wall checks measure from now on; 4 without one. */
  wallAs(part: string, mm: number): void;
  /**
   * The mesh the worker answers for `part` from now on, in the layout of its
   * mesh files, and the names of its faces: for a shape a box cannot be,
   * such as one with leaning faces (F-600). `bought` are the standard parts
   * that stand in it, by the feature that places them (F-401).
   */
  drawAs(part: string, bytes: ArrayBuffer, faces: string[], bought?: { body: string; bytes: ArrayBuffer; faces: string[] }[]): void;
  /** What the ways to lay `part` on the plate come to from now on, by the face that lies there (F-506). */
  waysAs(part: string, ways: Record<string, WayChange>): void;
  /**
   * The geometry worker crashes on the rebuild of `part` as it is now, for
   * `error`. As in the core, it is tried again only once the part or its
   * target changes.
   */
  crashOn(part: string, error: string): void;
  /**
   * From now on each part waits for its first rebuild, as when the core
   * opens a project. Each call of the returned function builds the next one,
   * and says whether there was one.
   */
  buildOneByOne(): () => boolean;
  /**
   * The app's first start: the first-run guide opens, and the first
   * Print-ready part will have taken `printable_s` seconds (NF-18).
   */
  firstStart(printable_s: number): void;
  /** Makes the conversation's file fail to be written, for `why`, or be written again with `null` (D-11). */
  failChatSaves(why: string | null): void;
  /** The conversation shown came from a file this app did not write (NF-12). */
  foreignChat(): void;
  /** Breaks the file of the conversation `id`, for `why`. */
  breakChat(id: string, why: string): void;
}

/** A call of a scripted reply: a failed one may say where it failed and which fixes the model was offered (F-214). */
export type ScriptedCall = Omit<ChatCall, 'place' | 'fixes'> & Partial<Pick<ChatCall, 'place' | 'fixes'>>;

/** A scripted reply of the mocked model. */
export interface MockReply {
  pieces: string[];
  /** Default `done`. `hang` waits until the reply is stopped. */
  end?: 'done' | 'cut_off' | 'hang' | { fail: Failure };
  /** After a failed `end`, the turn asks again, `wait_s` seconds later, and goes on with the next scripted reply at once (F-309). */
  retry?: ChatRetry;
  /** The model reasons first: a thinking piece comes before the text, and the reply says it thought. */
  thinking?: boolean;
  /** Milliseconds between two pieces. Default 30; a fast cloud model sends one every few. */
  pieceMs?: number;
  /** How long its calls run, in milliseconds. Default none. */
  callMs?: number;
  /**
   * The reply starts once this is done, so a test can look at what shows
   * before it however slow its machine is. Default: at once.
   */
  after?: Promise<void>;
  /**
   * The tool calls the reply ends with, as the core has run them. A reply
   * that ends `done` with calls goes on with the next scripted reply, as a
   * turn goes on with its calls' results, unless an `ask_questions` or a
   * `submit_plan` call is `ok`: then the turn ends, and its questions wait
   * for answers (F-203) or its plan for approval (F-204). In a build, each
   * `ok` call of a tool a hand edit takes changes the staged model.
   */
  calls?: ScriptedCall[];
  /**
   * The call of `calls`, by its id, that waits for the user's click before
   * it runs, and why (F-209, NF-12). The turn pauses there: the calls
   * before it ran. Allowed, it runs as scripted; declined, it does not run
   * and the turn goes on without it. A stop ends the turn.
   */
  confirm?: { call: string; why: ChatConfirming['why'] };
  /**
   * The limit the turn reaches as this reply ends (F-209): the turn stops
   * there with a message, and a build waits with what it changed. Calls
   * beyond the limit are scripted as `not_run`.
   */
  limit?: ChatReached;
  /**
   * The tokens the reply reports, for the ledger (F-305). A turn whose
   * tokens or cost reach a limit or its provider's budget stops by itself.
   * Default: none, as from a server that reports nothing.
   */
  usage?: MockUsage;
  /**
   * In a build, what Verify measures when this reply ends without a call.
   * Default: every assertion holds, but `checks_pass`, which this version
   * does not check. A failed check sends the model back,
   * up to 3 rounds in all, as the core does (F-204, AD-18).
   */
  verdict?: Verdict;
  /**
   * In a build, the corrections the assistant proposed of checks that fail
   * in `verdict`: such a check waits for the user and costs no more rounds
   * (F-204, AD-18).
   */
  corrections?: Omit<ChatCorrection, 'was' | 'accepted'>[];
  /**
   * In a build that ends with this reply: it changed nothing in the model,
   * such as one that only exported a part, so nothing waits for the user
   * (F-205).
   */
  unchanged?: boolean;
  /**
   * The parts the assistant gets pictures of once Verify has passed the
   * build at this reply, when the switch is on and the model reads images
   * (F-206): the next scripted reply answers them. Default: none, so a
   * script needs no reply for them.
   */
  looks?: string[];
  /** In a run, how the stage this reply works on ends (F-215). One scripted reply is one stage; its calls change the staged model. */
  stage?: MockStageEnd;
}

/** A file the mocked image picker returns. */
export interface MockImage {
  name: string;
  /** What the file's bytes are, as the core would tell from them; `null` for no image. */
  media_type: string | null;
  bytes: number;
}

/** The name of the model the mocked core starts with. */
export const MOCK_MODEL = 'Mock model';

/** How long the mocked model takes for each piece of a reply. */
const PIECE_MS = 30;

/** The core's limits on images (`acw-agent`). */
const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
const MAX_IMAGES = 4;

export const MOCK_APP_INFO: AppInfo = {
  name: 'AI CAD Workbench',
  version: '0.1.0',
  os: 'linux',
  arch: 'x86_64',
  start_ms: null,
};

/** The folders the mocked core can open. Every other folder is no project. */
const LOST_TARGET: MadeFor = {
  name: 'mine',
  own: false,
  target: null,
  error: 'target mine: the plate "glass" is not one of its plates',
  kept: {
    printer: 'bambu-lab-p1s',
    nozzle: { diameter_mm: 0.6, material: 'hardened_steel' },
    plate: 'glass',
    material: 'petg',
  },
};

export function mockProjects(): Record<string, MockProject> {
  const made_for = mockDefaultTarget();
  const gearbox: MockProject = {
    name: 'gearbox',
    made_for,
    parts: [
      {
        id: 'motor_mount',
        name: 'Motor mount',
        made_for,
        weight: null,
        lifecycle: MOCK_MODELED,
        bought: false,
        aliases: { top: 'base.end' },
        prints: [],
        fits_off: [],
        features: [
          feature('outline', 'sketch', {
            on: { plane: 'XY' },
            entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: 40 } }],
          }, 'Footprint of the motor mount', 'user'),
          feature(
            'base',
            'extrude',
            { profile: 'outline', distance_mm: { expr: 'base_t' }, operation: 'new' },
            'Plate the motor screws onto',
          ),
          feature('bolt_holes', 'hole', {
            face: 'base.end',
            kind: 'plain',
            diameter_mm: 3.2,
            depth_mm: 'through',
            at: [
              { id: 'h1', at_mm: [-24, -14] },
              { id: 'h2', at_mm: [24, -14] },
              { id: 'h3', at_mm: [24, 14] },
              { id: 'h4', at_mm: [-24, 14] },
            ],
          }, 'M3 clearance for the motor flange screws'),
          feature(
            'corners',
            'fillet',
            { edges: ['base.side.e1', 'base.side.e3'], radius_mm: 2 },
            'Round the outer edges so nothing snags the wiring',
          ),
        ],
      },
      {
        id: 'spur_gear',
        name: 'Spur gear',
        made_for,
        weight: null,
        lifecycle: MOCK_MODELED,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          feature('gear_outline', 'sketch', {
            on: { plane: 'XY' },
            entities: [{ id: 'c', circle: { centre_mm: [0, 0], d_mm: 40 } }],
          }, 'Pitch circle of the spur gear', 'user'),
          feature(
            'blank',
            'extrude',
            { profile: 'gear_outline', distance_mm: 8, operation: 'new' },
            'Gear disc as thick as the face width',
          ),
          feature('lightening', 'hole', {
            face: 'blank.end',
            kind: 'plain',
            diameter_mm: 6,
            depth_mm: 'through',
            at: [{ id: 'l1', at_mm: [12, 0] }],
          }, 'Take weight out of the gear'),
          feature('ring', 'pattern', {
            features: ['lightening'],
            polar: { axis: { axis: 'Z' }, count: { expr: 'hole_n' }, angle_deg: 360 },
          }, 'Repeat the weight-saving hole around the axis'),
          // The loft tool cannot change a loft's inputs in this version (Appendix A, 2.1).
          {
            ...feature('hub', 'loft', { sections: ['hub_low', 'hub_high'], ruled: false }, 'Step down to the motor shaft'),
            settable: false,
          },
        ],
      },
    ],
    parameters: [
      { name: 'base_t', expression: '4 mm', value: '4.00 mm', error: null, used_by: NO_USERS },
      { name: 'plate_h', expression: 'base_t * 12', value: '48.00 mm', error: null, used_by: NO_USERS },
      { name: 'wall_t', expression: 'shell_t + 1 mm', value: null, error: 'unknown parameter shell_t', used_by: NO_USERS },
      { name: 'hole_n', expression: '6', value: '6.00', error: null, used_by: NO_USERS },
    ],
    history: { undo: ['Set plate_h', 'Set base_t'], redo: [] },
    before: {
      plate_h: { name: 'plate_h', expression: 'base_t * 10', value: '40.00 mm', error: null, used_by: NO_USERS },
      base_t: { name: 'base_t', expression: '3 mm', value: '3.00 mm', error: null, used_by: NO_USERS },
    },
  };
  // A plate that carries a bearing, which stands in the part for reference (F-401).
  const axle: MockProject = {
    name: 'axle',
    made_for,
    parts: [
      {
        id: 'axle_plate',
        name: 'Axle plate',
        made_for,
        weight: null,
        lifecycle: MOCK_MODELED,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          feature('outline', 'sketch', {
            on: { plane: 'XY' },
            entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: 40 } }],
          }, 'Footprint of the plate', 'user'),
          feature('plate', 'extrude', { profile: 'outline', distance_mm: 8, operation: 'new' }, 'Plate that carries the axle'),
          feature('wheel_bearing', 'standard_part', {
            kind: 'bearing',
            size: '608',
            on: { face: 'plate.end' },
            at: [{ id: 'c', at_mm: [0, 0] }],
          }, 'The axle runs in a 608 bearing'),
        ],
      },
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
  };
  // A lid screwed on a block: the screw ends in a heat insert, with air below it (F-109, F-401).
  const screwed = (id: string, name: string, extrude: string, distance_mm: number, offset_mm: number, ...more: FeatureView[]): PartView => ({
    id,
    name,
    made_for,
    weight: null,
    lifecycle: MOCK_MODELED,
    bought: false,
    aliases: {},
    prints: [],
    fits_off: [],
    features: [
      feature('outline', 'sketch', {
        on: { plane: 'XY', offset_mm },
        entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 30, width_mm: 20 } }],
      }, `Footprint of the ${id}`, 'user'),
      feature(extrude, 'extrude', { profile: 'outline', distance_mm, operation: 'new' }, 'The part itself'),
      ...more,
    ],
  });
  const middle = [{ id: 'a', at_mm: [0, 0] }];
  const screwedLid: MockProject = {
    name: 'box',
    made_for,
    parts: [
      screwed(
        'base', 'Base', 'block', 10, 0,
        feature('seat', 'hole', { face: 'block.end', kind: 'heat_insert', size: 'M3', at: middle }, 'Seat of the insert'),
        feature('insert', 'standard_part', { kind: 'heat_insert', size: 'M3x5.7', on: { face: 'block.end' }, at: middle }, 'A thread that lasts'),
      ),
      screwed(
        'lid', 'Lid', 'cover', 3, 10,
        feature('way', 'hole', { face: 'cover.end', kind: 'clearance', size: 'M3', at: middle }, 'The screw goes through'),
        feature('screw', 'standard_part', { kind: 'screw', size: 'M3', length_mm: 8, on: { face: 'cover.end' }, at: middle }, 'Holds the lid'),
      ),
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
  };
  // A lid whose heat-insert holes take their size from the PETG fit table, and a cover with plain holes (F-501, F-503).
  const petg = mockDefaultTarget({ id: 'petg', name: 'PETG' });
  const plate = (id: string, why: string) => [
    feature('outline', 'sketch', {
      on: { plane: 'XY' },
      entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: 40 } }],
    }, `Footprint of the ${id}`, 'user'),
    feature('plate', 'extrude', { profile: 'outline', distance_mm: 8, operation: 'new' }, why),
  ];
  const corners = [
    { id: 'c1', at_mm: [-24, -14] },
    { id: 'c2', at_mm: [24, -14] },
    { id: 'c3', at_mm: [24, 14] },
    { id: 'c4', at_mm: [-24, 14] },
  ];
  const enclosure: MockProject = {
    name: 'enclosure',
    made_for: petg,
    past: {
      entries: [
        { kind: 'change', at: '2026-12-18T09:00:00Z', by: 'ai_turn', label: 'Assistant: Lid and cover for the box', parts: [{ part: 'lid', features: [] }, { part: 'cover', features: [] }] },
        { kind: 'change', at: '2026-12-18T09:30:00Z', label: 'Change Lid · Plate: Distance = 8 mm', parts: [{ part: 'lid', features: ['plate'] }] },
      ],
    },
    parts: [
      {
        id: 'lid',
        name: 'Lid',
        made_for: petg,
        lifecycle: MOCK_MODELED,
        weight: null,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          ...plate('lid', 'Lid thick enough for the inserts'),
          feature('inserts', 'hole', { face: 'plate.end', kind: 'heat_insert', size: 'M3', at: corners }, 'Inserts for the screws that hold the cover'),
        ],
      },
      {
        id: 'cover',
        name: 'Cover',
        made_for: petg,
        lifecycle: MOCK_MODELED,
        weight: null,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          ...plate('cover', 'Cover over the board'),
          feature('screw_holes', 'hole', { face: 'plate.end', kind: 'plain', diameter_mm: 3.4, depth_mm: 'through', at: corners }, 'Holes for the M3 screws'),
        ],
      },
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
  };
  // Two printed parts to report fits on (F-904): a mount with holes and joints, and a lid that shares its fit table.
  const hinges: MockProject = {
    name: 'hinges',
    made_for,
    parts: [
      {
        id: 'mount',
        name: 'Mount',
        made_for,
        lifecycle: MOCK_MODELED,
        weight: null,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          ...plate('mount', 'Mount that carries the hinge'),
          feature('inserts', 'hole', { face: 'plate.end', kind: 'heat_insert', size: 'M3', at: corners }, 'Inserts for the screws of the lid'),
          feature('seat', 'hole', { face: 'plate.end', kind: 'bearing_seat', size: '608', at: [{ id: 'c', at_mm: [0, 0] }] }, 'The hinge runs in a 608 bearing'),
          feature('vent', 'hole', { face: 'plate.end', kind: 'plain', diameter_mm: 5, depth_mm: 'through', at: [{ id: 'v', at_mm: [16, 0] }] }, 'Lets warm air out'),
        ],
      },
      {
        id: 'lid',
        name: 'Lid',
        made_for,
        lifecycle: MOCK_MODELED,
        weight: null,
        bought: false,
        aliases: {},
        prints: [],
        fits_off: [],
        features: [
          ...plate('lid', 'Lid over the hinge'),
          feature('knob', 'hole', { face: 'plate.end', kind: 'heat_insert', size: 'M4', at: [{ id: 'k', at_mm: [0, 0] }] }, 'Holds the knob'),
        ],
      },
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
    printed: ['mount', 'lid'],
  };
  // Four parts of a car, each sketched where it goes, so the nose cone
  // hides the wheels in it (F-109). The two wheels are of one shape and
  // stand in one place, so they share a mesh.
  const sketched = (id: string, centre_mm: [number, number], [length_mm, width_mm, depth]: [number, number, number], why: string): PartView => ({
    id,
    name: readable(id),
    made_for,
    lifecycle: MOCK_MODELED,
    weight: null,
    bought: false,
    aliases: {},
    prints: [],
    fits_off: [],
    features: [
      feature('outline', 'sketch', { on: { plane: 'XY' }, entities: [{ id: 'r', rect: { centre_mm, length_mm, width_mm } }] }, `Outline of the ${id}`, 'user'),
      feature('body', 'extrude', { profile: 'outline', distance_mm: depth, operation: 'new' }, why),
      ...(id.startsWith('wheel')
        ? [feature('hub', 'hole', { face: 'body.end', kind: 'bearing_seat', size: '608', at: [{ id: 'c', at_mm: [0, 0] }] }, 'The wheel runs on a 608 bearing')]
        : []),
    ],
  });
  const car: MockProject = {
    name: 'car',
    made_for,
    parts: [
      sketched('nose_cone', [90, 0], [180, 70, 50], 'Nose that carries the front wing'),
      sketched('side_pod', [60, 40], [120, 30, 40], 'Side pod beside the cockpit'),
      sketched('wheel_front', [60, 0], [40, 40, 25], 'Wheel for the front axle'),
      sketched('wheel_rear', [60, 0], [40, 40, 25], 'Wheel for the rear axle'),
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
  };
  // A floor cut in two for the printer: the halves touch at x = 60, where a
  // joint is to go (F-507).
  const floor: MockProject = {
    name: 'floor',
    made_for,
    parts: [
      sketched('floor_front', [30, 40], [60, 80, 5], 'Front half of the floor'),
      sketched('floor_rear', [90, 40], [60, 80, 5], 'Rear half of the floor'),
    ],
    parameters: [],
    history: { undo: [], redo: [] },
    before: {},
  };
  // The parts of a car in their places (F-111, F-117): one wheel at four
  // corners, a chassis plate and a nose, on a skeleton that hangs on four
  // parameters. The rear wing stands nowhere yet.
  const plain = (id: string, outline: InputValue, depth: number, why: string): PartView => ({
    id,
    name: readable(id),
    made_for,
    lifecycle: MOCK_MODELED,
    weight: null,
    bought: false,
    aliases: {},
    prints: [],
    fits_off: [],
    features: [
      feature('outline', 'sketch', { on: { plane: 'XY' }, entities: [outline] }, `Outline of the ${id}`, 'user'),
      feature('body', 'extrude', { profile: 'outline', distance_mm: depth, operation: 'new' }, why),
    ],
  });
  const why = (text: string): IntentView => ({ text, author: 'ai', at: WRITTEN_AT });
  const across = (y: string): InputValue => [0, { expr: y }, 0];
  const wheel = (axle: string, side: 'left' | 'right') => ({
    part: 'wheel',
    input: {
      anchor: { axis: 'Z' },
      on: { skeleton: axle },
      offset_mm: across(side === 'left' ? 'track_width / 2' : '-track_width / 2'),
      ...(side === 'right' && { flip: true }),
    },
    intent: why(`The ${axle.replace('_', ' ')}'s ${side} wheel`),
  });
  const racer: MockProject = {
    name: 'racer',
    made_for,
    asSketched: true,
    parts: [
      plain('wheel', { id: 'c', circle: { centre_mm: [0, 0], d_mm: 90 } }, 40, 'One wheel for all four corners'),
      plain('chassis', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 360, width_mm: 110 } }, 6, 'Plate that carries the battery and the motor'),
      plain('nose', { id: 'r', rect: { centre_mm: [80, 0], length_mm: 160, width_mm: 60 } }, 40, 'Nose that carries the front wing'),
      plain('rear_wing', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: 220 } }, 20, 'Wing that presses the rear wheels down'),
    ],
    parameters: [
      { name: 'axle_h', expression: '45 mm', value: '45.00 mm', error: null, used_by: NO_USERS },
      { name: 'ride_height', expression: '20 mm', value: '20.00 mm', error: null, used_by: NO_USERS },
      { name: 'track_width', expression: '200 mm', value: '200.00 mm', error: null, used_by: NO_USERS },
      { name: 'wheelbase', expression: '430 mm', value: '430.00 mm', error: null, used_by: NO_USERS },
    ],
    layout: {
      skeleton: {
        front_axle: {
          input: { axis: { axis: 'Y', through_mm: [{ expr: 'wheelbase / 2' }, 0, { expr: 'axle_h' }] } },
          intent: why('Half a wheelbase before the middle, at the height of the wheel hubs'),
        },
        rear_axle: {
          input: { axis: { axis: 'Y', through_mm: [{ expr: '-wheelbase / 2' }, 0, { expr: 'axle_h' }] } },
          intent: why('Half a wheelbase behind the middle'),
        },
        centre_plane: { input: { plane: { plane: 'XZ' } }, intent: why('Left and right mirror each other here') },
        floor: { input: { plane: { plane: 'XY', offset_mm: { expr: 'ride_height' } } }, intent: why('The underside of the car') },
        nose_mount: { input: { point_mm: [180, 0, { expr: 'ride_height' }] }, intent: null },
      },
      places: {
        chassis: { part: 'chassis', input: { anchor: { face: 'body.start' }, on: { skeleton: 'floor' } }, intent: why('The plate is the floor of the car') },
        nose: { part: 'nose', input: { on: { skeleton: 'nose_mount' } }, intent: why('The nose starts where the plate ends') },
        wheel_fl: wheel('front_axle', 'left'),
        wheel_fr: wheel('front_axle', 'right'),
        wheel_rl: wheel('rear_axle', 'left'),
        wheel_rr: wheel('rear_axle', 'right'),
      },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A front corner whose wheel rolls on an upright that steers (F-111): it
  // swings about the king pin by 30 degrees each way, and what hangs on it goes
  // along. The arm slides with the travel of the suspension.
  const steered: MockProject = {
    name: 'steered',
    made_for,
    asSketched: true,
    parts: [
      plain('chassis', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 200, width_mm: 80 } }, 6, 'Plate that carries the front axle'),
      plain('arm', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 24, width_mm: 40 } }, 6, 'Carries the upright'),
      plain('upright', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 24, width_mm: 20 } }, 40, 'Holds the wheel, and steers it'),
      plain('wheel', { id: 'c', circle: { centre_mm: [0, 0], d_mm: 60 } }, 24, 'The left front wheel'),
    ],
    parameters: [
      { name: 'lock', expression: '30 deg', value: '30.00 deg', error: null, used_by: NO_USERS },
      { name: 'track_width', expression: '160 mm', value: '160.00 mm', error: null, used_by: NO_USERS },
      { name: 'travel', expression: '12 mm', value: '12.00 mm', error: null, used_by: NO_USERS },
    ],
    layout: {
      skeleton: {
        floor: { input: { plane: { plane: 'XY' } }, intent: why('The underside of the car') },
        front_axle: { input: { axis: { axis: 'Y', through_mm: [70, 0, 30] } }, intent: why('The front wheels turn about it') },
        king_pin: { input: { axis: { axis: 'Z', through_mm: [70, { expr: 'track_width / 2 - 10 mm' }, 0] } }, intent: why('The upright steers about it') },
      },
      places: {
        chassis: { part: 'chassis', input: { on: { skeleton: 'floor' } }, intent: null },
        arm: { part: 'arm', input: { on: { skeleton: 'floor' }, offset_mm: [70, 60, 2] }, intent: null },
        upright: { part: 'upright', input: { on: { skeleton: 'king_pin' }, offset_mm: [0, 0, 10] }, intent: null },
        wheel: { part: 'wheel', input: { anchor: { axis: 'Z' }, on: { skeleton: 'front_axle' }, offset_mm: [0, { expr: 'track_width / 2 + 2 mm' }, 0] }, intent: null },
      },
      joints: {
        bump: {
          input: { kind: 'slider', moves: 'arm', on: 'chassis', at: { axis: 'Z' }, range_mm: [{ expr: '-travel / 3' }, { expr: 'travel' }] },
          intent: why('The wheel gives way to a bump'),
        },
        roll: { input: { kind: 'revolute', moves: 'wheel', on: 'upright', at: { skeleton: 'front_axle' } }, intent: why('The wheel rolls') },
        steer: {
          input: { kind: 'revolute', moves: 'upright', on: 'arm', at: { skeleton: 'king_pin' }, range_deg: [{ expr: '-lock' }, { expr: 'lock' }] },
          intent: why('The front wheels steer'),
        },
      },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A front corner on two arms of one length (F-111): they close a loop, so
  // the wheel is lifted and stays upright. The upper arm says by itself where
  // its end is: with another length it does not meet the upright.
  const arm = plain('arm', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 20, width_mm: 50 } }, 4, 'Holds the upright');
  const wishbones: MockProject = {
    name: 'wishbones',
    made_for,
    asSketched: true,
    parts: [
      plain('chassis', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 200, width_mm: 40 } }, 60, 'Carries the suspension'),
      arm,
      plain('upright', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 20, width_mm: 8 } }, 50, 'Holds the wheel'),
      plain('wheel', { id: 'c', circle: { centre_mm: [0, 0], d_mm: 60 } }, 24, 'The left front wheel'),
    ],
    parameters: [
      { name: 'upper_arm', expression: '50 mm', value: '50.00 mm', error: null, used_by: NO_USERS },
      { name: 'droop', expression: '20 deg', value: '20.00 deg', error: null, used_by: NO_USERS },
    ],
    layout: {
      skeleton: {
        floor: { input: { plane: { plane: 'XY' } }, intent: why('The underside of the car') },
        front_axle: { input: { axis: { axis: 'Y', through_mm: [70, 0, 25] } }, intent: why('The front wheel turns about it') },
        lower_hinge: { input: { axis: { axis: 'X', through_mm: [70, 20, 10] } }, intent: null },
        lower_ball: { input: { point_mm: [70, 70, 10] }, intent: null },
        upper_hinge: { input: { axis: { axis: 'X', through_mm: [70, 20, 40] } }, intent: null },
        upper_ball: { input: { point_mm: [70, 70, 40] }, intent: null },
        upper_end: { input: { point_mm: [70, { expr: '20 mm + upper_arm' }, 40] }, intent: why('The end of the upper arm') },
      },
      places: {
        chassis: { part: 'chassis', input: { on: { skeleton: 'floor' } }, intent: null },
        lower_arm: { part: 'arm', input: { on: { skeleton: 'floor' }, offset_mm: [70, 45, 8] }, intent: null },
        upper_arm: { part: 'arm', input: { on: { skeleton: 'floor' }, offset_mm: [70, 45, 38] }, intent: null },
        upright: { part: 'upright', input: { on: { skeleton: 'floor' }, offset_mm: [70, 74, 0] }, intent: null },
        wheel: { part: 'wheel', input: { anchor: { axis: 'Z' }, on: { skeleton: 'front_axle' }, offset_mm: [0, 80, 0] }, intent: null },
      },
      joints: {
        lower_in: { input: { kind: 'revolute', moves: 'lower_arm', on: 'chassis', at: { skeleton: 'lower_hinge' }, range_deg: [{ expr: '-droop' }, 40] }, intent: null },
        lower_out: { input: { kind: 'ball', moves: 'upright', on: 'lower_arm', at: { skeleton: 'lower_ball' }, tilt_deg: 45 }, intent: null },
        roll: { input: { kind: 'revolute', moves: 'wheel', on: 'upright', at: { skeleton: 'front_axle' } }, intent: null },
        upper_in: { input: { kind: 'revolute', moves: 'upper_arm', on: 'chassis', at: { skeleton: 'upper_hinge' }, range_deg: [-30, 30] }, intent: null },
        upper_out: {
          input: { kind: 'ball', moves: 'upright', on: 'upper_arm', at: { skeleton: 'upper_ball' }, on_at: { skeleton: 'upper_end' }, tilt_deg: 45 },
          intent: why('Holds the top of the upright'),
        },
      },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A bought shock on a chassis (F-111): its rod goes 20 mm in and 10 mm out.
  // It is a box here, so its far end stands for the rod and its long sides for the spring.
  const damped: MockProject = {
    name: 'damped',
    made_for,
    asSketched: true,
    parts: [
      plain('chassis', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 200, width_mm: 60 } }, 6, 'Carries the suspension'),
      plain('damper', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 100, width_mm: 16 } }, 16, 'The front shock'),
    ],
    parameters: [],
    layout: {
      skeleton: { floor: { input: { plane: { plane: 'XY' } }, intent: why('The underside of the car') } },
      places: {
        chassis: { part: 'chassis', input: { on: { skeleton: 'floor' } }, intent: null },
        shock_fl: {
          part: 'damper',
          input: { on: { skeleton: 'floor' }, offset_mm: [20, 0, 10] },
          intent: null,
          shock: {
            rod: 'shock_fl/damper',
            length_mm: 100,
            shortest_mm: 80,
            longest_mm: 110,
            rod_faces: ['.side[right]'],
            spring_faces: ['.start', '.end', '.side[front]', '.side[back]'],
          },
        },
      },
      joints: { shock_in: { input: { kind: 'fixed', moves: 'shock_fl', on: 'chassis' }, intent: why('The shock is bolted to the chassis') } },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A plate and a mount that share four screw holes (F-118): each has a side of the interface.
  const holes = [[-15, 10], [15, 10], [15, -10], [-15, -10]].map((at_mm, i) => ({ id: 'abcd'[i]!, at_mm }));
  const takes = (side: 'base' | 'attached', face: string, kind: string, why: string): FeatureView =>
    feature('mount_holes', 'hole', { face, kind, size: 'M3', at: { interface: 'motor_mount', item: 'hole_points', side } }, why);
  const [deckPlate, motorMount] = [
    plain('chassis', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 200, width_mm: 80 } }, 6, 'Plate that carries the motor'),
    plain('mount', { id: 'r', rect: { centre_mm: [0, 0], length_mm: 50, width_mm: 40 } }, 30, 'Holds the motor'),
  ];
  const shared: MockProject = {
    name: 'shared',
    made_for,
    asSketched: true,
    parts: [
      { ...deckPlate, features: [...deckPlate.features, takes('base', 'body.end', 'clearance', 'The screws of the mount pass here')] },
      { ...motorMount, features: [...motorMount.features, takes('attached', 'body.start', 'heat_insert', 'Holds the screws from the plate')] },
    ],
    parameters: racer.parameters,
    layout: {
      skeleton: {
        deck: { input: { plane: { plane: 'XY', offset_mm: { expr: 'ride_height + 6 mm' } } }, intent: why('The top of the plate') },
        middle: racer.layout!.skeleton.floor!,
      },
      interfaces: {
        motor_mount: {
          input: {
            on: { skeleton: 'deck' },
            at_mm: [{ expr: '155 mm - wheelbase / 2' }, 0],
            holes,
            joint: { kind: 'screws', size: 'M3', into: 'heat_insert' },
          },
          intent: why('Four screws from below hold the motor'),
        },
      },
      places: {
        chassis: { part: 'chassis', input: { on: { skeleton: 'middle' } }, intent: why('The plate is the floor of the car') },
        mount: { part: 'mount', input: { on: { interface: 'motor_mount' } }, intent: why('The mount stands on its screws') },
      },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A small car put together from ten parts (F-111): the exploded view takes
  // it apart, with the screws and the battery that are bought for it (F-109).
  const box = (id: string, [length_mm, width_mm, high]: [number, number, number], why: string, more: FeatureView[] = []): PartView => {
    const part = plain(id, { id: 'r', rect: { centre_mm: [0, 0], length_mm, width_mm } }, high, why);
    return { ...part, features: [...part.features, ...more] };
  };
  const at = (part: string, x: number, z: number, reason: string) => ({
    part,
    input: { on: { skeleton: 'middle' }, offset_mm: [x, 0, z] },
    intent: why(reason),
  });
  const buggy: MockProject = {
    name: 'buggy',
    made_for,
    asSketched: true,
    parts: [
      box('chassis', [360, 110, 6], 'Plate that carries everything'),
      box('battery_tray', [150, 60, 10], 'Holds the battery low in the car', [
        feature('battery', 'component', { component: 'gens-ace-redline-2s-5000', on: { face: 'body.end' }, at_mm: [0, 0] }, 'Sits in the middle of the car'),
      ]),
      box('motor_mount', [40, 60, 30], 'Holds the motor before the rear axle', [
        feature('screws', 'standard_part', { kind: 'screw', size: 'M3', length_mm: 10, on: { face: 'body.end' }, at: [{ id: 's1', at_mm: [0, 0] }] }, 'Holds the motor'),
      ]),
      box('steering_rack', [30, 100, 12], 'Turns the front wheels'),
      box('engine_cover', [220, 90, 20], 'Covers the battery and the motor'),
      box('nose', [120, 60, 40], 'Carries the front wing'),
      box('front_wing', [60, 220, 8], 'Presses the front wheels down'),
      box('wing_pylon', [16, 40, 70], 'Holds the rear wing up'),
      box('rear_wing', [60, 220, 12], 'Presses the rear wheels down'),
      plain('wheel', { id: 'c', circle: { centre_mm: [0, 0], d_mm: 90 } }, 40, 'One wheel for all four corners'),
    ],
    parameters: racer.parameters,
    layout: {
      skeleton: {
        front_axle: racer.layout!.skeleton.front_axle!,
        rear_axle: racer.layout!.skeleton.rear_axle!,
        middle: { input: { point_mm: [0, 0, { expr: 'ride_height' }] }, intent: why('The middle of the car, at its underside') },
      },
      places: {
        chassis: at('chassis', 0, 0, 'The plate is the floor of the car'),
        battery_tray: at('battery_tray', 10, 6, 'Low, in the middle'),
        motor_mount: at('motor_mount', -100, 6, 'Close to the rear axle'),
        steering_rack: at('steering_rack', 140, 6, 'Between the front wheels'),
        engine_cover: at('engine_cover', -10, 70, 'Over the battery and the motor'),
        nose: at('nose', 240, 0, 'Before the plate'),
        front_wing: at('front_wing', 330, 0, 'Before the nose'),
        wing_pylon: at('wing_pylon', -170, 6, 'Behind the motor'),
        rear_wing: at('rear_wing', -170, 76, 'On the pylon'),
        wheel_fl: wheel('front_axle', 'left'),
        wheel_fr: wheel('front_axle', 'right'),
        wheel_rl: wheel('rear_axle', 'left'),
        wheel_rr: wheel('rear_axle', 'right'),
      },
    },
    history: { undo: [], redo: [] },
    before: {},
  };
  // A whole car of thirty parts, with what is bought for it (F-401, F-407):
  // the project panel lists it without a part's details in the way.
  const spots = (id: string, x: number, y: number) =>
    [[-x, -y], [x, -y], [x, y], [-x, y]].map(([px, py], i) => ({ id: `${id}${i + 1}`, at_mm: [px!, py!] }));
  const carPart = (id: string, at: number, more: FeatureView[] = []): PartView => {
    const centre_mm = [(at % 6) * 90, Math.floor(at / 6) * 70];
    return {
      id,
      name: readable(id),
      made_for,
      lifecycle: MOCK_MODELED,
      weight: null,
      bought: false,
      aliases: {},
      prints: [],
      fits_off: [],
      features: [
        feature('outline', 'sketch', { on: { plane: 'XY' }, entities: [{ id: 'r', rect: { centre_mm, length_mm: 70, width_mm: 50 } }] }, `Outline of the ${readable(id).toLowerCase()}`, 'user'),
        feature('body', 'extrude', { profile: 'outline', distance_mm: 8, operation: 'new' }, 'The part itself'),
        ...more,
        feature('edges', 'fillet', { edges: ['body.side.e1', 'body.side.e3'], radius_mm: 2 }, 'Round the outer edges'),
      ],
    };
  };
  const bolts = (size: string, length_mm: number, style: string | null = null) =>
    feature('screws', 'standard_part', { kind: 'screw', size, length_mm, ...(style && { style }), on: { face: 'body.end' }, at: spots('s', 24, 14) }, 'Screws that hold the part on the chassis');
  const inserts = [
    feature('insert_holes', 'hole', { face: 'body.end', kind: 'heat_insert', size: 'M3', at: spots('i', 24, 14) }, 'Seats for the inserts'),
    feature('inserts', 'standard_part', { kind: 'heat_insert', size: 'M3x5.7', on: { face: 'body.end' }, at: spots('n', 24, 14) }, 'Threads that last when the car is opened often'),
  ];
  const seat = [
    feature('seat', 'hole', { face: 'body.end', kind: 'bearing_seat', size: '608', at: [{ id: 'c', at_mm: [0, 0] }] }, 'The wheel runs on a 608 bearing'),
    feature('bearing', 'standard_part', { kind: 'bearing', size: '608', on: { face: 'body.end' }, at: [{ id: 'b', at_mm: [0, 0] }] }, 'Carries the axle'),
  ];
  const slots = [
    feature('slot_outline', 'sketch', {
      on: { face: 'body.end' },
      entities: [-12, 12].map((y, i) => ({ id: `s${i + 1}`, slot: { centre_mm: [0, y], between_centres_mm: 14, width_mm: 4.5 } })),
    }, 'Where the straps go through'),
    feature('strap_slots', 'extrude', { profile: 'slot_outline', distance_mm: 'through', operation: 'cut' }, 'Straps hold the battery'),
  ];
  const holds = (id: string, component: string, reason: string) => feature(id, 'component', { component, on: { face: 'body.end' }, at_mm: [0, 0] }, reason);
  const fullCar: MockProject = {
    name: 'full-car',
    made_for,
    asSketched: true,
    parts: [
      carPart('chassis_front', 0, inserts),
      carPart('chassis_middle', 1, inserts),
      carPart('chassis_rear', 2, inserts),
      carPart('floor_front', 3, [bolts('M3', 8, 'countersunk')]),
      carPart('floor_rear', 4, [bolts('M3', 8, 'countersunk')]),
      carPart('diffuser', 5, [bolts('M3', 8, 'countersunk')]),
      carPart('nose_cone', 6, [bolts('M3', 10)]),
      carPart('front_wing', 7),
      carPart('front_wing_flap', 8),
      carPart('front_endplate_left', 9),
      carPart('front_endplate_right', 10),
      carPart('side_pod_left', 11, [bolts('M3', 10)]),
      carPart('side_pod_right', 12, [bolts('M3', 10)]),
      carPart('engine_cover', 13),
      carPart('airbox', 14),
      carPart('motor_mount', 15, [
        feature('bore', 'hole', { face: 'body.end', kind: 'plain', diameter_mm: 13, depth_mm: 'through', at: [{ id: 'm', at_mm: [0, 0] }] }, 'The motor boss sits in it'),
        feature('motor_holes', 'hole', { face: 'body.end', kind: 'clearance', size: 'M3', depth_mm: 'through', at: spots('h', 12, 12) }, 'Holes for the motor screws'),
        holds('motor', 'hobbywing-quicrun-3652sl-g2', 'Drives the rear axle'),
      ]),
      carPart('gear_cover', 16),
      carPart('battery_tray', 17, [...slots, holds('battery', 'gens-ace-redline-2s-5000', 'Sits low, in the middle of the car')]),
      carPart('servo_mount', 18, [holds('servo', 'hitec-hs-422', 'Steers the front wheels')]),
      carPart('receiver_box', 19, [holds('receiver', 'flysky-fs-ia6b', 'Away from the motor wires')]),
      carPart('upright_front_left', 20, seat),
      carPart('upright_front_right', 21, seat),
      carPart('upright_rear_left', 22, seat),
      carPart('upright_rear_right', 23, seat),
      carPart('steering_rack', 24),
      carPart('rear_wing', 25),
      carPart('rear_wing_pylon', 26, [bolts('M3', 10)]),
      carPart('rear_endplate_left', 27),
      carPart('rear_endplate_right', 28),
      carPart('halo', 29),
    ],
    parameters: gearbox.parameters.slice(0, 2),
    history: { undo: [], redo: [] },
    before: {},
    printed: ['nose_cone', 'front_wing'],
    checks: { battery_tray: [{ check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['body.side[front]'] }] },
  };
  const overhangs: CheckResult[] = [{ check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: ['body.side.e1'] }];
  const rcF1: MockProject = {
    name: 'rc-f1',
    made_for,
    asSketched: true,
    parts: [
      carPart('chassis_tub', 0),
      carPart('front_axle_carrier', 1, seat),
      carPart('rear_axle_carrier', 2, seat),
      carPart('motor_mount', 3, inserts),
      carPart('gear_cover', 4),
      carPart('battery_strap', 5),
      carPart('servo_tray', 6),
      carPart('steering_rack_mount', 7),
      carPart('receiver_box', 8, inserts),
      carPart('front_wing', 9),
      carPart('engine_cover', 10),
    ],
    parameters: gearbox.parameters.slice(0, 2),
    history: { undo: [], redo: [] },
    before: {},
    printed: ['chassis_tub', 'front_axle_carrier', 'rear_axle_carrier', 'battery_strap', 'receiver_box'],
    outdated: { rear_axle_carrier: 'Set axle_bore = 8.2 mm' },
    confirmed: ['chassis_tub', 'front_axle_carrier', 'battery_strap'],
    prepared: ['gear_cover', 'servo_tray'],
    checks: { front_wing: overhangs, motor_mount: overhangs },
    plan: F1_PLAN,
  };
  // As large as a project gets (NF-07): 200 parts of 25 features each, 5 of them bought parts, with a finding on each part.
  const wholeCar = (): MockProject => {
    const count = 200;
    const more = Array.from({ length: 23 }, (_, i) => {
      const at_mm = [(i % 6) * 11 - 27, Math.floor(i / 6) * 11 - 18];
      return i < 5
        ? feature(`screw_${i}`, 'standard_part', { kind: 'screw', size: 'M3', length_mm: 6 + 2 * i, on: { face: 'body.end' }, at: [{ id: 's', at_mm }] }, 'Holds the part')
        : feature(`hole_${i}`, 'hole', { face: 'body.end', kind: 'plain', diameter_mm: 3.4, depth_mm: 'through', at: [{ id: 'a', at_mm }] }, 'Saves weight');
    });
    const ids = Array.from({ length: count }, (_, i) => `part_${i + 1}`);
    return {
      name: 'whole-car',
      made_for,
      asSketched: true,
      // Six in a row are 540 mm wide, so the rows go on as a long car does.
      parts: ids.map((id, i) => carPart(id, i, more)),
      parameters: ids.flatMap((id) => [
        { name: `${id}_t`, expression: '8 mm', value: '8.00 mm', error: null, used_by: NO_USERS },
        { name: `${id}_l`, expression: '70 mm', value: '70.00 mm', error: null, used_by: NO_USERS },
      ]),
      history: { undo: [], redo: [] },
      before: {},
      checks: Object.fromEntries(ids.map((id) => [id, [{ check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['body.side[front]'] }]])),
    };
  };
  // A project with a life before today (F-213): a print that failed, the
  // changes after it and the print that fits, and a part that was deleted.
  const whole = (part: string) => [{ part, features: [] }];
  const slicer3mf = { kind: 'export', format: null, file: 'exports/Motor mount-1f0c55d2-print.3mf' } as const;
  const life: MockPast = {
    entries: [
      { kind: 'change', at: '2026-12-18T14:02:11Z', by: 'ai_turn', label: 'Assistant: Motor mount for the gearbox', parts: whole('motor_mount') },
      { kind: 'change', at: '2026-12-18T14:20:40Z', by: 'ai_turn', label: 'Assistant: Spur gear with a hub, and a cover', parts: [...whole('spur_gear'), ...whole('cover')] },
      { kind: 'change', at: '2026-12-18T14:41:05Z', label: 'Set hole_n = 6', parameters: ['hole_n'], parts: [{ part: 'spur_gear', features: ['ring'] }] },
      { ...slicer3mf, tool: 'export_slicer_3mf', slicer: null, at: '2026-12-19T09:12:30Z', parts: whole('motor_mount') },
      { kind: 'print', result: 'failed', note: 'The corners lifted from the plate', pieces: null, version: '1f0c55d2', at: '2026-12-19T11:40:02Z', label: 'Mark Motor mount as printed', parts: whole('motor_mount') },
      { kind: 'change', at: '2026-12-19T13:05:47Z', label: 'Set radius of Motor mount · Corners to 5 mm', parts: [{ part: 'motor_mount', features: ['corners'] }], undone: '2026-12-19T13:07:10Z' },
      { kind: 'change', at: '2026-12-19T13:20:18Z', by: 'ai_turn', label: 'Assistant: A wider base so the corners hold', parts: [{ part: 'motor_mount', features: ['base', 'corners'] }] },
      { ...slicer3mf, tool: 'open_in_slicer', file: 'exports/Motor mount-9ab4e017-print.3mf', slicer: 'Bambu Studio', at: '2026-12-19T13:31:55Z', parts: whole('motor_mount') },
      { kind: 'print', result: 'ok', note: 'Sits flat, the motor fits', pieces: null, version: '9ab4e017', at: '2026-12-19T16:10:20Z', label: 'Mark Motor mount as printed', parts: whole('motor_mount') },
      { kind: 'change', at: '2026-12-21T10:02:33Z', label: 'Delete Cover', parts: whole('cover') },
      { kind: 'change', at: '2026-12-21T10:15:00Z', label: 'Set wall_t = 2 mm', parameters: ['wall_t'], lost: true },
    ],
  };
  return {
    '/projects/gearbox': gearbox,
    '/projects/reprint': { ...gearbox, name: 'reprint', history: { undo: [], redo: [] }, past: life },
    // Ten thousand entries and more, as after years of work (NF-05).
    '/projects/long-life': { ...gearbox, name: 'long-life', history: { undo: [], redo: [] }, past: { ...life, times: 910 } },
    '/projects/full-car': fullCar,
    '/projects/floor': floor,
    '/projects/car': car,
    '/projects/racer': racer,
    // Three parts of it, and the plan for the rest (F-901); the wheel is not in it.
    '/projects/shared': shared,
    '/projects/planned-car': { ...racer, name: 'planned-car', parts: racer.parts.slice(0, 3), layout: undefined, plan: CAR_PLAN },
    // A car half done: parts at every step of their lifecycle, and the plan for the rest (F-901).
    '/projects/rc-f1': rcF1,
    // Made only when a test opens it.
    get '/projects/whole-car'() {
      return wholeCar();
    },
    // The user decided some things for all of it, and one came from somebody else (F-212, NF-12).
    '/projects/decided': { ...racer, name: 'decided', parts: racer.parts.slice(0, 3), layout: undefined, decisions: DECIDED, unconfirmed: [2] },
    // A car's side view to design along, and a motor beside its mount (F-700, F-704).
    '/projects/traced': tracedCar(gearbox),
    // The same without the files Git left out, as on another computer (F-709).
    '/projects/cloned': { ...tracedCar(gearbox), name: 'cloned', lacks: [MOCK_FILES.motor.file, MOCK_FILES.sideView.file] },
    '/projects/buggy': buggy,
    '/projects/steered': steered,
    '/projects/wishbones': wishbones,
    '/projects/damped': damped,
    '/projects/hinges': hinges,
    '/projects/axle': axle,
    '/projects/box': screwedLid,
    '/projects/enclosure': enclosure,
    '/projects/crashed': {
      ...gearbox,
      name: 'crashed',
      history: { undo: [], redo: [] },
      recovery: { edits: ['Set base_t', 'Set plate_h'], damaged: false, can_discard: true },
    },
    // A part that did not rebuild when the project opened (F-104, F-214).
    '/projects/broken': {
      ...gearbox,
      name: 'broken',
      parts: gearbox.parts.map((part) => ({
        ...part,
        features: part.features.map((f) =>
          f.id === 'corners' ? { ...f, inputs: { ...f.inputs, radius_mm: 30 } } : f,
        ),
      })),
    },
    // intent.jsonl lost the record of why corners exists (F-207).
    '/projects/lost-reason': {
      ...gearbox,
      name: 'lost-reason',
      parts: gearbox.parts.map((part) => ({
        ...part,
        features: part.features.map((f) => (f.id === 'corners' ? { ...f, intent: null } : f)),
      })),
    },
    // targets.lock was edited by hand, and the target does not read (F-800).
    '/projects/lost-target': {
      ...gearbox,
      name: 'lost-target',
      made_for: LOST_TARGET,
      parts: gearbox.parts.map((part) => ({ ...part, made_for: LOST_TARGET })),
    },
    // A project from before targets has none (F-800).
    '/projects/no-target': {
      ...gearbox,
      name: 'no-target',
      made_for: null,
      parts: gearbox.parts.map((part) => ({ ...part, made_for: null })),
    },
    // Parts at several steps of their lifecycle (F-900): one with a check
    // finding, one printed, one with no body yet.
    '/projects/workshop': {
      ...gearbox,
      name: 'workshop',
      history: { undo: [], redo: [] },
      parts: [
        ...gearbox.parts,
        {
          id: 'cover',
          name: 'Cover',
          made_for,
          lifecycle: MOCK_MODELED,
          weight: null,
          bought: false,
          aliases: {},
          prints: [],
          fits_off: [],
          features: [
            feature('cover_outline', 'sketch', {
              on: { plane: 'XY' },
              entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 50, width_mm: 30 } }],
            }, 'Outline of the gear cover, still to be extruded', 'user'),
          ],
        },
      ],
      printed: ['spur_gear'],
      checks: {
        motor_mount: [
          { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] },
        ],
      },
    },
    // A part that does not rebuild, as a project can open from disk (F-900).
    '/projects/stuck': {
      ...gearbox,
      name: 'stuck',
      history: { undo: [], redo: [] },
      parts: [
        ...gearbox.parts,
        {
          id: 'clip',
          name: 'Clip',
          made_for,
          lifecycle: MOCK_MODELED,
          weight: null,
          bought: false,
          aliases: {},
          prints: [],
          fits_off: [],
          features: [
            feature('clip_outline', 'sketch', {
              on: { plane: 'XY' },
              entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 12, width_mm: 6 } }],
            }, 'Outline of the cable clip', 'user'),
            feature(
              'clip_body',
              'extrude',
              { profile: 'clip_outline', distance_mm: { expr: 'wall_t' }, operation: 'new' },
              'As thick as the walls, whose parameter does not evaluate',
            ),
          ],
        },
      ],
    },
    // The motor mount was laid on a face that a later edit took away (F-506).
    '/projects/turned': {
      ...gearbox,
      name: 'turned',
      history: { undo: [], redo: [] },
      laid: { motor_mount: { face: 'rib.end' } },
    },
    '/projects/cut-off': {
      ...gearbox,
      name: 'cut-off',
      history: { undo: [], redo: [] },
      recovery: { edits: ['Set base_t'], damaged: true, can_discard: false },
    },
  };
}

/** `project` at 1:7 with a car's side view as a blueprint, and a motor somebody else drew on its first part. */
function tracedCar(project: MockProject): MockProject {
  const [mount, ...others] = project.parts;
  const motor = feature('motor', 'import', { file: MOCK_FILES.motor.file, on: { face: 'base.end' }, origin: 'base', at_mm: [0, 12] }, 'The motor this mount holds', 'user');
  return {
    ...project,
    name: 'traced',
    history: { undo: [], redo: [] },
    parts: [{ ...mount!, features: [...mount!.features, motor] }, ...others],
    brought: BROUGHT,
  };
}

/** When the mock's features were written, as the core stamps intent records. */
const WRITTEN_AT = '2026-12-18T09:00:00Z';

/** A feature with its intent record: every feature keeps one (F-207). */
function feature(
  id: string,
  kind: string,
  inputs: Record<string, InputValue>,
  why: string,
  author: IntentView['author'] = 'ai',
): FeatureView {
  const intent = { text: why, author, at: WRITTEN_AT };
  return { id, name: readable(id), kind, suppressed: false, inputs: { id, ...inputs }, settable: true, sizes: [], gist: null, worked: [], intent };
}

/** The settings the mock's `export_slicer_3mf` suggests: Bambu Studio's for a 0.4 mm nozzle (F-509). */
export const MOCK_SLICER_SETTINGS = {
  layer_height_mm: 0.2,
  line_width_mm: 0.42,
  wall_count: 2,
  top_layer_count: 5,
  bottom_layer_count: 3,
  sparse_infill_pct: 15,
};

/** The limits of an AI turn until the user sets others, as in the core (F-209). */
export const DEFAULT_LIMITS: Limits = { tool_calls: 50, minutes: 15, tokens: 1_000_000, cost_usd: 2 };

/** Each limit's range, as the core checks it (F-209). */
const LIMIT_RANGES: Record<keyof Limits, [number, number]> = {
  tool_calls: [1, 1000],
  minutes: [1, 240],
  tokens: [1000, 100_000_000],
  cost_usd: [0.01, 1000],
};

/** Why `limits` cannot be set, or `null` when each lies in its range. */
function limitsInvalid(limits: Limits): string | null {
  for (const [name, [min, max]] of Object.entries(LIMIT_RANGES) as [keyof Limits, [number, number]][]) {
    const value = limits[name];
    const whole = name !== 'cost_usd';
    if (!Number.isFinite(value) || value < min || value > max || (whole && !Number.isInteger(value))) {
      return `${name}: from ${min} to ${max}`;
    }
  }
  return null;
}

/** A conversation with nothing in it yet. */
export function emptyChat(model: string | null, abilities: ChatAbilities = mockAbilities(null)): Slices['chat'] {
  return {
    model,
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
    limits: { ...DEFAULT_LIMITS },
    looks: true,
    priced: false,
    spent: { tokens: 0, cost_usd: null },
    session: noCost(),
    nearing: [],
    abilities,
  };
}

/** The providers that take an API key, as the core lists them (F-300, F-306). */
const KEY_PROVIDERS = ['anthropic', 'openai_compatible'];

function emptySlices(): Slices {
  return {
    project: null,
    parts: [],
    parameters: [],
    bought: [],
    skeleton: [],
    interfaces: [],
    places: [],
    joints: [],
    steering: [],
    layout: null,
    collisions: NO_COLLISIONS,
    assembly_order: NO_ORDER,
    vehicle: { measures: [], left_out: [] },
    balance: noBalance(),
    on_the_way: NO_WAYS,
    plates: [],
    build_plates: { plates: [], parts: [], to_arrange: [] },
    analysis: noAnalysis(),
    shopping: noShopping(),
    plan: NO_PLAN,
    decisions: [],
    imports: { one_to: 1, followed: false, files: [], blueprints: [], traces: [] },
    history: { undo: [], redo: [], stamp: 0, reading: false },
    versions: { variants: [], versions: [], comparing: null },
    recovery: null,
    meshes: [],
    selection: [],
    chat: emptyChat(null),
    chats: { items: [], current: null, save_error: null, foreign: false },
    privacy: { local_only: false, connections: [], dropped: 0, settings_error: null },
    clients: new MockClients().view(false, null),
    keys: { providers: KEY_PROVIDERS.map((provider) => ({ provider, saved: false })), error: null },
    models: defaultModels(),
    preview: null,
    fixes: null,
    optimize: null,
    fits: mockFits(new MockPrinters().view().printers, new Map()),
    costs: new MockCosts().view(defaultModels(), null, null),
    benchmark: { offers: [], running: null, runs: [], error: null },
    // As in the core: the built-in materials, until the library opens.
    materials: { ...new MockMaterials().view(), editable: false },
    components: { ...new MockComponents().view(), editable: false },
    component_files: new MockComponentFiles().view(),
    printers: { ...new MockPrinters().view(), editable: false },
    targets: { printers: [], materials: [] },
    checks: [],
    rebuild: null,
    target_change: null,
    // A browser starts as an app in use does: the guide is closed until a
    // test or the user opens it (see `firstStart`).
    first_run: { open: false, printer_picked: false, printable_s: null },
    slicer: new MockSlicer().view(),
    slicing: { on: true, currency: 'EUR', prices: {}, parts: [], plates: [], test_piece: null },
    print: null,
    splitting: { mode: 'ask', offer: null },
    last_run: null,
    recent: { items: [], error: null },
    panel: { closed: [], sizes: {} },
  };
}

/** The Claude models the core's menu offers (F-300, F-313). */
export const CLAUDE_MODELS = [
  { id: 'claude-sonnet-5-5', label: 'Sonnet 5.5', retained: false },
  { id: 'claude-sonnet-5-6', label: 'Sonnet 5.6', retained: false },
  { id: 'claude-opus-5-6', label: 'Opus 5.6', retained: true },
  { id: 'claude-haiku-5-5', label: 'Haiku 5.5', retained: false },
  { id: 'claude-fable-5-2', label: 'Fable 5.2', retained: true },
  { id: 'claude-opus-5-5', label: 'Opus 5.5', retained: false },
];

/** The models slice of a first start, as the core's settings have it (F-300, F-313). */
export function defaultModels(): ModelsView {
  return {
    provider: null,
    anthropic: {
      model: 'claude-sonnet-5-5',
      capabilities: mockCapabilities('anthropic', 'claude-sonnet-5-5', {}, undefined),
    },
    claude_code: {
      model: 'claude-sonnet-5-5',
      capabilities: mockCapabilities('claude_code', 'claude-sonnet-5-5', {}, undefined),
      looked: true,
      found: true,
      version: null,
      signed_in: null,
      error: null,
    },
    openai_compatible: { base_url: 'http://localhost:11434/v1', model: '', capabilities: null, local: true, found: [] },
    claude_models: structuredClone(CLAUDE_MODELS),
    error: null,
  };
}

/** Whether `baseUrl` names this computer, as the core's guard tells (F-304). */
function onThisComputer(baseUrl: string): boolean {
  try {
    const host = new URL(baseUrl).hostname;
    return host === 'localhost' || host === '[::1]' || host.startsWith('127.');
  } catch {
    return false;
  }
}

/** The models the mocked local server offers, until a test changes them. */
export const MOCK_LOCAL_MODELS = ['llama3.2:3b', 'qwen3-vl:8b'];

/** A model's name as the core takes it: 1 to 256 characters, no spaces or control characters. */
function checkedModel(model: string): string | Failure {
  const name = model.trim();
  if (name === '') return { code: 'model_invalid', detail: 'name the model' };
  if ([...name].length > 256) return { code: 'model_invalid', detail: "a model's name has 256 characters at most" };
  if (/[\s\p{Cc}]/u.test(name)) {
    return { code: 'model_invalid', detail: "a model's name has no spaces or control characters" };
  }
  if (name.startsWith('-')) return { code: 'model_invalid', detail: "a model's name does not start with a dash" };
  return name;
}

/** An OpenAI-compatible server's address as the core takes it, without a trailing slash. */
function checkedBaseUrl(baseUrl: string): string | Failure {
  const trimmed = baseUrl.trim().replace(/\/+$/, '');
  let url: URL | null = null;
  try {
    url = new URL(trimmed);
  } catch {
    url = null;
  }
  if (!url || !['http:', 'https:'].includes(url.protocol) || url.hostname === '' || url.username || url.password) {
    return { code: 'model_invalid', detail: `${trimmed} is not an http or https address with a host` };
  }
  if (/[?#]/.test(trimmed)) {
    return {
      code: 'model_invalid',
      detail: `${trimmed} has a query or a fragment; give the address up to its version, such as /v1`,
    };
  }
  return trimmed;
}

function fail(code: string, detail: string): Promise<never> {
  return Promise.reject({ code, detail } satisfies Failure);
}

/**
 * Answers the core's commands without a core, for UI tests and for running
 * the UI in a plain browser (docs/architecture.md, "Tests"). It keeps one
 * project open at a time and sends patches like the core does. A patch
 * arrives after the answer of the command that caused it: Tauri does not
 * promise the order, and this is the harder one for the UI.
 */
export function createMockCore(
  info: AppInfo = MOCK_APP_INFO,
  now: () => number = () => 0,
  projects: Record<string, MockProject> = mockProjects(),
  connected: string | null = null,
): MockCore {
  const calls: MockCall[] = [];
  const handlers = new Set<(patch: Patch) => void>();
  const delays = new Map<CommandName, number>();
  const holds = new Map<CommandName, Promise<void>>();
  /** Why read tools fail now, or `null`. */
  let readFailure: Failure | null = null;
  let formRefusal: ReadyRefusal | null = null;
  let startMs: number | null = null;
  let picked: string | null = null;
  let dropping = 0;

  let revision = 0;
  let shown = emptySlices();
  let state = emptySlices();
  let folder: string | null = null;
  let modelRevision = 0;
  // Each open of a project starts from its files.
  let open: MockProject | null = null;
  /** The open project's checks and prints, as the lifecycle reads them (F-900). */
  let lifecycleFacts = noLifecycleFacts();
  /**
   * The model before each undo step and after each redo step, beside
   * `history`. A step from the project's files has none: undo and redo swap
   * its parameter with `before`.
   */
  let steps: { undo: (Model | null)[]; redo: (Model | null)[] } = { undo: [], redo: [] };
  /** The `steps` that the last undo or redo went through: an edit makes new ones. */
  let replayed: typeof steps | null = null;
  /** Every mesh file made so far, by handle, as the project's cache keeps them. */
  const meshFiles = new Map<string, ArrayBuffer>();
  /** Each part's box, as the meshes show it, for `measure`. */
  const boxes = new Map<string, MockBox>();
  const pieceHandlers = new Set<(piece: Piece) => void>();
  let model: string | null = connected;
  /** The first-run guide belongs to the app, and so does how long the first part takes in a test. */
  let firstRun: Slices['first_run'] = emptySlices().first_run;
  let firstTook: number | null = null;
  /** The programs from outside, and the one that works in the conversation (F-310). */
  const clients = new MockClients();
  let guest: string | null = null;
  /** The program that works in the conversation or waits for the user there. */
  const atWork = () => (state.chat.turn !== null || state.chat.waiting !== null ? guest : null);
  /** Local-only mode and the log belong to the app, not to a project. */
  let privacy: Slices['privacy'] = { local_only: false, connections: [], dropped: 0, settings_error: null };
  /**
   * The keys slice. Like the core, the mock keeps whether a provider has a
   * key, never the key (F-306).
   */
  let keys: Slices['keys'] = {
    providers: KEY_PROVIDERS.map((provider) => ({ provider, saved: false })),
    error: null,
  };
  let keychainFailure: Failure | null = null;
  /** The materials and the library that keeps the user's (F-502). Like the keys, they belong to the app. */
  const materials = new MockMaterials();
  /** The components; the same library keeps the user's (F-400). */
  const components = new MockComponents();
  /** The maker's files of the component that is being added (F-403). */
  const componentFiles = new MockComponentFiles();
  /** The printers, the slicers they come from, and the default one (F-500). They belong to the app too. */
  const printers = new MockPrinters();
  /** The slicers of this mocked computer and the user's pick (F-509). They belong to the app too. */
  const slicer = new MockSlicer();
  const ownLayouts = new MockOwnLayouts();
  /** What a slicer says of the parts, and what filament costs (F-510). */
  const slicing = new MockSlicing();
  const splitting = new MockSplitting();
  /** What the form of a test piece shows (F-513). */
  let trying: TestPieceChoice | null = null;
  /** What the print dialog is open for (F-807). */
  let printing: PrintOf | null = null;
  /** The problem report, and how the last run of the app ended (F-121). */
  const problems = new MockProblems();
  const recent = new MockRecent();
  /**
   * A printer's usable volume, for the fit check (F-802). The core reads
   * the values `targets.lock` pins; the mock reads the library's, so a part
   * made for a printer the library no longer has gets no fit result here.
   */
  const usableOf = (id: string) => printers.view().printers.find((p) => p.id === id)?.profile?.usable;
  /** The ledger, the prices and the budgets (F-305). The library keeps the ledger. */
  const costs = new MockCosts();
  const benchmark = new MockBenchmark();
  /** The models slice. Like the core's settings, it belongs to the app, not to a project. */
  let models: ModelsView = defaultModels();
  /** The Claude Code on this mocked computer, and whether it is signed in. */
  let claudeCode: { found: boolean; signedIn: boolean | null } = { found: true, signedIn: true };
  let localModels: string[] | null = [...MOCK_LOCAL_MODELS];
  /** What detection finds, by `provider model` (F-302). */
  const detections = new Map<string, MockDetection | Failure>();
  /** What detection answered this session, by the model's key. */
  const detected = new Map<string, MockDetection | Failure>();
  /** The calibrated fit tables, by `printer material`; they belong to the app (F-501). */
  const calibrated = new Map<string, FitTableView>();
  /** The calibrated fit table each target of the open project pins (AD-13); undo brings back the pins before. */
  let pins: Pins = {};
  /** What the user reported on the open project's prints, and the features' own corrections (F-904); undo brings back what it was. */
  let feedback = noFeedback();
  /** How each part of the open project was laid on the plate (F-506); undo brings back how it lay. */
  let laid: Record<string, Laid> = {};
  /** Whose mirror image a part is (F-101); undo brings back which. */
  let links: MockLinks = {};
  /** The warnings the user accepted on each part of the open project (F-900); undo brings back which. */
  let accepted: Record<string, MockAccepted[]> = {};
  /** The parts of it the user prints with supports (F-900); undo brings back which. */
  let supported: string[] = [];
  /** The components the open project holds (F-402); undo brings back which. */
  let kept: KeptComponents = {};
  /** The open project's plan (F-901); undo brings back what it was. */
  let plan: Plan = whole(null);
  /** What the open project remembers (F-212); undo brings back what it was. */
  let decided: MockDecision[] = [];
  /** The files the open project brought in, its blueprints and its scale (F-700, F-103); undo brings back what they were. */
  let brought: Brought = NOTHING_BROUGHT;
  /** Those of the files its folder lacks (F-709). */
  let lacking: ReadonlySet<string> = new Set();
  /** What the next pick of a file to import answers (F-700). */
  let importing = null as PickedFile | null | Failure;
  /** What the next pick of a photo of a failed print answers (F-907). */
  let photo = null as TakenPhoto | null | Failure;
  /** Which decisions are the user's: the app's library knows, whatever project is open (NF-12). */
  const own = new MockOwn();
  /** What the user noted about prices (F-409). */
  let prices = NO_PRICES;
  /** What lies on which build plate (F-511). */
  let plates: MockBuildPlate[] = [];
  /** What each reply proposed for the project plan, by its id. */
  const proposed = new Map<number, unknown>();
  /** What a hand edit reads beside the model. */
  function editContext(): EditContext {
    const defaults = mockFits(printers.view().printers, new Map()).tables;
    const library = fitLibrary();
    const defaultOf = (target: TargetView) =>
      defaults.find((t) => t.printer === target.printer.id && t.material === fitKey(target, library));
    return { targets: state.targets, library, defaultOf, checks: state.checks, meshes: state.meshes, boxes, components: components.view().components, toBuy: state.shopping.bought.map((row) => row.key), laying: layingNow(), lacking, misfits };
  }
  /** How the committed model's parts lie on a plate of their own (F-511). */
  function layingNow(): Laying {
    const supports = (part: string) => (supportFor(state.checks.find((c) => c.part === part)) ?? []).length > 0;
    return { parts: state.parts, alone: state.plates, boxes, supports };
  }
  function fitLibrary(): Library {
    return { calibrated, materials: materials.view().materials };
  }
  /** What the next coupon save answers. */
  let couponAnswer: SavedCoupon | null | Failure = { bytes: 93482 };
  /** Why the library is closed, which the calibrations share; `null` while it is open. */
  let calibrationLibrary: string | null = null;
  /** What a test made each part's checks find (F-504). */
  const found = new Map<string, Found>();
  /** The bodies a test draws parts with, by part. */
  const drawnAs = new Map<string, BodyMesh[]>();
  /** The thinnest wall a test gave each part, in mm. */
  const walls = new Map<string, number>();
  /** What a test made of the ways a part can lie, by part and face (F-506). */
  const wayChanges = new Map<string, Record<string, WayChange>>();
  /** The model of the last patch, with its checks: a change of target is found against it (F-805). */
  let shownModel: ShownModel | null = null;
  /** Each version of a part the kernel has built for this project, and whether the kernel runs at all. */
  const rebuilt = new Set<string>();
  let kernelRuns = false;
  /** The part versions a test made the geometry worker crash on, and why. */
  const crashes = new Map<string, { version: string; error: string }>();
  /** The parts built so far while they build one by one; `null` when all are at once. */
  let builtParts: Set<string> | null = null;
  /** How many pairs of placed parts still wait to be compared (F-112). */
  let comparing = 0;
  let unreachable: Unreachable[] = [];
  /** What a test says the vehicle measures (F-411). */
  let measured: MockMeasured = {};
  /** What a test says of the balance, such as a part that waits (F-406). */
  let balanceSaid: Partial<BalanceView> = {};
  /** Whether the batteries come out, where a test says so; else each does, upwards (F-406). */
  let batteriesOut: AssemblyOrderView['batteries'] | null = null;
  let onTheWay: Partial<OnTheWayView> = {};
  /** What a test says of the room components have (F-404, F-407). */
  let roomless: Pick<CollisionsView, 'findings' | 'no_room'> = { findings: [], no_room: [] };
  /** What a test says no longer fits after a swap, and the last edit while it was one (F-405). */
  let misfits: ToolWarning[] = [];
  let swapped: { part: string; is: string; revision: number } | null = null;
  let planTried: PlanTried = { collisions: [], no_room: [], not_compared: [] };
  /** The calibration of `report`, as the rules engine gives it, or the refusal. */
  function calibrate(printer: string, material: string, report: CouponReport): FitTableView | Failure {
    return mockCalibrate(printers.view().printers, printer, material, report, calibrated.get(`${printer} ${material}`));
  }
  /** What the user set by hand, by adapter and model, as the settings keep it. */
  const setByHand: Record<ModelProvider, Record<string, CapabilityValues>> = {
    anthropic: {},
    claude_code: {},
    openai_compatible: {},
  };
  /** The model `provider`'s adapter reaches, as detection keeps its answer. */
  function modelKey(provider: ModelProvider): string {
    const name = models[provider].model;
    return provider === 'openai_compatible' ? `${provider} ${models.openai_compatible.base_url} ${name}` : `${provider} ${name}`;
  }
  /** Detects what `provider`'s model can do, unless detection answered for it and not `again`. */
  function detect(provider: ModelProvider, again: boolean): void {
    const name = models[provider].model;
    const answer = detected.get(modelKey(provider));
    if (name === '' || (answer && !('code' in answer) && !again)) return;
    detected.set(modelKey(provider), detections.get(`${provider} ${name}`) ?? { found: {}, source: null });
  }
  /** The models slice's capabilities, as the core computes them. */
  function withCapabilities(view: ModelsView): ModelsView {
    const of = (provider: ModelProvider) =>
      mockCapabilities(
        provider,
        view[provider].model,
        setByHand[provider][view[provider].model] ?? {},
        detected.get(modelKey(provider)),
      );
    return {
      ...view,
      anthropic: { ...view.anthropic, capabilities: of('anthropic') },
      claude_code: { ...view.claude_code, capabilities: of('claude_code') },
      openai_compatible: { ...view.openai_compatible, capabilities: of('openai_compatible') },
    };
  }
  /** What the model in use can do, for the chat panel. */
  function abilitiesNow(): ChatAbilities {
    const provider = models.provider;
    return mockAbilities(provider ? withCapabilities(models)[provider].capabilities : null);
  }
  /** Connects what `models` pick, as the core's `connect` does. */
  function connectPicked(): void {
    const picked = models.provider;
    if (picked === 'claude_code' && !models.claude_code.found) {
      model = null;
      models = {
        ...models,
        error: {
          code: 'model_setup',
          detail:
            'Claude Code is not on this computer. Install it from claude.com/code, sign in with your Claude account, then check again',
        },
      };
      return;
    }
    if (picked) model = models[picked].model;
    models = { ...models, error: null };
  }
  let settingsFailure: Failure | null = null;
  /**
   * Answers a change of the app's settings as the core does once it took
   * effect: applied, or the failure that kept the file from saving it.
   */
  /** Ends the work of the programs from outside, as the user's Stop does, and their connections (NF-15). */
  function cutOffPrograms(): void {
    clients.end();
    if (guest === null) return;
    const live = state.chat.turn !== null || state.chat.waiting === 'confirmation';
    if (live) void answers.chat_stop({});
    guest = null;
  }

  function savedSettings(): Promise<Applied> {
    privacy = { ...privacy, settings_error: settingsFailure?.detail ?? null };
    if (!settingsFailure) return applied();
    publish();
    return Promise.reject(structuredClone(settingsFailure));
  }
  /** Answers a keychain call for `provider`: whether a key is now saved. */
  function keychain(provider: string, saved: boolean): Promise<Applied> {
    if (!KEY_PROVIDERS.includes(provider)) {
      return fail('key_invalid', `"${provider}" is not a provider that takes a key`);
    }
    if (keychainFailure) {
      keys = { ...keys, error: keychainFailure };
      publish();
      return Promise.reject(structuredClone(keychainFailure));
    }
    keys = {
      providers: keys.providers.map((k) => (k.provider === provider ? { provider, saved } : k)),
      error: null,
    };
    return applied();
  }
  const scripts: MockReply[] = [];
  let nextImage: MockImage | null = null;
  /** Ids of messages and images; a new conversation goes on counting. */
  let chatIds = 1;
  /** The conversations in each project's folder (D-11). */
  const chats = new MockChats();
  const timeline = new MockHistory();
  /** Why the user stays in the conversation, if so: it runs, or something of it waits for them. */
  function chatBusy(): Failure | null {
    if (state.recovery) return { code: 'recovery_waiting', detail: 'decide about the recovered edits first' };
    if (!state.project) return { code: 'no_project', detail: 'no project is open' };
    if (state.chat.turn !== null) return { code: 'turn_running', detail: 'the assistant is still answering' };
    if (state.chat.waiting === 'review' || state.chat.waiting === 'run') return { code: 'review_waiting', detail: "accept or reject the assistant's change first" };
    if (state.chat.waiting === 'confirmation') return { code: 'confirmation_waiting', detail: 'allow or decline the call that waits first' };
    return null;
  }
  /** Shows the conversation `id`; the images of the next message go along. Answers why not. */
  function showChat(id: string): Failure | null {
    const draft = state.chat.draft;
    const kept = keptRuns.get(id);
    const fits = kept?.base === designKey(modelNow());
    const read = chats.open(
      id,
      kept &&
        ((run) => {
          if (!fits) return { ...run, state: 'outdated', can_go_on: false };
          const stages = run.stages.map((s, n): RunStage => (s.state !== 'working' ? s : kept.run.edits.has(n) ? { ...s, state: 'paused', failure: 'stopped', can_keep: true } : { ...s, state: 'waiting' }));
          return waits({ ...run, stages }, kept.run, run.state === 'working' ? 'closed' : run.pause, kept.run.ends);
        }),
    );
    if ('error' in read) {
      return read.error === null
        ? { code: 'no_chat', detail: `there is no conversation "${id}"` }
        : { code: 'chat_unreadable', detail: read.error };
    }
    state.chat = { ...read, draft };
    if (kept && fits) {
      running = kept.run;
      staged = kept.run.before;
      keptRuns.delete(id);
    }
    costs.newSession(read.session);
    return null;
  }
  /** The runs that had not ended when their project closed, by their conversations, and the model they were built on (F-215). */
  const keptRuns = new Map<string, { run: NonNullable<typeof running>; base: string }>();
  /** The project closes: what the stages of its run built is kept until it opens again. */
  function keepRun(): void {
    const id = chats.shown();
    // The stage under way starts anew.
    if (running && id !== null) keptRuns.set(id, { run: { ...running, at: null, before: (running.at === null ? staged : running.before) ?? modelNow() }, base: designKey(modelNow()) });
    running = null;
  }
  /** The model a build changes, while its workspace is open (F-204): what Accept commits. */
  let staged: Model | null = null;
  /** The kept versions of the open project, and its variants, which undo takes along (F-114). */
  const versions = new MockVersions<Model>({ key: designKey, onto: withDesign, also: alsoDiffers });
  let variants: MockVariants = NO_VARIANTS;
  /** The plan whose build went back for a warning alone, while the build is as that found it. */
  let warnedOf: number | null = null;
  /** The skeleton and the places of the open project (F-111, F-117). */
  let layout: MockLayout = NO_LAYOUT;
  let start: MockStart | null = null;
  let asSketched = false;
  /**
   * The last failure, or the finding to fix, and the fixes found for it
   * (F-214, F-505). Like the core, the mock finds them one after the other,
   * after the refusal is out, and previews the first one for a finding. A
   * fix under preview is the staged model.
   */
  let failed: {
    error: ToolError | null;
    finding: FixesView['finding'];
    /** The print that went wrong (F-907). */
    print: FixesView['print'];
    change: string | null;
    revision: number;
    /** Every fix the search finds; `shown` of them are out. */
    found: MockFix[];
    shown: number;
    searching: boolean;
    previewing: number | null;
    timers: ReturnType<typeof setTimeout>[];
  } | null = null;
  /** The limits of the next turn (F-209). */
  let limits: Limits = { ...DEFAULT_LIMITS };
  /** Whether the assistant looks at pictures of what it built (F-206). */
  let looks = true;
  /** How the user wants plans built (F-215). */
  let workMode: WorkMode = 'auto';
  /** The run that works or waits: its plan, the stage at work, what each stage did, and the staged model before that. */
  let running: (MockRunOf & { at: number | null; ends: Map<number, MockStageEnd>; edits: Map<number, ChatCall[]>; before: Model }) | null = null;
  const canRun = () => abilitiesNow().tools && guest === null;
  /** The pictures of a build that a test set, or why there are none. */
  let drawn: BuildPictures | Failure | null = null;
  /** Why the slicer's 3MF does not fit the plate, as the core says it; `null` when it fits (F-802). */
  let misfitReason: string | null = null;
  let slicerMoves: [number, number] | null = null;
  /** Why the search for the fixes of a finding breaks off; `null` when it ends by itself. */
  let brokenOff: string | null = null;
  /** The best way to print a part, while the user looks at it (F-505, F-506). As a fix's, its preview is the staged model. */
  let optimizing: MockOptimization<Model> | null = null;
  let optimizeTimer: ReturnType<typeof setTimeout> | undefined;
  /** What an optimization leaves alone, and why it breaks off; `null` when it ends by itself. */
  let leftAlone: LeftAlone[] = [];
  let optimizeBroken: { reason: string; ways: number } | null = null;
  /** The turn that waits for the user's click on one of its calls (F-209). */
  let waitingCall: { turn: number; said: string; script: MockReply; calls: ChatCall[]; at: number } | null = null;
  /** The reply under way. */
  let replying: {
    turn: number;
    said: string;
    script: MockReply;
    timers: ReturnType<typeof setTimeout>[];
  } | null = null;

  /** Looks for the fixes of `error`, in place of the ones before. */
  function searchFixes(error: ToolError, change: string | null, refused: MockRefused | null): void {
    offer({ error, finding: null, print: null, change }, mockFixes(error, modelNow(), refused));
  }

  /** Shows `found`, the fixes for a failure, a finding or a failed print, one after the other. */
  function offer(what: Pick<NonNullable<typeof failed>, 'error' | 'finding' | 'print' | 'change'>, found: MockFix[]): void {
    dropFixes();
    const search: NonNullable<typeof failed> = {
      ...what,
      revision: modelRevision,
      found,
      shown: 0,
      searching: true,
      previewing: null,
      timers: [],
    };
    failed = search;
    for (let n = 1; n <= found.length + 1; n += 1) {
      search.timers.push(
        setTimeout(() => {
          if (n <= found.length) search.shown = n;
          else search.searching = false;
          // F-505: a finding's first fix shows by itself.
          if (n === 1 && found[0] && search.finding && !staged) {
            staged = found[0].model;
            search.previewing = 0;
          }
          publish();
        }, PIECE_MS * n),
      );
    }
  }

  /** Tries the ways to print a part one after the other, and previews the best. */
  function optimizeNext(): void {
    optimizeTimer = setTimeout(() => {
      if (!optimizing) return;
      optimizing.step(optimizeBroken);
      if (optimizing.searching) optimizeNext();
      else showOptimized();
      publish();
    }, PIECE_MS);
  }

  /** Stages what is picked of the optimization, in place of what was. */
  function showOptimized(): void {
    staged = optimizing?.made() ?? null;
    if (optimizing) optimizing.previewing = staged !== null;
  }

  /** Is done with the failure or the optimization, and with what is under preview. */
  function dropFixes(): void {
    clearTimeout(optimizeTimer);
    if (optimizing?.previewing) staged = null;
    optimizing = null;
    for (const timer of failed?.timers ?? []) clearTimeout(timer);
    if (failed && failed.previewing !== null) staged = null;
    failed = null;
  }

  /** Stops the reply under way without ending it. */
  function dropReply(): void {
    for (const timer of replying?.timers ?? []) clearTimeout(timer);
    replying = null;
    waitingCall = null;
  }

  /** A reply that streams. */
  function streaming(id: number): ChatMessage {
    return {
      id,
      role: 'assistant',
      text: '',
      images: [],
      selection: [],
      state: 'streaming',
      error: null,
      calls: [],
      answers: [],
      approval: null,
      verdict: null,
      limit: null,
      thought: false,
      looked: [],
      taken_back: false,
      retry: null,
      model: guest ?? model,
      by: null,
      stage: null,
      asks_stages: false,
      facts: null,
      goes_on: null,
    };
  }

  /** What Verify measures when a script names nothing: see {@link MockReply.verdict}. */
  function defaultVerdict(plan: PlanInput): Verdict {
    return {
      checks: [
        ...plan.assertions.map((a): PlanCheck =>
          a.kind === 'checks_pass'
            ? { id: a.id, status: 'unchecked', measured_mm: null, detail: 'the print checks (F-504) do not run in this version' }
            : { id: a.id, status: 'passed', measured_mm: a.min_mm ?? null, detail: null },
        ),
        // F-404, F-407: each space and each component where the plan has it.
        ...(plan.spaces ?? []).map((s): PlanCheck => ({ id: `spaces.${s.name}`, status: 'passed', measured_mm: null, detail: null })),
        ...(plan.components ?? []).map((c): PlanCheck => ({ id: `layout.${c.part}`, status: 'passed', measured_mm: null, detail: null })),
        // F-102: Verify tries each key size, after the plan's own checks.
        ...(plan.parameters ?? []).map((p): PlanCheck => ({ id: `parameters.${p.name}`, status: 'passed', measured_mm: null, detail: null })),
      ],
    };
  }

  /**
   * F-209: what becomes of the card of a build that ends before Verify, at the
   * reply `turn`. What it changed stays and waits for the user, with how its
   * checks stand: as scripted, or not measured. One that changed nothing is over.
   */
  function endsEarly(card: ChatPlan, turn: number, ended: ChatMessage['state'], limit: ChatReached | null, verdict?: Verdict): Partial<ChatPlan> {
    if (!staged || designKey(staged) === designKey(modelNow())) {
      staged = null;
      return { state: 'stopped', ended: turn };
    }
    const open = (check: PlanCheck): PlanCheck => ({ ...check, status: 'pending', measured_mm: null, detail: null });
    const stands = verdict ?? { checks: defaultVerdict(card.approved ?? card.proposed).checks.map(open) };
    const pause = limit ? 'limit' : ended === 'cut_off' || ended === 'failed' ? ended : 'stopped';
    return { state: 'review', ended: turn, verdict: stands, pause, limit };
  }

  function currentPlans(): ChatPlan[] {
    return state.chat.plans;
  }

  /** A proposed project plan that the user answered with a message instead (F-901). */
  function proposalsAside(proposals: ChatProposal[]): ChatProposal[] {
    return proposals.map((p) => (p.state === 'proposed' ? { ...p, state: 'set_aside' } : p));
  }

  /** The plan card being built, if any. */
  function building(): ChatPlan | undefined {
    return state.chat.plans.find((p) => p.state === 'building');
  }

  /** Plans that waited for approval and were not approved are set aside by a new turn. */
  function setAside(plans: ChatPlan[]): ChatPlan[] {
    return plans.map((p) => (p.state === 'proposed' ? { ...p, state: 'set_aside', raises: null } : p));
  }

  /** What the build of `plan` may use beyond the user's limits, as the core reckons it (`acw-agent`, F-209). */
  function raisesOf(plan: PlanInput): PlanRaises | null {
    const calls = Math.min(Math.max(plan.call_count ?? 0, plan.steps.length), 1000);
    const allowed = Math.min(calls + Math.max(Math.floor(calls / 2), 10), 1000);
    const needed = allowed * 25_000 + (allowed * allowed * 300) / 2;
    const tokens = Math.min(Math.ceil(needed / 100_000) * 100_000, 100_000_000);
    const raises: PlanRaises = {
      calls,
      tool_calls: allowed > limits.tool_calls ? allowed : null,
      tokens: tokens > limits.tokens ? tokens : null,
    };
    return raises.tool_calls === null && raises.tokens === null ? null : raises;
  }

  /** `submit_plan`'s rules, as far as the card can break them (Appendix A). */
  function planInvalid(plan: PlanInput): string | null {
    if (JSON.stringify(plan).includes(':null')) return 'null is not a value; leave the field out instead';
    if (plan.steps.length === 0) return 'steps: at least one step';
    const short = plan.steps.findIndex((step) => step.trim().length < 3);
    if (short >= 0) return `steps[${short}]: at least 3 characters`;
    if (plan.assertions.length === 0 && !plan.parameters?.length) return 'assertions: at least one assertion has to prove the result';
    const guessed = plan.assertions.findIndex(
      (a) => a.kind === 'hole' && a.hole_kind !== 'plain' && (a.min_mm ?? a.max_mm) !== undefined,
    );
    if (guessed >= 0) return `assertions[${guessed}]: only a plain hole takes min_mm and max_mm`;
    return null;
  }

  /** The card of the project plan the reply `reply` proposed (F-901). */
  function proposalOf(reply: number, input: unknown): ChatProposal {
    const { items = [], questions = [] } = (input ?? {}) as { items?: unknown[]; questions?: unknown[] };
    return { reply, state: 'proposed', edited: false, entries: items.length, questions: questions.length, plan: null };
  }

  /** The questions of an `ask_questions` call's input. */
  function questionsOf(input: unknown): ChatQuestion[] {
    const asked = (input as { questions?: { question: string; default: string; options?: string[] }[] }).questions;
    return (asked ?? []).map((q) => ({ question: q.question, default: q.default, options: q.options ?? [], planned: false }));
  }

  /** What `call` would do to targets, after the calls `before` it in its reply, as the core works it out for the Allow card (F-209). */
  function targetsMoved(call: ChatCall, before: ChatCall[]): TargetChange[] {
    const run = ({ tool, input }: ChatCall, model: Model) => proposeEdit(tool.split('@')[0]!, input, model, editContext()).model;
    if (!['set_target', 'apply_calibration'].includes(call.tool.split('@')[0]!)) return [];
    const now = before.reduce((model, one) => (one.state === 'ok' && EDITS.includes(one.tool) ? (run(one, model) ?? model) : model), staged ?? modelNow());
    const after = run(call, now);
    return after ? mockTargetChanges(now, after) : [];
  }

  /**
   * Ends the reply `turn` with what it said and its calls. A reply that
   * ended with calls goes on with the next one, as the core's turn does.
   */
  function endReply(
    turn: number,
    ended: ChatMessage['state'],
    error: Failure | null = null,
    calls: ChatCall[] = [],
  ): void {
    if (replying?.turn !== turn) return;
    const said = replying.said;
    const script = replying.script;
    dropReply();
    if (running?.at != null) return endOfStage(running, running.at, turn, { said, ended, calls, script, error });
    // F-305: a reply that is stopped or fails reports no tokens.
    if (script.usage && state.project && (ended === 'done' || ended === 'cut_off')) {
      costs.record(script.usage, state.project.folder);
    }
    // F-209, NF-12: a call that needs the user's click pauses the turn.
    const confirm = ended === 'done' ? script?.confirm : undefined;
    const at = confirm ? calls.findIndex((c) => c.id === confirm.call) : -1;
    const call = calls[at];
    if (confirm && call) {
      waitingCall = { turn, said, script: { ...script, confirm: undefined, usage: undefined }, calls, at };
      changeChat((chat) => ({
        ...chat,
        turn: null,
        waiting: 'confirmation',
        confirming: { reply: turn, id: call.id, tool: call.tool, input: structuredClone(call.input), why: confirm.why, targets: targetsMoved(call, calls.slice(0, at)) },
        messages: chat.messages.map((m) =>
          m.id === turn ? { ...m, text: said, state: 'done', calls: calls.slice(0, at) } : m,
        ),
      }));
      publish();
      return;
    }
    // F-309: a failed reply is asked for again, and the turn goes on.
    const { retry } = script;
    if (ended === 'failed' && retry) {
      const next = chatIds++;
      changeChat((chat) => ({
        ...chat,
        turn: next,
        messages: [
          ...chat.messages.map((m) => (m.id === turn ? { ...m, text: said, state: 'retried' as const, error, retry } : m)),
          streaming(next),
        ],
      }));
      publish();
      streamReply(next, scripts.shift() ?? { pieces: ['Done.'] });
      return;
    }
    // F-209: a turn at one of its limits stops with a message.
    const ran = (tool: string) => calls.find((c) => c.tool === tool && c.state === 'ok');
    const goesOn = calls.length > 0 && !ran('ask_questions') && !ran('submit_plan') && !ran('propose_project_plan');
    const limit = ended === 'done' ? (script?.limit ?? (goesOn ? costs.reached() : null)) : null;
    if (limit) ended = 'limit';
    const asked = ended === 'done' ? ran('ask_questions') : undefined;
    const submitted = ended === 'done' ? ran('submit_plan') : undefined;
    const project = ended === 'done' ? ran('propose_project_plan') : undefined;
    const plan = building();
    // F-204: each call of the build changes the staged model.
    const whole = ended === 'done' || ended === 'limit';
    if (plan && staged && whole) {
      for (const call of calls) {
        if (call.state !== 'ok' || !EDITS.includes(call.tool)) continue;
        const { model: changed } = proposeEdit(call.tool, call.input, staged, editContext());
        if (changed) staged = changed;
      }
    }
    // F-206: what it changes after it looked, it has not seen.
    const changes = whole && calls.some((c) => c.state === 'ok' && EDITS.includes(c.tool));
    let plans: ChatPlan[] = currentPlans().map((p) => (p === plan && changes && p.seen ? { ...p, seen: false } : p));
    const built = plans.find((p) => p.state === 'building');
    if (changes) warnedOf = null;
    let looked: string[] = [];
    let waiting: Slices['chat']['waiting'] = asked ? 'answers' : null;
    let verdict: Verdict | null = null;
    let next: number | null = null;
    if (submitted) {
      plans = [
        ...plans,
        {
          reply: turn,
          state: 'proposed',
          proposed: structuredClone(submitted.input) as PlanInput,
          approved: null,
          raises: raisesOf(structuredClone(submitted.input) as PlanInput),
          picks: null,
          verdict: null,
          pause: null,
          limit: null,
          corrections: [],
          rounds: 0,
          ended: null,
          seen: null,
        },
      ];
      waiting = asked ? 'answers' : 'approval';
    } else if (plan && ended !== 'done') {
      const end = endsEarly(plan, turn, ended, limit, script?.verdict);
      if (end.state === 'review') waiting = 'review';
      plans = plans.map((p) => (p === built ? { ...p, ...end } : p));
    } else if (built && (built.seen || built.reply === warnedOf) && calls.length === 0) {
      // F-206: it looked, or read a warning (F-112), and left the build as it is, so the verdict stands.
      waiting = 'review';
      plans = plans.map((p) => (p === built ? { ...p, state: 'review', ended: turn } : p));
    } else if (built && calls.length === 0) {
      // Verify: the core measures, not the model (AD-18).
      verdict = script?.verdict ?? defaultVerdict(built.approved ?? built.proposed);
      const rounds = built.rounds + 1;
      const measured = verdict.checks;
      const corrections = (script?.corrections ?? []).flatMap((c): ChatCorrection[] => {
        const was = measured.find((m) => m.id === c.planned.id && m.status === 'failed');
        return was ? [{ ...c, was, accepted: false }] : [];
      });
      const failed = measured.some((c) => c.status === 'failed' && !corrections.some((o) => o.was === c));
      const retry = failed && rounds < 3;
      if (!failed && looks && abilitiesNow().images) looked = script?.looks ?? [];
      const unchanged = script?.unchanged === true;
      // A warning alone goes back once, so that the last message can name it.
      const warned = !failed && looked.length === 0 && measured.some((c) => c.status === 'warned');
      if (warned) warnedOf = built.reply;
      if (retry || warned || looked.length > 0) next = chatIds++;
      else if (unchanged) staged = null;
      else waiting = 'review';
      const seen = looked.length > 0 || built.seen;
      const end: Partial<ChatPlan> = unchanged
        ? { state: 'unchanged', ended: turn }
        : { state: 'review', corrections, ended: turn };
      plans = plans.map((p) => (p === built ? { ...p, verdict, rounds, seen, ...(next === null ? end : {}) } : p));
    }
    if (project) {
      proposed.set(turn, structuredClone(project.input));
      waiting = 'project_plan';
    }
    // F-212: an offer waits on its card, and the turn goes on.
    const read = state.chats.foreign || state.chat.messages.some((m) => m.images.length > 0);
    const offered = ended === 'done' ? calls.filter((c) => c.tool === 'propose_decision' && c.state === 'ok') : [];
    if (ended === 'done' && calls.length > 0 && !asked && !submitted && !project) next = chatIds++;
    changeChat((chat) => ({
      ...chat,
      turn: next,
      questions: asked ? { reply: turn, items: questionsOf(asked.input) } : null,
      plans,
      proposals: project ? [...chat.proposals, proposalOf(turn, project.input)] : chat.proposals,
      offers: [...chat.offers, ...offered.map((call, i) => mockOffer(call.input, chat.offers.length + i, turn, decided, read))],
      waiting,
      messages: [
        ...chat.messages.map((m) =>
          m.id === turn
            ? { ...m, text: said, state: ended, error, calls, verdict, limit, thought: script?.thinking === true, looked }
            : m,
        ),
        ...(next === null ? [] : [streaming(next)]),
      ],
    }));
    publish();
    if (next !== null) streamReply(next, scripts.shift() ?? { pieces: ['Done.'] });
  }

  /** The run that works or waits. */
  const theRun = (): ChatRun => state.chat.runs.at(-1)!;
  function changeRun(run: ChatRun): void {
    changeChat((chat) => ({ ...chat, runs: [...chat.runs.slice(0, -1), run] }));
  }

  /** The user kept the stages at `places` and rejected the others: the run is over. */
  function decideRun(places: ReadonlySet<number>): void {
    staged = null;
    running = null;
    const run = theRun();
    const stages = run.stages.map((s, n): RunStage => ({
      ...s,
      rests_on: [],
      can_keep: false,
      state: places.has(n) ? 'accepted' : s.can_keep ? 'rejected' : s.state === 'paused' ? 'failed' : ['waiting', 'asked'].includes(s.state) ? 'left_out' : s.state,
    }));
    changeRun({ ...run, state: 'decided', can_go_on: false, stages });
    changeChat((chat) => ({
      ...chat,
      waiting: null,
      plans: chat.plans.map((p) => (p.reply === run.plan ? { ...p, state: places.size > 0 ? 'accepted' : 'rejected' } : p)),
    }));
  }

  /** The staged model with what `calls` change. */
  function madeBy(calls: ChatCall[], from: Model): Model {
    const edits = calls.filter((call) => call.state === 'ok' && EDITS.includes(call.tool));
    return edits.reduce((model, call) => proposeEdit(call.tool, call.input, model, editContext()).model ?? model, from);
  }

  /** Starts the next stage of the run, or leaves the run to the user (F-215). */
  function goOn(run: NonNullable<typeof running>): void {
    const n = nextStage(theRun(), run);
    run.at = n;
    if (n === null) {
      const done = theRun().stages.every(({ state }) => !['waiting', 'asked', 'paused'].includes(state));
      changeRun({ ...waits(theRun(), run, null, run.ends), verdict: done ? defaultVerdict(run.input) : null });
      changeChat((chat) => ({ ...chat, turn: null, waiting: 'run' }));
      return;
    }
    run.before = staged ?? modelNow();
    const stage = { run: theRun().plan, stage: n };
    const next = chatIds + 1;
    const note: ChatMessage = { ...streaming(chatIds), role: 'user', text: '[A note of the app]', state: 'done', model: null, stage };
    note.answers = theRun().stages[n]!.answers;
    // F-209: a stage that stopped with something built goes on with it.
    if (theRun().stages[n]!.state === 'paused' && run.edits.has(n)) note.goes_on = theRun().plan;
    run.again.delete(n);
    chatIds += 2;
    const stages = theRun().stages.map((s, at): RunStage => (at === n ? { ...s, state: 'working', failure: null, can_keep: false, rests_on: [] } : { ...s, rests_on: [] }));
    changeRun({ ...theRun(), state: 'working', pause: null, limit: null, can_go_on: false, stages });
    changeChat((chat) => ({ ...chat, turn: next, waiting: null, messages: [...chat.messages, note, { ...streaming(next), stage }] }));
    streamReply(next, scripts.shift() ?? { pieces: ['Built.'] });
  }

  /** Ends the reply of the stage at `n`, and goes on with the next one. */
  function endOfStage(
    run: NonNullable<typeof running>,
    n: number,
    turn: number,
    { said, ended, calls, script, error }: { said: string; ended: ChatMessage['state']; calls: ChatCall[]; script: MockReply; error: Failure | null },
  ): void {
    if (script.usage && state.project && ended === 'done') costs.record(script.usage, state.project.folder);
    const limit = ended === 'done' ? (script.limit ?? null) : null;
    changeChat((chat) => ({
      ...chat,
      messages: chat.messages.map((m) => (m.id === turn ? { ...m, text: said, state: limit ? 'limit' : ended, limit, error, calls } : m)),
    }));
    const pauses = limit !== null && ['time', 'run_cost', 'budget'].includes(limit.limit);
    if (ended !== 'done' || pauses) {
      // What is finished stays, and so does what this stage built (F-209). One that built nothing starts anew with Go on.
      staged = madeBy(calls, run.before);
      const made = [...(run.edits.get(n) ?? []), ...(designKey(staged) === designKey(run.before) ? [] : calls)];
      if (made.length > 0) run.edits.set(n, made);
      run.at = null;
      const stages = theRun().stages.map((s, at): RunStage => {
        if (at !== n) return s;
        return made.length > 0 ? { ...s, state: 'paused', failure: 'stopped', can_keep: true } : { ...s, state: 'waiting' };
      });
      const pause = pauses ? 'limit' : ended === 'stopped' ? 'stopped' : 'failed';
      changeRun({ ...waits({ ...theRun(), stages }, run, pause, run.ends), limit });
      changeChat((chat) => ({ ...chat, turn: null, waiting: 'run' }));
    } else {
      const end: MockStageEnd = limit ? { state: 'paused', failure: 'limit' } : (script.stage ?? {});
      if (['built', 'paused'].includes(end.state ?? 'built')) {
        staged = madeBy(calls, run.before);
        run.edits.set(n, [...(run.edits.get(n) ?? []), ...calls]);
      }
      run.ends.set(n, end);
      changeRun({ ...askPlan(endStage(theRun(), run.input, n, end), run.asked), cost_usd: costs.spent().cost_usd ?? theRun().cost_usd, tokens: costs.spent().tokens });
      goOn(run);
    }
    publish();
  }

  function changeChat(change: (chat: Slices['chat']) => Slices['chat']): void {
    state.chat = change(state.chat);
  }

  /** Streams the reply `turn` piece by piece, as the core sends `agent:stream`. */
  function streamReply(turn: number, script: MockReply): void {
    const reply: NonNullable<typeof replying> = { turn, said: '', script, timers: [] };
    replying = reply;
    if (!script.after) return streamPieces(reply);
    void script.after.then(() => {
      // Not once it was stopped meanwhile.
      if (replying === reply) streamPieces(reply);
    });
  }

  function streamPieces(reply: NonNullable<typeof replying>): void {
    const { turn, script } = reply;
    const first = script.thinking ? 1 : 0;
    const every = script.pieceMs ?? PIECE_MS;
    if (script.thinking) {
      reply.timers.push(
        setTimeout(() => {
          for (const handler of pieceHandlers) handler({ turn, seq: 0, text: '', thinking: true });
        }, every),
      );
    }
    script.pieces.forEach((text, n) => {
      const seq = n + first;
      reply.timers.push(
        setTimeout(
          () => {
            reply.said += text;
            for (const handler of pieceHandlers) handler({ turn, seq, text, thinking: false });
          },
          every * (seq + 1),
        ),
      );
    });
    const end = script.end ?? 'done';
    if (end === 'hang') return;
    const over = every * (script.pieces.length + first + 1);
    const tools = script.calls?.map(({ tool }) => tool) ?? [];
    if (tools.length > 0) {
      reply.timers.push(
        setTimeout(() => {
          for (const handler of pieceHandlers) handler({ turn, seq: script.pieces.length + first, text: '', thinking: false, tools });
        }, over),
      );
    }
    reply.timers.push(
      setTimeout(
        () => {
          if (typeof end === 'object') {
            endReply(turn, 'failed', end.fail);
          } else {
            endReply(turn, end, null, script.calls?.map((call) => ({ place: null, fixes: [], ...call })));
          }
        },
        over + (script.callMs ?? 0),
      ),
    );
  }

  /** Sends the slices that changed since the last patch, as the core does. */
  /** Why the fits slice cannot show kept calibrations, as the core words it. */
  function fitsLibraryError(): Failure | null {
    return calibrationLibrary === null
      ? null
      : { code: 'library', detail: `the saved fit calibrations cannot be read: ${calibrationLibrary}` };
  }

  /** What a test of a model goes by (F-312). */
  function benchmarkFacts(): MockFacts {
    return { models, keys, localOnly: privacy.local_only, price: (provider) => costs.price(models, provider), left: (provider) => costs.left(provider) };
  }

  /** Why the library cannot keep the ledger, as the core words it. */
  function costsLibraryError(): Failure | null {
    return calibrationLibrary === null
      ? null
      : { code: 'library', detail: `the library database cannot keep the cost ledger: ${calibrationLibrary}` };
  }

  /** What the car of `model` weighs, and where (F-406). */
  function balanceOf(model: Model, places: PlaceView[], skeleton: ElementView[], solids: Map<string, MockBox>): BalanceView {
    const library = materials.view();
    const balance = mockBalance({
      ...model,
      places,
      skeleton,
      layout: model.layout ?? NO_LAYOUT,
      boxes: solids,
      kept: model.kept ?? {},
      weightOf: (id) => {
        const part = model.parts.find((one) => one.id === id);
        return part ? mockWeight(part, volume(part, model.parameters), solids.get(id), library) : null;
      },
    });
    return { ...balance, ...balanceSaid };
  }

  /** What `change` would do to the model, with its ghost (F-205). */
  function previewOf(change: Model): PreviewView {
    const stagedBoxes = new Map<string, MockBox>();
    const ghost = partMeshes(seated(change), change.parameters, meshFiles, stagedBoxes, asSketched, change.kept, change.brought?.one_to);
    const compared = mockPreview({ ...modelNow(), seated: seated(modelNow()), meshes: state.meshes }, { ...change, seated: seated(change) }, ghost, boxes, stagedBoxes, materials.view());
    const altered = mockChecks(ghost, change.parts, stagedBoxes, usableOf, new Map(), new Set(), walls, change.laid ?? {}, wayChanges, accepted, change.parameters, new Set(supported))
      .filter(({ part }) => compared.parts.some((p) => p.part === part))
      .map((own) => ({ ...own, fits: null, waiting_corrections: [], components: [] }));
    const weighed = change.parts.map((part) => ({ part, weight: compared.parts.find((p) => p.part === part.id)?.after?.weight ?? null }));
    const { places, skeleton } = laidOut(change);
    const balance = balanceOf(change, places, skeleton, stagedBoxes);
    return {
      ...compared,
      balance: JSON.stringify(balance) === JSON.stringify(state.balance) ? null : balance,
      // F-504: how each part the change adds or alters comes out of the checks.
      checks: altered,
      // F-510: and what it takes to print then.
      slicing: slicing.view(weighed, altered, slicer.view()).parts,
      skeleton: mockElementChanges(state.skeleton, laidOut(change).skeleton),
      interfaces: mockInterfaceChanges(state.interfaces, laidOut(change).interfaces),
      places: mockPlaceChanges(state.places, laidOut(change).places),
      joints: mockJointChanges(state.joints, laidOut(change).joints),
      rules: mockRuleChanges(start, change.start ?? null),
      blueprints: movedBlueprints(change.brought ?? NOTHING_BROUGHT),
      traces: movedTraces(change),
      plates: mockPlates(change.parts, ghost, stagedBoxes, change.laid ?? {}, usableOf),
    };
  }

  /** All traced lines as a change leaves them, or `null` when it changes none (F-101). */
  function movedTraces(after: Model): PreviewView['traces'] {
    const [was, now] = [mockTraces(brought, state.parts), mockTraces(after.brought ?? NOTHING_BROUGHT, after.parts)];
    return JSON.stringify(was) === JSON.stringify(now) ? null : now;
  }

  /** All blueprints as a change leaves them, or `null` when it moves none (F-700). */
  function movedBlueprints(after: Brought): PreviewView['blueprints'] {
    const [was, now] = [mockBlueprints(brought), mockBlueprints(after)];
    return JSON.stringify(was) === JSON.stringify(now) ? null : now;
  }

  /**
   * NF-02: what this change rebuilt, or `null` when the kernel had nothing
   * to do, as for most undos: the core keeps what it built. The times are
   * made up, the same each run, and the first one starts the kernel.
   */
  function rebuiltNow(sizesOf: (part: PartView) => ReturnType<typeof drawnSizes>): RebuildView | null {
    const fresh = state.meshes
      .filter((mesh) => mesh.state === 'ready' && mesh.bodies.length > 0)
      .map((mesh) => state.parts.find((part) => part.id === mesh.part)!)
      .map((part) => `${part.id} ${mockVersion(part, state.parameters, sizesOf(part))}`)
      .filter((version) => !rebuilt.has(version));
    if (fresh.length === 0) return null;
    fresh.forEach((version) => rebuilt.add(version));
    const with_start = !kernelRuns;
    kernelRuns = true;
    return { ms: 420 * fresh.length + (with_start ? 1300 : 0), parts: fresh.length, with_start };
  }

  /** What names each part of the model as it is now, and how it lies. */
  function drawnNow(): (id: string) => string {
    const { defaultOf } = editContext();
    return (id) => {
      const part = state.parts.find((p) => p.id === id);
      return part ? mockVersion(part, state.parameters, drawnSizes(pointsOf(part, { pins, feedback, parameters: state.parameters }, defaultOf))) + liesKey(laid[id]) : '';
    };
  }

  function publish(): void {
    // AD-14: whether a print is outdated is derived from the part as it is now.
    const { defaultOf } = editContext();
    const sizesOf = (part: PartView) => drawnSizes(pointsOf(part, { pins, feedback, parameters: state.parameters }, defaultOf));
    const sized = withSizes({ parts: withPrints(modelNow(), defaultOf), parameters: state.parameters, layout, start });
    state.parts = sized.parts;
    state.parameters = sized.parameters;
    // F-805: a new target tries again what a crash stopped.
    if (shownModel && state.project) {
      for (const { id } of retargeted(shownModel.model, modelNow())) crashes.delete(id);
    }
    // The core rebuilds what the viewport shows after each change. Here
    // the meshes are ready at once: no part waits as `building`, unless a
    // test asks for it.
    // A part whose rebuild crashed the worker is not tried again until it or its target changes.
    const stopped = new Set(
      state.parts.filter((p) => crashes.get(p.id)?.version === mockVersion(p, state.parameters, sizesOf(p))).map((p) => p.id),
    );
    state.meshes = partMeshes(seated(modelNow()), state.parameters, meshFiles, boxes, asSketched, kept, brought.one_to).map((mesh) => {
      if (stopped.has(mesh.part)) return { part: mesh.part, state: 'failed', bodies: [], error: crashes.get(mesh.part)!.error };
      const drawn = drawnAs.get(mesh.part);
      if (drawn) return { part: mesh.part, state: 'ready', bodies: structuredClone(drawn), error: null };
      return builtParts && !builtParts.has(mesh.part) ? { part: mesh.part, state: 'building', bodies: [], error: null } : mesh;
    });
    state.rebuild = state.project && (rebuiltNow(sizesOf) ?? state.rebuild);
    // F-111, F-117: the elements and the places, worked out from the model.
    Object.assign(state, laidOut(modelNow()));
    state.layout = mockLayoutView(start, modelNow());
    // F-112: the core compares the placed parts after a change; here at once, unless a test holds it.
    const compared = mockCollisions(state.places, boxes, layout.clearance_mm ?? null, meshFiles);
    state.collisions = comparing === 0 || compared.pair_count === 0 ? compared : { ...compared, state: 'checking', findings: [], waiting_count: Math.min(comparing, compared.pair_count) };
    // The zones and the sizes come from the components' specs, which the mock does not place: a test says what the core found.
    if (state.collisions.state === 'checked') {
      state.collisions = { ...state.collisions, findings: [...state.collisions.findings, ...roomless.findings], no_room: roomless.no_room };
    }
    // F-112: how the parts go together takes the real shapes, so a test says what comes of it.
    const looking = state.collisions.state === 'checking';
    const atPlace = state.places.filter((place) => place.pose);
    state.assembly_order = {
      ...NO_ORDER,
      state: atPlace.length === 0 ? 'nothing' : looking ? 'checking' : 'checked',
      waits: looking,
      ...(looking ? {} : { part_count: atPlace.length, screw_count: atPlace.filter(({ part }) => boxes.get(part)?.bought?.some(({ item }) => item.startsWith('screws['))).length, findings: unreachable }),
    };
    state.vehicle = mockVehicle(state.parameters, state.places, measured);
    // F-113: so does what they meet while the joints move.
    const moving = state.joints.filter(({ kind, axle }) => kind !== 'fixed' && axle !== null).length;
    state.on_the_way = {
      ...NO_WAYS,
      clearance_mm: layout.clearance_mm ?? null,
      state: moving === 0 ? 'nothing' : looking ? 'checking' : 'checked',
      moving_count: moving,
      ...(moving === 0 || looking ? {} : onTheWay),
    };
    // F-107, F-401: what each feature is in one line, and the bought parts.
    state.parts = state.parts.map((part) => ({
      ...part,
      features: part.features.map((f) => ({ ...f, gist: mockGist(f, part, state.parameters, kept), worked: mockWorked(f, pointsOf(part, modelNow(), defaultOf)) })),
    }));
    state.bought = mockBought(state.parts, state.places.map((place) => place.part), state.parameters, kept);
    // F-506, F-801: how each part lies on the plate it is made for.
    state.plates = mockPlates(state.parts, state.meshes, boxes, laid, usableOf);
    // F-504: the core checks each part after its rebuild; here at once.
    const [committed, fits] = [modelNow(), fitLibrary()];
    state.checks = mockChecksInPieces(mockChecks(state.meshes, state.parts, boxes, usableOf, found, stopped, walls, laid, wayChanges, accepted, state.parameters, new Set(supported)), state.parts).map((checks) => {
      const part = state.parts.find((p) => p.id === checks.part);
      return {
        ...checks,
        fits: part ? mockFitFlag(settled(part, state.parameters), committed, fits, feedback.corrections) : null,
        waiting_corrections: part ? mockWaiting(part, pointsOf(part, committed, defaultOf)) : [],
        components: part ? mockComponentNotes(part, kept, components.view().components) : [],
      };
    });
    // F-600, F-900: each part's mass, from the rebuild the viewport shows,
    // and its lifecycle, derived again for every patch, never kept.
    const library = materials.view();
    // F-511: a part on a build plate whose file is written is prepared too.
    const laying = layingNow();
    const versionOf = drawnNow();
    const written = new Set(
      standing(plates, laying)
        .filter((plate) => lifecycleFacts.plates.has(mockPlateKey(plate, versionOf)))
        .flatMap((plate) => plate.pieces.map((piece) => piece.part)),
    );
    state.parts = mockAsFar(state.parts.map((part) => ({
      ...part,
      weight: mockWeight(part, volume(part, state.parameters), boxes.get(part.id), library),
      lifecycle: mockLifecycle(
        part,
        state.meshes.find((m) => m.part === part.id),
        state.checks.find((c) => c.part === part.id),
        state.parameters,
        lifecycleFacts,
        sizesOf(part),
        liesKey(laid[part.id]),
        written.has(part.id),
      ),
    })));
    // F-511: the build plates, and what is to be laid out on them.
    state.build_plates = mockBuildPlates(plates, { ...laying, parts: state.parts }, {
      stands: state.places.map((place) => place.part),
      building: (part) => state.meshes.some((m) => m.part === part && m.state === 'building'),
      versionOf,
      prepared: lifecycleFacts.plates,
    });
    // F-600: the masses together, and where the parts balance.
    state.analysis = mockAnalysis(state.parts, state.meshes, boxes, state.places, (part) => volume(part, state.parameters));
    // F-406: and the whole car with what is bought for it.
    state.balance = balanceOf(modelNow(), state.places, state.skeleton, boxes);
    if (state.assembly_order.state === 'checked') {
      const upwards = state.balance.batteries.map(({ place, part, item }) => ({ what: { place, part, item: item ?? part, body: null, faces: [] }, way: [0, 0, 1] as Vec3, by: [] }));
      state.assembly_order = { ...state.assembly_order, batteries: batteriesOut ?? upwards };
    }
    // F-706: what to print and what to buy.
    state.shopping = mockShopping(state.parts, state.analysis, state.places.map((place) => place.part), state.parameters, kept, prices);
    // F-805: what a new target did to the parts. A project just opened has
    // nothing to compare with.
    const now = state.project ? structuredClone({ revision: modelRevision, model: modelNow(), checks: state.checks }) : null;
    if (shownModel && now && shownModel.revision !== now.revision) {
      state.target_change = mockTargetChange(shownModel, now, defaultOf, fits) ?? state.target_change;
    }
    shownModel = now;
    // F-901: where each entry of the plan stands, and what a waiting proposal would make of it.
    state.plan = mockPlanView(plan, state.parts);
    state.decisions = own.view(decided);
    state.imports = mockImports(brought, state, lacking);
    state.chat = {
      ...state.chat,
      proposals: state.chat.proposals.map((p) => ({ ...p, plan: p.state === 'proposed' ? mockMerged(plan, proposed.get(p.reply)) : null })),
    };
    // The fixes are for the model they were found on (F-214).
    if ((failed ?? optimizing)?.revision !== modelRevision) dropFixes();
    state.optimize = optimizing?.view() ?? null;
    state.fixes = failed && {
      error: failed.error,
      finding: failed.finding,
      print: failed.print,
      change: failed.change,
      fixes: failed.found.slice(0, failed.shown).map((f) => f.fix),
      searching: failed.searching,
      ...(failed.finding && !failed.searching && brokenOff !== null ? { stopped: brokenOff } : {}),
      previewing: failed.previewing,
    };
    // F-205: a change, a build's or a fix's, waits with its ghost and what it alters.
    // F-114: and so does a kept version that is compared.
    const change = state.chat.waiting === 'review' || state.chat.waiting === 'run' || (failed && failed.previewing !== null) || optimizing?.previewing || versions.comparing ? staged : null;
    state.preview = change ? previewOf(change) : null;
    // F-510: what each part takes to print, once its checks are done.
    state.slicer = slicer.view();
    state.slicing = slicing.view(state.parts.map((part) => ({ part, weight: part.weight })), state.checks, state.slicer, state.build_plates.plates, triedMass());
    if (!state.project) printing = null;
    state.print = printing && mockPrintDialog(printing, { parts: state.parts, checks: state.checks, plates: state.build_plates.plates }, slicing, state.slicer, modelRevision.toString());
    state.shopping = mockTimed(state.shopping, state.slicing.parts);
    // F-804: whether a part is too big, once nothing waits for the user.
    const free = state.preview === null && state.chat.turn === null && !['review', 'run', 'confirmation'].includes(state.chat.waiting ?? '') && state.recovery === null;
    splitting.follow(state.project && { folder: state.project.folder, revision: modelRevision, replayed: replayed === steps }, free, state.parts, state.checks);
    state.splitting = splitting.view();
    // As in the core: Claude has a price, and a server on this computer costs nothing.
    const priced = model !== null && (models.provider === null || costs.price(models, models.provider).state !== 'unknown');
    const live = state.chat.turn !== null || state.chat.waiting === 'confirmation';
    state.chat = {
      ...state.chat,
      model,
      program: atWork(),
      limits: { ...limits },
      mode: workMode,
      can_run: canRun(),
      plans: state.chat.plans.map((p) => ({
        ...p,
        picks: p.state === 'proposed' ? pickWay(p.proposed, workMode, limits, canRun()) : null,
      })),
      looks,
      priced,
      spent: costs.spent(),
      session: { ...costs.session },
      nearing: live ? costs.nearing() : [],
      abilities: abilitiesNow(),
    };
    if (state.project) {
      chats.keep(state.chat);
      state.chats = chats.view();
      const reach = [...steps.undo, ...steps.redo].flatMap((model) => model?.variants ?? []);
      const names = new Map(state.parts.flatMap((part) => part.prints.map((print) => [print.id, print.name] as const)));
      state.versions = versions.view(modelNow(), reach, names);
      state.history = { ...state.history, stamp: timeline.stamp, reading: timeline.reading };
    }
    state.privacy = structuredClone(privacy);
    state.clients = clients.view(privacy.local_only, atWork());
    state.keys = structuredClone(keys);
    state.materials = materials.view();
    state.components = components.view();
    state.component_files = componentFiles.view();
    if (state.project) state.targets = mockTargets(printers.view(), state.materials, modelNow());
    models = withCapabilities(models);
    state.models = structuredClone(models);
    state.printers = printers.view();
    state.fits = mockFits(state.printers.printers, calibrated, fitsLibraryError());
    state.costs = costs.view(models, state.project?.folder ?? null, costsLibraryError());
    state.benchmark = benchmark.view(benchmarkFacts());
    state.selection = state.selection.flatMap((s) => refreshSelected(s, state.meshes) ?? []);
    // NF-18: as in the core, the first part for the slicer stops the clock once.
    const printable = state.parts.some((p) => ['print_ready', 'printed', 'fit_confirmed'].includes(p.lifecycle.status));
    if (firstTook !== null && firstRun.printable_s === null && printable) firstRun = { ...firstRun, printable_s: firstTook };
    state.first_run = { ...firstRun };
    state.last_run = problems.lastRun;
    state.recent = recent.view();
    const set: Partial<Record<SliceName, unknown>> = {};
    for (const key of Object.keys(state) as SliceName[]) {
      if (JSON.stringify(state[key]) !== JSON.stringify(shown[key])) {
        set[key] = structuredClone(state[key]);
      }
    }
    if (Object.keys(set).length === 0) {
      return;
    }
    const patch: Patch = { base: revision, revision: revision + 1, set: set as Partial<Slices> };
    revision += 1;
    shown = structuredClone(state);
    if (dropping > 0) {
      dropping -= 1;
      return;
    }
    setTimeout(() => {
      for (const handler of handlers) {
        handler(structuredClone(patch));
      }
    }, 0);
  }

  /** A change that worked: its patch goes out, and the answer names its revision. */
  function applied(): Promise<Applied> {
    publish();
    return Promise.resolve({ revision });
  }

  /** The committed model: what an edit starts from and undo keeps. */
  function modelNow(): Model {
    return { parts: state.parts, parameters: state.parameters, made_for: state.project?.made_for ?? null, pins, feedback, layout, links, start, asSketched, laid, accepted, supported, kept, plan, decided, prices, brought, plates, variants, resolution: state.project?.resolution.now };
  }

  function showModel(model: Model): void {
    pins = model.pins ?? {};
    feedback = model.feedback ?? noFeedback();
    layout = model.layout ?? NO_LAYOUT;
    links = model.links ?? {};
    start = model.start ?? null;
    laid = model.laid ?? {};
    accepted = model.accepted ?? {};
    supported = model.supported ?? [];
    kept = model.kept ?? {};
    plan = model.plan ?? whole(null);
    decided = model.decided ?? [];
    brought = model.brought ?? NOTHING_BROUGHT;
    prices = model.prices ?? NO_PRICES;
    plates = model.plates ?? [];
    variants = model.variants ?? NO_VARIANTS;
    state.parts = model.parts;
    state.parameters = model.parameters;
    if (state.project) {
      state.project = { ...state.project, made_for: model.made_for, resolution: mockResolution(model.resolution ?? 'fine', model.made_for) };
    }
  }

  function showOpen(project: MockProject, at: string, saved: boolean): void {
    lifecycleFacts = noLifecycleFacts();
    pins = project.pins ?? {};
    feedback = noFeedback();
    layout = structuredClone(project.layout) ?? NO_LAYOUT;
    links = {};
    start = null;
    asSketched = project.asSketched ?? false;
    laid = structuredClone(project.laid ?? {});
    accepted = {};
    supported = [];
    variants = NO_VARIANTS;
    versions.open();
    const taken = keptFor(project.parts, {}, components.view().components, null);
    kept = typeof taken === 'string' ? {} : taken;
    plan = whole(structuredClone(project.plan) ?? null);
    decided = structuredClone(project.decisions ?? []);
    brought = structuredClone(project.brought ?? NOTHING_BROUGHT);
    lacking = new Set(project.lacks);
    own.add(decided.filter((_, i) => !project.unconfirmed?.includes(i)));
    prices = structuredClone(project.prices) ?? NO_PRICES;
    plates = structuredClone(project.plates) ?? [];
    const { defaultOf } = editContext();
    const sizesOf = (part: PartView) => drawnSizes(pointsOf(part, { pins, parameters: state.parameters }, defaultOf));
    // A project's check results are its own, as the core keeps them by version.
    found.clear();
    walls.clear();
    wayChanges.clear();
    crashes.clear();
    rebuilt.clear();
    shownModel = null;
    for (const [part, results] of Object.entries(project.checks ?? {})) {
      found.set(part, { results: structuredClone(results), not_checked: [] });
    }
    steps = { undo: project.history.undo.map(() => null), redo: project.history.redo.map(() => null) };
    state = {
      project: {
        name: project.name,
        folder: at,
        revision: modelRevision,
        saved,
        save_error: null,
        made_for: structuredClone(project.made_for),
        resolution: mockResolution(project.resolution ?? 'fine', project.made_for),
      },
      parts: openingPrints(structuredClone(project.parts), project.parameters, project.printed, RECORDED_AT, sizesOf),
      parameters: evaluated(structuredClone(project.parameters), project.brought?.one_to),
      bought: [],
      skeleton: [],
      interfaces: [],
      places: [],
      joints: [],
      steering: [],
      layout: null,
      collisions: NO_COLLISIONS,
      assembly_order: NO_ORDER,
      vehicle: { measures: [], left_out: [] },
      balance: noBalance(),
      on_the_way: NO_WAYS,
      plates: [],
      build_plates: { plates: [], parts: [], to_arrange: [] },
      analysis: noAnalysis(),
      shopping: noShopping(),
      plan: NO_PLAN,
      decisions: [],
      imports: { one_to: 1, followed: false, files: [], blueprints: [], traces: [] },
      history: { ...structuredClone(project.history), stamp: 0, reading: false },
      versions: { variants: [], versions: [], comparing: null },
      recovery: null,
      meshes: [],
      selection: [],
      chat: { ...emptyChat(model, abilitiesNow()), draft: state.chat.draft },
      chats: chats.view(),
      privacy: structuredClone(privacy),
      clients: clients.view(privacy.local_only, null),
      keys: structuredClone(keys),
      models: structuredClone(models),
      preview: null,
      fixes: null,
      optimize: null,
      fits: mockFits(printers.view().printers, calibrated, fitsLibraryError()),
      costs: costs.view(models, at, costsLibraryError()),
      benchmark: benchmark.view(benchmarkFacts()),
      materials: materials.view(),
      components: components.view(),
      component_files: componentFiles.view(),
      printers: printers.view(),
      targets: mockTargets(printers.view(), materials.view(), project),
      checks: [],
      rebuild: null,
      target_change: null,
      first_run: { ...firstRun },
      slicer: slicer.view(),
      slicing: slicing.view([], [], slicer.view()),
      print: null,
      splitting: splitting.view(),
      last_run: problems.lastRun,
      recent: recent.view(),
      panel: state.panel,
    };
    for (const part of state.parts) {
      for (const print of part.prints) {
        const drawn = sizesOf(part);
        const said = project.confirmed?.includes(part.id) ? Object.fromEntries(Object.keys(drawn).map((id) => [id, { fit: 'fits' as const, measured_mm: null }])) : null;
        feedback.prints[print.id] = { drawn, said };
        const edit = project.outdated?.[part.id];
        // Its version is none the part has now.
        if (edit !== undefined) Object.assign(print, { version: '0f1e2d3c', outdated: true, outdated_by: edit });
      }
      if (project.prepared?.includes(part.id)) prepare(lifecycleFacts, part, state.parameters, sizesOf(part), liesKey(laid[part.id]));
    }
    // The steps the project opens with were made in this session.
    timeline.open(at, project.past, RECORDED_AT);
    for (const label of [...[...project.history.undo].reverse(), ...project.history.redo]) {
      const name = label.replace(/^Set /, '');
      const users = withSizes(modelNow()).parameters.find((p) => p.name === name)?.used_by.features ?? [];
      const parts = new Set(users.map((user) => user.split('/')[0]!));
      timeline.step({
        kind: 'change',
        at: RECORDED_AT,
        label,
        parameters: [name],
        parts: [...parts].map((part) => ({ part, features: users.filter((u) => u.startsWith(`${part}/`)).map((u) => u.split('/')[1]!) })),
      });
    }
    for (const _ of project.history.redo) timeline.turn('undo', RECORDED_AT);
    // D-11: the last conversation is there again.
    chats.enter(at);
    const last = chats.last();
    if (last !== null) showChat(last);
  }

  function openFolder(at: string): Promise<Applied> {
    if (at === folder) {
      return applied();
    }
    const project = projects[at];
    if (!project) {
      return fail('not_a_project', `${at} holds no project`);
    }
    // The open project is saved first.
    if (state.project) {
      state.project.saved = true;
    }
    keepRun();
    dropReply();
    dropFixes();
    costs.newSession();
    staged = null;
    folder = at;
    open = structuredClone(project);
    modelRevision = 0;
    chats.enter(null);
    recent.opened(at, open.name, RECORDED_AT);
    if (open.recovery) {
      state = { ...emptySlices(), recovery: { name: open.name, folder: at, ...open.recovery } };
    } else {
      showOpen(open, at, true);
    }
    return applied();
  }

  /** As in the core: what the assistant does, and what waits for the user, holds the open project. */
  function heldBack(): Promise<Applied> | null {
    if (state.recovery) return fail('recovery_waiting', 'decide about the recovered edits first');
    const busy = state.project ? chatBusy() : null;
    if (busy) return Promise.reject(busy);
    if (state.fixes?.previewing != null) return fail('fix_waiting', 'apply the previewed fix first');
    if (optimizing?.previewing) return fail('optimize_waiting', 'apply the previewed optimization first');
    return comparisonWaits();
  }

  /** Commits the previewed fix or optimization as one undo step named `label`. */
  function takeStaged(label: string): Promise<Applied> {
    if (!state.project || !staged) return fail('no_project', 'no project is open');
    steps = { undo: [modelNow(), ...steps.undo], redo: [] };
    state.history = { ...state.history, undo: [label, ...state.history.undo], redo: [] };
    showModel(withCauses(modelNow(), staged, label, editContext().defaultOf));
    tell(steps.undo[0]!, modelNow(), label, 'recovery');
    modelRevision += 1;
    state.project = { ...state.project, revision: modelRevision, saved: false };
    dropFixes();
    return applied();
  }

  /** As in the core: a version that is compared holds the staged workspace (F-114). */
  function comparisonWaits(): Promise<never> | null {
    return versions.comparing ? fail('version_waiting', 'close the comparison with the kept version first') : null;
  }

  /** Closes the comparison, if there is one. */
  function endComparison(): void {
    if (!versions.comparing) return;
    versions.comparing = null;
    staged = null;
  }

  function notListed(at: string): Promise<never> | null {
    return recent.find(at) ? null : fail('no_recent', 'the project is not on the list');
  }

  function step(from: 'undo' | 'redo', based_on: number, entry?: number): Promise<Applied> {
    if (state.recovery) {
      return fail('recovery_waiting', 'decide about the recovered edits first');
    }
    if (!state.project) {
      return fail('no_project', 'no project is open');
    }
    const waits = comparisonWaits();
    if (waits) return waits;
    if (entry === undefined && state.history[from].length === 0) {
      return fail(from === 'undo' ? 'nothing_to_undo' : 'nothing_to_redo', `there is nothing to ${from}`);
    }
    if (based_on !== modelRevision) {
      return fail('stale', `the command was made on revision ${based_on}, but the model is at ${modelRevision} now`);
    }
    const count = entry === undefined ? 1 : timeline.stepsTo(from, entry);
    if (count === null) return fail('step_gone', 'undo and redo do not reach that step any more');
    for (let i = 0; i < count; i += 1) stepOnce(from);
    return applied();
  }

  /** Takes one step to the other side of the undo history. */
  function stepOnce(from: 'undo' | 'redo'): void {
    replayed = steps;
    const [label = '', ...rest] = state.history[from];
    const to = from === 'undo' ? 'redo' : 'undo';
    state.history = { ...state.history, [from]: rest, [to]: [label, ...state.history[to]] };
    timeline.turn(from, RECORDED_AT);
    const model = steps[from].shift() ?? null;
    if (model) {
      steps[to].unshift(modelNow());
      showModel(model);
    } else {
      steps[to].unshift(null);
      const name = label.replace(/^Set /, '');
      const index = state.parameters.findIndex((p) => p.name === name);
      const other = open?.before?.[name];
      if (open?.before && other && index >= 0) {
        open.before[name] = state.parameters[index] as ParameterView;
        state.parameters = state.parameters.map((p, i) => (i === index ? other : p));
      }
    }
    modelRevision += 1;
    if (state.project) state.project = { ...state.project, revision: modelRevision, saved: false };
  }

  /** Tells the timeline of the step `label` from `was` to `now`: a record of a print, or a change (F-213). */
  function tell(was: Model, now: Model, label: string, by: ChangeSource = 'hand', chat: string | null = null, recorded?: Model['recorded']): void {
    const known = new Set(was.parts.flatMap((part) => part.prints.map((print) => print.id)));
    if (recorded) {
      const prints = now.parts.flatMap((part) =>
        part.prints.filter(({ id }) => !known.has(id)).map(({ result, pieces, version }) => ({ part: part.id, result, pieces: pieces ?? 1, version: version.slice(0, 8) })),
      );
      const parts = [...new Set(prints.map(({ part }) => part))].map((part) => ({ part, features: [] }));
      timeline.step({ kind: 'plate', ...recorded, prints, at: RECORDED_AT, by, label, parts }, chat);
      return;
    }
    const tried = now.parts.flatMap((part) => part.prints.filter(({ id }) => !known.has(id)).flatMap(({ note, test_piece }) => (test_piece ? [{ part: part.id, features: test_piece, note }] : [])));
    if (tried[0]) {
      const parts = tried.map(({ part, features }) => ({ part, features }));
      timeline.step({ kind: 'test_piece', note: tried[0].note, at: RECORDED_AT, by, label, parts }, chat);
      return;
    }
    const print = now.parts.flatMap((part) => part.prints).find(({ id }) => !known.has(id));
    const part = now.parts.find((p) => p.prints.some(({ id }) => id === print?.id));
    if (print && part) {
      const { result, note, version, pieces } = print;
      const parts = [{ part: part.id, features: [] }];
      timeline.step({ kind: 'print', result, note, version: version.slice(0, 8), pieces, at: RECORDED_AT, by, label, parts }, chat);
    } else {
      timeline.step({ kind: 'change', at: RECORDED_AT, by, label, ...mockChanged(was, now) }, chat);
    }
  }

  /** Tells the timeline of a file made of `part`, or of the whole project. */
  function tellExport(tool: string, part: string | null, format: string | null, file: string, slicer: string | null): void {
    const parts = part === null ? [] : [{ part, features: [] }];
    timeline.exported({ kind: 'export', tool, format, file, slicer, at: RECORDED_AT, parts });
  }

  type Answer<C extends CommandName> = (args: Commands[C]['args']) => Promise<Commands[C]['result']>;
  const answers: { [C in CommandName]: Answer<C> } = {
    app_info: () => Promise.resolve({ ...info, start_ms: startMs }),
    ui_ready: () => {
      startMs ??= Math.round(now());
      return Promise.resolve(startMs);
    },
    project_snapshot: () => Promise.resolve({ revision, slices: structuredClone(shown) } satisfies Snapshot),
    joint_positions: ({ asked }) => Promise.resolve(mockJointPositions(shown.places, shown.joints, asked)),
    lift_travel: ({ asked, place }) => Promise.resolve(mockLiftTravel(shown.places, shown.joints, asked, place)),
    project_pick_folder: () => {
      const answer = picked;
      picked = null;
      return Promise.resolve(answer);
    },
    project_create: async ({ folder: at, layout: from }) => {
      if (projects[at]) {
        return fail('not_empty', `${at} is not empty`);
      }
      const name = at.split('/').filter(Boolean).pop() ?? 'project';
      // As in the core, a new project pins the user's calibration (AD-13).
      const { made: made_for, table } = pinnedNew(mockDefaultTarget(undefined, printers.view()), fitLibrary());
      const pinned = table ? { [made_for.name]: table } : {};
      projects[at] = { name, made_for, parts: [], parameters: [], history: { undo: [], redo: [] }, pins: pinned };
      await openFolder(at);
      if (!from) return { revision };
      const begun = mockStarted(ownLayouts.startsFrom(from.input.layout));
      if (!begun) return fail('layout', `there is no layout "${from.input.layout}"`);
      // F-413: all of it is one step, which undo takes back to the empty project.
      const { one_to, ...started } = begun;
      const parameters = evaluated(started.parameters.map((p) => ({ ...p, error: null, used_by: NO_USERS })), one_to);
      commit({ ...modelNow(), ...started, parameters, brought: { ...NOTHING_BROUGHT, one_to }, plan: whole(started.plan) }, from.label);
      return { revision };
    },
    layouts_offered: ({ language }) => Promise.resolve(ownLayouts.offered(language)),
    layout_add: () => {
      const added = ownLayouts.add();
      return added !== null && typeof added !== 'string' ? Promise.reject(added) : Promise.resolve(added);
    },
    layout_remove: ({ file }) => {
      const failure = ownLayouts.remove(file);
      return failure ? Promise.reject(failure) : Promise.resolve(null);
    },
    project_open: ({ folder: at }) => openFolder(at),
    project_recover: ({ restore }) => {
      const recovery = state.recovery;
      if (!recovery || !open || folder === null) {
        return fail('no_recovery', 'no recovery is waiting');
      }
      if (!restore && !recovery.can_discard) {
        return fail('must_restore', 'the last save was cut off, so only restoring makes the files whole');
      }
      // Restored edits are in the files now; either way the journal is empty.
      // Undo does not reach over a restart, and the timeline has the edits either way.
      const lost = recovery.edits.map((label) => ({ kind: 'change' as const, at: RECORDED_AT, label, lost: !restore }));
      delete open.recovery;
      delete projects[folder]?.recovery;
      open.past = { entries: [...(open.past?.entries ?? []), ...lost] };
      showOpen(open, folder, true);
      return applied();
    },
    project_close: () => {
      keepRun();
      folder = null;
      open = null;
      dropReply();
      dropFixes();
      costs.newSession();
      staged = null;
      chats.enter(null);
      timeline.open(null, undefined, RECORDED_AT);
      state = emptySlices();
      return applied();
    },
    project_picture: ({ folder: at, picture }) => {
      if (at === folder) recent.setPicture(at, picture);
      return applied();
    },
    recent_look: () => {
      recent.lookAtAll();
      publish();
      return Promise.resolve(null);
    },
    recent_open: ({ folder: at }) => {
      const refused = notListed(at) ?? (at === folder ? null : heldBack());
      if (refused) return refused;
      if (at === folder || recent.look(at)) return openFolder(at);
      publish();
      return fail('recent_missing', `${at} holds no project`);
    },
    recent_moved: async ({ folder: at, to }) => {
      await (notListed(at) ?? heldBack());
      recent.hold();
      try {
        await openFolder(to);
        recent.moved(at, to);
      } finally {
        recent.letGo();
      }
      return applied();
    },
    recent_remove: ({ folder: at }) => {
      const refused = notListed(at);
      if (refused) return refused;
      recent.remove(at);
      return applied();
    },
    recent_picture: ({ folder: at }) => notListed(at) ?? Promise.resolve(recent.picture(at)),
    chat_send: ({ text }) => {
      if (state.recovery) return fail('recovery_waiting', 'decide about the recovered edits first');
      if (!state.project) return fail('no_project', 'no project is open');
      // F-310: what the user says to a program that waits for them goes to it.
      if (atWork() === null) guest = null;
      if (!model && !guest) return fail('no_model', 'no model is connected');
      if (state.chat.turn !== null) return fail('turn_running', 'the assistant is still answering');
      if (state.chat.waiting === 'review' || state.chat.waiting === 'run') return fail('review_waiting', "accept or reject the assistant's change first");
      if (state.chat.waiting === 'confirmation') {
        return fail('confirmation_waiting', 'allow or decline the call that waits first');
      }
      const said = text.trim();
      if (said === '' && state.chat.draft.length === 0) {
        return fail('empty_message', 'the message has no text and no image');
      }
      // F-305: a used-up budget starts no turn that costs money.
      if (failed && failed.previewing !== null) return fail('fix_waiting', 'apply the previewed fix, or go back first');
      if (optimizing?.previewing) return fail('optimize_waiting', 'apply the previewed optimization, or discard it first');
      const waits = comparisonWaits();
      if (waits) return waits;
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      // F-302: the core detects what the model in use can do before its first turn.
      if (models.provider) detect(models.provider, false);
      // The turn may change what the fixes are for (F-214).
      dropFixes();
      const id = chatIds++;
      const turn = chatIds++;
      const user: ChatMessage = {
        id,
        role: 'user',
        text: said,
        images: state.chat.draft,
        selection: structuredClone(state.selection),
        state: 'done',
        error: null,
        calls: [],
        answers: [],
        approval: null,
        verdict: null,
        limit: null,
        thought: false,
        looked: [],
        taken_back: false,
        retry: null,
        model: null,
        by: null,
        stage: null,
        asks_stages: false,
        facts: null,
        goes_on: null,
      };
      state.chat = {
        ...state.chat,
        messages: [...state.chat.messages, user, streaming(turn)],
        draft: [],
        turn,
        questions: null,
        plans: setAside(state.chat.plans),
        proposals: proposalsAside(state.chat.proposals),
        waiting: null,
      };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['You said: ', said] });
      return result;
    },
    chat_answer: ({ answers }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      // F-310: what the user says to a program that waits for them goes to it.
      if (atWork() === null) guest = null;
      if (!model && !guest) return fail('no_model', 'no model is connected');
      if (state.chat.turn !== null) return fail('turn_running', 'the assistant is still answering');
      const questions = state.chat.questions;
      if (!questions) return fail('no_questions', 'the assistant has asked no questions to answer');
      if (answers.length !== questions.items.length) {
        return fail(
          'answers_mismatch',
          `the assistant asked ${questions.items.length} questions, and ${answers.length} answers came`,
        );
      }
      if (failed && failed.previewing !== null) return fail('fix_waiting', 'apply the previewed fix, or go back first');
      if (optimizing?.previewing) return fail('optimize_waiting', 'apply the previewed optimization, or discard it first');
      const waits = comparisonWaits();
      if (waits) return waits;
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      // The turn may change what the fixes are for (F-214).
      dropFixes();
      const id = chatIds++;
      const turn = chatIds++;
      const user: ChatMessage = {
        id,
        role: 'user',
        text: '',
        images: [],
        selection: structuredClone(state.selection),
        state: 'done',
        error: null,
        calls: [],
        answers: questions.items.map((q, n) => {
          const given = answers[n]?.trim() ?? '';
          const answer = given === '' ? q.default : given;
          return { question: q.question, answer, default: answer === q.default };
        }),
        approval: null,
        verdict: null,
        limit: null,
        thought: false,
        looked: [],
        taken_back: false,
        retry: null,
        model: null,
        by: null,
        stage: null,
        asks_stages: false,
        facts: null,
        goes_on: null,
      };
      state.chat = {
        ...state.chat,
        messages: [...state.chat.messages, user, streaming(turn)],
        turn,
        questions: null,
        plans: setAside(state.chat.plans),
        waiting: null,
      };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['Planned with your answers.'] });
      return result;
    },
    plan_try: ({ edited }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      const invalid = planInvalid(edited);
      return invalid ? fail('plan_invalid', invalid) : Promise.resolve(structuredClone(planTried));
    },
    chat_approve: ({ plan, edited }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      // F-310: what the user says to a program that waits for them goes to it.
      if (atWork() === null) guest = null;
      if (!model && !guest) return fail('no_model', 'no model is connected');
      if (state.chat.turn !== null) return fail('turn_running', 'the assistant is still answering');
      const card = state.chat.plans.at(-1);
      if (state.chat.waiting !== 'approval' || card?.reply !== plan || card.state !== 'proposed') {
        return fail('no_plan', 'no plan of the assistant waits for approval');
      }
      const invalid = edited ? planInvalid(edited) : null;
      if (invalid) return fail('plan_invalid', invalid);
      if (edited && planTried.collisions.length + planTried.no_room.length > 0) return fail('plan_invalid', 'the components do not go together');
      if (failed && failed.previewing !== null) return fail('fix_waiting', 'apply the previewed fix, or go back first');
      if (optimizing?.previewing) return fail('optimize_waiting', 'apply the previewed optimization, or discard it first');
      const waits = comparisonWaits();
      if (waits) return waits;
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      // An edit that changes nothing is no edit.
      const changed = edited !== null && JSON.stringify(edited) !== JSON.stringify(card.proposed);
      const approved = changed ? structuredClone(edited) : structuredClone(card.proposed);
      // The turn may change what the fixes are for (F-214).
      dropFixes();
      const id = chatIds++;
      const turn = chatIds++;
      const user: ChatMessage = {
        id,
        role: 'user',
        text: '',
        images: [],
        selection: structuredClone(state.selection),
        state: 'done',
        error: null,
        calls: [],
        answers: [],
        approval: { plan, edited: changed },
        verdict: null,
        limit: null,
        thought: false,
        looked: [],
        taken_back: false,
        retry: null,
        model: null,
        by: null,
        stage: null,
        asks_stages: false,
        facts: null,
        goes_on: null,
      };
      staged = modelNow();
      state.chat = {
        ...state.chat,
        messages: [...state.chat.messages, user, streaming(turn)],
        turn,
        plans: state.chat.plans.map((p) => (p === card ? { ...p, state: 'building', approved, raises: null } : p)),
        waiting: null,
      };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['Built.'] });
      return result;
    },
    chat_ask_stages: ({ plan }) => {
      const card = state.chat.plans.at(-1);
      if (state.chat.waiting !== 'approval' || card?.reply !== plan) return fail('no_plan', 'no plan of the assistant waits for approval');
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      const turn = chatIds + 1;
      const asked: ChatMessage = { ...streaming(chatIds), role: 'user', state: 'done', model: null, asks_stages: true };
      chatIds += 2;
      state.chat = {
        ...state.chat,
        messages: [...state.chat.messages, asked, streaming(turn)],
        turn,
        plans: setAside(state.chat.plans),
        waiting: null,
      };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['In stages.'] });
      return result;
    },
    chat_ask_print: ({ text, photo }) => {
      if (!failed?.print || failed.searching) return fail('no_print_failure', 'there is no failed print to ask about');
      if (state.chat.turn !== null) return fail('turn_running', 'the assistant is still answering');
      if (atWork() !== null) return fail('program_at_work', 'a program from outside is at work in the conversation');
      guest = null;
      if (!model) return fail('no_model', 'no model is connected');
      const shown = failed.print.photo;
      if (photo && !abilitiesNow().images) return fail('no_image_input', 'the model reads no images');
      if (photo && (shown === null || shown.missing)) return fail('photo_missing', 'the folder has no photo of the print');
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      const facts = mockFacts(failed.print, failed.found.length);
      dropFixes();
      const turn = chatIds + 1;
      const images = photo ? [{ id: turn + 1, name: 'print.jpg', media_type: 'image/jpeg', bytes: 214_000, kept: true }] : [];
      const asked: ChatMessage = { ...streaming(chatIds), role: 'user', text, images, state: 'done', model: null, facts };
      chatIds += 3;
      state.chat = { ...state.chat, messages: [...state.chat.messages, asked, streaming(turn)], turn, plans: setAside(state.chat.plans), waiting: null };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['I looked at what the app tried.'] });
      return result;
    },
    chat_ask_swap: ({ text }) => {
      if (state.chat.turn !== null) return fail('turn_running', 'the assistant is still answering');
      if (atWork() !== null) return fail('program_at_work', 'a program from outside is at work in the conversation');
      if (swapped === null || swapped.revision !== state.project?.revision) return fail('no_swap', 'the last change of the model swapped no component');
      guest = null;
      if (!model) return fail('no_model', 'no model is connected');
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      const turn = chatIds + 1;
      const asked: ChatMessage = { ...streaming(chatIds), role: 'user', text, state: 'done', model: null, facts: mockSwapFacts(swapped.part, swapped.is, misfits) };
      chatIds += 2;
      state.chat = { ...state.chat, messages: [...state.chat.messages, asked, streaming(turn)], turn, plans: setAside(state.chat.plans), waiting: null };
      const result = applied();
      streamReply(turn, scripts.shift() ?? { pieces: ['I looked at what the swap left.'] });
      return result;
    },
    chat_run: ({ plan, edited, limits: most }) => {
      const card = state.chat.plans.at(-1);
      if (state.chat.waiting !== 'approval' || card?.reply !== plan || card.state !== 'proposed') {
        return fail('no_plan', 'no plan of the assistant waits for approval');
      }
      const input = structuredClone(edited ?? card.proposed);
      const invalid = planInvalid(input);
      if (invalid) return fail('plan_invalid', invalid);
      if ((input.stages ?? []).length < 2) return fail('no_stages', 'the plan has no stages to work through');
      const held = costs.startTurn(models, limits);
      if (held) return Promise.reject(held);
      dropFixes();
      const yes: ChatMessage = { ...streaming(chatIds++), role: 'user', state: 'done', model: null, approval: { plan, edited: edited !== null } };
      staged = modelNow();
      // F-901: what the project plan still asks about a part waits for the user.
      running = { input, asked: askedOf(input, state.plan), at: null, ends: new Map(), edits: new Map(), again: new Set(), before: staged };
      state.chat = {
        ...state.chat,
        messages: [...state.chat.messages, yes],
        plans: state.chat.plans.map((p) => (p === card ? { ...p, state: 'running', approved: input, raises: null } : p)),
        runs: [...state.chat.runs, askPlan(newRun(plan, input, { ...most }), running.asked)],
        waiting: null,
      };
      goOn(running);
      return applied();
    },
    chat_run_answer: ({ stage, answers }) => {
      const asked = state.chat.runs.at(-1)?.stages[stage];
      if (!running || asked?.state !== 'asked') return fail('no_questions', 'the assistant has asked no questions to answer');
      if (answers.length !== asked.questions.length) return fail('answers_mismatch', 'one answer for each question');
      const given = asked.questions.map((q, i) => ({ question: q.question, answer: answers[i] ?? q.default, default: answers[i] == null }));
      const { asked: planned } = running;
      const ofPlan = (at: number) => given.filter((_, i) => asked.questions[i]!.planned && planned.some((one) => one.planned.question === asked.questions[i]!.question && one.stages.includes(at)));
      const stages = theRun().stages.map((s, n): RunStage => (n === stage ? { ...s, state: 'waiting', questions: [], answers: [...s.answers, ...given] } : { ...s, answers: [...s.answers, ...ofPlan(n)] }));
      for (const one of planned) one.answer ??= given.find((_, i) => asked.questions[i]!.planned && asked.questions[i]!.question === one.planned.question)?.answer ?? null;
      changeRun({ ...theRun(), stages });
      // One that was stopped, or is at a limit, starts again with Go on alone.
      if (theRun().pause !== null) changeRun({ ...theRun(), can_go_on: nextStage(theRun(), running) !== null });
      else if (running.at === null) goOn(running);
      return applied();
    },
    chat_go_on: () => {
      const card = state.chat.plans.at(-1);
      if (state.chat.waiting === 'review' && card?.pause != null) {
        if (!model && !guest) return fail('no_model', 'no model is connected');
        const held = costs.startTurn(models, limits);
        if (held) return Promise.reject(held);
        const turn = chatIds + 1;
        const yes: ChatMessage = { ...streaming(chatIds), role: 'user', text: 'What you built before is still there.', state: 'done', model: null, goes_on: card.reply };
        chatIds += 2;
        const goesOn: Partial<ChatPlan> = { state: 'building', pause: null, limit: null, ended: null, rounds: 0 };
        state.chat = { ...state.chat, messages: [...state.chat.messages, yes, streaming(turn)], turn, plans: state.chat.plans.map((p) => (p === card ? { ...p, ...goesOn } : p)), waiting: null };
        const result = applied();
        streamReply(turn, scripts.shift() ?? { pieces: ['Built.'] });
        return result;
      }
      if (!running || state.chat.waiting !== 'run') return fail('no_run', 'no run waits');
      theRun().stages.forEach(({ state }, n) => state === 'paused' && running!.again.add(n));
      goOn(running);
      return applied();
    },
    chat_run_accept: ({ stages }) => {
      if (!running || state.chat.waiting !== 'run') return fail('no_run', 'no run waits');
      const places = new Set(stages.map(({ stage }) => stage));
      const loose = stages.find(({ stage }) => theRun().stages[stage]!.rests_on.some((on) => !places.has(on)));
      if (loose) return fail('refused', `"${loose.label}" rests on a stage that is left out`);
      // In the order they were built.
      for (const [n, calls] of running.edits) {
        const kept = stages.find(({ stage }) => stage === n);
        if (!kept) continue;
        const made = madeBy(calls, modelNow());
        // F-901: the answers it was built with go into the project plan with it.
        const answers = running.asked.flatMap(({ planned, stages: its, answer }) => (answer !== null && its.includes(n) ? [{ id: planned.id, answer }] : []));
        commit(answers.length > 0 ? { ...made, plan: mockAnswered(whole(made.plan ?? null), answers) } : made, kept.label);
      }
      decideRun(places);
      return applied();
    },
    chat_mode: ({ mode }) => {
      workMode = mode;
      return savedSettings();
    },
    chat_new: ({ drop_unsaved }) => {
      const busy = chatBusy();
      if (busy) return Promise.reject(busy);
      if (state.chat.messages.length === 0) return applied();
      const unsaved = chats.unsaved(state.chat);
      if (unsaved && !drop_unsaved) return Promise.reject(unsaved);
      chats.leave();
      state.chat = { ...emptyChat(model, abilitiesNow()), draft: state.chat.draft };
      costs.newSession();
      return applied();
    },
    chat_open: ({ id, drop_unsaved }) => {
      // A run that waits in it needs the staged workspace (F-215).
      const held = !chats.isCurrent(id) && keptRuns.has(id) ? heldBack() : null;
      if (held) return held;
      const unsaved = drop_unsaved ? null : chats.unsaved(state.chat);
      const failure = chatBusy() ?? (chats.isCurrent(id) ? null : (unsaved ?? showChat(id)));
      return failure ? Promise.reject(failure) : applied();
    },
    chat_accept: ({ label }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (state.chat.waiting !== 'review' || !staged) {
        return fail('no_review', 'no change of the assistant waits for a decision');
      }
      // One AI turn is one undo step (F-205).
      steps = { undo: [modelNow(), ...steps.undo], redo: [] };
      state.history = { ...state.history, undo: [label, ...state.history.undo], redo: [] };
      showModel(withCauses(modelNow(), staged, label, editContext().defaultOf));
      staged = null;
      tell(steps.undo[0]!, modelNow(), label, 'ai_turn', chats.view().current);
      modelRevision += 1;
      state.project = { ...state.project, revision: modelRevision, saved: false };
      state.chat = {
        ...state.chat,
        plans: state.chat.plans.map((p) => (p.state === 'review' ? { ...p, state: 'accepted' } : p)),
        waiting: null,
      };
      return applied();
    },
    chat_proposal_accept: ({ reply, plan: edited, label, based_on }) => {
      const refused = editable('set_project_plan', based_on);
      if (refused) return refused;
      const card = state.chat.proposals.at(-1);
      if (state.chat.waiting !== 'project_plan' || card?.reply !== reply) return fail('no_plan', 'no plan of the assistant waits for the user');
      const { model, result } = proposeEdit('set_project_plan', edited ?? card.plan!, modelNow(), editContext());
      if (model) {
        const changed = edited !== null && !samePlan(whole(edited), whole(card.plan));
        state.chat = {
          ...state.chat,
          waiting: null,
          proposals: state.chat.proposals.map((p) => (p === card ? { ...p, state: 'accepted', edited: changed, plan: null } : p)),
        };
        commit(model, label);
      }
      return Promise.resolve({ revision, result });
    },
    chat_offer_keep: ({ offer, label, based_on }) => {
      const refused = editable('set_decisions', based_on);
      if (refused) return refused;
      const card = state.chat.offers[offer];
      if (card?.state !== 'offered') return fail('no_offer', 'no offer of the assistant waits for the user there');
      const { model, result } = proposeEdit('set_decisions', { decisions: mockKept(decided, card) }, modelNow(), editContext());
      if (model) {
        own.add([decisionOf(card.decision, card.why)]);
        state.chat = { ...state.chat, offers: state.chat.offers.map((o) => (o === card ? { ...o, state: 'kept' } : o)) };
        commit(model, label);
      }
      return Promise.resolve({ revision, result });
    },
    chat_offer_decline: ({ offer }) => {
      const card = state.chat.offers[offer];
      if (card?.state !== 'offered') return fail('no_offer', 'no offer of the assistant waits for the user there');
      state.chat = { ...state.chat, offers: state.chat.offers.map((o) => (o === card ? { ...o, state: 'declined' } : o)) };
      return applied();
    },
    decision_confirm: ({ decision }) => {
      const entry = decided.find((it) => it.decision === decision);
      if (!entry) return fail('no_decision', 'the project has no such decision');
      own.add([entry]);
      return applied();
    },
    chat_proposal_decline: ({ reply }) => {
      if (state.chat.waiting !== 'project_plan' || state.chat.proposals.at(-1)?.reply !== reply) {
        return fail('no_plan', 'no plan of the assistant waits for the user');
      }
      state.chat = {
        ...state.chat,
        waiting: null,
        proposals: state.chat.proposals.map((p) => (p.reply === reply ? { ...p, state: 'declined', plan: null } : p)),
      };
      return applied();
    },
    fix_search: ({ part: id }) => {
      if (state.recovery) return fail('recovery_waiting', 'decide about the recovered edits first');
      if (!state.project) return fail('no_project', 'no project is open');
      if (staged) return fail('refused', 'a change is waiting: accept or reject it first');
      const part = state.parts.find((p) => p.id === id);
      const broken = part && brokenInput(part, state.parameters);
      if (!broken) return fail('no_failure', `part "${id}" rebuilds`);
      const [feature, field, message, code] = broken;
      searchFixes({ code, message, part: id, feature, field, fixes: [] }, null, null);
      return applied();
    },
    fix_finding: ({ part, check }) => {
      if (state.recovery) return fail('recovery_waiting', 'decide about the recovered edits first');
      if (!state.project) return fail('no_project', 'no project is open');
      if (failed && failed.previewing !== null) return fail('fix_waiting', 'apply the previewed fix, or go back first');
      if (optimizing?.previewing) return fail('optimize_waiting', 'apply the previewed optimization, or discard it first');
      if (staged) return fail('refused', 'a change is waiting: accept or reject it first');
      const checks = state.checks.find((c) => c.part === part);
      const result = checks?.results.find((r) => r.check === check);
      if (!result || result.status === 'pass' || result.status === 'note') return fail('no_finding', `the ${check} check of part "${part}" finds nothing to fix`);
      const ways = found.has(part) ? [] : (checks?.orientation.ways ?? []);
      offer({ error: null, finding: { part, result }, print: null, change: null }, mockFindingFixes(part, result, modelNow(), ways));
      return applied();
    },
    fix_print: ({ record }) => {
      const busy = heldBack();
      if (busy) return busy;
      if (!state.project) return fail('no_project', 'no project is open');
      if (staged) return fail('refused', 'a change is waiting: accept or reject it first');
      const part = state.parts.find((p) => p.prints.some((print) => print.id === record));
      const print = part?.prints.find((one) => one.id === record);
      if (!part || !print?.failure) return fail('no_print_failure', `print ${record} does not say what went wrong`);
      const { cause } = print.failure;
      const now = modelNow();
      const { target } = part.made_for ?? now.made_for ?? { target: null };
      const petg = target?.material.id === 'pla' ? proposeEdit('set_target', { part: part.id, printer: target.printer.id, material: 'petg' }, now, editContext()).model : null;
      const checks = state.checks.find((c) => c.part === part.id);
      offer({ error: null, finding: null, print: mockFailedPrint(part.id, print, cause), change: null }, mockPrintFixes(cause, part.id, now, checks, petg));
      return applied();
    },
    fix_preview: ({ index }) => {
      const fix = failed?.found.slice(0, failed.shown)[index];
      if (!failed || !fix) return fail('no_fix', 'that fix is not on offer');
      staged = fix.model;
      failed.previewing = index;
      return applied();
    },
    fix_back: () => {
      if (failed && failed.previewing !== null) {
        staged = null;
        failed.previewing = null;
      }
      return applied();
    },
    fix_accept: ({ label }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (!failed || failed.previewing === null || !staged) return fail('no_fix', 'that fix is not on offer');
      return takeStaged(label);
    },
    fix_dismiss: () => {
      dropFixes();
      return applied();
    },
    optimize_start: ({ part }) => {
      const busy = heldBack();
      if (busy) return busy;
      if (!state.project) return fail('no_project', 'no project is open');
      if (staged) return fail('refused', 'a change is waiting: accept or reject it first');
      const checks = state.checks.find((c) => c.part === part);
      if (!checks) return fail('part_gone', `there is no part "${part}"`);
      dropFixes();
      optimizing = new MockOptimization(modelNow(), modelRevision, structuredClone(checks), leftAlone);
      optimizeNext();
      return applied();
    },
    optimize_way: ({ index }) => {
      if (!optimizing?.pick(index)) return fail('no_optimization', 'there is no such way');
      showOptimized();
      return applied();
    },
    optimize_change: ({ index, keep }) => {
      if (!optimizing?.keep(index, keep)) return fail('no_optimization', 'there is no such change');
      showOptimized();
      return applied();
    },
    optimize_accept: ({ label }) => {
      if (!optimizing?.previewing) return fail('no_optimization', 'nothing is in the preview');
      return takeStaged(label);
    },
    optimize_dismiss: () => {
      dropFixes();
      return applied();
    },
    target_change_dismiss: () => {
      state.target_change = null;
      return applied();
    },
    chat_reject: () => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (state.chat.waiting === 'run') {
        decideRun(new Set());
        return applied();
      }
      if (state.chat.waiting !== 'review') {
        return fail('no_review', 'no change of the assistant waits for a decision');
      }
      staged = null;
      state.chat = {
        ...state.chat,
        plans: state.chat.plans.map((p) => (p.state === 'review' ? { ...p, state: 'rejected' } : p)),
        waiting: null,
      };
      return applied();
    },
    chat_correct: ({ plan, check, yes }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (state.chat.waiting !== 'review') {
        return fail('no_review', 'no change of the assistant waits for a decision');
      }
      const card = state.chat.plans.find((p) => p.reply === plan && p.state === 'review');
      const correction = card?.corrections.find((c) => c.planned.id === check);
      if (!correction) return fail('no_correction', 'the assistant proposed no such correction');
      const checks = card?.verdict?.checks.map((c) => (c.id === check ? (yes ? correction.now : correction.was) : c)) ?? [];
      const corrections = card?.corrections.map((c) => (c === correction ? { ...c, accepted: yes } : c)) ?? [];
      state.chat = {
        ...state.chat,
        plans: state.chat.plans.map((p) => (p === card ? { ...p, verdict: { checks }, corrections } : p)),
      };
      return applied();
    },
    chat_stop: () => {
      if (replying) endReply(replying.turn, 'stopped');
      else if (waitingCall) {
        // A stop while a call waits ends the turn; what a build changed waits for the user.
        const { turn, said, calls, at } = waitingCall;
        waitingCall = null;
        const notRun = (c: ChatCall): ChatCall => ({
          ...c,
          state: 'not_run',
          code: null,
          detail: 'The user stopped the turn before this call ran.',
        });
        const plan = building();
        const end = plan ? endsEarly(plan, turn, 'stopped', null) : {};
        changeChat((chat) => ({
          ...chat,
          waiting: end.state === 'review' ? 'review' : null,
          confirming: null,
          plans: chat.plans.map((p) => (p === plan ? { ...p, ...end } : p)),
          messages: chat.messages.map((m) =>
            m.id === turn
              ? { ...m, text: said, state: 'stopped', calls: [...calls.slice(0, at), ...calls.slice(at).map(notRun)] }
              : m,
          ),
        }));
      }
      return applied();
    },
    chat_confirm: ({ allow }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (!waitingCall) return fail('no_confirmation', 'no tool call waits for a click');
      const { turn, said, script, calls, at } = waitingCall;
      waitingCall = null;
      const call = calls[at]!;
      const decided: ChatCall = allow
        ? call
        : { ...call, state: 'not_run', code: null, detail: 'The user declined this call, so it did not run.' };
      state.chat = { ...state.chat, waiting: null, confirming: null };
      replying = { turn, said, script, timers: [] };
      endReply(turn, 'done', null, [...calls.slice(0, at), decided, ...calls.slice(at + 1)]);
      return applied();
    },
    price_set: ({ provider, model: name, price }) => {
      const checked = checkedModel(name);
      const refused = typeof checked === 'string' ? costs.setPrice(provider, checked, price) : checked;
      return refused ? Promise.reject(refused) : savedSettings();
    },
    budget_set: ({ provider, usd }) => {
      const refused = costs.setBudget(provider, usd);
      return refused ? Promise.reject(refused) : savedSettings();
    },
    benchmark_start: (asked) => {
      const refused = benchmark.start(benchmarkFacts(), asked);
      return refused ? Promise.reject(refused) : applied();
    },
    benchmark_stop: () => {
      benchmark.stop();
      return applied();
    },
    benchmark_remove: ({ id }) => {
      benchmark.remove(id);
      return applied();
    },
    limits_set: ({ limits: next }) => {
      const wrong = limitsInvalid(next);
      if (wrong) return fail('limits_invalid', wrong);
      // They hold even when the file cannot be written, as in the core.
      limits = { ...next };
      changeChat((chat) => ({
        ...chat,
        plans: chat.plans.map((p) => (p.state === 'proposed' ? { ...p, raises: raisesOf(p.proposed) } : p)),
      }));
      return savedSettings();
    },
    panel_set: ({ closed, sizes }) => {
      state.panel = { closed, sizes };
      return applied();
    },
    version_keep: ({ name }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      const made = versions.keep(modelNow(), 'kept', name.trim());
      if (!made) return fail('version_not_kept', 'the folder cannot be written');
      timeline.exported({ kind: 'version', version: made.id, name: name.trim(), at: made.at });
      return applied();
    },
    version_rename: ({ id, name }) => (versions.rename(id, name.trim()) ? applied() : fail('version_unreadable', 'the version is not there')),
    version_delete: ({ id }) => {
      const version = state.versions.versions.find((one) => one.id === id);
      if (version?.held) return fail('version_held', 'a variant is in this version');
      if (versions.comparing?.id === id) endComparison();
      versions.delete(id);
      return applied();
    },
    version_compare: ({ id }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      endComparison();
      const held = heldBack();
      if (held) return held;
      const then = versions.design(id, modelNow());
      if (!then) {
        publish();
        return fail('version_unreadable', 'the version is not there');
      }
      staged = then;
      versions.compare(id, modelNow(), then);
      return applied();
    },
    version_back: () => {
      endComparison();
      return applied();
    },
    version_accept: ({ label }) => {
      if (!versions.comparing || !staged) return fail('no_comparison', 'no version is compared');
      if (!versions.keepNew(modelNow(), 'replaced')) return fail('version_not_kept', 'the folder cannot be written');
      const then = staged;
      endComparison();
      commit(then, label);
      return applied();
    },
    looks_set: ({ on }) => {
      // As the limits: it holds even when the file cannot be written.
      looks = on;
      return savedSettings();
    },
    test_piece: ({ choice }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      trying = choice;
      publish();
      return Promise.resolve({ revision, piece: choice && testPiece(choice) });
    },
    print_dialog: ({ of }) => {
      if (of && !state.project) return fail('no_project', 'no project is open');
      if (of) slicer.look();
      printing = of;
      return applied();
    },
    print_picture: ({ job }) => Promise.resolve(state.print?.job?.id === job ? MOCK_PLATE_PICTURE : null),
    connect_page: () => Promise.resolve(null),
    build_pictures: () => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (state.chat.waiting !== 'review' && state.chat.waiting !== 'run') {
        return fail('no_review', 'no change of the assistant waits for a decision');
      }
      return drawn && 'code' in drawn ? Promise.reject(drawn) : Promise.resolve(drawn ?? mockPictures(state.preview));
    },
    chat_attach_image: () => {
      if (!state.project) return fail('no_project', 'no project is open');
      // F-302: a model that reads no images takes none; the picker does not open.
      if (!abilitiesNow().images) {
        return fail('no_image_input', 'the model in use reads no images; pick one that does in the model menu');
      }
      const picked = nextImage;
      nextImage = null;
      if (!picked) return applied();
      if (picked.bytes > MAX_IMAGE_BYTES) {
        return fail('image_too_large', `an image may have ${MAX_IMAGE_BYTES} bytes at most`);
      }
      if (state.chat.draft.length >= MAX_IMAGES) {
        return fail('too_many_images', `a message takes ${MAX_IMAGES} images at most`);
      }
      if (!picked.media_type) return fail('not_an_image', 'the file is not a PNG, JPEG, GIF or WebP image');
      const image: ChatImage = { id: chatIds++, name: picked.name, media_type: picked.media_type, bytes: picked.bytes, kept: true };
      state.chat = { ...state.chat, draft: [...state.chat.draft, image] };
      return applied();
    },
    privacy_set_local_only: ({ on }) => {
      // On holds even unsaved; off waits for the file, as in the core.
      if (on || !settingsFailure) privacy = { ...privacy, local_only: on };
      if (on) cutOffPrograms();
      return savedSettings();
    },
    clients_set_on: ({ on }) => {
      // As in the core, off holds even unsaved, and on waits for the file.
      if (!on || !settingsFailure) clients.on = on;
      if (!on) cutOffPrograms();
      return savedSettings();
    },
    clients_lines: () =>
      Promise.resolve({
        claude_code: 'claude mcp add --scope user ai-cad-workbench "--" "/apps/AI CAD Workbench" --mcp',
        claude_desktop: JSON.stringify({ mcpServers: { 'ai-cad-workbench': { command: '/apps/AI CAD Workbench', args: ['--mcp'] } } }, null, 2),
      }),
    clients_way: () => (state.clients.state === 'on' ? Promise.resolve(clients.way()) : fail('clients_off', 'no program can connect now')),
    keys_save: ({ provider, key }) => {
      const k = key.trim();
      if (k === '' || k.length > 1024 || !/^[\x21-\x7e]+$/.test(k)) {
        return fail('key_invalid', 'a key holds visible ASCII characters only, without spaces');
      }
      return keychain(provider, true);
    },
    keys_remove: ({ provider }) => keychain(provider, false),
    calibration_save_coupon: () => {
      const answer = structuredClone(couponAnswer);
      couponAnswer = { bytes: 93482 };
      return answer !== null && 'code' in answer ? Promise.reject(answer) : Promise.resolve(answer);
    },
    calibration_preview: ({ printer, material, report }) => {
      const table = calibrate(printer, material, report);
      return 'code' in table ? Promise.reject(table) : Promise.resolve(table);
    },
    calibration_save: ({ printer, material, report }) => {
      const table = calibrate(printer, material, report);
      if ('code' in table) return Promise.reject(table);
      if (calibrationLibrary !== null) {
        return fail('library_unavailable', `the library database cannot keep fit calibrations: ${calibrationLibrary}`);
      }
      calibrated.set(`${printer} ${material}`, table);
      return applied();
    },
    materials_save: ({ id, values }) => {
      const failure = materials.save(id, values);
      return failure ? Promise.reject(failure) : applied();
    },
    materials_add: async ({ from, name }) => {
      const id = materials.add(from, name);
      if (typeof id !== 'string') return Promise.reject(id);
      const { revision } = await applied();
      return { id, revision };
    },
    materials_remove: ({ id }) => {
      const failure = materials.remove(id);
      slicing.keep(materials.view());
      return failure ? Promise.reject(failure) : applied();
    },
    components_save: async ({ id, draft, files_url }) => {
      const saved = components.save(id, draft, componentFiles.view().fields, files_url);
      if (typeof saved !== 'string') return Promise.reject(saved);
      const { revision } = await applied();
      return { id: saved, revision };
    },
    components_remove: ({ id }) => {
      const failure = components.remove(id);
      return failure ? Promise.reject(failure) : applied();
    },
    component_swaps: ({ part, id }) => {
      const swaps = mockSwaps(state.parts, part, id, components.view().components, kept, prices);
      return swaps ? Promise.resolve(swaps) : fail('no_component', `${id} of ${part} places no component`);
    },
    component_files_open: ({ open }) => {
      componentFiles.open(open);
      return applied();
    },
    component_files_pick: async () => {
      componentFiles.take();
      await applied();
      return null;
    },
    component_files_remove: ({ which }) => {
      componentFiles.remove(which);
      return applied();
    },
    component_files_side: ({ side }) => {
      componentFiles.side(side);
      return applied();
    },
    component_datasheet_read: async () => {
      const failure = componentFiles.start(state.chat.model);
      if (failure) return Promise.reject(failure);
      const started = await applied();
      componentFiles.ends();
      publish();
      return started;
    },
    component_datasheet_stop: () => {
      componentFiles.stop();
      return applied();
    },
    printers_scan: () => Promise.resolve(structuredClone(printers.slicers)),
    printers_import: async ({ slicer, preset }) => {
      const id = printers.import(slicer, preset);
      if (typeof id !== 'string') return Promise.reject(id);
      const { revision } = await applied();
      return { id, revision };
    },
    printers_remove: ({ id }) => {
      const failure = printers.remove(id);
      if (failure) return Promise.reject(failure);
      // As in the core: a printer's calibrations go with it.
      for (const pair of [...calibrated.keys()]) {
        if (pair.startsWith(`${id} `)) calibrated.delete(pair);
      }
      return applied();
    },
    printers_set_default: ({ id }) => {
      const failure = printers.setDefault(id);
      if (!failure) firstRun = { ...firstRun, printer_picked: true };
      return failure ? Promise.reject(failure) : applied();
    },
    problem_note: () => Promise.resolve(null),
    problem_report: ({ window }) => Promise.resolve(problems.report(window, state.project?.name ?? null)),
    problem_report_save: () => {
      const answer = problems.save();
      return answer !== null && 'code' in answer ? Promise.reject(answer) : Promise.resolve(answer);
    },
    problem_report_show: () => {
      const failure = problems.show();
      return failure ? Promise.reject(failure) : Promise.resolve(null);
    },
    problem_dismiss: () => {
      problems.lastRun = null;
      return applied();
    },
    slicer_look: () => {
      slicer.look();
      return applied();
    },
    slicer_use: ({ slicer: app }) => {
      const failure = slicer.use(app);
      return failure ? Promise.reject(failure) : savedSettings();
    },
    slicer_pick: () => {
      const picked = slicer.pick();
      if (picked === null) return Promise.resolve(null);
      return picked === 'picked' ? savedSettings() : Promise.reject(picked);
    },
    import_pick: () => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (importing === null) return Promise.resolve(null);
      if ('code' in importing) return Promise.reject(importing);
      mockReads(importing);
      const restored = lacking.has(importing.file);
      if (restored) lacking = new Set([...lacking].filter((file) => file !== (importing as PickedFile).file));
      return Promise.resolve({ ...structuredClone(importing), restored });
    },
    print_photo: () => {
      if (!state.project) return fail('no_project', 'no project is open');
      return photo !== null && 'code' in photo ? Promise.reject(photo) : Promise.resolve(photo);
    },
    slicing_set: ({ on }) => {
      slicing.on = on;
      return savedSettings();
    },
    split_mode_set: ({ mode }) => {
      splitting.pick(mode);
      return savedSettings();
    },
    split_offer_dismiss: () => {
      splitting.decline();
      return applied();
    },
    slicing_again: () => {
      slicer.look();
      return applied();
    },
    filament_price_set: ({ material, per_kg, currency }) => {
      const failure = slicing.price(materials.view(), material, per_kg, currency);
      return failure ? Promise.reject(failure) : savedSettings();
    },
    first_run_set: ({ open }) => {
      firstRun = { ...firstRun, open };
      return savedSettings();
    },
    model_set: ({ provider, model: name, base_url }) => {
      if (provider !== 'anthropic' && provider !== 'claude_code' && provider !== 'openai_compatible') {
        return fail('model_invalid', `"${String(provider)}" is not a provider the app has an adapter for`);
      }
      const checked = checkedModel(name);
      if (typeof checked !== 'string') return Promise.reject(checked);
      if (provider === 'anthropic') {
        models = { ...models, provider, anthropic: { ...models.anthropic, model: checked } };
      } else if (provider === 'claude_code') {
        models = { ...models, provider, claude_code: { ...models.claude_code, model: checked } };
      } else {
        if (base_url === null) return fail('model_invalid', 'the OpenAI-compatible adapter needs an address');
        const address = checkedBaseUrl(base_url);
        if (typeof address !== 'string') return Promise.reject(address);
        models = {
          ...models,
          provider,
          openai_compatible: {
            ...models.openai_compatible,
            base_url: address,
            model: checked,
            local: onThisComputer(address),
          },
        };
      }
      // The conversation stays and goes on with the new model (UC-08).
      // The pick holds even when the settings file cannot keep it.
      connectPicked();
      return savedSettings();
    },
    claude_code_check: () => {
      const { found, signedIn } = claudeCode;
      const asked = found && !privacy.local_only;
      models = {
        ...models,
        claude_code: {
          ...models.claude_code,
          found,
          version: asked ? '2.1.353 (Claude Code)' : null,
          signed_in: asked ? signedIn : null,
          error:
            found && privacy.local_only
              ? { code: 'local_only', detail: 'local-only mode is on, so the app does not ask Claude Code' }
              : null,
        },
      };
      if (models.provider === 'claude_code') connectPicked();
      return applied();
    },
    models_detect: ({ provider, again }) => {
      const which = provider ?? models.provider;
      if (which) detect(which, again);
      return applied();
    },
    model_set_capability: ({ provider, name, value }) => {
      if (provider !== 'anthropic' && provider !== 'claude_code' && provider !== 'openai_compatible') {
        return fail('model_invalid', `"${String(provider)}" is not a provider the app has an adapter for`);
      }
      const named = models[provider].model;
      if (named === '') return fail('model_invalid', 'name the model first');
      if (!CAPABILITY_NAMES.includes(name)) return fail('model_invalid', `"${String(name)}" is not a capability the app knows`);
      if (fixedFor(provider, name)) return fail('model_invalid', `the adapter decides "${name}" itself`);
      const tokens = name === 'context_tokens' || name === 'output_tokens';
      if (value !== null && tokens && (typeof value !== 'number' || !Number.isInteger(value) || value < 1)) {
        return fail('model_invalid', `"${name}" is a number of tokens, 1 or more`);
      }
      if (value !== null && !tokens && typeof value !== 'boolean') return fail('model_invalid', `"${name}" is yes or no`);
      const set: CapabilityValues = { ...(setByHand[provider][named] ?? {}) };
      if (value === null) delete set[name as CapabilityName];
      else set[name as CapabilityName] = value;
      if (Object.keys(set).length === 0) delete setByHand[provider][named];
      else setByHand[provider][named] = set;
      return savedSettings();
    },
    models_discover: ({ base_url }) => {
      // Each address keeps its own answer, newest first, as the core keeps them.
      const answered = (found: FoundModels) => {
        const others = models.openai_compatible.found.filter((f) => f.base_url !== found.base_url);
        models = { ...models, openai_compatible: { ...models.openai_compatible, found: [found, ...others].slice(0, 8) } };
      };
      const address = checkedBaseUrl(base_url);
      if (typeof address !== 'string') {
        answered({ base_url, models: [], total: 0, error: address });
        return applied();
      }
      const reachable = onThisComputer(address) || !privacy.local_only;
      const offered = onThisComputer(address) && reachable ? localModels : null;
      const sorted = offered ? [...offered].sort() : [];
      const found: FoundModels = offered
        ? { base_url: address, models: sorted.slice(0, 100), total: sorted.length, error: null }
        : {
            base_url: address,
            models: [],
            total: 0,
            error: {
              code: 'model_unreachable',
              detail: reachable
                ? `the model could not be reached: nothing answers at ${address}`
                : `the model could not be reached: ${new URL(address).hostname} is not this computer`,
            },
          };
      answered(found);
      return applied();
    },
    chat_detach_image: ({ id }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      if (!state.chat.draft.some((i) => i.id === id)) return fail('no_image', `no image ${id} is attached`);
      state.chat = { ...state.chat, draft: state.chat.draft.filter((i) => i.id !== id) };
      return applied();
    },
    edit_undo: ({ based_on, to }) => step('undo', based_on, to),
    edit_redo: ({ based_on, to }) => step('redo', based_on, to),
    history_read: ({ since }) => Promise.resolve(timeline.page(since)),
    tools_list: () => Promise.resolve(structuredClone(MENU_TOOLS) as MenuTool[]),
    edit_call: ({ tool, input, label, confirmed, based_on }) => {
      if (tool === 'split_part') splitting.starts(String((input as { part?: unknown }).part));
      const refused = editable(tool, based_on);
      if (refused) {
        return refused;
      }
      // The build's change holds the workspace until the user decides (AD-16).
      if (staged) {
        const held = refusal(tool, 'DENIED', 'an AI turn holds the workspace: accept or reject its change first');
        return Promise.resolve({ revision, result: held.result });
      }
      // A `confirm` tool needs the user's click on its own dialog (F-209).
      if (!confirmed && MENU_TOOLS.some((listed) => listed.name === tool && listed.risk === 'confirm')) {
        return Promise.resolve({ revision, result: refusal(tool, 'DENIED', `${tool} needs the user's OK first`).result });
      }
      if (VARIANTS.includes(tool)) {
        if (tool !== 'change_variant' && !versions.keepNew(modelNow(), 'left')) return fail('version_not_kept', 'the folder cannot be written');
        const change = versions.propose(tool, input as Record<string, unknown>, modelNow());
        if (!('model' in change)) return Promise.resolve({ revision, result: refusal(tool, 'INVALID_INPUT', change.message, { field: change.field }).result });
        commit(change.model, label);
        return Promise.resolve({ revision, result: { ok: true, measure: change.measure, warnings: [], affected: [], rebuilt: [], moves: [], error: null } });
      }
      const proposed = proposeEdit(tool, input, modelNow(), editContext());
      const { model, result } = proposed;
      if (!model || !state.project) {
        // F-214: a part's failure starts the search for its fixes; another refusal ends the one before.
        dropFixes();
        if (!model && proposed.failed && result.error) {
          searchFixes(result.error, label, { tool, input: input as Record<string, unknown>, after: proposed.failed });
        }
        publish();
        return Promise.resolve({ revision, result });
      }
      // F-212: what a hand edit adds or words anew is the user's.
      if (tool === 'set_decisions') own.add(own.anew(decided, model.decided ?? []));
      const was = modelNow();
      commit(model, label);
      const { part, set } = (input ?? {}) as { part?: string; set?: { component?: string } };
      swapped = tool === 'set_feature' && part && set?.component ? { part, is: set.component, revision: state.project.revision } : null;
      if (tool === 'record_print' || tool === 'record_plate') {
        // F-114: what is printed is kept by itself, and the print counts also when that fails.
        const before = new Set(was.parts.flatMap((part) => part.prints.map(({ id }) => id)));
        const made = state.parts.flatMap((part) => part.prints.map(({ id }) => id)).filter((id) => !before.has(id));
        if (versions.keepNew(was, 'printed')) versions.printed(was, made);
        else result.warnings.push({ code: 'VERSION_NOT_KEPT', message: 'the folder cannot be written' });
        publish();
      }
      return Promise.resolve({ revision, result });
    },
    edit_calls: ({ calls, label, based_on }) => {
      const refused = calls.map(({ tool }) => editable(tool, based_on)).find((why) => why !== null);
      if (refused) {
        return refused;
      }
      if (staged) {
        const held = refusal(calls[0]?.tool ?? '', 'DENIED', 'an AI turn holds the workspace: accept or reject its change first');
        return Promise.resolve({ revision, result: held.result });
      }
      const { model, result } = proposeAll(calls, modelNow(), editContext());
      // Several calls start no search for fixes, as in the core.
      dropFixes();
      if (model) commit(model, label);
      else publish();
      return Promise.resolve({ revision, result });
    },
    selection_set: ({ target, add }) => {
      if (state.recovery) {
        return fail('recovery_waiting', 'decide about the recovered edits first');
      }
      if (!state.project) {
        return fail('no_project', 'no project is open');
      }
      const selected = mockSelect(target, state.meshes);
      if ('code' in selected) {
        return Promise.reject(selected);
      }
      // As the core: together, those not selected yet join, and all of them leave.
      const same = (a: Selected, b: Selected) => JSON.stringify(a) === JSON.stringify(b);
      const others = state.selection.filter((s) => !selected.some((one) => same(s, one)));
      const missing = selected.filter((one) => !state.selection.some((s) => same(s, one)));
      state.selection = !add ? selected : missing.length === 0 ? others : [...state.selection, ...missing];
      return applied();
    },
    selection_clear: () => {
      state.selection = [];
      return applied();
    },
    read_call: ({ tool, input }) => {
      if (state.recovery) {
        return fail('recovery_waiting', 'decide about the recovered edits first');
      }
      if (!state.project) {
        return fail('no_project', 'no project is open');
      }
      if (readFailure) {
        return Promise.reject(readFailure);
      }
      if (tool === 'suggest_joints') {
        return Promise.resolve(suggestJoints(input as Record<string, unknown>, modelNow()));
      }
      if (tool === 'find_ready_parts') {
        const answer = formRefusal ?? mockReadyParts(input as Parameters<typeof mockReadyParts>[0], modelNow());
        if ('message' in answer) return Promise.resolve(readyRefusal(tool, answer as ReadyRefusal).result);
        return Promise.resolve({ ok: true, measure: answer, warnings: [], affected: [], rebuilt: [], moves: [], error: null });
      }
      if (tool === 'suggest_material') {
        const question = input as FilamentQuestion;
        const made = state.parts.find((p) => p.id === question.part)?.made_for ?? state.project.made_for;
        const measure = mockSuggestMaterial(question, materials.view(), mockMachine(question, made, printers.view()));
        return Promise.resolve({ ok: true, measure: { ...measure }, warnings: [], affected: [], rebuilt: [], moves: [], error: null });
      }
      if (tool === 'explain_value') {
        const { defaultOf } = editContext();
        const model = modelNow();
        return Promise.resolve(
          mockExplain(input as WhyQuestion, {
            parts: state.parts,
            parameters: state.parameters,
            points: (part) => pointsOf(part, model, defaultOf),
            table: (part) => tableOf(part.made_for, model.pins ?? {}, defaultOf),
            fitSource: (part, uses) => fitSource(part.made_for!.target!, model.pins?.[part.made_for!.name], fitLibrary(), uses),
            step: (wanted) => timeline.newest(wanted),
          }),
        );
      }
      if (tool !== 'measure' && tool !== 'measure_cut') {
        return Promise.resolve({
          ok: false,
          measure: {},
          warnings: [],
          affected: [],
          rebuilt: [],
          moves: [],
          error: { code: 'DENIED', message: `${tool} is not a read`, tool, fixes: [] },
        });
      }
      return Promise.resolve(mockMeasure(input, boxes, state.places));
    },
    model_sizes: ({ part, reference }) => {
      const [own, shown] = [state.parts.find((p) => p.id === part), state.meshes.find((m) => m.part === part)];
      if (!own || !shown) return Promise.resolve([]);
      const faces = shown.bodies.flatMap((body) => body.faces.flat());
      const { defaultOf } = editContext();
      const points = pointsOf(own, modelNow(), defaultOf);
      return Promise.resolve(mockSizes(own, reference, faces, state.parameters, (feature) => mockWorked(feature, points)));
    },
    export_sizes: ({ part }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      const shown = state.meshes.some((m) => m.part === part && m.bodies.length > 0);
      return shown ? Promise.resolve(structuredClone(MOCK_EXPORT_SIZES)) : fail('export_sizes', 'the part has no body to export');
    },
    export_show: ({ file }) => {
      if (!state.project) return fail('no_project', 'no project is open');
      return file.startsWith('exports/') ? Promise.resolve(null) : fail('not_an_exported_file', "it is not a file of the project's exports/");
    },
    export_call: ({ tool, input, confirmed }) => {
      if (state.recovery) {
        return fail('recovery_waiting', 'decide about the recovered edits first');
      }
      if (!state.project) {
        return fail('no_project', 'no project is open');
      }
      if (tool === 'export_shopping_list') {
        const { format } = input as { format: string };
        const file = `exports/shopping-list.${format}`;
        tellExport(tool, null, format, file, null);
        publish();
        const row_count = state.shopping.printed.length + state.shopping.bought.length;
        return Promise.resolve({ ok: true, measure: { file, bytes: 7_412, row_count }, warnings: [], affected: [], rebuilt: [], moves: [], error: null });
      }
      if (tool === 'export_plate') return exportPlate(input as { plate: number; open?: boolean });
      if (tool === 'export_test_piece') return exportTestPiece(input as TestPieceChoice & { open?: boolean });
      if (tool === 'start_print') return startPrint(input as PrintOf & { job: string });
      const opens = tool === 'open_in_slicer';
      if (tool !== 'export' && tool !== 'export_slicer_3mf' && !opens) {
        return fail('not_an_export', `${tool} is not an export`);
      }
      // F-209: it leaves the project, so the button that says so is the click.
      if (opens && !confirmed) {
        return Promise.resolve(refusal(tool, 'DENIED', `${tool} waits for the user's click`, {}).result);
      }
      const { part, format, face } = input as { part?: string; format?: string; face?: string };
      if (part === undefined) return exportAssembly();
      if (!state.parts.some((p) => p.id === part)) {
        return Promise.resolve(refusal(tool, 'INVALID_INPUT', `there is no part "${part}"`, { field: 'part' }).result);
      }
      // The core's version is a hash; the model's revision stands in for it.
      const version = modelRevision.toString(16).padStart(8, '0');
      // D-03: the file is called as the part is.
      const { name } = state.parts.find((p) => p.id === part) as PartView;
      const fine = mockResolutionTag(state.project.resolution.now, format ?? null);
      if (tool === 'export') {
        // F-703: the outline of a face, whose name the file has too.
        const of = face === undefined ? '' : `-${face.replaceAll('.', '-')}`;
        const outline = face === undefined ? null : mockOutline(face);
        const measure = {
          // The resolution is only for what has triangles of its own.
          file: `exports/${name}-${version}${of || (format === 'glb' ? '' : fine)}.${format}`,
          version,
          bytes: 48_213,
          ...(outline ? { outline } : {}),
        };
        // A face of a feature on top is of a part that is more than a sheet.
        const warnings = outline && outline.thickness_mm === undefined ? [{ code: 'NOT_A_PLATE', part, message: `${part} is not the same all the way through` }] : [];
        tellExport(tool, part, format ?? null, measure.file, null);
        publish();
        return Promise.resolve({ ok: true, measure, warnings, affected: [part], rebuilt: [], moves: [], error: null });
      }
      // F-509: the slicer's 3MF goes on the plate of the part's target, and
      // the answer names the target and the settings it suggests.
      const made = state.parts.find((p) => p.id === part)?.made_for ?? null;
      if (!made) {
        const why = `${part} is made for no printer, so the file has no plate to go on; set the project's target with set_target`;
        return Promise.resolve(refusal(tool, 'INVALID_INPUT', why, { field: 'part' }).result);
      }
      if (!made.target) {
        const why = `the target ${made.name} that ${part} is made for cannot be used: ${made.error ?? 'it does not read'}; set it again with set_target`;
        return Promise.resolve(refusal(tool, 'INVALID_INPUT', why, { field: 'part' }).result);
      }
      const { printer, nozzle_mm, material, plate } = made.target;
      // F-509: a slicer that does not open the file is a warning; the file stays.
      const opened = opens ? slicer.open() : null;
      const measure = {
        ...(opened && 'slicer' in opened ? { slicer: opened.slicer } : {}),
        file: `exports/${name}-${version}${fine}-print.3mf`,
        version,
        bytes: 48_213,
        target: made.name,
        made_for: [printer.name, `${nozzle_mm} mm nozzle`, material.name, plate.name].join(' · '),
        settings: MOCK_SLICER_SETTINGS,
        // F-900: the user prints the part with supports.
        ...(state.checks.find((c) => c.part === part)?.accepted.some((a) => a.supports) ? { supports: true } : {}),
        ...(slicerMoves ? { slicer_move_mm: slicerMoves } : {}),
      };
      const warnings: { code: string; part: string; message: string }[] = [];
      if (misfitReason) warnings.push({ code: 'DOES_NOT_FIT', part, message: misfitReason });
      if (slicerMoves) warnings.push({ code: 'MOVED_INTO_THE_WAY', part, message: `the slicer moves what it opens to the middle of the plate, and part "${part}" then lies where the printer cannot print` });
      if (opened && 'why' in opened) {
        const message = `the file is written, but no slicer opened it: ${opened.why}`;
        warnings.push({ code: 'SLICER_NOT_OPENED', part, message });
      }
      // F-900: the file holds the part's version, so it can be Print-ready.
      const exported = state.parts.find((p) => p.id === part) as PartView;
      const sizes = drawnSizes(pointsOf(exported, modelNow(), editContext().defaultOf));
      prepare(lifecycleFacts, exported, state.parameters, sizes, liesKey(laid[part]));
      tellExport(tool, part, null, measure.file, opened && 'slicer' in opened ? opened.slicer : null);
      publish();
      return Promise.resolve({ ok: true, measure, warnings, affected: [part], rebuilt: [], moves: [], error: null });
    },
    fit_table_correct: ({ part, label, based_on }) => {
      const refused = editable('apply_calibration', based_on);
      if (refused) return refused;
      const context = editContext();
      const parts = state.parts.map((p) => settled(p, state.parameters));
      const found = mockCorrection(part, { ...context, parts, pins, feedback });
      const why = 'why' in found ? found.why : (found.measure.no_fit_table ?? null);
      if ('why' in found || !found.table) {
        return Promise.resolve({ revision, result: refusal('propose_fit_correction', 'INVALID_INPUT', why ?? '', { part, field: 'part' }).result });
      }
      const { table, measure } = found;
      // The library keeps the corrected table, then the project moves to it (AD-13).
      calibrated.set(`${table.printer} ${table.material}`, table);
      return answers.edit_call({ tool: 'apply_calibration', input: { targets: measure.fit_table?.targets }, label, confirmed: true, based_on });
    },
    edit_preview: ({ tool, input, based_on }) => {
      const refused = editable(tool, based_on);
      return refused ?? Promise.resolve(proposeEdit(tool, input, modelNow(), editContext()).result);
    },
    edit_calls_preview: ({ calls, based_on }) => {
      const refused = calls.map(({ tool }) => editable(tool, based_on)).find((why) => why !== null);
      if (refused) {
        return refused;
      }
      const { model, result } = proposeAll(calls, modelNow(), editContext());
      return Promise.resolve({ result, preview: model && previewOf(model) });
    },
    split_joints: ({ calls, based_on, part, cut, comes_apart }) => {
      const refused = calls.map(({ tool }) => editable(tool, based_on)).find((why) => why !== null);
      if (refused) {
        return refused;
      }
      const { result } = proposeAll(calls, modelNow(), editContext());
      if (!result.ok) return Promise.resolve(result);
      const found = mockJointsAt((result.measure as unknown as SplitMeasure).joints, cut, comes_apart);
      if (!found) return Promise.resolve(refusal('split_part', 'INVALID_INPUT', `no two pieces of ${part} are joined at the cut ${cut}`, { part, field: 'cut' }).result);
      return Promise.resolve({ ok: true, measure: { ...found }, warnings: [], affected: [], rebuilt: [], moves: [], error: null });
    },
  };

  /** The test piece of `choice` as the window shows it, or why there is none (F-513). */
  function testPiece(choice: TestPieceChoice): TestPieceView {
    const { defaultOf } = editContext();
    const trial = mockTrial(choice, state.parts, (part) => pointsOf(part, modelNow(), defaultOf));
    const target = state.parts.find((p) => p.id === choice.part)?.made_for?.target;
    const none = { blocks: [], tries: [], others: [], left_out: null, made_for: null };
    if ('why' in trial) return { ...none, error: refusal('export_test_piece', 'INVALID_INPUT', trial.why, { field: trial.field }).result.error };
    if (!target) return { ...none, error: refusal('export_test_piece', 'INVALID_INPUT', 'the part is made for no printer and material yet; set a target first (F-800)', { field: 'part' }).result.error };
    return mockTestPiece(trial, [target.printer.name, `${target.nozzle_mm} mm nozzle`, target.material.name, target.plate.name].join(' · '));
  }

  /** What the test piece whose form is open is made for, and its mass, for the slicer. */
  function triedMass(): { target: TargetView; mass_g: number } | null {
    const target = state.parts.find((p) => p.id === trying?.part)?.made_for?.target;
    const piece = trying && target ? testPiece(trying) : null;
    return piece && target && piece.error === null ? { target, mass_g: mockBlockMass(piece) } : null;
  }

  /** `export_test_piece` (F-513): the blocks on one plate as a 3MF, opened in the slicer when asked. */
  function exportTestPiece({ open: opens = false, ...choice }: TestPieceChoice & { open?: boolean }): Promise<EditResult> {
    const tool = 'export_test_piece';
    const piece = testPiece(choice);
    if (piece.error) return Promise.resolve({ ok: false, measure: {}, warnings: [], affected: [], rebuilt: [], moves: [], error: piece.error });
    const opened = opens ? slicer.open() : null;
    const by = opened && 'slicer' in opened ? opened.slicer : null;
    const version = mockHandle(JSON.stringify(piece.tries)).slice(0, 8);
    const measure = {
      ...(by === null ? {} : { slicer: by }),
      blocks: piece.blocks.map(({ part, feature, size_mm }) => ({ part, ...(feature === null ? {} : { feature }), size_mm })),
      tries: piece.tries.map(({ part, feature }) => ({ part, feature })),
      file: `exports/test-piece-${choice.feature}-${version}-print.3mf`,
      version,
      bytes: 21_480,
      target: state.parts.find((p) => p.id === choice.part)!.made_for!.name,
      made_for: piece.made_for,
      settings: MOCK_SLICER_SETTINGS,
    };
    const warnings: ToolWarning[] = [];
    if (piece.left_out) warnings.push({ code: 'OTHER_SIDE_LEFT_OUT', part: piece.left_out.part, feature: piece.left_out.feature, message: `${piece.left_out.feature} is made for another printer or material` });
    if (opened && 'why' in opened) warnings.push({ code: 'SLICER_NOT_OPENED', message: `the file is written, but no slicer opened it: ${opened.why}` });
    const parts = piece.blocks.map(({ part, feature }) => ({ part, features: feature === null ? [] : [feature] }));
    timeline.exported({ kind: 'export', tool, format: null, file: measure.file, slicer: by, at: RECORDED_AT, parts });
    publish();
    return Promise.resolve({ ok: true, measure, warnings, affected: parts.map(({ part }) => part), rebuilt: [], moves: [], error: null });
  }

  /** `start_print` (F-807): the job the print dialog shows, in Bambu Connect. */
  function startPrint({ job: id, ...of }: PrintOf & { job: string }): Promise<EditResult> {
    const tool = 'start_print';
    const job = state.print?.job;
    if (!job || job.id !== id || JSON.stringify(state.print!.of) !== JSON.stringify(of)) {
      const why = 'the print dialog does not show this job any more; slice it again';
      return Promise.resolve(refusal(tool, 'INVALID_INPUT', why, { field: 'job' }).result);
    }
    const plate = 'plate' in of ? state.build_plates.plates.find((p) => p.number === of.plate)! : null;
    const names = plate ? [...new Set(plate.pieces.map((p) => p.part))] : [(of as { part: string }).part];
    const part = plate ? null : (state.parts.find((p) => p.id === names[0]) as PartView);
    const sent = slicer.send();
    const to = 'to' in sent ? sent.to : null;
    const file = `exports/${plate ? `plate-${plate.number}` : part!.name}-${modelRevision.toString(16).padStart(8, '0')}-print.gcode.3mf`;
    const measure = {
      ...(to === null ? {} : { sent_to: to }),
      file,
      bytes: 412_300,
      printer: job.profile.printer,
      filament: job.profile.filament,
      time_s: job.time_s,
      grams: job.grams,
    };
    const warnings = 'why' in sent ? [{ code: 'PRINT_NOT_SENT', message: `the file is written, but nothing opened it: ${sent.why}` }] : [];
    // F-900: the file holds what is printed, so it is Print-ready.
    if (part) prepare(lifecycleFacts, part, state.parameters, drawnSizes(pointsOf(part, modelNow(), editContext().defaultOf)), liesKey(laid[part.id]));
    else lifecycleFacts.plates.add(mockPlateKey(plates.find((p) => p.number === plate!.number)!, drawnNow()));
    const parts = names.map((name) => ({ part: name, features: [] }));
    timeline.exported({ kind: 'export', tool, format: null, file, slicer: to, at: RECORDED_AT, parts });
    publish();
    return Promise.resolve({ ok: true, measure, warnings, affected: names, rebuilt: [], moves: [], error: null });
  }

  /** `export` of the whole assembly as glTF (F-703): what stands nowhere is left out and named. */
  function exportAssembly(): Promise<EditResult> {
    const { parts, places } = state;
    const standing = places.filter((place) => !place.error && !place.waits);
    if (standing.length === 0) return Promise.resolve(refusal('export', 'INVALID_INPUT', 'no part stands anywhere yet: name one, or place the parts with place_part', { field: 'part' }).result);
    const version = mockHandle(JSON.stringify([modelRevision, standing])).slice(0, 8);
    const measure = { file: `exports/assembly-${version}.glb`, version, bytes: 1_204_880 };
    const missing = parts.filter((part) => part.piece === undefined && !standing.some((place) => place.part === part.id));
    const warnings = missing.length === 0 ? [] : [{ code: 'NOT_PLACED', message: `the file is without ${missing.map(({ id }) => id).join(', ')}` }];
    tellExport('export', null, 'glb', measure.file, null);
    publish();
    const affected = [...new Set(standing.map(({ part }) => part))];
    return Promise.resolve({ ok: true, measure, warnings, affected, rebuilt: [], moves: [], error: null });
  }

  /** `export_plate` (F-511): the plate's 3MF, opened in the slicer when asked. */
  function exportPlate({ plate: number, open: opens = false }: { plate: number; open?: boolean }): Promise<EditResult> {
    const tool = 'export_plate';
    const plate = state.build_plates.plates.find((p) => p.number === number);
    if (!plate) return Promise.resolve(refusal(tool, 'INVALID_INPUT', `there is no plate ${number}`, { field: 'plate' }).result);
    if (plate.printable !== true) {
      return Promise.resolve(refusal(tool, 'CHECK_FAILED', `plate ${number} cannot be printed as it is: move its pieces apart`, { field: 'plate' }).result);
    }
    const sized = drawnNow();
    const key = mockPlateKey(plates.find((p) => p.number === number)!, sized);
    const version = mockHandle(key).slice(0, 8);
    const opened = opens ? slicer.open() : null;
    const { printer, nozzle_mm, material, plate: bed } = plate.target;
    const measure = {
      ...(opened && 'slicer' in opened ? { slicer: opened.slicer } : {}),
      plate: number,
      piece_count: plate.pieces.length,
      file: `exports/plate-${number}-${version}${mockResolutionTag(state.project?.resolution.now ?? 'fine', '3mf')}-print.3mf`,
      version,
      bytes: 48_213 * plate.pieces.length,
      target: state.parts.find((p) => p.id === plate.pieces[0]!.part)!.made_for!.name,
      made_for: [printer.name, `${nozzle_mm} mm nozzle`, material.name, bed.name].join(' · '),
      settings: MOCK_SLICER_SETTINGS,
      ...(plate.supports ? { supports: true } : {}),
      ...(plate.in_slicer ? { slicer_move_mm: plate.in_slicer.move_mm } : {}),
    };
    const warnings: { code: string; part?: string; message: string }[] = [];
    if (plate.pieces.some((p) => p.in_the_way.length > 0)) warnings.push({ code: 'PIECES_TOO_NEAR', message: 'two pieces lie nearer to each other than a slicer puts them' });
    for (const { part, copy } of plate.in_slicer?.in_the_way ?? []) {
      warnings.push({ code: 'MOVED_INTO_THE_WAY', part, message: `the slicer moves what it opens to the middle of the plate, and part "${part}", piece ${copy}, then lies where the printer cannot print` });
    }
    if (opened && 'why' in opened) warnings.push({ code: 'SLICER_NOT_OPENED', message: `the file is written, but no slicer opened it: ${opened.why}` });
    lifecycleFacts.plates.add(key);
    const parts = [...new Set(plate.pieces.map((p) => p.part))].map((part) => ({ part, features: [] }));
    timeline.exported({ kind: 'export', tool, format: null, file: measure.file, slicer: opened && 'slicer' in opened ? opened.slicer : null, at: RECORDED_AT, parts });
    publish();
    return Promise.resolve({ ok: true, measure, warnings, affected: parts.map(({ part }) => part), rebuilt: [], moves: [], error: null });
  }

  /** Makes `model` the committed one, as one undo step named `label`. */
  function commit(model: Model, label: string): void {
    steps = { undo: [modelNow(), ...steps.undo], redo: [] };
    state.history = { ...state.history, undo: [label, ...state.history.undo], redo: [] };
    showModel(withCauses(modelNow(), model, label, editContext().defaultOf));
    tell(steps.undo[0]!, modelNow(), label, undefined, undefined, model.recorded);
    modelRevision += 1;
    if (state.project) state.project = { ...state.project, revision: modelRevision, saved: false };
    publish();
  }

  /** Why a hand edit cannot be sent now, as the core's command refuses it, or `null`. */
  function editable(tool: string, based_on: number): Promise<never> | null {
    if (state.recovery) {
      return fail('recovery_waiting', 'decide about the recovered edits first');
    }
    if (!state.project) {
      return fail('no_project', 'no project is open');
    }
    if (!EDITS.includes(tool)) {
      return fail('not_an_edit', `${tool} does not change the model`);
    }
    const waits = comparisonWaits();
    if (waits) return waits;
    if (based_on !== modelRevision) {
      return fail('stale', `the command was made on revision ${based_on}, but the model is at ${modelRevision} now`);
    }
    return null;
  }

  // A model connected from the start is a change of its own, as in the
  // core: the window's first snapshot names it.
  if (model) publish();

  return {
    calls,
    pickFolder(folder) {
      picked = folder;
    },
    fullFolder(full) {
      versions.full = full;
    },
    breakVersion(id, error) {
      versions.break(id, error);
      publish();
    },
    slow(command, ms) {
      delays.set(command, ms);
    },
    hold(command) {
      let release = () => {};
      const held = new Promise<void>((resolve) => (release = resolve));
      holds.set(command, held);
      return () => {
        // A later hold of the same command stands.
        if (holds.get(command) === held) holds.delete(command);
        release();
      };
    },
    holdHistory() {
      const go = timeline.hold();
      publish();
      return () => {
        go();
        publish();
      };
    },
    breakHistory(count) {
      timeline.broken = count;
    },
    dropPatches(count) {
      dropping = count;
    },
    connectModel(name) {
      model = name;
      publish();
    },
    scriptReply(script) {
      scripts.push(script);
    },
    pickImage(image) {
      nextImage = image;
    },
    drawPictures(pictures) {
      drawn = pictures;
    },
    connectProgram(name) {
      clients.connect(name);
      publish();
    },
    leaveProgram(name) {
      clients.leave(name);
      if (guest === name) {
        if (replying) endReply(replying.turn, 'failed', { code: 'program_left', detail: `${name} disconnected from the app` });
        guest = null;
      }
      publish();
    },
    programBegins(name, task) {
      guest = name;
      const turn = chatIds + 1;
      const asked: ChatMessage = { ...streaming(chatIds), role: 'user', text: task, state: 'done', model: null, by: name };
      chatIds += 2;
      state.chat = { ...emptyChat(model, abilitiesNow()), draft: state.chat.draft, messages: [asked, streaming(turn)], turn };
      publish();
      streamReply(turn, scripts.shift() ?? { pieces: [], end: 'hang' });
    },
    failPrograms({ error = null, unkept = null }) {
      clients.error = error;
      clients.unkept = unkept;
      publish();
    },
    logConnection(connection) {
      privacy = { ...privacy, connections: [...privacy.connections, { open: false, ...connection }] };
      publish();
    },
    endConnections() {
      privacy = { ...privacy, connections: privacy.connections.map((c) => ({ ...c, open: false })) };
      publish();
    },
    failKeychain(failure) {
      keychainFailure = failure;
    },
    failSettings(failure) {
      settingsFailure = failure;
    },
    addCosts(provider, folder, tokens, cost) {
      costs.addEarlier(provider, folder, tokens, cost);
      publish();
    },
    testModel(tell) {
      tell(benchmark);
      publish();
    },
    closeLibrary(failure) {
      materials.close(failure);
      printers.close(failure);
      components.close(failure);
      // As in the core: the same file keeps the fit calibrations.
      calibrationLibrary = failure && failure.detail;
      publish();
    },
    installApps(apps) {
      slicer.installed = apps;
    },
    installConnect(installed) {
      slicer.connect = installed;
    },
    startSlicer(starts) {
      slicer.starts = starts;
    },
    sliceAs(says) {
      slicing.waits = says === 'waits';
      slicing.leavesBare = says === 'bare';
      slicing.fails = typeof says === 'string' ? null : says;
      publish();
    },
    componentFiles(picks, reading = 'read') {
      Object.assign(componentFiles, { picks, reading });
    },
    drag(step) {
      componentFiles.over(step === 'over');
      if (step === 'drop') componentFiles.take();
      publish();
    },
    endDatasheet(how) {
      componentFiles.ends(how);
      publish();
    },
    pickImport(file) {
      importing = file;
    },
    pickPhoto(picked) {
      photo = picked;
    },
    pickLayout(file) {
      ownLayouts.picks = file;
    },
    putLayoutFile(file, why) {
      ownLayouts.unusable.push({ file, why });
    },
    pickProgram(program) {
      slicer.picks = program;
    },
    startAfter(run) {
      problems.lastRun = run;
      publish();
    },
    saveReportAs(answer) {
      problems.saves = answer;
    },
    checkReportKeys(checked) {
      problems.keysChecked = checked;
    },
    installSlicers(slicers) {
      printers.slicers = slicers;
    },
    breakPrinter(id, error) {
      printers.break(id, error);
      publish();
    },
    setClaudeCode(found, signedIn) {
      claudeCode = { found, signedIn };
    },
    serveModels(offered) {
      localModels = offered;
    },
    detectAs(provider, name, found) {
      detections.set(`${provider} ${name}`, found);
    },
    checkAs(part, results, notChecked = []) {
      if (results === null) {
        found.delete(part);
      } else {
        found.set(part, structuredClone({ results, not_checked: notChecked }));
      }
      publish();
    },
    drawAs(part, bytes, faces, bought = []) {
      const drawn = [{ body: 'main', bytes, faces }, ...bought].map(({ body, bytes, faces }): BodyMesh => {
        const handle = mockHandle(`${part} ${body} ${faces.join()}`);
        meshFiles.set(handle, bytes);
        const triangles = new Uint32Array(bytes)[3] ?? 0;
        return { body, standard_part: body !== 'main', handle, triangles, faces: faces.map((name) => [name]), edges: [] };
      });
      drawnAs.set(part, drawn);
      publish();
    },
    wallAs(part, mm) {
      walls.set(part, mm);
      publish();
    },
    waysAs(part, ways) {
      wayChanges.set(part, structuredClone(ways));
      publish();
    },
    buildOneByOne() {
      const built = (builtParts = new Set<string>());
      return () => {
        const next = state.parts.find((part) => !built.has(part.id));
        if (next) {
          built.add(next.id);
          publish();
        }
        return next !== undefined;
      };
    },
    crashOn(id, error) {
      const part = state.parts.find((p) => p.id === id);
      if (part) {
        const sizes = drawnSizes(pointsOf(part, modelNow(), editContext().defaultOf));
        crashes.set(id, { version: mockVersion(part, state.parameters, sizes), error });
      }
      publish();
    },
    comparing(count) {
      comparing = count;
      publish();
    },
    unreachable(findings) {
      unreachable = findings;
      publish();
    },
    planTried(tried) {
      planTried = tried;
    },
    onTheWay(found) {
      onTheWay = found;
      publish();
    },
    roomless(found) {
      roomless = found;
      publish();
    },
    misfits(found) {
      misfits = found;
    },
    measured(said) {
      measured = said;
      publish();
    },
    balance(said, batteries) {
      balanceSaid = said;
      batteriesOut = batteries ?? null;
      publish();
    },
    saveCouponAs(answer) {
      couponAnswer = answer;
    },
    recent(items, gone = []) {
      recent.fill(items, gone);
      publish();
    },
    folderGone(at, gone) {
      recent.setGone(at, gone);
    },
    failRecent(why) {
      recent.error = why;
      publish();
    },
    firstStart(printable_s) {
      firstRun = { open: true, printer_picked: false, printable_s: null };
      firstTook = printable_s;
      publish();
    },
    failChatSaves(why) {
      chats.saveError = why;
      publish();
    },
    foreignChat() {
      chats.foreign = true;
      publish();
    },
    breakChat(id, why) {
      chats.break(id, why);
      publish();
    },
    dropConnections(count) {
      privacy = { ...privacy, dropped: privacy.dropped + count };
      publish();
    },
    breakSearch(reason) {
      brokenOff = reason;
    },
    optimizeAs(left, reason = null, ways = 1) {
      leftAlone = left;
      optimizeBroken = reason === null ? null : { reason, ways };
    },
    slicerMoves(by) {
      slicerMoves = by;
    },
    misfit(reason) {
      misfitReason = reason;
    },
    refuseForms(refusal) {
      formRefusal = refusal;
    },
    failReads(failure) {
      readFailure = failure;
    },
    failSaves(failure) {
      if (state.project) {
        state.project = { ...state.project, save_error: failure, saved: failure ? false : state.project.saved };
        publish();
      }
    },
    async invoke(command, args) {
      // Arguments cross the IPC as JSON, as Tauri sends them: the core never
      // holds the window's own objects.
      const sent = args === undefined ? {} : (JSON.parse(JSON.stringify(args)) as typeof args);
      calls.push({ command, args: sent ?? {} });
      const answer = answers[command] as Answer<typeof command> | undefined;
      if (!answer) {
        throw new Error(`Command ${String(command)} not found`);
      }
      const delay = delays.get(command);
      if (delay) {
        await new Promise((resolve) => setTimeout(resolve, delay));
      }
      const held = holds.get(command);
      if (held) {
        await held;
      }
      // The core sends the patch, also after a failure, then answers.
      try {
        return await answer((sent ?? {}) as Commands[typeof command]['args']);
      } finally {
        publish();
      }
    },
    image(file) {
      const taken = photo !== null && 'file' in photo && photo.file === file ? photo : null;
      const size = taken?.size_px ?? (importing && 'file' in importing && importing.file === file ? importing.size_px : brought.files[file]?.size_px);
      return size && !lacking.has(file) ? mockImage(size) : Promise.reject(new Error(`no image ${file}`));
    },
    mesh(handle) {
      const file = meshFiles.get(handle);
      return file ? Promise.resolve(file.slice(0)) : Promise.reject(new Error(`no mesh ${handle}`));
    },
    listen<E extends EventName>(event: E, handler: (payload: Events[E]) => void) {
      if (event === 'agent:stream') {
        const pieces = handler as (piece: Piece) => void;
        pieceHandlers.add(pieces);
        return Promise.resolve(() => pieceHandlers.delete(pieces));
      }
      if (event !== 'state:patch') {
        return Promise.resolve(() => {});
      }
      const wrapped = handler as (patch: Patch) => void;
      handlers.add(wrapped);
      return Promise.resolve(() => handlers.delete(wrapped));
    },
  };
}
