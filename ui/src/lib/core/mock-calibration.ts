// The flag on parts built on default fits, and `apply_calibration`, for
// the mocked core (F-501). The core derives the flag from the model and
// the library on each publish (crates/acw-app/src/fit_flag.rs) and sizes
// every hole by kind and every joint's female end with the rules engine
// (crates/acw-tools/src/calibration.rs). The mock sizes heat-insert holes
// alone, the hole the mockup draws; another feature is flagged and moves,
// but lists no number.
import type {
  CalibrationMeasure,
  CalibrationSize,
  FeatureView,
  FitFlag,
  FitTableView,
  MadeFor,
  MaterialView,
  PartView,
  TargetView,
  ToolWarning,
} from './types';

/** The calibrated or corrected table each target pins, by its name in targets.lock; a target missing here pins its default (AD-13). */
export type Pins = Record<string, FitTableView>;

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
    default:
      return false;
  }
}

/** The material whose fit tables a target builds with: a material the user added builds with those of a built-in one. */
export function fitKey(target: TargetView, library: Library): string {
  return library.materials.find((m) => m.id === target.material.id)?.fit_material ?? target.material.id;
}

/** Where the numbers of a target's `table` come from, as the core names it; without a table it is the target's default. */
export function fitSource(target: TargetView, table: FitTableView | undefined, library: Library): string {
  const from = table?.calibrated ? 'calibrated' : table?.corrected ? 'corrected' : 'default';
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

export function sameTable(a: FitTableView | undefined, b: FitTableView): boolean {
  return (
    a !== undefined &&
    a.press_mm === b.press_mm &&
    a.sliding_mm === b.sliding_mm &&
    a.loose_mm === b.loose_mm &&
    a.hole_shrink_mm === b.hole_shrink_mm
  );
}

/** The library's calibration a target can move to, or `null`: there is none, or the target pins it already. */
function otherCalibration(made: MadeFor, library: Library, pins: Pins): FitTableView | null {
  const target = made.target;
  const table = target && calibrationOf(target, library);
  if (!table) return null;
  // A corrected default does not take the place of a calibration (F-904).
  if (target.calibrated && !table.calibrated) return null;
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
export function mockFitFlag(part: PartView, model: Calibrated, library: Library, corrections: Record<string, number> = {}): FitFlag | null {
  const pins = model.pins ?? {};
  const made = part.made_for;
  const target = made?.target;
  if (!made || !target) return null;
  // A hole with a correction of its own takes nothing from another table (F-904).
  const own = (feature: string) => `${part.id}/${feature}` in corrections;
  const features = part.features.filter((f) => takesFits(f) && !own(f.id)).map((f) => f.id);
  if (features.length === 0) return null;
  const table = otherCalibration(made, library, pins);
  if (target.calibrated && !table) return null;
  const key = fitKey(target, library);
  return {
    features,
    fit_source: fitSource(target, pins[made.name], library),
    material: library.materials.find((m) => m.id === key)?.values?.name ?? key,
    calibrated: target.calibrated,
    ready: table ? inUse(model).flatMap((m) => (otherCalibration(m, library, pins) === table ? [m.name] : [])) : [],
    ready_corrected: table !== null && !table.calibrated,
  };
}

/** The hole each heat insert asks for, by thread (crates/acw-rules/data/standard/inserts.toml). */
const INSERT_HOLE_MM: Record<string, number> = { M2: 3.2, 'M2.5': 4.0, M3: 4.0, M4: 5.6, M5: 6.4, M6: 8.0 };

/** The coupon's steel pin, at which a table's hole shrink is measured (`acw-rules`, fit.rs). */
const PEG_MM = 6;

/** Bambu Studio's hole compensation at a diameter, per side (`acw-rules`, fit.rs). */
const compensation = (d: number) => Math.min(Math.max(0.23415 - 0.008 * d, 0.088), 0.22);

/** A table's hole shrink per side at the diameter `d`, scaled from the coupon's. */
export const shrinkAt = (table: { hole_shrink_mm: number }, d: number) => (table.hole_shrink_mm * compensation(d)) / compensation(PEG_MM);

/** The hole a heat insert of `size` asks for, before any shrink. */
export const insertHole = (size: string): number | null => INSERT_HOLE_MM[size.split('x')[0] ?? ''] ?? null;

/** A heat-insert hole's diameter on `table`, kept to the micrometre as the rules engine keeps it. */
function insertDiameter(size: string, table: { hole_shrink_mm: number }): number | null {
  const hole = insertHole(size);
  return hole === null ? null : Math.round((hole + 2 * shrinkAt(table, hole)) * 1000) / 1000;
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

/** The pinned table of a target that pins its default: the fits slice's default for its printer and material. */
export type DefaultOf = (target: TargetView) => FitTableView | undefined;

/**
 * Runs `apply_calibration` on `model`: each target it moves takes the
 * library's calibration for its printer and material, and nothing else.
 */
export function mockApplyCalibration(
  args: Record<string, unknown>,
  model: Calibrated,
  library: Library,
  defaultOf: DefaultOf,
  corrections: Record<string, number> = {},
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
    for (const feature of part.features.filter(takesFits)) {
      if (`${part.id}/${feature.id}` in corrections) continue;
      const size = feature.inputs.size;
      if (feature.kind !== 'hole' || feature.inputs.kind !== 'heat_insert' || typeof size !== 'string' || !was) continue;
      const [was_mm, now_mm] = [insertDiameter(size, was), insertDiameter(size, move.table)];
      if (was_mm !== null && now_mm !== null && was_mm !== now_mm) {
        sizes.push({ part: part.id, feature: feature.id, size: 'diameter_mm', was_mm, now_mm });
      }
    }
  }
  const nextPins = { ...pins };
  for (const [name, { table }] of moves) nextPins[name] = table;
  const warnings: ToolWarning[] = parts.flatMap((part) => {
    const feature = part.made_for?.target?.calibrated === false ? part.features.find(takesFits) : undefined;
    return feature
      ? [{ code: 'FIT_UNCALIBRATED', part: part.id, feature: feature.id, message: `${feature.id} takes its numbers from a default table` }]
      : [];
  });
  return {
    model: { parts, made_for: moved(model.made_for), pins: nextPins },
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
