// The Checks tab's words for a part's flag on default fits, and for what
// `apply_calibration` changed (F-501). The core flags the part and sizes
// its holes with the rules engine (AD-04); this file only words the flag
// and the numbers. Feature ids come from the model and show as text (F-810).
import type { CalibrationMeasure, CalibrationSize, FeatureView, FitFlag, MadeFor, PartView } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { madeForLine } from './target';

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
};

/** The kind of a flagged feature, a key of `KINDS`, or `null` for one the tab has no word for. */
function kindOf(feature: FeatureView): string | null {
  const { kind, inputs } = feature;
  if (kind === 'hole' && typeof inputs.kind === 'string') return inputs.kind in KINDS ? inputs.kind : null;
  if (kind === 'pin' || kind === 'alignment_pin') return 'pin_hole';
  if (kind === 'dovetail') return 'dovetail_slot';
  if (kind === 'snap_fit') return 'snap_catch';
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

function listed(items: string[]): string {
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(items);
}

function capitalised(text: string): string {
  return text.charAt(0).toLocaleUpperCase(locale()) + text.slice(1);
}

/**
 * What the flagged features are, such as "Heat-insert holes and pin
 * holes", and whether that is one hole. A feature the part no longer
 * lists, or one the tab has no word for, goes by its id.
 */
function what(flag: FitFlag, part: PartView | undefined): { text: string; one: boolean } {
  const counts = new Map<string, number>();
  const named: string[] = [];
  for (const id of flag.features) {
    const feature = part?.features.find((f) => f.id === id);
    const kind = feature ? kindOf(feature) : null;
    if (part && feature && kind) counts.set(kind, (counts.get(kind) ?? 0) + countOf(feature, part));
    else named.push(t('checks.quote', { name: id }));
  }
  const words = [...counts].map(([kind, n]) => t((KINDS[kind] as [MessageKey, MessageKey])[n === 1 ? 1 : 0]));
  const total = [...counts.values()].reduce((a, b) => a + b, 0) + named.length;
  return { text: capitalised(listed([...words, ...named])), one: total === 1 };
}

/**
 * The row's label: default fits, or another calibration than the one in
 * Settings. A calibration holds no date, so the row never says which of
 * the two is newer.
 */
export function fitsLabel(flag: FitFlag): string {
  return t(flag.calibrated ? 'fits.label.other' : 'fits.label.default');
}

/**
 * What the user can do about the flag: move the targets to the library's
 * calibration, set a target that cannot be used again, or print the coupon.
 */
export function fitsStep(flag: FitFlag, madeFor: MadeFor | null): 'apply' | 'target' | 'coupon' {
  if (flag.ready.length > 0) return 'apply';
  return madeFor && !madeFor.target ? 'target' : 'coupon';
}

/**
 * The row's detail, such as "Heat-insert holes use the uncalibrated PETG
 * fit table. Print the fit coupon to measure your printer."
 */
export function fitsDetail(flag: FitFlag, part: PartView | undefined, madeFor: MadeFor | null): string {
  const { text, one } = what(flag, part);
  const first: MessageKey = flag.calibrated
    ? one
      ? 'fits.detail.otherOne'
      : 'fits.detail.other'
    : one
      ? 'fits.detail.defaultOne'
      : 'fits.detail.default';
  const then: Record<ReturnType<typeof fitsStep>, MessageKey> = {
    apply: flag.calibrated ? 'fits.detail.move' : 'fits.detail.ready',
    target: 'fits.detail.target',
    coupon: 'fits.detail.calibrate',
  };
  return `${t(first, { what: text, material: flag.material })} ${t(then[fitsStep(flag, madeFor)])}`;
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
};

/** A size as the rules engine keeps it: to the micrometre, at least to 0.01 mm (NF-21). */
function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 3 }).format(value);
}

/** One changed number, such as "inserts in lid: Ø 4.404 → 4.217 mm". */
export function sizeLine(size: CalibrationSize): string {
  const key = SIZES[size.size];
  return t('fits.changed', {
    feature: size.feature,
    part: size.part,
    size: key ? t(key) : size.size,
    was: mm(size.was_mm),
    now: mm(size.now_mm),
  });
}

/**
 * What the move did, in lines: what is made with the calibration now, then
 * each number it changed. `known` holds what the project and its parts are
 * made for, which names a target in the user's language.
 */
export function appliedLines(measure: CalibrationMeasure, known: (MadeFor | null)[]): string[] {
  const sizes = measure.sizes.map(sizeLine);
  const lines = measure.targets.map(({ target, made_for }) => {
    const made = known.find((m) => m?.name === target);
    return made?.target ? madeForLine(made, t) : made_for;
  });
  const targets = listed(lines);
  return [t(sizes.length > 0 ? 'fits.applied' : 'fits.appliedSame', { targets }), ...sizes];
}
