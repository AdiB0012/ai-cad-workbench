// The fits slice and the calibration math for the mock core (F-501). The
// core takes both from the rules engine (`acw-rules`, AD-04); the mock
// copies their rules so the UI can be tested without it.
import type { CouponReport, Failure, FitTableView, FitsView, StepFit } from './types';

/** The coupon's steps in mm per side and its peg, as the rules engine's. */
export const MOCK_COUPON = { steps_mm: [0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4], peg_mm: 6 };

const PRINTERS = [
  { id: 'bambu-lab-p1p', name: 'Bambu Lab P1P' },
  { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
];

/** The built-in materials and their default sliding clearance. */
const MATERIALS: { id: string; name: string; sliding: number }[] = [
  { id: 'pla', name: 'PLA', sliding: 0.2 },
  { id: 'petg', name: 'PETG', sliding: 0.25 },
  { id: 'asa', name: 'ASA', sliding: 0.3 },
  { id: 'abs', name: 'ABS', sliding: 0.25 },
  { id: 'pa', name: 'PA', sliding: 0.25 },
  { id: 'pa-cf', name: 'PA-CF', sliding: 0.25 },
  { id: 'tpu', name: 'TPU', sliding: 0.25 },
];

const SOURCES = [
  { title: 'Sovol: FDM 3D printing tolerances and fits', url: 'https://www.sovol3d.com/blogs/news/fits' },
  { title: 'Bambu Studio: general hole compensation', url: 'https://github.com/bambulab/BambuStudio' },
];

function defaultTable(printer: string, material: string, sliding: number): FitTableView {
  return {
    printer,
    material,
    calibrated: false,
    press_mm: 0.1,
    sliding_mm: sliding,
    loose_mm: 0.4,
    hole_shrink_mm: 0.186,
    sources: structuredClone(SOURCES),
    unreadable: null,
  };
}

/** The fits slice, with the calibrated tables in place of their defaults. */
export function mockFits(calibrated: Map<string, FitTableView>, libraryError: Failure | null = null): FitsView {
  return {
    printers: structuredClone(PRINTERS),
    materials: MATERIALS.map(({ id, name }) => ({ id, name })),
    tables: PRINTERS.flatMap((p) =>
      MATERIALS.map(
        (m) => structuredClone(calibrated.get(`${p.id} ${m.id}`)) ?? defaultTable(p.id, m.id, m.sliding),
      ),
    ),
    coupon: structuredClone(MOCK_COUPON),
    error: null,
    library_error: structuredClone(libraryError),
  };
}

const ORDER: StepFit[] = ['no_fit', 'press', 'sliding', 'loose'];
const WORD: Record<StepFit, string> = { no_fit: 'no fit', press: 'press', sliding: 'sliding', loose: 'loose' };

function mm(step: number | undefined): string {
  return (step ?? 0).toFixed(2);
}

function invalid(detail: string): Failure {
  return { code: 'calibration_invalid', detail };
}

/** The table a report gives, or why it is refused, by the rules engine's rules. */
export function mockCalibrate(printer: string, material: string, report: CouponReport): FitTableView | Failure {
  if (!PRINTERS.some((p) => p.id === printer)) return invalid(`"${printer}" is not a built-in printer`);
  if (!MATERIALS.some((m) => m.id === material)) return invalid(`"${material}" is not a built-in material`);
  const steps = MOCK_COUPON.steps_mm;
  const rows: [string, string, StepFit[]][] = [
    ['peg', 'printed peg', report.peg],
    ['steel', 'steel pin', report.steel],
  ];
  for (const [name, , fits] of rows) {
    if (fits.length !== steps.length) {
      return invalid(`the ${name} row has ${fits.length} fits, and the coupon has ${steps.length} holes`);
    }
    for (let i = 1; i < fits.length; i += 1) {
      const [was, now] = [fits[i - 1] ?? 'no_fit', fits[i] ?? 'no_fit'];
      if (ORDER.indexOf(now) < ORDER.indexOf(was)) {
        return invalid(
          `the ${name} row is tighter at ${mm(steps[i])} mm (${WORD[now]}) than at ` +
            `${mm(steps[i - 1])} mm (${WORD[was]}): test those holes again`,
        );
      }
    }
  }
  const first = (thing: string, fits: StepFit[], fit: StepFit): number | Failure => {
    const at = fits.indexOf(fit);
    const step = steps[at];
    return step === undefined
      ? invalid(`no hole gave the ${thing} a ${WORD[fit]} fit, so that clearance lies outside the coupon's steps`)
      : step;
  };
  const values = [
    first('printed peg', report.peg, 'press'),
    first('printed peg', report.peg, 'sliding'),
    first('printed peg', report.peg, 'loose'),
    first('steel pin', report.steel, 'sliding'),
  ];
  const [press, sliding, loose, shrink] = values;
  if (typeof press !== 'number') return press ?? invalid('no press fit');
  if (typeof sliding !== 'number') return sliding ?? invalid('no sliding fit');
  if (typeof loose !== 'number') return loose ?? invalid('no loose fit');
  if (typeof shrink !== 'number') return shrink ?? invalid('no hole shrink');
  return {
    printer,
    material,
    calibrated: true,
    press_mm: press,
    sliding_mm: sliding,
    loose_mm: loose,
    hole_shrink_mm: shrink,
    sources: [],
    unreadable: null,
  };
}
