// Print prep (spec section 7, "Modes"; F-903 to F-906): which part lies on
// the plate, what each part needs before, on and after the printer, and
// what each print record says. The core derives a part's lifecycle and
// which edit made a print outdated (AD-14, F-905); this file only sorts and
// words them. Names of edits and parts show as text (F-810).
import type { BuildPlateView, MadeFor, OnPlate, PartChecks, PartMesh, PartView, PrintView } from './core';
import type { CoreState } from './core-state.svelte';
import { fitOrigin, fitsStep, listed } from './fits';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { featureName } from './names.svelte';
import { lifecycleLabel } from './lifecycle';
import { showsOrientation } from './orientation';
import { inPieces } from './pieces';
import { allOnPlates, holds, piecesOf, pickedPlate, plateHolding } from './plates';
import { causeName } from './print-failure';
import { isMade } from './references';
import type { View } from './view.svelte';

/** What a part needs next, as the list above the project tree groups the parts. */
export type PrintNeed = 'report' | 'print' | 'reprint' | 'export' | 'check' | 'done';

/** The groups in the list's order, the nearest to done first, and the finished parts last. */
export const NEEDS: readonly { need: PrintNeed; title: MessageKey }[] = [
  { need: 'report', title: 'prep.need.report' },
  { need: 'print', title: 'prep.need.print' },
  { need: 'reprint', title: 'prep.need.reprint' },
  { need: 'export', title: 'prep.need.export' },
  { need: 'check', title: 'prep.need.check' },
  { need: 'done', title: 'prep.need.done' },
];

/**
 * What a part needs. One whose good print is of an earlier version is on
 * the reprint list, whatever its new version still needs (F-905).
 */
export function needOf({ lifecycle }: PartView): PrintNeed {
  if (lifecycle.outdated) return 'reprint';
  switch (lifecycle.status) {
    case 'planned':
    case 'modeled':
      return 'check';
    case 'checked':
      return 'export';
    case 'print_ready':
      return 'print';
    case 'printed':
      return 'report';
    case 'fit_confirmed':
      return 'done';
  }
}

export interface PrintGroup {
  need: PrintNeed;
  title: MessageKey;
  parts: PartView[];
}

/**
 * Every part that prints once, by what it needs; a need without a part has no
 * group. A file to design around needs nothing (F-704), and a part that
 * prints in pieces has them listed in its place (F-803).
 */
export function printGroups(parts: readonly PartView[]): PrintGroup[] {
  const prints = parts.filter((part) => isMade(part) && !inPieces(part));
  return NEEDS.map((group) => ({ ...group, parts: prints.filter((part) => needOf(part) === group.need) })).filter((group) => group.parts.length > 0);
}

/**
 * The groups below the plates: a part whose pieces all lie on plates is in
 * their list and leaves its own, unless the user has its fit to report or is
 * done with it (F-511).
 */
export function groupsBesidePlates(core: CoreState): PrintGroup[] {
  const stays = (part: PartView) => ['report', 'done'].includes(needOf(part)) || !allOnPlates(core, part.id);
  return printGroups(core.parts.filter(stays));
}

/**
 * The part on the plate: the one in view, else the last one that was, else
 * the first of the list. A split part never lies there itself: its first
 * piece does (F-803). On a plate the user opened that has none of them,
 * it is the first one there. The window never selects it by itself, since
 * the assistant reads the selection (F-110).
 */
export function partOnPlate(core: CoreState, view: View): PartView | null {
  const last = core.partInView ?? core.parts.find((part) => part.id === view.lastPart) ?? null;
  const wanted = inPieces(last) ? (core.parts.find((part) => part.id === last?.printed_as?.[0]) ?? last) : last;
  const plate = pickedPlate(core, view);
  if (plate && !(wanted && holds(plate, wanted.id))) return core.parts.find((part) => part.id === plate.pieces[0]?.part) ?? wanted;
  return wanted ?? printGroups(core.parts)[0]?.parts[0] ?? null;
}

/**
 * The plate Print prep shows with all that lies on it (F-511): the one the
 * user opened, else the first with the part they look at. `null` where that
 * part shows alone: it lies on none, a change that waits shows against it, or
 * the fit report asks about its holes, which the user clicks there.
 */
export function plateShown(core: CoreState, view: View): BuildPlateView | null {
  if (view.mode !== 'print' || core.pendingChange !== null) return null;
  const part = partOnPlate(core, view);
  if (part === null || (view.showsFit && askedPrint(part) !== null)) return null;
  return pickedPlate(core, view) ?? plateHolding(core, part.id);
}

/** The part the window speaks of: in Print prep the one on the plate, elsewhere the one in view. */
export function partShown(core: CoreState, view: View): PartView | null {
  return view.mode === 'print' ? partOnPlate(core, view) : core.partInView;
}

/** How `part` lies on its plate, or `null` without a target that can be used. */
export function plateOf(plates: readonly OnPlate[], part: string | undefined): OnPlate | null {
  return plates.find((on) => on.part === part) ?? null;
}

/** The newest print of `part` the user is asked to report on (F-904): of the part, or a test piece of it (F-513). */
export function askedPrint(part: PartView | null): PrintView | null {
  return part?.prints.find((print) => print.asks) ?? null;
}

/** The prints of the part itself. A test piece says nothing of the part as a whole (F-513). */
export function wholePrints(part: PartView): PrintView[] {
  return part.prints.filter((print) => print.test_piece === null);
}

/** What was on a test piece, such as "Axle seat and Inserts" (F-513). */
export function triedOn(part: string, features: string[]): string {
  return listed(features.map((feature) => featureName(part, feature)));
}

/** Whether the good print of `part` is on another printer or in another material than the part is made for now, so none says how it fits (F-904). */
export function printedElsewhere(part: PartView | null): boolean {
  if (part === null) return false;
  const prints = wholePrints(part);
  return !prints.some((print) => print.asks) && prints.some((print) => print.result === 'ok' && print.other_target && !print.outdated);
}

/** The good print that counts for a part: the newest. Records come newest first. */
function lastGood(part: PartView): PrintView | undefined {
  return wholePrints(part).find((print) => print.result === 'ok');
}

/** The day a print was recorded, such as "22 Dec 2026". */
export function printedOn(print: PrintView): string {
  return new Intl.DateTimeFormat(locale(), { dateStyle: 'medium' }).format(new Date(print.at));
}

/** What made a print outdated: the edit by its name in the history, or that none is known (F-905). */
export function outdatedText(print: PrintView): string {
  return print.outdated_by === null ? t('prep.outdatedUnknown') : t('prep.outdatedBy', { edit: print.outdated_by });
}

/** What the list says at the end of a part's row: its status, or the version of the print it speaks of. */
export function rowStatus(part: PartView): string {
  const print = lastGood(part);
  switch (needOf(part)) {
    case 'report':
    case 'done':
      return print ? printedOn(print) : lifecycleLabel(part.lifecycle, t);
    default:
      // The group says that the print is outdated.
      return lifecycleLabel({ ...part.lifecycle, outdated: false }, t);
  }
}

/** How many pieces of a printed part are still to come, such as "3 of 4 printed", or `null` when all are there. */
export function piecesNote(core: CoreState, part: PartView): string | null {
  const pieces = piecesOf(core, part.id);
  if (pieces === null || pieces.printed === 0 || pieces.printed >= pieces.needed) return null;
  return t('plates.printedOf', { printed: pieces.printed, needed: pieces.needed });
}

/** What a plate's list says at the end of a part's row: its status, or how much of it is printed already (F-511). */
export function plateRowStatus(core: CoreState, part: PartView): string {
  return piecesNote(core, part) ?? lifecycleLabel({ ...part.lifecycle, outdated: false }, t);
}

/** That the last print of the part as it is failed, and how where the user said so (F-907); `null` when none did. */
function lastFailed(part: PartView): string | null {
  const print = wholePrints(part).find((p) => p.result === 'failed' && !p.outdated);
  if (!print) return null;
  return print.failure ? t('prep.lastFailedWhy', { cause: causeName(print.failure.cause) }) : t('prep.lastFailed');
}

/** The line below a part's name, or `null` for none. */
export function rowNote(part: PartView): string | null {
  const print = lastGood(part);
  switch (needOf(part)) {
    case 'reprint':
      return print ? outdatedText(print) : null;
    case 'print':
      return lastFailed(part);
    case 'report':
      if (part.fits_off.length > 0) return t('prep.fitsOff', { features: listed(part.fits_off.map((feature) => featureName(part.id, feature))) });
      return printedElsewhere(part) ? t('prep.whyPrintAgain') : null;
    default:
      return null;
  }
}

/** What a print record says of the part now, as the table of print records shows it. */
export type PrintStanding = 'failed' | 'outdated' | 'confirmed' | 'other' | 'off' | 'fits' | 'pending' | 'ok';

export function standingOf(print: PrintView): PrintStanding {
  if (print.result === 'failed') return 'failed';
  if (print.outdated) return 'outdated';
  if (print.confirmed) return 'confirmed';
  if (print.other_target) return 'other';
  if (print.fits.some((row) => row.fit !== null && row.fit !== 'fits')) return 'off';
  // A test piece confirms no part, but what was tried can fit.
  if (print.test_piece !== null && print.fits.length > 0 && print.fits.every((row) => row.fit !== null)) return 'fits';
  return print.asks ? 'pending' : 'ok';
}

const STANDINGS: Record<PrintStanding, MessageKey> = {
  failed: 'prep.standing.failed',
  outdated: 'prints.outdated',
  confirmed: 'lifecycle.fit_confirmed',
  other: 'prep.standing.other',
  off: 'prep.standing.off',
  fits: 'fitReport.fits',
  pending: 'prep.standing.pending',
  ok: 'prints.ok',
};

/** The standing of a print of `part` in words, with what went wrong, the edit that made a print outdated and the fits that are off. */
export function standingText(part: string, print: PrintView): string {
  const standing = standingOf(print);
  const words = [t(STANDINGS[standing])];
  if (print.failure) words.push(causeName(print.failure.cause));
  if (standing === 'outdated' && print.outdated_by !== null) words.push(print.outdated_by);
  if (standing === 'off') {
    const off = print.fits.filter((row) => row.fit !== null && row.fit !== 'fits');
    words.push(listed(off.map((row) => featureName(part, row.feature))));
  }
  return words.join(' · ');
}

/** Every print of the project, newest first, each with its part. */
export function printRecords(parts: readonly PartView[]): { part: string; print: PrintView }[] {
  return parts.flatMap((part) => part.prints.map((print) => ({ part: part.id, print }))).sort((a, b) => b.print.id - a.print.id);
}

/**
 * Why the plate is empty: the part has no target, or one that cannot be
 * used, the face it lay on is gone, or it has no body yet. `null` while it
 * lies there, and while it rebuilds or does not rebuild, which the view
 * says for itself.
 */
export function whyOffPlate(
  on: OnPlate | null,
  made: MadeFor | null,
  mesh: PartMesh | undefined,
  checks: PartChecks | undefined,
): 'target' | 'unreadable' | 'lost' | 'empty' | null {
  if (!on) return made ? 'unreadable' : 'target';
  if (on.pose || !mesh || mesh.state !== 'ready') return null;
  if (checks && checks.orientation.lost !== null) return 'lost';
  return mesh.bodies.some((body) => !body.standard_part) ? null : 'empty';
}

/** Whether the Checks tab has something to say on how `part` lies, for the Orient button. */
export function canOrient(checks: PartChecks | undefined): boolean {
  return checks !== undefined && showsOrientation(checks);
}

/** What the printer's card says of the fit table a target builds with, and what the user can do about it (F-501). */
export function fitTable(made: MadeFor | null, checks: PartChecks | undefined): { text: MessageKey; ok: boolean; step: 'apply' | 'rest' | 'coupon' | null } | null {
  if (!made?.target) return null;
  // The flag of a part that uses the table knows of a better one in Settings, and of a default one that prints corrected.
  const flag = checks?.fits ?? null;
  const apply = flag !== null && fitsStep(flag, made) === 'apply';
  if (flag !== null && flag.open.length > 0) return { text: 'prep.table.partly', ok: false, step: apply ? 'apply' : 'rest' };
  if (made.target.calibrated) return { text: 'prep.table.calibrated', ok: true, step: apply ? 'apply' : null };
  const corrected = flag !== null && fitOrigin(flag.fit_source) === 'corrected';
  return { text: corrected ? 'prep.table.corrected' : 'prep.table.default', ok: false, step: apply ? 'apply' : 'coupon' };
}
