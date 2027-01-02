// The print dialog (F-807, F-810; docs/architecture.md, "Printer paths"):
// what the window opens it for, why it cannot, and how it words what the
// core and the slicer say. The core slices the part or the plate and hands
// it over; `start_print` is a tool no model may call, and only the dialog's
// Start does, so nothing here is in the right-click menu (AC-23).
import type { Actions } from './actions';
import { checkName } from './checks';
import type { NotSliced, NotSlicedCode, PrintDialogView, PrintOf, TargetView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { printsInPieces } from './pieces';
import { partsOn, plateBareNote, plateNumbered } from './plates';
import { isMade, notMadeTitle } from './references';
import { isBare } from './slicing';
import type { View } from './view.svelte';

/** Stands for the job of the print dialog among what was exported, beside the ids of the parts. No part has it: an id holds no hyphen. */
export const PRINT_JOB = 'print-job';

/** The maker whose printers Bambu Connect sends to. */
const MAKER = 'Bambu Lab';

export const sameOf = (a: PrintOf, b: PrintOf): boolean => ('part' in a ? 'part' in b && a.part === b.part : 'plate' in b && a.plate === b.plate);

/** What is printed, as the user calls it. */
export function printName(of: PrintOf): string {
  return 'part' in of ? partName(of.part) : t('plates.name', { plate: of.plate });
}

/** What it is made for. */
export function targetOf(core: CoreState, of: PrintOf): TargetView | null {
  if ('plate' in of) return plateNumbered(core, of.plate)?.target ?? null;
  return core.parts.find((part) => part.id === of.part)?.made_for?.target ?? null;
}

/** The ids of the parts that print, each once. */
function partsOf(core: CoreState, of: PrintOf): string[] {
  if ('part' in of) return [of.part];
  const plate = plateNumbered(core, of.plate);
  return plate ? partsOn(plate).map(({ part }) => part) : [];
}

/** Why the print dialog does not open for `of`, or `null` when it does. While a check runs it does, and waits. */
export function whyNotPrint(core: CoreState, of: PrintOf): MessageKey | null {
  if ('part' in of) {
    const part = core.parts.find((p) => p.id === of.part);
    if (part && !isMade(part)) return notMadeTitle(part);
    if (printsInPieces(core, of.part)) return 'split.whyPieces';
  } else {
    const printable = plateNumbered(core, of.plate)?.printable ?? null;
    if (printable !== true) return printable === null ? 'plates.whyRebuilds' : 'plates.whyBlocked';
  }
  const target = targetOf(core, of);
  if (target === null) return 'plates.whyNoTarget';
  const maker = core.printers.printers.find((printer) => printer.id === target.printer.id)?.profile?.vendor;
  if (maker !== undefined && maker !== MAKER) return 'printDialog.whyPrinter';
  for (const part of partsOf(core, of)) {
    const row = core.checks.find((checks) => checks.part === part);
    if (row?.state === 'checking') continue;
    const passed = row?.state === 'checked' && row.error === null && row.worst !== 'warn' && row.worst !== 'fail';
    if (!passed) return 'part' in of ? 'printDialog.whyChecks' : 'printDialog.whyChecksPlate';
  }
  return core.waits;
}

/** Why the open dialog has nothing to print any more. */
export function whyHeld(of: PrintOf, held: NonNullable<PrintDialogView['held']>): MessageKey {
  switch (held) {
    case 'gone':
      return 'part' in of ? 'printDialog.gone' : 'printDialog.gonePlate';
    case 'not_checked':
      return 'part' in of ? 'printDialog.whyChecks' : 'printDialog.whyChecksPlate';
    case 'in_the_way':
      return 'plates.whyBlocked';
    case 'other_printer':
      return 'printDialog.whyPrinter';
  }
}

const REASONS: Record<NotSlicedCode, MessageKey> = {
  too_big: 'printDialog.no.too_big',
  no_file: 'printDialog.no.no_file',
  no_presets: 'printDialog.no.no_presets',
  no_printer: 'printDialog.no.no_printer',
  no_filament: 'printDialog.no.no_filament',
  presets_unreadable: 'printDialog.no.presets_unreadable',
  not_started: 'printDialog.no.not_started',
  failed: 'printDialog.no.failed',
  too_slow: 'printDialog.no.too_slow',
  unknown_slicer: 'printDialog.no.no_slicer',
  no_slicer: 'printDialog.no.no_slicer',
  not_for_connect: 'printDialog.no.no_slicer',
};

/** Why the slicer made no job. */
export function whyNoJob({ code, slicer }: NotSliced): string {
  return t(REASONS[code], { slicer: slicer ?? t('slicer.program') });
}

/** What Bambu Studio and OrcaSlicer warn of, by their names for it. */
const WARNINGS: Record<string, MessageKey> = {
  bed_temperature_too_high_than_filament: 'printDialog.warn.warm',
  the_actual_nozzle_hrc_smaller_than_the_required_nozzle_hrc: 'printDialog.warn.nozzle',
};

/** A warning of the slicer. One the app does not know shows by the slicer's own name for it, as text (F-810). */
export function slicerWarning(warning: string): string {
  const known = WARNINGS[warning];
  return known ? t(known) : t('printDialog.warn.other', { warning: warning.replaceAll('_', ' ') });
}

/** The warnings of the print checks that the user accepted, with the part's name where several print. Not what the part's supports hold: that prints as it should. */
export function stillWarns(core: CoreState, of: PrintOf): string[] {
  return partsOf(core, of).flatMap((part) => {
    const accepted = core.checks.find((row) => row.part === part)?.accepted ?? [];
    return accepted.filter((one) => !one.whole_part).map(({ check }) => ('part' in of ? checkName(check) : t('printDialog.ofPart', { check: checkName(check), part: partName(part) })));
  });
}

/** That what hangs over has no supports in the job of the dialog, or `null`. */
export function bareNote(core: CoreState, { of, supports, job }: PrintDialogView): string | null {
  if ('part' in of) return isBare(supports, job) ? t('slicing.bare') : null;
  const plate = plateNumbered(core, of.plate);
  return plate ? plateBareNote(core, plate, job) : null;
}

/** Registers what opens the dialog for each part and each build plate. Returns what takes them out again. */
export function registerPrintDialogs(actions: Actions, core: CoreState, view: View): () => void {
  const opens = (id: string, of: PrintOf, label: MessageKey, title: MessageKey) =>
    actions.register({
      id,
      label: () => label,
      title: () => title,
      params: () => ({ what: printName(of) }),
      enabled: () => whyNotPrint(core, of) === null,
      why: () => whyNotPrint(core, of),
      run: () => view.openPrint(of),
    });
  const removes = [
    ...core.parts.map(({ id }) => opens(`print.dialog.${id}`, { part: id }, 'printDialog.open', 'printDialog.openTitle')),
    ...core.buildPlates.plates.map(({ number }) => opens(`plate.print.${number}`, { plate: number }, 'printDialog.openPlate', 'printDialog.openTitle')),
  ];
  return () => removes.forEach((remove) => remove());
}
