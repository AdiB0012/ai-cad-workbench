// The Checks tab's words for a part's flag on default fits (F-501), for a
// size that another fit table or target moved (F-805), and for fit
// corrections (F-904). The core flags the part and sizes its holes with the
// rules engine (AD-04); this file only words the flag and the numbers.
// Names come from the model and show as text (F-810).
import type { CalibrationSize, FeatureCorrection, FeatureView, FitFlag, FitVerdict, MadeFor, PartView, PastFit, WaitingCorrection } from './core';
import type { Piece } from './calibration';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { featureName, partName } from './names.svelte';

/** What a feature that takes fit-table numbers is, as the tab names it: the plural and the singular. */
const KINDS: Record<string, [MessageKey, MessageKey]> = {
  heat_insert: ['fits.kind.heatInserts', 'fits.kind.heatInsert'],
  tapped: ['fits.kind.tappedHoles', 'fits.kind.tappedHole'],
  captive_nut: ['fits.kind.nutPockets', 'fits.kind.nutPocket'],
  bearing_seat: ['fits.kind.bearingSeats', 'fits.kind.bearingSeat'],
  clearance: ['fits.kind.clearanceHoles', 'fits.kind.clearanceHole'],
  pin_hole: ['fits.kind.pinHoles', 'fits.kind.pinHole'],
  dovetail_slot: ['fits.kind.dovetailSlots', 'fits.kind.dovetailSlot'],
  snap_catch: ['fits.kind.snapCatches', 'fits.kind.snapCatch'],
  split_joint: ['fits.kind.splitJoints', 'fits.kind.splitJoint'],
  gear_bore: ['fits.kind.gearBores', 'fits.kind.gearBore'],
};

/** The kind of a flagged feature, a key of `KINDS`, or `null` for one the tab has no word for. */
function kindOf(feature: FeatureView): string | null {
  const { kind, inputs } = feature;
  if (kind === 'hole' && typeof inputs.kind === 'string') return inputs.kind in KINDS ? inputs.kind : null;
  if (kind === 'pin' || kind === 'alignment_pin') return 'pin_hole';
  if (kind === 'dovetail') return 'dovetail_slot';
  if (kind === 'snap_fit') return 'snap_catch';
  if (kind === 'split_joint') return kind;
  // F-410: a printed gear's bore for its shaft.
  if (kind === 'gear') return 'gear_bore';
  return null;
}

/** How many holes, pockets or slots a feature makes, as far as one or several: one at each of its points, and more where a pattern or a mirror copies it. */
function countOf(feature: FeatureView, part: PartView): number {
  const points = Array.isArray(feature.inputs.at) ? Math.max(feature.inputs.at.length, 1) : 1;
  const copied = part.features.some(
    ({ kind, suppressed, inputs }) =>
      (kind === 'pattern' || kind === 'mirror') &&
      !suppressed &&
      Array.isArray(inputs.features) &&
      inputs.features.includes(feature.id),
  );
  return copied ? points + 1 : points;
}

export function listed(items: string[]): string {
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(items);
}

export function capitalised(text: string): string {
  return text.charAt(0).toLocaleUpperCase(locale()) + text.slice(1);
}

/**
 * What the flagged features are, such as "Heat-insert holes and pin
 * holes", and whether that is one hole. A feature the part no longer
 * lists, or one the tab has no word for, goes by its name.
 */
function what(flag: FitFlag, part: PartView | undefined): { text: string; one: boolean } {
  const counts = new Map<string, number>();
  const named: string[] = [];
  for (const id of flag.features) {
    const feature = part?.features.find((f) => f.id === id);
    const kind = feature ? kindOf(feature) : null;
    if (part && feature && kind) counts.set(kind, (counts.get(kind) ?? 0) + countOf(feature, part));
    else named.push(t('checks.quote', { name: featureName(part?.id ?? '', id) }));
  }
  const words = [...counts].map(([kind, n]) => t((KINDS[kind] as [MessageKey, MessageKey])[n === 1 ? 1 : 0]));
  const total = [...counts.values()].reduce((a, b) => a + b, 0) + named.length;
  return { text: capitalised(listed([...words, ...named])), one: total === 1 };
}

/** How a fit source begins when the table is a default one corrected from the user's prints (F-904). */
const CORRECTED = 'corrected:';
/** The same for a calibration that has not measured the value yet. */
const ESTIMATED = 'estimated:';

const corrected = (flag: FitFlag) => flag.fit_source.startsWith(CORRECTED);
/** The part's own calibration has not measured a value yet, and neither has the one in Settings. */
const waits = (flag: FitFlag) => flag.open.length > 0 && flag.ready.length === 0;
/** The part is on a calibration, and Settings holds another one, such as the same with the steel pin's row. */
const other = (flag: FitFlag) => flag.calibrated || (flag.open.length > 0 && flag.ready.length > 0);

/**
 * The row's label: default fits, a calibration that has not measured a value
 * yet, or another calibration than the one in Settings. A calibration holds
 * no date, so the row never says which of the two is newer.
 */
export function fitsLabel(flag: FitFlag): string {
  if (corrected(flag)) return t('fits.label.corrected');
  if (waits(flag)) return t('fits.label.open');
  return t(other(flag) ? 'fits.label.other' : 'fits.label.default');
}

/**
 * What the user can do about the flag: move the targets to the library's
 * calibration, set a target that cannot be used again, try the piece of the
 * coupon that nobody tried yet, or print the coupon.
 */
export function fitsStep(flag: FitFlag, madeFor: MadeFor | null): 'apply' | 'target' | 'rest' | 'coupon' {
  if (flag.ready.length > 0) return 'apply';
  if (madeFor && !madeFor.target) return 'target';
  return flag.open.length > 0 ? 'rest' : 'coupon';
}

/**
 * The calibration a flag with open values waits for: its printer and
 * material, and the piece of the coupon that measures them. The steel pin
 * measures the hole shrink, the printed peg the clearances.
 */
export function openCalibrationOf({ fit_source, open }: Pick<FitFlag, 'fit_source' | 'open'>): { printer: string; material: string; piece: Piece } | null {
  if (open.length === 0 || !fit_source.startsWith(ESTIMATED)) return null;
  const [printer = '', material = ''] = fit_source.slice(ESTIMATED.length).split('/');
  return { printer, material, piece: open.some((value) => value !== 'hole_shrink') ? 'peg' : 'steel' };
}

/**
 * The row's detail, such as "Heat-insert holes use the uncalibrated PETG
 * fit table. Print the fit coupon to measure your printer."
 */
export function fitsDetail(flag: FitFlag, part: PartView | undefined, madeFor: MadeFor | null): string {
  const { text, one } = what(flag, part);
  const [several, single]: [MessageKey, MessageKey] = other(flag)
    ? ['fits.detail.other', 'fits.detail.otherOne']
    : corrected(flag)
      ? ['fits.detail.corrected', 'fits.detail.correctedOne']
      : waits(flag)
        ? ['fits.detail.open', 'fits.detail.openOne']
        : ['fits.detail.default', 'fits.detail.defaultOne'];
  const first = one ? single : several;
  const then: Record<ReturnType<typeof fitsStep>, MessageKey> = {
    apply: flag.ready_corrected ? 'fits.detail.readyCorrected' : other(flag) ? 'fits.detail.move' : 'fits.detail.ready',
    target: 'fits.detail.target',
    rest: `fits.detail.rest.${openCalibrationOf(flag)?.piece ?? 'steel'}`,
    coupon: corrected(flag) ? 'fits.detail.calibrateRest' : 'fits.detail.calibrate',
  };
  return `${t(first, { what: text, material: flag.material })} ${t(then[fitsStep(flag, madeFor)])}`;
}

/**
 * The detail of a correction from a print that does not hold at the size
 * the feature has now, such as "Vent was corrected from a print at 5.00 mm.
 * At 8.00 mm it is drawn as designed. Print it to see how it fits."
 */
export function waitingDetail(part: string, { feature, made_at_mm, now_mm, from_table }: WaitingCorrection): string {
  const now = t(from_table ? 'fits.waiting.fromTable' : 'fits.waiting.asDesigned', { now: mm(now_mm) });
  return `${t('fits.waiting.madeAt', { feature: featureName(part, feature), made: mm(made_at_mm) })} ${now} ${t('fits.waiting.print')}`;
}

const SIZES: Record<string, MessageKey> = {
  diameter_mm: 'fits.size.diameter',
  depth_mm: 'fits.size.depth',
  nut_flats_mm: 'fits.size.nutFlats',
  nut_depth_mm: 'fits.size.nutDepth',
  opening_d_mm: 'fits.size.opening',
  length_mm: 'fits.size.length',
  chamfer_mm: 'fits.size.chamfer',
  neck_mm: 'fits.size.neck',
  wide_mm: 'fits.size.wide',
  width_mm: 'fits.size.width',
  extend_mm: 'fits.size.extend',
  gap_mm: 'fits.size.gap',
  thickness_mm: 'fits.size.thickness',
  trailing_edge_mm: 'fits.size.tail',
  'bore.diameter_mm': 'fits.size.diameter',
  'bore.across_flat_mm': 'fits.size.acrossFlat',
};

/** A size as the rules engine keeps it: to the micrometre, at least to 0.01 mm (NF-21). */
export function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 3 }).format(value);
}

/** What a size of the rules engine is called, such as "Nut across flats". */
export function sizeName(size: string): string {
  const key = SIZES[size];
  return key ? capitalised(t(key)) : size;
}

function sizeWords({ part, feature, size, was_mm, now_mm }: CalibrationSize) {
  const key = SIZES[size];
  return { feature: featureName(part, feature), size: key ? t(key) : size, was: mm(was_mm), now: mm(now_mm) };
}

/** One changed number with its part, such as "Inserts in Lid: Ø 4.404 → 4.217 mm". */
export function sizeLine(size: CalibrationSize): string {
  return t('fits.changed', { ...sizeWords(size), part: partName(size.part) });
}

/** The same below the part's name, such as "Inserts: Ø 4.404 → 4.217 mm". */
export function partSizeLine(size: CalibrationSize): string {
  return t('fitCorrect.changed', sizeWords(size));
}

/** Where a number's fit comes from: a default table, one corrected from prints, the user's calibration, or a value of that one that is not measured yet. */
export function fitOrigin(source: string): 'default' | 'corrected' | 'calibrated' | 'estimated' {
  if (source.startsWith(CORRECTED)) return 'corrected';
  if (source.startsWith(ESTIMATED)) return 'estimated';
  return source.startsWith('calibrated:') ? 'calibrated' : 'default';
}

/** The kind of a joint, a key of `KINDS`, by the feature type a print's row names. */
const JOINTS: Record<string, string> = { pin: 'pin_hole', alignment_pin: 'pin_hole', dovetail: 'dovetail_slot', snap_fit: 'snap_catch', gear: 'gear_bore' };

/** What one row of a print's fits is, such as "heat-insert hole" (F-904). */
export function fitKind(kind: string): string {
  const words = KINDS[JOINTS[kind] ?? kind];
  return words ? t(words[1]) : t('fits.kind.plainHole');
}

/** The size of a hole, a seat or a joint that the user measures: across, across a nut's flats, or a slot's neck. */
export function dimension(kind: string): MessageKey {
  if (kind === 'captive_nut') return 'fits.size.nutFlats';
  if (kind === 'dovetail') return 'fits.size.neck';
  if (kind === 'snap_fit' || kind === 'split_joint') return 'fits.size.width';
  return 'fits.size.diameter';
}

/** The feature a face belongs to, by the face's name (Appendix B, section 5.1). */
export function featureOfFace(face: string): string {
  return face.split(/[[./]/, 1)[0] ?? face;
}

/** Whether `feature` made the face `name`: its own, or one that a pattern or a mirror copied, which the name says after its `/`. */
export function madeBy(feature: string, name: string): boolean {
  return name.split('/').some((own) => featureOfFace(own) === feature);
}

/** One hole's correction for its part alone, such as "Inserts: Ø 4.404 → 4.504 mm". */
export function featureLine(part: string, change: FeatureCorrection, kind: string): string {
  const { feature, was_mm, now_mm } = change;
  return t('fitCorrect.changed', { feature: featureName(part, feature), size: t(dimension(kind)), was: mm(was_mm), now: mm(now_mm) });
}

/** What was said of a fit, in the user's words, with the size measured if there is one. */
export function saidLine(part: string, { feature: id, fit, measured_mm }: Pick<PastFit, 'feature' | 'measured_mm'> & { fit: FitVerdict }): string {
  const feature = featureName(part, id);
  const said = t(`fitReport.said.${fit}`);
  return measured_mm === null
    ? t('fitReport.saidOf', { feature, said })
    : t('fitReport.saidMeasured', { feature, said, measured: mm(measured_mm) });
}
