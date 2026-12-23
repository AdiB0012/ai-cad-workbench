// Fit feedback for the mocked core (F-904): `report_fit`, the correction
// `propose_fit_correction` works out, and the corrected fit table behind
// `fit_table_correct`. The core's rules are in
// crates/acw-rules/src/feedback.rs and crates/acw-tools/src/fit_feedback.rs;
// the mock follows them closely enough to test the window: a report moves a
// value by one coupon step, or by what a measured hole lost if that is more.
import { calibrationOf, fitSource, insertHole, sameTable, shrinkAt, takesFits, type DefaultOf, type Library, type Pins } from './mock-calibration';
import type {
  CalibrationSize,
  CorrectionMeasure,
  FeatureCorrection,
  FeatureView,
  FitRow,
  FitTableCorrection,
  FitTableView,
  FitVerdict,
  MadeFor,
  PartView,
  PastFit,
  PrintView,
  TargetView,
} from './types';

/** What the user said of one feature of a print. */
export interface Said {
  fit: FitVerdict;
  measured_mm: number | null;
}

/**
 * What the core keeps beside the parts and the window does not see: each
 * print's drawn sizes and report, and each feature's own correction in mm
 * per side, by `part/feature`. An undo puts it back with the model.
 */
export interface MockFeedback {
  prints: Record<number, { drawn: Record<string, number>; said: Record<string, Said> | null }>;
  corrections: Record<string, number>;
}

export const noFeedback = (): MockFeedback => ({ prints: {}, corrections: {} });

/** The coupon's step in mm per side, by which a report without a measure moves a value. */
const STEP_MM = 0.05;

const um = (mm: number) => Math.round(mm * 1000) / 1000;

/** What a feature's fit rests on: its size without a fit value, and the value. */
interface Basis {
  kind: string;
  size: string | null;
  sized: boolean;
  /** The size before any fit value. */
  bare: number;
  value: 'press' | 'sliding' | 'loose' | 'hole_shrink';
}

const number = (value: unknown, otherwise: number): number => (typeof value === 'number' ? value : otherwise);

function basisOf(feature: FeatureView): Basis | null {
  const { kind, inputs } = feature;
  if (kind === 'hole' && !feature.suppressed && (inputs.kind ?? 'plain') === 'plain') {
    return { kind: 'plain', size: null, sized: false, bare: number(inputs.diameter_mm, 0), value: 'hole_shrink' };
  }
  if (!takesFits(feature)) return null;
  const fit = inputs.fit === 'press' || inputs.fit === 'loose' ? inputs.fit : 'sliding';
  if (kind !== 'hole') {
    return { kind, size: null, sized: true, bare: number(inputs.diameter_mm ?? inputs.width_mm, 4), value: fit };
  }
  const size = String(inputs.size);
  const thread = Number(size.replace(/^M/, '').split('x')[0]);
  const bare: Record<string, number> = {
    heat_insert: insertHole(size) ?? 0,
    bearing_seat: 21.9,
    tapped: um(thread * 0.835),
    captive_nut: um(thread * 1.835),
    clearance: thread,
  };
  const name = String(inputs.kind);
  return { kind: name, size, sized: true, bare: bare[name] ?? 0, value: name === 'clearance' ? 'loose' : 'hole_shrink' };
}

function valueOn(table: FitTableView, basis: Basis): number {
  if (!basis.sized) return 0;
  if (basis.value === 'hole_shrink') return um(shrinkAt(table, basis.bare));
  return table[`${basis.value}_mm`];
}

/** One hole, seat or joint of a part as it is drawn now. */
export interface MockPoint extends Basis {
  feature: string;
  per_side: number;
  drawn_mm: number;
  own: boolean;
}

/** The part's holes, seats and joints on `table`, with the corrections of their own. */
export function mockPoints(part: PartView, table: FitTableView | undefined, corrections: Record<string, number>): MockPoint[] {
  return part.features.flatMap((feature) => {
    const basis = basisOf(feature);
    if (!basis || (basis.sized && !table)) return [];
    const own = corrections[`${part.id}/${feature.id}`];
    const per_side = own ?? (table ? valueOn(table, basis) : 0);
    return [{ ...basis, feature: feature.id, per_side, drawn_mm: um(basis.bare + 2 * per_side), own: own !== undefined }];
  });
}

/** Each fit's drawn size, by feature: what a print keeps, and what the part's version holds beside the features. */
export function drawnSizes(points: MockPoint[]): Record<string, number> {
  return Object.fromEntries(points.map((p) => [p.feature, p.drawn_mm]));
}

/** The table a target builds with: the one it pins, or its default. */
export function tableOf(made: MadeFor | null, pins: Pins, defaultOf: DefaultOf): FitTableView | undefined {
  return made?.target ? (pins[made.name] ?? defaultOf(made.target)) : undefined;
}

/** The prints of a part with the fits each shows now, and the features that are off (`PartView.fits_off`). */
export function withFits(part: PartView, points: MockPoint[], feedback: MockFeedback): PartView {
  const prints = part.prints.map((print): PrintView => {
    const kept = feedback.prints[print.id];
    const shown = print.result === 'ok' && kept ? points.filter((p) => kept.drawn[p.feature] === p.drawn_mm) : [];
    const said = kept?.said ?? null;
    const fits = shown.map((p): FitRow => {
      const word = said?.[p.feature];
      return {
        feature: p.feature,
        kind: p.kind,
        size: p.size,
        drawn_mm: p.drawn_mm,
        sized: p.sized,
        fit: word?.fit ?? null,
        measured_mm: word?.measured_mm ?? null,
      };
    });
    const past = Object.entries(said ?? {})
      .filter(([feature]) => !shown.some((p) => p.feature === feature))
      .map(([feature, word]): PastFit => ({ feature, ...word }));
    const now = print.result === 'ok' && !print.outdated;
    const confirmed = now && said !== null && fits.every((f) => (f.fit === null ? !f.sized : f.fit === 'fits'));
    return { ...print, fits, past, whole: now && !points.some((p) => p.sized), confirmed };
  });
  return { ...part, prints, fits_off: told({ ...part, prints }).filter((t) => t.row.fit !== 'fits').map((t) => t.row.feature) };
}

/** What the newest print that shows each feature says of it, on the part's own printer and material. */
function told(part: PartView): { record: number; row: FitRow }[] {
  const target = part.made_for?.target;
  const seen = new Map<string, { record: number; row: FitRow }>();
  for (const print of part.prints) {
    const on = print.printed_with;
    if (!target || on?.printer.id !== target.printer.id || on.material.id !== target.material.id) continue;
    for (const row of print.fits) {
      if (row.fit !== null && !seen.has(row.feature)) seen.set(row.feature, { record: print.id, row });
    }
  }
  return [...seen.values()];
}

/** `report_fit` on `parts`: the report with the new words, or why it is refused. */
export function mockReport(
  args: Record<string, unknown>,
  parts: PartView[],
  feedback: MockFeedback,
): { part: PartView; print: PrintView; feedback: MockFeedback } | { field: string; why: string } {
  const record = Number(args.record);
  const part = parts.find((p) => p.prints.some((r) => r.id === record));
  const print = part?.prints.find((r) => r.id === record);
  const kept = feedback.prints[record];
  if (!part || !print || !kept) return { field: 'record', why: `prints.jsonl holds no print ${record}` };
  const fits = args.fits as { feature: string; fit: FitVerdict; measured_mm?: number }[];
  if (fits.length === 0 && !print.whole) {
    return { field: 'fits', why: `part "${part.id}" has holes, seats or joints to report on` };
  }
  const said = { ...kept.said };
  for (const [i, { feature, fit, measured_mm }] of fits.entries()) {
    const row = print.fits.find((f) => f.feature === feature);
    if (!row) return { field: `fits[${i}].feature`, why: `part "${part.id}" has no hole, seat or joint "${feature}" to report on` };
    if (measured_mm !== undefined && Math.abs(row.drawn_mm - measured_mm) > 1) {
      return { field: `fits[${i}].measured_mm`, why: `a measured size of ${measured_mm} mm is too far from the ${row.drawn_mm} mm drawn: measure it again` };
    }
    said[feature] = { fit, measured_mm: measured_mm ?? null };
  }
  return { part, print, feedback: { ...feedback, prints: { ...feedback.prints, [record]: { ...kept, said } } } };
}

/** How far a report moves a value in mm per side: one step, or all of a measured hole's further loss if that is more. */
function moved(row: FitRow, loss: number): number {
  const lost = row.measured_mm === null ? 0 : (row.drawn_mm - row.measured_mm) / 2 - loss;
  return row.fit === 'too_tight' ? Math.max(STEP_MM, lost) : -Math.max(STEP_MM, -lost);
}

/** What the correction works on: the project's parts, their pinned tables and the library. */
export interface FeedbackContext {
  parts: PartView[];
  pins: Pins;
  feedback: MockFeedback;
  library: Library;
  defaultOf: DefaultOf;
}

export interface MockCorrection {
  measure: CorrectionMeasure;
  /** The corrections of the change to the part. */
  corrections: Record<string, number>;
  /** The corrected table, where the fit table can take it. */
  table: FitTableView | null;
}

const made = (target: TargetView) =>
  [target.printer.name, `${target.nozzle_mm} mm nozzle`, target.material.name, target.plate.name].join(' · ');

/** The correction of `id`, as `acw_tools::fit_feedback::correction` works it out. */
export function mockCorrection(id: string, context: FeedbackContext): MockCorrection | { why: string } {
  const { parts, pins, feedback, library, defaultOf } = context;
  const part = parts.find((p) => p.id === id);
  const target = part?.made_for?.target;
  const base = tableOf(part?.made_for ?? null, pins, defaultOf);
  if (!part || !target || !base) return { why: 'the part is made for no printer and material yet; set a target first (F-800)' };
  const points = mockPoints(part, base, feedback.corrections);
  const off = told(part).filter((t) => t.row.fit !== 'fits');
  if (off.length === 0) {
    return { why: 'no print of the part on its printer and material was reported too tight or too loose at a hole, a seat or a joint as it is drawn now' };
  }
  const corrections = { ...feedback.corrections };
  const moves: { point: MockPoint; by: number }[] = [];
  const this_part = off.map(({ record, row }): FeatureCorrection => {
    const point = points.find((p) => p.feature === row.feature) as MockPoint;
    const loss = point.value === 'hole_shrink' ? point.per_side : base.hole_shrink_mm;
    const by = moved(row, loss);
    const now = um(Math.max(0, point.per_side + by));
    moves.push({ point, by });
    corrections[`${id}/${row.feature}`] = now;
    return {
      feature: row.feature,
      fit: row.fit as FitVerdict,
      ...(row.measured_mm === null ? {} : { measured_mm: row.measured_mm }),
      record,
      value: point.value,
      was_per_side_mm: point.per_side,
      now_per_side_mm: now,
      was_mm: point.drawn_mm,
      now_mm: um(point.bare + 2 * now),
    };
  });
  const table = tableChange(part, target, base, moves, context);
  const fit_table = 'why' in table ? null : table.measure;
  return {
    measure: {
      part: id,
      made_for: made(target),
      this_part,
      ...('why' in table ? { no_fit_table: table.why } : { fit_table: table.measure }),
      recommended: fit_table && fit_table.corrects.length >= 2 && fit_table.leaves.length === 0 ? 'fit_table' : 'this_part',
    },
    corrections,
    table: 'why' in table ? null : table.table,
  };
}

/** The same correction in the fit table, for every target in use that pins the same one. */
function tableChange(
  part: PartView,
  target: TargetView,
  base: FitTableView,
  moves: { point: MockPoint; by: number }[],
  { parts, pins, feedback, library, defaultOf }: FeedbackContext,
): { table: FitTableView; measure: FitTableCorrection } | { why: string } {
  const kept = calibrationOf(target, library);
  if (kept && !sameTable(kept, base)) {
    return { why: 'the library holds another fit table for this printer and material: move the project to it first, then print again' };
  }
  const takes = moves.filter(({ point }) => point.sized && !point.own);
  if (takes.length === 0) return { why: 'the holes that do not fit take no number from the fit table' };
  const table: FitTableView = { ...base, calibrated: base.calibrated, corrected: !base.calibrated };
  const values: FitTableCorrection['values'] = [];
  for (const value of ['press', 'sliding', 'loose', 'hole_shrink'] as const) {
    const of = takes.filter(({ point }) => point.value === value);
    if (of.length === 0) continue;
    // The shrink holds at the coupon's 6 mm, so a move at another size is scaled to it.
    const by = of.map((m) => (value === 'hole_shrink' ? m.by / (shrinkAt({ hole_shrink_mm: 1 }, m.point.bare) || 1) : m.by));
    const mean = by.reduce((a, b) => a + b, 0) / by.length;
    const step = Math.sign(mean) * Math.max(STEP_MM, Math.abs(mean) > STEP_MM * 1.2 ? Math.abs(mean) : 0);
    const now = um(Math.max(0, base[`${value}_mm`] + step));
    values.push({ value, was_mm: base[`${value}_mm`], now_mm: now });
    table[`${value}_mm`] = now;
  }
  const same = (p: PartView) => {
    const pinned = tableOf(p.made_for, pins, defaultOf);
    return p.made_for?.target?.printer.id === target.printer.id && pinned !== undefined && sameTable(pinned, base);
  };
  const sizes: CalibrationSize[] = parts.filter(same).flatMap((p) => {
    const after = mockPoints(p, table, feedback.corrections);
    return mockPoints(p, base, feedback.corrections).flatMap((was) => {
      const now = after.find((a) => a.feature === was.feature)?.drawn_mm ?? was.drawn_mm;
      if (now === was.drawn_mm) return [];
      return [{ part: p.id, feature: was.feature, size: SIZE[was.kind] ?? 'diameter_mm', was_mm: was.drawn_mm, now_mm: now }];
    });
  });
  const corrects = takes.map(({ point }) => point.feature);
  return {
    table,
    measure: {
      fit_source: fitSource(target, table, library),
      values,
      corrects,
      leaves: moves
        .filter(({ point }) => !corrects.includes(point.feature))
        .map(({ point }) => ({
          feature: point.feature,
          why: point.sized ? 'it has a correction of its own already' : 'a plain hole takes no number from the fit table',
        })),
      targets: [...new Set(parts.filter(same).map((p) => (p.made_for as MadeFor).name))].sort(),
      parts: [...new Set(sizes.map((s) => s.part))],
      sizes,
    },
  };
}

/** The size a fit's drawn number is, as `apply_calibration` names it. */
const SIZE: Record<string, CalibrationSize['size']> = {
  captive_nut: 'nut_flats_mm',
  dovetail: 'neck_mm',
  snap_fit: 'width_mm',
};
