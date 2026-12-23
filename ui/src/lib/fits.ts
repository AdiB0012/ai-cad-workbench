// The Checks tab's words for a part's flag on default fits, and for what
// `apply_calibration` changed (F-501). The core flags the part and sizes
// its holes with the rules engine (AD-04); this file only words the flag
// and the numbers. Feature ids come from the model and show as text (F-810).
import type { CalibrationMeasure, CalibrationSize, FeatureView, FitFlag, PartView } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';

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

/** How many holes, pockets or slots a feature makes: one at each of its points. */
function countOf(feature: FeatureView): number {
  return Array.isArray(feature.inputs.at) ? Math.max(feature.inputs.at.length, 1) : 1;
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
    if (feature && kind) counts.set(kind, (counts.get(kind) ?? 0) + countOf(feature));
    else named.push(t('checks.quote', { name: id }));
  }
  const words = [...counts].map(([kind, n]) => t((KINDS[kind] as [MessageKey, MessageKey])[n === 1 ? 1 : 0]));
  const total = [...counts.values()].reduce((a, b) => a + b, 0) + named.length;
  return { text: capitalised(listed([...words, ...named])), one: total === 1 };
}

/** The row's label: default fits, or an older calibration. */
export function fitsLabel(flag: FitFlag): string {
  return t(flag.calibrated ? 'fits.label.older' : 'fits.label.default');
}

/**
 * The row's detail, such as "Heat-insert holes use the uncalibrated PETG
 * fit table. Print the fit coupon to measure your printer." `material` is
 * the target's material, as a person reads it.
 */
export function fitsDetail(flag: FitFlag, part: PartView | undefined, material: string): string {
  const { text, one } = what(flag, part);
  const first: MessageKey = flag.calibrated
    ? one
      ? 'fits.detail.olderOne'
      : 'fits.detail.older'
    : one
      ? 'fits.detail.defaultOne'
      : 'fits.detail.default';
  const then: MessageKey = !flag.newer ? 'fits.detail.calibrate' : flag.calibrated ? 'fits.detail.newer' : 'fits.detail.ready';
  return `${t(first, { what: text, material })} ${t(then)}`;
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

/** What the move did, in lines: that the project uses its calibration, then each number it changed. */
export function appliedLines(measure: CalibrationMeasure): string[] {
  const sizes = measure.sizes.map(sizeLine);
  return [t(sizes.length > 0 ? 'fits.applied' : 'fits.appliedSame'), ...sizes];
}
