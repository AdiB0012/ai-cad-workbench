// The words of the list on the Checks tab that says what a new target did
// to the parts (F-805). The core checks the parts again and compares; this
// file only words the result. Names come from the project's files and show
// as text (F-810).
import type { CheckChange, PrintCheckStatus, RetargetedPart, TargetChangeView, TargetGroup, TargetView } from './core';
import { checkName, checksError, resultLabel, statusName } from './checks';
import { fitOrigin, listed, partSizeLine } from './fits';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { lifecycleLabel } from './lifecycle';
import { wayText } from './orientation';
import { madeForLine, nozzleLabel } from './target';

function arrow(was: string, now: string): string {
  return t('change.from', { was, now });
}

/** The choices that differ, such as "0.4 mm nozzle → 0.6 mm nozzle · PLA → PETG". */
function differences(was: TargetView, now: TargetView): string {
  const pieces = ({ printer, nozzle_mm, nozzle_material, material, plate }: TargetView) => [
    printer.name,
    nozzleLabel(nozzle_mm, nozzle_material, t),
    material.name,
    plate.name,
  ];
  const before = pieces(was);
  return pieces(now)
    .flatMap((piece, i) => (piece === before[i] ? [] : [arrow(before[i] ?? '', piece)]))
    .join(' · ');
}

const FITS: Record<ReturnType<typeof fitOrigin>, [MessageKey, MessageKey]> = {
  default: ['change.fits.default', 'change.fits.otherDefault'],
  corrected: ['change.fits.corrected', 'change.fits.otherCorrected'],
  calibrated: ['change.fits.calibrated', 'change.fits.otherCalibrated'],
  estimated: ['change.fits.calibrated', 'change.fits.otherCalibrated'],
};

/** What another fit table is, such as "default fits → your calibration", or "another calibration". */
function fitTables(was: string, now: string): string {
  const [before, after] = [fitOrigin(was), fitOrigin(now)];
  return before === after ? t(FITS[after][1]) : arrow(t(FITS[before][0]), t(FITS[after][0]));
}

/** What the group's parts moved from and to. */
export function groupLine({ kind, was, now, fits }: TargetGroup): string {
  if (!now) return t('change.none');
  const target = madeForLine(now, t);
  if (!was) return t('change.first', { target });
  if (fits) return t('change.fitTable', { target, fits: fitTables(fits.was, fits.now) });
  if (kind === 'values') return t('change.values', { target });
  // Two choices can share a name; the lines in full say no less then.
  return (was.target && now.target && differences(was.target, now.target)) || arrow(madeForLine(was, t), target);
}

const partsOf = (change: TargetChangeView): RetargetedPart[] => change.groups.flatMap((group) => group.parts);

/** Whether the change did something to the part that the list names, as far as is known. */
export function isChanged(part: RetargetedPart): boolean {
  const { status_changed, checks, sizes, best, error, edited } = part;
  return status_changed || checks.length > 0 || sizes.length > 0 || best !== null || error !== null || edited;
}

/** The parts whose checks ended and came out as before. */
export function unchangedLine(change: TargetChangeView): string | null {
  const same = partsOf(change).filter((part) => part.after !== null && !isChanged(part));
  return same.length > 0 ? t('change.unchanged', { parts: listed(same.map((part) => partName(part.part))) }) : null;
}

function counted(count: number, none: MessageKey, one: MessageKey, many: MessageKey): string {
  return count === 0 ? t(none) : count === 1 ? t(one) : t(many, { count });
}

/** Such as "3 parts checked again: 1 status changed, 2 sizes moved.", or how far the checks have come. */
export function summaryLine(change: TargetChangeView): string {
  const parts = partsOf(change);
  const done = parts.filter((part) => part.after !== null).length;
  if (done < parts.length) return t('change.checking', { done, total: parts.length });
  const checked = parts.length === 1 ? t('change.part') : t('change.parts', { count: parts.length });
  if (!parts.some(isChanged)) return t('change.nothing', { checked });
  const statuses = parts.filter((part) => part.status_changed).length;
  const sizes = parts.reduce((sum, part) => sum + part.sizes.length, 0);
  return t('change.summary', {
    checked,
    statuses: counted(statuses, 'change.noStatus', 'change.status', 'change.statuses'),
    sizes: counted(sizes, 'change.noSize', 'change.size', 'change.sizes'),
  });
}

/** The part's status, such as "Checked → Modeled · 1 warning". */
export function standingLine({ before, after, status_changed }: RetargetedPart): string {
  if (!after) return t('checks.checking');
  const now = lifecycleLabel(after, t);
  return before && status_changed ? arrow(lifecycleLabel(before, t), now) : now;
}

/** A check that came out otherwise, such as "Wall 1.00 mm: Pass → Warning". */
export function checkLine({ check, was, now }: CheckChange): string {
  const status = now ? statusName(now.status) : t('checks.status.notChecked');
  return t('change.check', {
    check: now ? resultLabel(now) : checkName(check),
    status: was ? arrow(statusName(was), status) : status,
  });
}

/** Everything the list says below a part's name, a line each, with the badge of a check. */
export function partLines(part: RetargetedPart): { text: string; badge?: PrintCheckStatus | 'none' }[] {
  return [
    ...part.checks.map((check) => ({ text: checkLine(check), badge: check.now?.status ?? ('none' as const) })),
    ...(part.error ? [{ text: checksError(part.error) }] : []),
    ...part.sizes.map((size) => ({ text: partSizeLine(size) })),
    ...(part.best ? [{ text: t('change.best', { was: wayText(part.best.was), now: wayText(part.best.now) }) }] : []),
    ...(part.edited ? [{ text: t('change.edited') }] : []),
  ];
}
