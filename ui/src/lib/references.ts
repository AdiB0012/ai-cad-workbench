// The files the user brought into the project, in words (F-700, F-704,
// F-709; docs/architecture.md, "Files brought in"). Their names, sources and
// licenses are text from outside and show as text (F-810).
import type { PartView, ReferenceFile } from './core/types';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';

/** Lengths as one line shows them, such as "37 × 37 × 68.4 mm" (NF-21). */
export function sizeText(lengths_mm: readonly number[]): string {
  const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1, useGrouping: false });
  return `${lengths_mm.map((length) => number.format(length)).join(' × ')} mm`;
}

/** Where a file comes from and its license, or that nobody said (F-709). */
export function originText({ source, license }: Pick<ReferenceFile, 'source' | 'license'>): string {
  const said = [source, license].filter((text) => text !== null);
  return said.length > 0 ? said.join(' · ') : t('reference.unsaid');
}

/**
 * Whether a part holds files the user brought in and nothing of its own,
 * such as a motor to design around (F-704). Nobody prints, checks or plans
 * it, as in the core (`acw_tools::references::is_reference`).
 */
export function isReference({ features }: Pick<PartView, 'features'>): boolean {
  const built = features.filter((feature) => !feature.suppressed);
  return built.length > 0 && built.every((feature) => feature.kind === 'import');
}

/** The parts of the project that the user makes, without those that only hold a file to design around. */
export const ownParts = (core: CoreState): PartView[] => core.parts.filter((part) => !isReference(part));

/** Whether the window says "Imported" in place of a part's status and next step. One whose file is missing or broken says that instead. */
export const showsReference = (part: PartView): boolean => isReference(part) && !part.lifecycle.failed;

/** The files in `part` that their license does not let the user pass on (F-709). */
export function keptFiles(core: CoreState, part: string): ReferenceFile[] {
  return core.imports.files.filter((file) => !file.may_share && file.parts.includes(part));
}

/** The name a file came with, for the hash the features know it by. */
export function fileName(core: CoreState, file: string): string | null {
  return core.imports.files.find((known) => known.file === file)?.name ?? null;
}
