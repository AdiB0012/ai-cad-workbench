// The fits slice and the calibration math for the mock core (F-501). The
// core takes both from the rules engine (`acw-rules`, AD-04). The default
// slice is the core's own, written to `mock-fits.json` by a test in
// `crates/acw-app/tests/calibration.rs` that fails when the two differ;
// the calibration rules are copied, so the UI can be tested without the
// core.
import DEFAULTS from './mock-fits.json';
import type { CouponReport, Failure, FitTableView, FitValue, FitsView, PrinterView, StepFit } from './types';

const BUILT_IN: FitsView = DEFAULTS as FitsView;

/** The coupon's steps in mm per side and its peg, as the rules engine's. */
export const MOCK_COUPON = BUILT_IN.coupon;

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

/** What the user pushes into the holes, and the codes of a fit beyond the first or the last hole. */
const PIECES = {
  peg: { thing: 'printed peg', loose: 'calibration_peg_loose', tight: 'calibration_peg_tight' },
  steel: { thing: 'steel pin', loose: 'calibration_pin_loose', tight: 'calibration_pin_tight' },
} as const;

/** The table's values, and what stands in for one the coupon has not measured. */
type Values = Pick<FitTableView, 'press_mm' | 'sliding_mm' | 'loose_mm' | 'hole_shrink_mm' | 'not_measured'>;

/**
 * The table a report gives, or why it is refused, by the rules engine's
 * rules and words: a piece the report leaves out keeps what `kept`, the
 * pair's calibration, measured of it, and a fit no hole showed lies between
 * its neighbours.
 */
export function mockCalibrate(
  printers: PrinterView[],
  printer: string,
  material: string,
  report: CouponReport,
  kept?: FitTableView,
): FitTableView | Failure {
  const profile = printers.find((p) => p.id === printer && p.profile);
  if (!profile) {
    return { code: 'calibration_invalid', detail: `there is no printer "${printer}"` };
  }
  const usual = BUILT_IN.tables.find((t) => t.printer === (profile.fit_printer ?? printer) && t.material === material);
  if (!usual) {
    return { code: 'calibration_invalid', detail: `there is no built-in material "${material}"` };
  }
  const refuse = (code: string, message: string): Failure => ({ code, detail: `calibration of ${printer} ${material}: ${message}` });
  const steps = MOCK_COUPON.steps_mm;
  if (!report.peg && !report.steel) {
    return refuse('calibration_invalid', "the report has neither the printed peg's row nor the steel pin's");
  }
  for (const piece of ['peg', 'steel'] as const) {
    const fits = report[piece];
    if (!fits) continue;
    if (fits.length !== steps.length) {
      return refuse('calibration_invalid', `the ${piece} row has ${fits.length} fits, and the coupon has ${steps.length} holes`);
    }
    for (let i = 1; i < fits.length; i += 1) {
      const [was, now] = [fits[i - 1] ?? 'no_fit', fits[i] ?? 'no_fit'];
      if (ORDER.indexOf(now) < ORDER.indexOf(was)) {
        return refuse(
          'calibration_order',
          `the ${piece} row is tighter at ${num(steps[i])} mm (${WORD[now]}) than at ` +
            `${num(steps[i - 1])} mm (${WORD[was]}): test those holes again`,
        );
      }
    }
  }
  /** The first hole with this fit, or its share of the way between the last tighter hole and the first looser one. */
  const step = (piece: 'peg' | 'steel', fits: StepFit[], fit: StepFit): { mm: number; between: boolean } | Failure => {
    const at = fits.indexOf(fit);
    if (at >= 0) return { mm: steps[at] ?? 0, between: false };
    const rank = (f: StepFit) => ORDER.indexOf(f);
    const looser = fits.findIndex((f) => rank(f) > rank(fit));
    if (looser <= 0) {
      const { thing, loose, tight } = PIECES[piece];
      const instead = looser < 0 ? 'is still tighter in the last hole' : 'is looser in the first hole already';
      return refuse(
        looser < 0 ? tight : loose,
        `no hole gave the ${thing} a ${WORD[fit]} fit, and it ${instead}, so that clearance lies outside the coupon's steps`,
      );
    }
    const [from, to] = [steps[looser - 1] ?? 0, steps[looser] ?? 0];
    const low = rank(fits[looser - 1] ?? 'no_fit');
    const share = (rank(fit) - low) / (rank(fits[looser] ?? 'loose') - low);
    return { mm: Math.round((from + (to - from) * share) * 1000) / 1000, between: true };
  };
  const base = kept ?? usual;
  const values: Values = {
    press_mm: base.press_mm,
    sliding_mm: base.sliding_mm,
    loose_mm: base.loose_mm,
    hole_shrink_mm: base.hole_shrink_mm,
    not_measured: base.calibrated ? { ...base.not_measured } : {},
  };
  // In a table corrected from prints, a value that is still the default's was in no report (F-904).
  if (!base.calibrated) {
    for (const value of ['press', 'sliding', 'loose', 'hole_shrink'] as const) {
      if (base[`${value}_mm`] === usual[`${value}_mm`]) values.not_measured[value] = 'default';
    }
  }
  const open = (value: FitValue) => ['peg_room', 'default'].includes(values.not_measured[value] ?? '');
  const taken = (value: FitValue, piece: 'peg' | 'steel', fits: StepFit[], fit: StepFit): Failure | null => {
    const got = step(piece, fits, fit);
    if ('code' in got) return got;
    values[`${value}_mm`] = got.mm;
    if (got.between) values.not_measured[value] = 'between_holes';
    else delete values.not_measured[value];
    return null;
  };
  if (report.peg) {
    for (const fit of ['press', 'sliding', 'loose'] as const) {
      const failure = taken(fit, 'peg', report.peg, fit);
      if (failure) return failure;
    }
  }
  if (report.steel) {
    const failure = taken('hole_shrink', 'steel', report.steel, 'sliding');
    if (failure) return failure;
  } else if (open('hole_shrink') && !open('sliding')) {
    const narrower = values.sliding_mm < usual.hole_shrink_mm;
    values.hole_shrink_mm = narrower ? values.sliding_mm : usual.hole_shrink_mm;
    values.not_measured.hole_shrink = narrower ? 'peg_room' : 'default';
  }
  return {
    printer,
    material,
    calibrated: true,
    corrected: false,
    default_of: null,
    ...values,
    // The mock cites every source of the default, the core those of the values left.
    sources: Object.values(values.not_measured).includes('default') ? usual.sources : [],
    unreadable: null,
  };
}
