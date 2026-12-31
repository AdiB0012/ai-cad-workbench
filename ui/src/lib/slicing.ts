// What a part takes to print, as the user's slicer works it out (F-510): how
// the window words the time, the filament, the support and the cost, and why
// there is none. The core runs the slicer and prices the filament; this only
// formats what it sent. The app's own estimate of the mass stands beside it
// (`lib/mass.ts`).
import type { NotSliced, NotSlicedCode, PartSlicing, PlateSlicing, PriceOf, SlicedPart, SlicerApp, SlicerInUse } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';

/** The names of the slicers the app can run without a window. */
const SLICERS: Record<SlicerApp, string> = {
  bambustudio: 'Bambu Studio',
  orcaslicer: 'OrcaSlicer',
  prusaslicer: 'PrusaSlicer',
};

export function slicerName(app: SlicerApp): string {
  return SLICERS[app];
}

/** A duration to the second, such as "1 h 12 min 5 s", as a slicer's window shows it. */
export function exactTime(seconds: number): string {
  const whole = Math.max(0, Math.round(seconds));
  const [hours, minutes, rest] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60, whole % 60];
  const words = [
    hours > 0 ? t('slicing.hours', { hours }) : null,
    minutes > 0 ? t('slicing.minutes', { minutes }) : null,
    rest > 0 || whole === 0 ? t('slicing.seconds', { seconds: rest }) : null,
  ];
  return words.filter((word) => word !== null).join(' ');
}

/** From here on a print's time shows to the minute, in seconds. */
const TO_THE_MINUTE_S = 3600;

/** A print's time, to the minute from an hour on. */
export function printTime(seconds: number): string {
  return exactTime(seconds < TO_THE_MINUTE_S ? seconds : Math.round(seconds / 60) * 60);
}

/** An amount of filament in grams, to 0.1 g. */
export function filament(grams: number): string {
  return t('preview.g', { value: grams.toFixed(1) });
}

/** What filament costs, in the user's currency. Less than the smallest coin is not nothing. */
export function money({ amount, currency }: PriceOf): string {
  const format = new Intl.NumberFormat(locale(), { style: 'currency', currency });
  const coin = 10 ** -(format.resolvedOptions().maximumFractionDigits ?? 2);
  return amount > 0 && amount < coin / 2 ? t('slicing.under', { cost: format.format(coin) }) : format.format(amount);
}

/** The support a print takes, or that it takes none. */
export function supportText(sliced: SlicedPart): string {
  if (sliced.support_grams <= 0) return t('slicing.noSupport');
  return t('slicing.support', { grams: sliced.support_grams.toFixed(1), volume: sliced.support_cm3.toFixed(2) });
}

/** Whether a print that needs supports came out of the slicer without any, so what hangs over prints in the air. */
export function isBare(supports: boolean, sliced: SlicedPart | null): boolean {
  return supports && sliced !== null && sliced.support_grams <= 0;
}

/**
 * What to set for the supports in the window of the slicer in use, in its own
 * words: the values it starts with leave some overhangs without any (F-509).
 * Without one the app knows, in those of Bambu Studio, whose printers are the
 * built-in ones.
 */
export function supportSettings({ in_use, support_angle_deg: angle }: SlicerInUse): string {
  const app = (Object.keys(SLICERS) as SlicerApp[]).find((one) => SLICERS[one] === in_use) ?? 'bambustudio';
  return angle === null ? '' : t(`slicer.supports.${app}`, { angle });
}

/** The tooltip of what to do about supports: `how`, where there is more to say, and why the slicer's own values will not do. */
export const supportTitle = (how: string | null = null): string => [how, t('slicer.supportsWhy')].filter((line) => line !== null).join('\n');

/** The line under a part: its time, its filament with the support in it, and what that costs. */
export function sliceLine(sliced: SlicedPart): string {
  const grams = sliced.grams.toFixed(1);
  const support = sliced.support_grams.toFixed(1);
  return [
    printTime(sliced.time_s),
    // Under 0.05 g it would read as no support.
    support === '0.0' ? t('preview.g', { value: grams }) : t('slicing.withSupport', { grams, support }),
    ...(sliced.cost ? [money(sliced.cost)] : []),
  ].join(' · ');
}

/** What a build plate takes to print, such as "3 h 12 min · 46.0 g PETG" (F-511). */
export function plateFacts(sliced: SlicedPart, material: string): string {
  const [grams, support] = [sliced.grams.toFixed(1), sliced.support_grams.toFixed(1)];
  return [
    printTime(sliced.time_s),
    support === '0.0' ? t('slicing.plate.filament', { grams, material }) : t('slicing.plate.support', { grams, material, support }),
    ...(sliced.cost ? [money(sliced.cost)] : []),
  ].join(' · ');
}

/** The slicer and the layers it sliced with, such as "Bambu Studio · 0.20 mm layers". */
export function slicedBy({ profile }: SlicedPart): string {
  return [slicerName(profile.slicer), t('slicing.layers', { height: profile.layer_height_mm.toFixed(2) })].join(' · ');
}

/** The tooltip of the numbers: the exact time, and the presets, which the user may pick otherwise in the slicer. */
export function sliceTitle(sliced: SlicedPart): string {
  const { printer, process, filament: spool, adjusted, support_angle_deg: angle } = sliced.profile;
  return [
    t('slicing.title', { slicer: slicerName(sliced.profile.slicer), time: exactTime(sliced.time_s) }),
    t('slicing.presets', { printer, process, filament: spool }),
    adjusted ? t('slicing.adjusted') : null,
    angle === null ? null : t('slicing.supportAngle', { angle }),
    t('slicing.yours'),
  ]
    .filter((line) => line !== null)
    .join('\n');
}

const REASONS: Record<NotSlicedCode, MessageKey> = {
  too_big: 'slicing.no.too_big',
  no_file: 'slicing.no.no_file',
  unknown_slicer: 'slicing.no.unknown_slicer',
  no_presets: 'slicing.no.no_presets',
  no_printer: 'slicing.no.no_printer',
  no_filament: 'slicing.no.no_filament',
  presets_unreadable: 'slicing.no.presets_unreadable',
  not_started: 'slicing.no.not_started',
  failed: 'slicing.no.failed',
  too_slow: 'slicing.no.too_slow',
  no_slicer: 'slicing.noSlicer',
  not_for_connect: 'slicing.no.unknown_slicer',
};

/** The reasons that are about a build plate and not a part (F-511). */
const PLATE_REASONS: Partial<Record<NotSlicedCode, MessageKey>> = {
  too_big: 'slicing.plate.too_big',
  no_file: 'slicing.plate.no_file',
  failed: 'slicing.plate.failed',
};

/** Why a part, or a build plate, has no print time. */
export function whyNotSliced({ code, slicer }: NotSliced, of: 'part' | 'plate' = 'part'): string {
  const reason = (of === 'plate' ? PLATE_REASONS[code] : undefined) ?? REASONS[code];
  return t(reason, { slicer: slicer ?? t('slicer.program') });
}

/** Whether slicing again may end otherwise. A part that is too big stays so until it changes. */
export function mayWork({ code }: NotSliced): boolean {
  return code !== 'too_big';
}

/** What the window knows of the print time of a part or a build plate. */
export type SliceState = 'sliced' | 'failed' | 'waiting';

export function sliceState(row: PartSlicing | PlateSlicing): SliceState {
  if (row.sliced) return 'sliced';
  return row.not_sliced ? 'failed' : 'waiting';
}

/** What a value became more or less by, such as "+43 s". */
export function difference(by: number, text: (size: number) => string): string {
  return `${by < 0 ? '−' : '+'}${text(Math.abs(by))}`;
}
