// The flag on parts built on default fits, and `apply_calibration`, for
// the mocked core (F-501). The core derives the flag from the model and
// the library on each publish (crates/acw-app/src/fit_flag.rs) and sizes
// every hole by kind and every joint's female end with the rules engine
// (crates/acw-tools/src/calibration.rs). The mock knows the sizes of the
// heat inserts and a few bearings, and comes close for the other kinds.
import type {
  CalibrationMeasure,
  CalibrationSize,
  FeatureView,
  FitFlag,
  FitTableView,
  FitValue,
  MadeFor,
  MaterialView,
  PartView,
  TargetView,
  ToolWarning,
} from './types';

/** The calibrated or corrected table each target pins, by its name in targets.lock; a target missing here pins its default (AD-13). */
export type Pins = Record<string, FitTableView>;

/** Each feature's own correction from a print, by `part/feature`: mm per side, and the size it was made at (F-904). */
export type Corrections = Record<string, { per_side: number; at_mm: number }>;

/** What the flag and the move read of the library. */
export interface Library {
  /** The user's tables, by `printer material`: calibrations, and default tables corrected from prints (F-904). */
  calibrated: Map<string, FitTableView>;
  materials: Pick<MaterialView, 'id' | 'values' | 'fit_material'>[];
}

/** What `apply_calibration` changes: the targets of the parts and the project, and what they pin. */
export interface Calibrated {
  parts: PartView[];
  made_for: MadeFor | null;
  pins?: Pins;
}

/** Whether a feature takes numbers from its part's fit table, as the core's rebuild does. */
export function takesFits(feature: FeatureView): boolean {
  if (feature.suppressed) return false;
  const { kind, inputs } = feature;
  switch (kind) {
    case 'hole':
      return inputs.kind !== undefined && inputs.kind !== 'plain';
    case 'pin':
    case 'alignment_pin':
      return inputs.end === 'hole';
    case 'dovetail':
      return inputs.end === 'slot';
    case 'snap_fit':
      return inputs.end === 'catch';
    case 'split_joint':
      return inputs.end === 'socket' || inputs.shape === 'tab' || inputs.shape === 'catch';
    default:
      return false;
  }
}

/** The material whose fit tables a target builds with: a material the user added builds with those of a built-in one. */
export function fitKey(target: TargetView, library: Library): string {
  return library.materials.find((m) => m.id === target.material.id)?.fit_material ?? target.material.id;
}

/** Whether a calibration has not measured `value`, nor two holes beside it, as `FitTable::knows` says of any other. */
const isOpen = (table: FitTableView, value: FitValue): boolean =>
  table.calibrated && ['peg_room', 'default'].includes(table.not_measured[value] ?? '');

/** Whether the user's own print decides `value`, as `FitTable::knows` says. */
export const knows = (table: FitTableView, value: FitValue): boolean => table.calibrated && !isOpen(table, value);

/** Where the numbers of a target's `table` come from, as the core names it, for those that use the values `uses`; without a table it is the target's default. */
export function fitSource(target: TargetView, table: FitTableView | undefined, library: Library, uses: FitValue[] = []): string {
  const open = table !== undefined && uses.some((value) => isOpen(table, value));
  const from = open ? 'estimated' : table?.calibrated ? 'calibrated' : table?.corrected ? 'corrected' : 'default';
  return `${from}:${target.printer.id}/${fitKey(target, library)}`;
}

/** The library's calibration for a target's printer and material. */
export function calibrationOf(target: TargetView, library: Library): FitTableView | undefined {
  return library.calibrated.get(`${target.printer.id} ${fitKey(target, library)}`);
}

/**
 * What a target that `set_target` pins anew holds as its fit table: the
 * library's calibration where there is one, as the core pins it.
 */
export function pinnedNew(made: MadeFor, library: Library): { made: MadeFor; table: FitTableView | null } {
  const table = made.target && calibrationOf(made.target, library);
  if (!made.target || !table) return { made, table: null };
  return { made: { ...made, target: { ...made.target, calibrated: table.calibrated } }, table };
}

const VALUES: FitValue[] = ['press', 'sliding', 'loose', 'hole_shrink'];

export function sameTable(a: FitTableView | undefined, b: FitTableView): boolean {
  return (
    a !== undefined &&
    a.press_mm === b.press_mm &&
    a.sliding_mm === b.sliding_mm &&
    a.loose_mm === b.loose_mm &&
    a.hole_shrink_mm === b.hole_shrink_mm &&
    VALUES.every((value) => a.not_measured[value] === b.not_measured[value])
  );
}

/** The library's calibration a target can move to, or `null`: there is none, or the target pins it already. */
function otherCalibration(made: MadeFor, library: Library, pins: Pins): FitTableView | null {
  const target = made.target;
  const table = target && calibrationOf(target, library);
  if (!table) return null;
  // A project never gives up a value that was measured, for one that was not.
  const pinned = pins[made.name];
  if (pinned ? VALUES.some((value) => knows(pinned, value) && !knows(table, value)) : target.calibrated && !table.calibrated) return null;
  return sameTable(pins[made.name], table) ? null : table;
}

/** Each target something is made for, once, in the order of targets.lock. */
function inUse(model: Pick<Calibrated, 'parts' | 'made_for'>): MadeFor[] {
  const made = [model.made_for, ...model.parts.map((p) => p.made_for)].filter((m): m is MadeFor => m !== null);
  return [...new Map(made.map((m) => [m.name, m])).values()].sort((a, b) => (a.name < b.name ? -1 : 1));
}

/**
 * The part's flag, as `fit_flag::flags` gives it: `null` for a part with
 * no fit-table number, or one whose target pins the library's calibration.
 */
export function mockFitFlag(part: PartView, model: Calibrated, library: Library, corrections: Corrections = {}): FitFlag | null {
  const pins = model.pins ?? {};
  const made = part.made_for;
  const target = made?.target;
  if (!made || !target) return null;
  // A hole with a correction of its own takes nothing from another table, unless the correction waits (F-904).
  const own = (feature: FeatureView) => corrections[`${part.id}/${feature.id}`]?.at_mm === um(basisOf(feature)?.design ?? 0);
  const features = part.features.filter((f) => takesFits(f) && !own(f));
  if (features.length === 0) return null;
  const table = otherCalibration(made, library, pins);
  // A calibration that lacks a value is only behind the features that use it.
  const pinned = pins[made.name];
  const lacks = (feature: FeatureView) => VALUES.filter((value) => pinned && isOpen(pinned, value) && usesOf(feature).includes(value));
  const open = VALUES.filter((value) => features.some((f) => lacks(f).includes(value)));
  if (target.calibrated && !table && open.length === 0) return null;
  const key = fitKey(target, library);
  return {
    features: features.filter((f) => table !== null || open.length === 0 || lacks(f).length > 0).map((f) => f.id),
    fit_source: fitSource(target, pinned, library, open),
    open,
    material: library.materials.find((m) => m.id === key)?.values?.name ?? key,
    calibrated: target.calibrated && open.length === 0,
    ready: table ? inUse(model).flatMap((m) => (otherCalibration(m, library, pins) === table ? [m.name] : [])) : [],
    ready_corrected: table !== null && !table.calibrated,
  };
}

/** The hole each heat insert asks for, by thread (crates/acw-rules/data/standard/inserts.toml). */
const INSERT_HOLE_MM: Record<string, number> = { M2: 3.2, 'M2.5': 4.0, M3: 4.0, M4: 5.6, M5: 6.4, M6: 8.0 };

/** The outer diameter of a bearing, by its number without the capping (crates/acw-rules/data/standard/bearings.toml). */
const BEARING_MM: Record<string, number> = { '623': 10, '624': 13, '625': 16, '626': 19, '608': 22, '688': 16, '6800': 19 };

/** The tap drill of a thread, its diameter less its pitch, and the width across its nut's flats: what their holes are named by (`HoleSize::held_mm` in acw-rules). */
const DRILL_MM: Record<string, number> = { M2: 1.6, 'M2.5': 2.05, M3: 2.5, M4: 3.3, M5: 4.2, M6: 5, M8: 6.75 };
const FLATS_MM: Record<string, number> = { M2: 4, 'M2.5': 5, M3: 5.5, M4: 7, M5: 8, M6: 10, M8: 13 };

/** A dovetail's width at the face for its depth, where the design gives none (crates/acw-rules/src/joint.rs). */
const DOVETAIL_WIDTH_PER_DEPTH = 4;

/** The coupon's steel pin, at which a table's hole shrink is measured (`acw-rules`, fit.rs). */
const PEG_MM = 6;

/** Bambu Studio's hole compensation at a diameter, per side (`acw-rules`, fit.rs). */
const compensation = (d: number) => Math.min(Math.max(0.23415 - 0.008 * d, 0.088), 0.22);

/** A table with what a print added to its hole shrink, the same at every size (`FitTable::hole_shrink_even_mm` in acw-rules). */
export interface Shrink {
  hole_shrink_mm: number;
  hole_shrink_even_mm?: number;
}

/** A table's hole shrink per side at the diameter `d`, scaled from the coupon's. */
export const shrinkAt = ({ hole_shrink_mm, hole_shrink_even_mm: even = 0 }: Shrink, d: number) =>
  Math.max(((hole_shrink_mm - even) * compensation(d)) / compensation(PEG_MM) + even, 0);

/** The hole a heat insert of `size` asks for, before any shrink. */
const insertHole = (size: string): number | null => INSERT_HOLE_MM[size.split('x')[0] ?? ''] ?? null;

/** A size kept to the micrometre, as the rules engine keeps it. */
export const um = (mm: number) => Math.round(mm * 1000) / 1000;

/** What a feature's fit rests on: its size without a fit value, and the value. */
interface Basis {
  kind: string;
  size: string | null;
  sized: boolean;
  /** Its size runs from wall to wall: a lap's and a scarf's socket have one wall. */
  measurable: boolean;
  /** The size before any fit value. */
  bare: number;
  /** The size the design gives it, by which its correction is kept (F-904). */
  design: number;
  value: FitValue;
}

/** The values of the fit table that size a feature: a nut's pocket takes two (`HoleSize::uses` in acw-rules). */
function usesOf(feature: FeatureView): FitValue[] {
  const basis = basisOf(feature);
  if (!basis?.sized) return [];
  return basis.kind === 'captive_nut' ? ['loose', 'hole_shrink'] : [basis.value];
}

const number = (value: unknown, otherwise: number): number => (typeof value === 'number' ? value : otherwise);

function basisOf(feature: FeatureView): Basis | null {
  const { kind, inputs } = feature;
  if (kind === 'hole' && !feature.suppressed && (inputs.kind ?? 'plain') === 'plain') {
    const bare = number(inputs.diameter_mm, 0);
    return { kind: 'plain', size: null, sized: false, measurable: true, bare, design: bare, value: 'hole_shrink' };
  }
  if (!takesFits(feature)) return null;
  const fit = inputs.fit === 'press' || inputs.fit === 'loose' ? inputs.fit : 'sliding';
  if (kind !== 'hole') {
    const measurable = inputs.shape !== 'lap' && inputs.shape !== 'scarf';
    const unnamed = kind === 'dovetail' ? DOVETAIL_WIDTH_PER_DEPTH * number(inputs.depth_mm, 1) : 4;
    const bare = number(inputs.diameter_mm ?? inputs.width_mm, unnamed);
    return { kind, size: null, sized: true, measurable, bare, design: bare, value: fit };
  }
  const size = String(inputs.size);
  const thread = Number(size.replace(/^M/, '').split('x')[0]);
  const bearing = BEARING_MM[size.replace(/\D+$/, '')] ?? 22;
  const bare: Record<string, number> = {
    heat_insert: insertHole(size) ?? 0,
    bearing_seat: um(bearing - 0.1),
    tapped: um(thread * 0.835),
    captive_nut: um(thread * 1.835),
    clearance: thread,
  };
  const named: Record<string, number | undefined> = { bearing_seat: bearing, tapped: DRILL_MM[size], captive_nut: FLATS_MM[size] };
  const name = String(inputs.kind);
  const before = bare[name] ?? 0;
  const value = name === 'clearance' ? 'loose' : 'hole_shrink';
  return { kind: name, size, sized: true, measurable: true, bare: before, design: named[name] ?? before, value };
}

function valueOn(table: FitTableView, basis: Basis): number {
  if (!basis.sized) return 0;
  if (basis.value === 'hole_shrink') return shrinkAt(table, basis.bare);
  return table[`${basis.value}_mm`];
}

/** One hole, seat or joint of a part as it is drawn now. */
export interface MockPoint extends Basis {
  feature: string;
  per_side: number;
  drawn_mm: number;
  /** A correction of its own gives the value. */
  own: boolean;
  /** The size its correction was made at, where it has another one now. */
  waits_for_mm: number | null;
}

/** The part's holes, seats and joints on `table`, with the corrections of their own, each at the size it was made at. */
export function mockPoints(part: PartView, table: FitTableView | undefined, corrections: Corrections): MockPoint[] {
  return part.features.flatMap((feature) => {
    const basis = basisOf(feature);
    if (!basis || (basis.sized && !table)) return [];
    const correction = corrections[`${part.id}/${feature.id}`];
    const own = correction?.at_mm === um(basis.design) ? correction : undefined;
    const per_side = own?.per_side ?? (table ? valueOn(table, basis) : 0);
    const waits_for_mm = correction && !own ? correction.at_mm : null;
    return [{ ...basis, feature: feature.id, per_side, drawn_mm: um(basis.bare + 2 * per_side), own: own !== undefined, waits_for_mm }];
  });
}

/** The size a fit's drawn number is, as `apply_calibration` names it. */
const SIZE: Record<string, CalibrationSize['size']> = {
  captive_nut: 'nut_flats_mm',
  dovetail: 'neck_mm',
  snap_fit: 'width_mm',
};

/** The sizes of `part` that differ from table `was` to table `now`; a fit with a correction of its own keeps its size. */
export function sizeChanges(
  part: PartView,
  was: FitTableView | undefined,
  now: FitTableView,
  corrections: Corrections,
): CalibrationSize[] {
  const after = mockPoints(part, now, corrections);
  return mockPoints(part, was, corrections).flatMap(({ feature, kind, drawn_mm: was_mm }) => {
    const now_mm = after.find((point) => point.feature === feature)?.drawn_mm ?? was_mm;
    return now_mm === was_mm ? [] : [{ part: part.id, feature, size: SIZE[kind] ?? 'diameter_mm', was_mm, now_mm }];
  });
}

/** The pinned table of a target that pins its default: the fits slice's default for its printer and material. */
export type DefaultOf = (target: TargetView) => FitTableView | undefined;

/**
 * Each fit the targets of `now` size otherwise than those of `was`, as
 * `acw_core::fits::moved_sizes` lists it: both on the features of `now`, so
 * an edit is not taken for the target's doing.
 */
export function changedSizes(was: Calibrated, now: Calibrated, defaultOf: DefaultOf, corrections: Corrections): CalibrationSize[] {
  const table = (made: MadeFor | null, { pins = {} }: Calibrated) => (made?.target ? (pins[made.name] ?? defaultOf(made.target)) : undefined);
  return now.parts.flatMap((part) => {
    const before = was.parts.find((p) => p.id === part.id);
    const after = table(part.made_for, now);
    if (!before || !after) return [];
    const sizes = sizeChanges(part, table(before.made_for, was), after, corrections);
    return sizes.filter(({ feature }) => before.features.some((f) => f.id === feature));
  });
}

/** Why a call that names no target moves none, in the core's words. */
function nothingMoves(used: MadeFor[]): string {
  const broken = used.filter((m) => !m.target).map((m) => `"${m.name}"`);
  const why: string[] = [];
  if (broken.length < used.length || used.length === 0) {
    why.push(
      "the library holds no calibration that the project's targets do not pin already: " +
        'calibrate their printer and material first (Settings, Printers and calibration)',
    );
  }
  if (broken.length > 0) {
    why.push(`set_target has to set ${broken.join(', ')} again first: what targets.lock holds breaks a rule`);
  }
  return why.join('; ');
}

/**
 * Runs `apply_calibration` on `model`: each target it moves takes the
 * library's calibration for its printer and material, and nothing else.
 */
export function mockApplyCalibration(
  args: Record<string, unknown>,
  model: Calibrated,
  library: Library,
  defaultOf: DefaultOf,
  corrections: Corrections = {},
):
  | { model: Calibrated; measure: CalibrationMeasure; affected: string[]; warnings: ToolWarning[] }
  | { field: string; why: string } {
  const pins = model.pins ?? {};
  const used = inUse(model);
  const named = Array.isArray(args.targets) ? args.targets.map(String) : null;
  const unused = named?.find((name) => !used.some((m) => m.name === name));
  if (unused !== undefined) {
    return { field: 'targets', why: `nothing is made for target "${unused}", so it has nothing to move` };
  }
  const moves = new Map<string, { made: MadeFor; table: FitTableView; was: string }>();
  for (const current of used.filter((m) => named === null || named.includes(m.name))) {
    if (!current.target) {
      if (named !== null) return { field: 'targets', why: `${current.error ?? 'it does not read'}; set_target sets it again` };
      continue;
    }
    const table = otherCalibration(current, library, pins);
    const source = fitSource(current.target, pins[current.name], library);
    if (table) {
      moves.set(current.name, { made: { ...current, target: { ...current.target, calibrated: table.calibrated } }, table, was: source });
    } else if (named !== null) {
      const why = current.target.calibrated
        ? `no other calibration than the one it pins (${source})`
        : `no calibration for its printer and material (${source}): calibrate them first (Settings, Printers and calibration)`;
      return { field: 'targets', why: `target "${current.name}" has nothing to move to: the library holds ${why}` };
    }
  }
  if (moves.size === 0) return { field: 'targets', why: nothingMoves(used) };
  const moved = (m: MadeFor | null) => (m && moves.get(m.name) ? { ...(moves.get(m.name) as { made: MadeFor }).made, own: m.own } : m);
  const parts = model.parts.map((p) => ({ ...p, made_for: moved(p.made_for) }));
  const sizes: CalibrationSize[] = [];
  for (const part of model.parts) {
    const move = part.made_for && moves.get(part.made_for.name);
    const target = part.made_for?.target;
    if (!move || !target) continue;
    const was = pins[part.made_for?.name ?? ''] ?? defaultOf(target);
    sizes.push(...sizeChanges(part, was, move.table, corrections));
  }
  const nextPins = { ...pins };
  for (const [name, { table }] of moves) nextPins[name] = table;
  const next = { parts, made_for: moved(model.made_for), pins: nextPins };
  const warnings: ToolWarning[] = parts.flatMap((part) => {
    const feature = part.made_for?.target?.calibrated === false ? part.features.find(takesFits) : undefined;
    return feature
      ? [{ code: 'FIT_UNCALIBRATED', part: part.id, feature: feature.id, message: `${feature.id} takes its numbers from a default table` }]
      : [];
  });
  return {
    model: next,
    measure: {
      targets: [...moves].map(([target, { made, table, was }]) => {
        const { printer, nozzle_mm, material, plate } = made.target as TargetView;
        const made_for = [printer.name, `${nozzle_mm} mm nozzle`, material.name, plate.name].join(' · ');
        return { target, made_for, was, fit_source: fitSource(made.target as TargetView, table, library) };
      }),
      parts: model.parts.filter((p) => sizes.some((s) => s.part === p.id)).map((p) => p.id),
      sizes,
    },
    affected: parts.filter((p) => p.made_for && moves.has(p.made_for.name)).map((p) => p.id).sort(),
    warnings,
  };
}
