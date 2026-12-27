// What the calibration form makes of the user's answers on the coupon
// (F-501), and which piece of the coupon a table still waits for. The form
// sends the answers to the core, whose rules engine works out the table
// (AD-04): no fit is computed here.
import type { CouponReport, FitTableView, FitValue, StandIn, StepFit } from './core';

/** A column of the report: the printed peg's or the steel pin's. */
export type Piece = keyof CouponReport;

/** One answer per hole, tightest hole first; `null` while there is none. */
export type Answers = (StepFit | null)[];

/**
 * The user's answers with those that follow from them: a piece that wobbles
 * in a hole wobbles in every wider one, and one that does not go into a hole
 * goes into no tighter one. An answer the user gave stays as it is, also
 * where it contradicts another: the core says so then.
 */
export function withImplied(answers: Answers): Answers {
  const wobbles = answers.indexOf('loose');
  const closed = answers.lastIndexOf('no_fit');
  return answers.map((given, i) => {
    if (given !== null) return given;
    if (wobbles >= 0 && i > wobbles) return 'loose';
    return i < closed ? 'no_fit' : null;
  });
}

/** Whether a column has all its answers, some or none. */
export function filled(answers: Answers): 'full' | 'partly' | 'empty' {
  const full = withImplied(answers);
  if (full.every((fit) => fit === null)) return 'empty';
  return full.includes(null) ? 'partly' : 'full';
}

/**
 * The report of both columns, or `null` while there is none to send: a
 * column is left out when nobody tried its piece, and is full otherwise.
 */
export function reportOf(answers: Record<Piece, Answers>): CouponReport | null {
  const pieces = (['peg', 'steel'] as const).filter((piece) => filled(answers[piece]) !== 'empty');
  if (pieces.length === 0 || pieces.some((piece) => filled(answers[piece]) === 'partly')) return null;
  return Object.fromEntries(pieces.map((piece) => [piece, withImplied(answers[piece])]));
}

/** The table's values, in its order, each with the piece of the coupon that measures it. */
export const VALUES: { value: FitValue; key: 'press_mm' | 'sliding_mm' | 'loose_mm' | 'hole_shrink_mm'; piece: Piece }[] = [
  { value: 'press', key: 'press_mm', piece: 'peg' },
  { value: 'sliding', key: 'sliding_mm', piece: 'peg' },
  { value: 'loose', key: 'loose_mm', piece: 'peg' },
  { value: 'hole_shrink', key: 'hole_shrink_mm', piece: 'steel' },
];

/** Whether the user's print decides a value although no hole showed it: it lies between two that did. */
export const settled = (standIn: StandIn | undefined): boolean => standIn === undefined || standIn === 'between_holes';

/** The pieces of the coupon that a calibrated table still waits for. */
export function untried({ calibrated, not_measured }: Pick<FitTableView, 'calibrated' | 'not_measured'>): Piece[] {
  if (!calibrated) return [];
  return [...new Set(VALUES.filter(({ value }) => !settled(not_measured[value])).map(({ piece }) => piece))];
}

/** What stands in for the values a calibrated table has not measured, each once, in the table's order. */
export function standIns({ not_measured }: Pick<FitTableView, 'not_measured'>): StandIn[] {
  return [...new Set(VALUES.flatMap(({ value }) => not_measured[value] ?? []))];
}
