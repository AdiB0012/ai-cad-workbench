// A print that went wrong (F-907), in words: what the user can say of it, why
// each change of the part answers it, and which causes lie outside the design.
// The core finds all of it; this only words it in the UI's language (NF-19).
import { readsAt } from './component-files';
import type { FailedPrintView, FailureCause, Fix, ModelsView, OutsideCause, PartView, PrintView, Source, WentWrong } from './core';
import { listed, numberText } from './fixes';
import { t, type MessageKey } from './i18n/index.svelte';
import { writtenAt } from './intent';
import { partName } from './names.svelte';

/** What the form offers, in the order of a print: what fails on the plate first, then what breaks, then what does not fit. */
export const WENT_WRONG: readonly WentWrong[] = ['came_off', 'corner_lifted', 'sagged', 'strings', 'broke_along_layer', 'broke_elsewhere', 'does_not_fit'];

/** The kinds of photo the system's picker offers, as its filter names them. */
export const PHOTO_KINDS = 'JPEG, PNG, WebP';

export function causeName(cause: WentWrong): string {
  return t(`printFailure.cause.${cause}`);
}

/** Whether `cause` is a failure the record keeps: a part that does not fit did come out. */
export function isFailure(cause: WentWrong | null): cause is FailureCause {
  return cause !== null && cause !== 'does_not_fit';
}

/**
 * Whether the user can still say of `print` what went wrong, and look for what
 * to change: nothing of the part was printed after it, but for what lay on the
 * same plate. A later print answers it already.
 */
export function isLastGo(part: PartView, print: PrintView): boolean {
  const newest = part.prints.find((p) => p.test_piece === null);
  return print.test_piece === null && newest?.at === print.at && !part.prints.some((p) => p.answers?.id === print.id);
}

/** What the button on a record says that asks what went wrong. */
export function wrongLabel(print: PrintView): MessageKey {
  if (print.failure) return 'printFailure.change';
  return print.result === 'failed' ? 'printFailure.title' : 'printFailure.later';
}

/** Which failed print a record answers. */
export function answersText({ at, cause }: NonNullable<PrintView['answers']>): string {
  const when = writtenAt(at);
  return cause === null ? t('printFailure.answers', { when }) : t('printFailure.answersWhy', { when, cause: causeName(cause) });
}

/** Why a change answers the print, what it brings, and what another material asks. */
export function reasons({ remedy, brings, ...fix }: Fix): string[] {
  const lines = remedy ? [t(`printFailure.why.${remedy}`)] : [];
  if (fix.kind === 'material') {
    const { name, was, heat_c: heat, was_heat_c: wasHeat } = fix;
    if (remedy === 'stronger') lines.push(t('printFailure.holds', { name, was, mpa: numberText(fix.z_mpa), wasMpa: numberText(fix.was_z_mpa) }));
    if (heat !== null && wasHeat !== null) lines.push(t('printFailure.heat', { name, was, heat: numberText(heat), wasHeat: numberText(wasHeat) }));
    lines.push(...fix.care.map((care) => t(`filament.care.${care}`)));
  }
  if (brings) lines.push(t('printFailure.brings'));
  return lines;
}

export function outsideText(what: OutsideCause): string {
  return t(`printFailure.outside.${what}`);
}

/** Where a rule was published. */
export function sourceLine(sources: readonly Source[]): string {
  const titles = listed([...new Set(sources.map(({ title }) => title))]);
  return t(sources.length === 1 ? 'printFailure.source' : 'printFailure.sources', { titles });
}

/** Which way the changes take the part to be loaded, where that counts. */
export function loadText({ load }: FailedPrintView): string | null {
  if (!load) return null;
  return t(load.named ? 'printFailure.loadNamed' : 'printFailure.loadLongest', { axis: load.axis });
}

/** What the user asks the assistant with a click. */
export function question({ part, cause }: Pick<FailedPrintView, 'part' | 'cause'>): string {
  return t(`printFailure.ask.${cause}`, { part: partName(part) });
}

/** Where the photo goes when the assistant gets it. */
export function photoGoes(models: ModelsView): string {
  const to = readsAt(models);
  return to === 'here' ? t('printFailure.photoStays') : t('printFailure.photoGoes', { provider: to });
}
