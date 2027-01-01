// The files the user brought into the project, in words (F-700, F-704,
// F-709; docs/architecture.md, "Files brought in"). Their names, sources and
// licenses are text from outside and show as text (F-810).
import type { FeatureView, PartView, ReferenceFile } from './core/types';
import type { CoreState } from './core-state.svelte';
import { locale, t, type MessageKey } from './i18n/index.svelte';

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

/**
 * Whether the user makes `part`: it is neither a file to design around nor a
 * component that stands in the project by itself, and nobody said that it is
 * bought (F-404). Nobody prints, checks or plans the others, as in the core
 * (`acw_tools::references::is_made`).
 */
export const isMade = (part: Pick<PartView, 'features' | 'bought' | 'not_printed'>): boolean => !part.bought && !part.not_printed && !isReference(part);

/** Why nobody prints or checks a part that is not made. */
export const notMadeTitle = ({ bought, not_printed }: Pick<PartView, 'bought' | 'not_printed'>): MessageKey =>
  not_printed ? 'reference.notPrintedTitle' : bought ? 'reference.boughtTitle' : 'reference.partTitle';

/** Whether `part` has a shape of the user's own to work on. One they buy has it too, such as a steel rod. */
export const isDrawn = (part: Pick<PartView, 'features' | 'bought' | 'not_printed'>): boolean => isMade(part) || part.not_printed === true;

/** The parts of the project that the user makes. */
export const ownParts = (core: CoreState): PartView[] => core.parts.filter(isMade);

/** What the window says in place of a part's status and next step, or `null` for a part to make. One whose file is missing or broken says that instead. */
export const instead = (part: PartView): MessageKey | null => (isMade(part) || part.lifecycle.failed ? null : part.bought || part.not_printed ? 'reference.bought' : 'reference.part');

/** The files in `part` that their license does not let the user pass on (F-709). */
export function keptFiles(core: CoreState, part: string): ReferenceFile[] {
  return core.imports.files.filter((file) => !file.may_share && file.parts.includes(part));
}

/** The imported models of `part` that are in use, one feature each. */
export function importsOf(core: CoreState, part: string): FeatureView[] {
  return core.parts.find(({ id }) => id === part)?.features.filter(({ kind, suppressed }) => kind === 'import' && !suppressed) ?? [];
}

/** The name a file came with, for the hash the features know it by. */
export function fileName(core: CoreState, file: string): string | null {
  return core.imports.files.find((known) => known.file === file)?.name ?? null;
}
