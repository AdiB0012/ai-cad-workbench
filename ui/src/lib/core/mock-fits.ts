// The fits slice and the calibration math for the mock core (F-501). The
// core takes both from the rules engine (`acw-rules`, AD-04). The default
// slice is the core's own, written to `mock-fits.json` by a test in
// `crates/acw-app/tests/calibration.rs` that fails when the two differ;
// the calibration rules are copied, so the UI can be tested without the
// core.
import DEFAULTS from './mock-fits.json';
import type { CouponReport, Failure, FitTableView, FitsView, PrinterView, StepFit } from './types';

const BUILT_IN: FitsView = DEFAULTS as FitsView;

/** The coupon's steps in mm per side and its peg, as the rules engine's. */
export const MOCK_COUPON = BUILT_IN.coupon;

/** The largest clearance and hole shrink a table may hold (`acw-rules`, fit.rs). */
const MAX_CLEARANCE_MM = 1.0;
const MAX_HOLE_SHRINK_MM = 0.5;

/**
 * The fits slice of these printers, with the calibrated tables in place of
 * their defaults. An imported printer shows the defaults of the built-in
 * one it names (F-500).
 */
export function mockFits(
  printers: PrinterView[],
  calibrated: Map<string, FitTableView>,
  libraryError: Failure | null = null,
): FitsView {
  const profiles = printers.flatMap((p) => p.profile ?? []);
  const tables = profiles.flatMap((p) => {
    const from = p.fit_printer ?? p.id;
    const default_of = from === p.id ? null : (BUILT_IN.printers.find((b) => b.id === from)?.name ?? null);
    return BUILT_IN.tables
      .filter((t) => t.printer === from)
      .map((t) => calibrated.get(`${p.id} ${t.material}`) ?? { ...t, printer: p.id, default_of });
  });
  return {
    ...structuredClone(BUILT_IN),
    printers: profiles.map(({ id, name }) => ({ id, name })),
    tables: structuredClone(tables),
    library_error: structuredClone(libraryError),
  };
}

const ORDER: StepFit[] = ['no_fit', 'press', 'sliding', 'loose'];
const WORD: Record<StepFit, string> = { no_fit: 'no fit', press: 'press', sliding: 'sliding', loose: 'loose' };

/** A number as Rust's `Display` writes it: 0.2, 0.15, 0. */
function num(value: number | undefined): string {
  return String(value ?? 0);
}

/** The table a report gives, or why it is refused, by the rules engine's rules and words. */
export function mockCalibrate(
  printers: PrinterView[],
  printer: string,
  material: string,
  report: CouponReport,
): FitTableView | Failure {
  if (!printers.some((p) => p.id === printer && p.profile)) {
    return { code: 'calibration_invalid', detail: `there is no printer "${printer}"` };
  }
  if (!BUILT_IN.materials.some((m) => m.id === material)) {
    return { code: 'calibration_invalid', detail: `there is no built-in material "${material}"` };
  }
  const refuse = (message: string): Failure => ({
    code: 'calibration_invalid',
    detail: `calibration of ${printer} ${material}: ${message}`,
  });
  const steps = MOCK_COUPON.steps_mm;
  const rows: [string, StepFit[]][] = [
    ['peg', report.peg],
    ['steel', report.steel],
  ];
  for (const [name, fits] of rows) {
    if (fits.length !== steps.length) {
      return refuse(`the ${name} row has ${fits.length} fits, and the coupon has ${steps.length} holes`);
    }
    for (let i = 1; i < fits.length; i += 1) {
      const [was, now] = [fits[i - 1] ?? 'no_fit', fits[i] ?? 'no_fit'];
      if (ORDER.indexOf(now) < ORDER.indexOf(was)) {
        return refuse(
          `the ${name} row is tighter at ${num(steps[i])} mm (${WORD[now]}) than at ` +
            `${num(steps[i - 1])} mm (${WORD[was]}): test those holes again`,
        );
      }
    }
  }
  const first = (thing: string, fits: StepFit[], fit: StepFit): number | Failure => {
    const step = steps[fits.indexOf(fit)];
    return step === undefined
      ? refuse(`no hole gave the ${thing} a ${WORD[fit]} fit, so that clearance lies outside the coupon's steps`)
      : step;
  };
  const [press, sliding, loose, shrink] = [
    first('printed peg', report.peg, 'press'),
    first('printed peg', report.peg, 'sliding'),
    first('printed peg', report.peg, 'loose'),
    first('steel pin', report.steel, 'sliding'),
  ];
  if (typeof press !== 'number') return press;
  if (typeof sliding !== 'number') return sliding;
  if (typeof loose !== 'number') return loose;
  if (typeof shrink !== 'number') return shrink;
  // FitTable::validate, as calibrate runs it.
  const table = `fit table ${printer} ${material}`;
  for (const [field, value, max] of [
    ['press', press, MAX_CLEARANCE_MM],
    ['sliding', sliding, MAX_CLEARANCE_MM],
    ['loose', loose, MAX_CLEARANCE_MM],
    ['hole_shrink', shrink, MAX_HOLE_SHRINK_MM],
  ] as const) {
    if (!Number.isFinite(value) || value < 0 || value > max) {
      return {
        code: 'calibration_invalid',
        detail: `${table}: ${field} must be between 0 and ${num(max)} mm per side, not ${num(value)}`,
      };
    }
  }
  if (!(press < sliding && sliding < loose)) {
    return {
      code: 'calibration_invalid',
      detail:
        `${table}: the clearances must grow from press to sliding to loose, ` +
        `and they are ${num(press)}, ${num(sliding)} and ${num(loose)} mm`,
    };
  }
  return {
    printer,
    material,
    calibrated: true,
    corrected: false,
    default_of: null,
    press_mm: press,
    sliding_mm: sliding,
    loose_mm: loose,
    hole_shrink_mm: shrink,
    sources: [],
    unreadable: null,
  };
}
