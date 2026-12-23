// The flag on parts built on default fits, and `apply_calibration`, for
// the mocked core (F-501). The core derives the flag from the model and
// the library on each publish (crates/acw-app/src/fit_flag.rs) and sizes
// every hole by kind and every joint's female end with the rules engine
// (crates/acw-tools/src/calibration.rs). The mock sizes heat-insert holes
// alone, the hole the mockup draws; another feature is flagged and moves,
// but lists no number.
import type { CalibrationMeasure, CalibrationSize, FeatureView, FitFlag, FitTableView, MadeFor, PartView, TargetView, ToolWarning } from './types';

/** The calibrated table each target pins, by its name in targets.lock; a target missing here pins its default (AD-13). */
export type Pins = Record<string, FitTableView>;

/** The calibrations of the library, by `printer material`, as the mock keeps them. */
export type Library = Map<string, FitTableView>;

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

function fitSource(target: TargetView, calibrated: boolean): string {
  return `${calibrated ? 'calibrated' : 'default'}:${target.printer.id}/${target.material.id}`;
}

function sameTable(a: FitTableView | undefined, b: FitTableView): boolean {
  return (
    a !== undefined &&
    a.press_mm === b.press_mm &&
    a.sliding_mm === b.sliding_mm &&
    a.loose_mm === b.loose_mm &&
    a.hole_shrink_mm === b.hole_shrink_mm
  );
}

/** The library's calibration a target can move to, or `null`: there is none, or the target pins it already. */
export function newerCalibration(made: MadeFor, library: Library, pins: Pins): FitTableView | null {
  const target = made.target;
  if (!target) return null;
  const table = library.get(`${target.printer.id} ${target.material.id}`);
  if (!table) return null;
  return target.calibrated && sameTable(pins[made.name], table) ? null : table;
}

/** The part's flag, as `fit_flag::flags` gives it: `null` for a part with no fit-table number, or one on the newest calibration. */
export function mockFitFlag(part: PartView, library: Library, pins: Pins): FitFlag | null {
  const made = part.made_for;
  const target = made?.target;
  if (!made || !target) return null;
  const features = part.features.filter(takesFits).map((f) => f.id);
  if (features.length === 0) return null;
  const newer = newerCalibration(made, library, pins);
  if (target.calibrated && !newer) return null;
  return {
    features,
    fit_source: fitSource(target, target.calibrated),
    calibrated: target.calibrated,
    newer: newer ? fitSource(target, true) : null,
  };
}

/** The hole each heat insert asks for, by thread (crates/acw-rules/data/standard/inserts.toml). */
const INSERT_HOLE_MM: Record<string, number> = { M2: 3.2, 'M2.5': 4.0, M3: 4.0, M4: 5.6, M5: 6.4, M6: 8.0 };

/** The coupon's steel pin, at which a table's hole shrink is measured (`acw-rules`, fit.rs). */
const PEG_MM = 6;

/** Bambu Studio's hole compensation at a diameter, per side (`acw-rules`, fit.rs). */
const compensation = (d: number) => Math.min(Math.max(0.23415 - 0.008 * d, 0.088), 0.22);

/** A heat-insert hole's diameter on `table`, kept to the micrometre as the rules engine keeps it. */
function insertHole(size: string, table: { hole_shrink_mm: number }): number | null {
  const hole = INSERT_HOLE_MM[size.split('x')[0] ?? ''];
  if (hole === undefined) return null;
  const shrink = (table.hole_shrink_mm * compensation(hole)) / compensation(PEG_MM);
  return Math.round((hole + 2 * shrink) * 1000) / 1000;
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
):
  | { model: Calibrated; measure: CalibrationMeasure; affected: string[]; warnings: ToolWarning[] }
  | { field: string; why: string } {
  const pins = model.pins ?? {};
  const made = [model.made_for, ...model.parts.map((p) => p.made_for)].filter((m): m is MadeFor => m !== null);
  const used = [...new Set(made.map((m) => m.name))].sort();
  const named = Array.isArray(args.targets) ? args.targets.map(String) : null;
  const unused = named?.find((name) => !used.includes(name));
  if (unused !== undefined) {
    return { field: 'targets', why: `nothing is made for target "${unused}", so it has nothing to move` };
  }
  const moves = new Map<string, { made: MadeFor; table: FitTableView; was: string }>();
  for (const name of used.filter((name) => named === null || named.includes(name))) {
    const current = made.find((m) => m.name === name) as MadeFor;
    if (!current.target) {
      if (named !== null) return { field: 'targets', why: `${current.error ?? 'it does not read'}; set_target sets it again` };
      continue;
    }
    const table = newerCalibration(current, library, pins);
    if (table) {
      const was = fitSource(current.target, current.target.calibrated);
      moves.set(name, { made: { ...current, target: { ...current.target, calibrated: true } }, table, was });
    } else if (named !== null) {
      const source = fitSource(current.target, current.target.calibrated);
      const why = current.target.calibrated
        ? `its fit table (${source}) is the library's calibration already`
        : `the library holds no calibration for its printer and material (${source}): calibrate them first (Settings, Printers and calibration)`;
      return { field: 'targets', why };
    }
  }
  if (moves.size === 0) {
    const why =
      'no target of the project has a newer calibration in the library: calibrate its printer and material first (Settings, Printers and calibration)';
    return { field: 'targets', why };
  }
  const moved = (m: MadeFor | null) => (m && moves.get(m.name) ? { ...(moves.get(m.name) as { made: MadeFor }).made, own: m.own } : m);
  const parts = model.parts.map((p) => ({ ...p, made_for: moved(p.made_for) }));
  const sizes: CalibrationSize[] = [];
  for (const part of model.parts) {
    const move = part.made_for && moves.get(part.made_for.name);
    const target = part.made_for?.target;
    if (!move || !target) continue;
    const was = target.calibrated ? pins[part.made_for?.name ?? ''] : defaultOf(target);
    for (const feature of part.features.filter(takesFits)) {
      const size = feature.inputs.size;
      if (feature.kind !== 'hole' || feature.inputs.kind !== 'heat_insert' || typeof size !== 'string' || !was) continue;
      const [was_mm, now_mm] = [insertHole(size, was), insertHole(size, move.table)];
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
        return { target, made_for, was, fit_source: `calibrated:${table.printer}/${table.material}` };
      }),
      parts: model.parts.filter((p) => sizes.some((s) => s.part === p.id)).map((p) => p.id),
      sizes,
    },
    affected: parts.filter((p) => p.made_for && moves.has(p.made_for.name)).map((p) => p.id).sort(),
    warnings,
  };
}
