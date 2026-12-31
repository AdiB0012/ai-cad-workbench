// Fit feedback for the mocked core (F-904): `report_fit`, the correction
// `propose_fit_correction` works out, and the corrected fit table behind
// `fit_table_correct`. The core's rules are in
// crates/acw-rules/src/feedback.rs and crates/acw-tools/src/fit_feedback.rs;
// the mock follows them closely enough to test the window: a report moves a
// value by one coupon step, or by what a measured hole lost if that is more.
import {
  calibrationOf,
  fitSource,
  knows,
  mockPoints,
  sameTable,
  sizeChanges,
  um,
  type Corrections,
  type DefaultOf,
  type Library,
  type MockPoint,
  type Pins,
  type Shrink,
} from './mock-calibration';
import type {
  CorrectionMeasure,
  FeatureCorrection,
  FitRow,
  FitTableCorrection,
  FitTableView,
  FitVerdict,
  MadeFor,
  PartView,
  PastFit,
  PrintView,
  TargetView,
  ToolWarning,
  WaitingCorrection,
} from './types';

/** What the user said of one feature of a print. */
export interface Said {
  fit: FitVerdict;
  measured_mm: number | null;
}

/**
 * What the core keeps beside the parts and the window does not see: each
 * print's drawn sizes and report, and each feature's own correction. An
 * undo puts it back with the model.
 */
export interface MockFeedback {
  prints: Record<number, { drawn: Record<string, number>; said: Record<string, Said> | null }>;
  corrections: Corrections;
}

export const noFeedback = (): MockFeedback => ({ prints: {}, corrections: {} });

/** The coupon's step in mm per side, by which a report without a measure moves a value. */
const STEP_MM = 0.05;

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
    const other_target = !onTarget(part, print);
    // F-513: a test piece shows what was on it alone, as long as it is drawn at that size.
    const same = (p: MockPoint) => kept?.drawn[p.feature] === p.drawn_mm;
    // F-907: a part that broke after the user said how it fits did come out.
    const cameOut = print.result === 'ok' || kept?.said != null;
    const shown = cameOut && kept ? points.filter((p) => (print.test_piece === null && !print.outdated) || same(p)) : [];
    const said = kept?.said ?? null;
    const fits = shown.map((p): FitRow => {
      const word = said?.[p.feature];
      return {
        feature: p.feature,
        kind: p.kind,
        size: p.size,
        drawn_mm: p.drawn_mm,
        measurable: p.measurable,
        sized: p.sized,
        fit: word?.fit ?? null,
        measured_mm: word?.measured_mm ?? null,
      };
    });
    const past = Object.entries(said ?? {})
      .filter(([feature]) => !shown.some((p) => p.feature === feature))
      .map(([feature, word]): PastFit => ({ feature, ...word }));
    const now = print.result === 'ok' && print.test_piece === null && !print.outdated;
    const confirmed = now && !other_target && said !== null && fits.every((f) => (f.fit === null ? !f.sized : f.fit === 'fits'));
    return { ...print, asks: false, other_target, fits, past, whole: now && !points.some((p) => p.sized), confirmed };
  });
  // Newest first, so the first of each kind is the newest.
  const shows = prints.filter((p) => !p.other_target && (p.whole || p.fits.length > 0));
  const own = shows.filter((p) => p.test_piece === null);
  const asked = own.find((p) => !p.outdated) ?? own[0];
  if (asked) asked.asks = true;
  // F-513: and the newest test piece of each hole or joint.
  const tried = new Set<string>();
  for (const print of shows.filter((p) => p.test_piece !== null)) {
    print.asks = print.fits.some(({ feature }) => !tried.has(feature));
    for (const { feature } of print.fits) tried.add(feature);
  }
  return { ...part, prints, fits_off: told({ ...part, prints }).filter((t) => t.row.fit !== 'fits').map((t) => t.row.feature) };
}

/** Whether the print was made on the printer and in the material the part is made for now. */
function onTarget(part: PartView, { printed_with: on }: PrintView): boolean {
  const target = part.made_for?.target;
  return target != null && on?.printer.id === target.printer.id && on.material.id === target.material.id;
}

/** What the prints on the part's own printer and material say of each feature: one of its version now first, then the newest. */
function told(part: PartView): { record: number; row: FitRow }[] {
  const seen = new Map<string, { record: number; row: FitRow }>();
  const own = part.prints.filter((p) => !p.other_target);
  for (const print of [...own.filter((p) => !p.outdated), ...own.filter((p) => p.outdated)]) {
    for (const row of print.fits) {
      if (row.fit !== null && !seen.has(row.feature)) seen.set(row.feature, { record: print.id, row });
    }
  }
  return [...seen.values()];
}

/**
 * `CORRECTION_WAITS` for each correction of `part` that held at the points
 * `was` and waits at `points`, as `acw_tools::fit_feedback` warns of it: with
 * what a print of the size of now showed.
 */
export function mockWaitsNow(part: PartView, was: MockPoint[], points: MockPoint[]): ToolWarning[] {
  return points.flatMap(({ feature, waits_for_mm, design, sized }): ToolWarning[] => {
    if (waits_for_mm === null || !was.some((p) => p.feature === feature && p.own)) return [];
    const takes = sized ? 'takes its number from the fit table again' : 'is drawn as designed again';
    const shown = told(part).find(({ row }) => row.feature === feature);
    const words = { fits: 'it fits', too_tight: 'it is too tight', too_loose: 'it is too loose' };
    const known = shown?.row.fit ? `print ${shown.record} showed that ${words[shown.row.fit]} there` : 'print it to see how it fits';
    const why = `is from a print of ${waits_for_mm} mm and does not hold at ${um(design)} mm, so it ${takes}; ${known} (F-904)`;
    return [{ code: 'CORRECTION_WAITS', part: part.id, feature, message: `the correction of ${feature} ${why}` }];
  });
}

/** The corrections of `part` that wait for another size, as `fit_flag::waiting` lists them: not where a print at the size of now was reported on. */
export function mockWaiting(part: PartView, points: MockPoint[]): WaitingCorrection[] {
  const known = new Set(told(part).map(({ row }) => row.feature));
  return points.flatMap(({ feature, waits_for_mm, design, sized }) =>
    waits_for_mm === null || known.has(feature) ? [] : [{ feature, made_at_mm: waits_for_mm, now_mm: um(design), from_table: sized }],
  );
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
  if (print.other_target) {
    return { field: 'record', why: `print ${record} was made on another printer or in another material than part "${part.id}" is made for now` };
  }
  const fits = args.fits as { feature: string; fit: FitVerdict; measured_mm?: number }[];
  if (fits.length === 0 && !print.whole) {
    return { field: 'fits', why: `part "${part.id}" has holes, seats or joints to report on` };
  }
  const off = print.fits.find((row) => row.fit !== null && row.fit !== 'fits');
  if (fits.length === 0 && off) {
    return { field: 'fits', why: `${off.feature} does not fit, so part "${part.id}" does not fit as a whole` };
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

/** A report on one feature, with what its fit rests on. */
interface Reported {
  row: FitRow;
  point: MockPoint;
}

/** What a measured hole lost per side beyond what its value assumes, in the way the report says; 0 without a measure, or when it speaks against the report. */
function lostMore(row: FitRow, point: MockPoint, base: FitTableView): number {
  if (row.measured_mm === null) return 0;
  const assumed = point.value === 'hole_shrink' ? point.per_side : base.hole_shrink_mm;
  const more = (row.drawn_mm - row.measured_mm) / 2 - assumed;
  return Math.max(0, row.fit === 'too_tight' ? more : -more);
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
  corrections: Corrections;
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
  const reports = told(part);
  const off = reports.filter((t) => t.row.fit !== 'fits');
  if (off.length === 0) {
    return { why: 'no print of the part on its printer and material was reported too tight or too loose at a hole, a seat or a joint as it is drawn now' };
  }
  const corrections = { ...feedback.corrections };
  const this_part = off.map(({ record, row }): FeatureCorrection => {
    const point = points.find((p) => p.feature === row.feature) as MockPoint;
    const way = row.fit === 'too_tight' ? 1 : -1;
    const now = um(Math.max(0, point.per_side + way * Math.max(STEP_MM, lostMore(row, point, base))));
    corrections[`${id}/${row.feature}`] = { per_side: now, at_mm: um(point.design) };
    return {
      feature: row.feature,
      fit: row.fit as FitVerdict,
      ...(row.measured_mm === null ? {} : { measured_mm: row.measured_mm }),
      record,
      value: point.value,
      was_per_side_mm: um(point.per_side),
      now_per_side_mm: now,
      was_mm: point.drawn_mm,
      now_mm: um(point.bare + 2 * now),
    };
  });
  const said = reports.map(({ row }): Reported => ({ row, point: points.find((p) => p.feature === row.feature) as MockPoint }));
  const table = tableChange(target, base, said, context);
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
  target: TargetView,
  base: FitTableView,
  reports: Reported[],
  { parts, pins, feedback, library, defaultOf }: FeedbackContext,
): { table: FitTableView; measure: FitTableCorrection } | { why: string } {
  const kept = calibrationOf(target, library);
  if (kept && !sameTable(kept, base)) {
    return { why: 'the library holds another fit table for this printer and material: move the project to it first, then print again' };
  }
  const table: FitTableView & Shrink = { ...base, corrected: !base.calibrated, not_measured: { ...base.not_measured } };
  const values: FitTableCorrection['values'] = [];
  const corrects: string[] = [];
  const leaves: FitTableCorrection['leaves'] = [];
  const off = reports.filter(({ row }) => row.fit !== 'fits');
  for (const { point } of off) {
    if (!point.sized) leaves.push({ feature: point.feature, why: 'it is a plain hole, whose diameter comes from the design' });
    else if (point.own) leaves.push({ feature: point.feature, why: 'it has a correction of its own from an earlier print' });
  }
  for (const value of ['press', 'sliding', 'loose', 'hole_shrink'] as const) {
    const on = reports.filter(({ point }) => point.value === value && point.sized && !point.own);
    const wrong = on.filter(({ row }) => row.fit !== 'fits');
    const first = wrong[0];
    if (!first) continue;
    // Many features take the value, so it moves only when those reported agree.
    const other = on.find(({ row }) => row.fit !== first.row.fit);
    if (other) {
      const how = other.row.fit === 'fits' ? 'fits' : `is ${other.row.fit === 'too_tight' ? 'too tight' : 'too loose'}`;
      const why = `${other.point.feature} takes the same value from the table and ${how}`;
      leaves.push(...wrong.map(({ point }) => ({ feature: point.feature, why })));
      continue;
    }
    const lost = wrong.flatMap(({ row, point }) => {
      const more = lostMore(row, point, base);
      return more === 0 ? [] : [more];
    });
    const mean = lost.reduce((a, b) => a + b, 0) / Math.max(1, lost.length);
    const was_mm = base[`${value}_mm`];
    const now_mm = um(Math.max(0, was_mm + (first.row.fit === 'too_tight' ? 1 : -1) * Math.max(STEP_MM, mean)));
    values.push({ value, was_mm, now_mm });
    table[`${value}_mm`] = now_mm;
    // Every hole gets as much more, whatever its size.
    if (value === 'hole_shrink') table.hole_shrink_even_mm = um((table.hole_shrink_even_mm ?? 0) + now_mm - was_mm);
    // The user's own print shows the value now.
    delete table.not_measured[value];
    corrects.push(...wrong.map(({ point }) => point.feature));
  }
  if (values.length === 0) {
    return { why: `the fit table stays as it is. ${leaves.map(({ feature, why }) => `${feature}: ${why}`).join('; ')}` };
  }
  // Before the steel pin was tried, the hole shrink rests on the room the peg moves in.
  if (table.calibrated && !knows(table, 'hole_shrink') && knows(table, 'sliding')) {
    const now_mm = Math.min(defaultOf(target)?.hole_shrink_mm ?? Infinity, table.sliding_mm);
    if (now_mm !== table.hole_shrink_mm) values.push({ value: 'hole_shrink', was_mm: table.hole_shrink_mm, now_mm });
    table.hole_shrink_mm = now_mm;
    table.not_measured.hole_shrink = now_mm === table.sliding_mm ? 'peg_room' : 'default';
  }
  const same = (p: PartView) => {
    const pinned = tableOf(p.made_for, pins, defaultOf);
    return p.made_for?.target?.printer.id === target.printer.id && pinned !== undefined && sameTable(pinned, base);
  };
  const sizes = parts.filter(same).flatMap((p) => sizeChanges(p, base, table, feedback.corrections));
  return {
    table,
    measure: {
      fit_source: fitSource(target, table, library),
      values,
      corrects,
      leaves,
      targets: [...new Set(parts.filter(same).map((p) => (p.made_for as MadeFor).name))].sort(),
      parts: [...new Set(sizes.map((s) => s.part))],
      sizes,
    },
  };
}
