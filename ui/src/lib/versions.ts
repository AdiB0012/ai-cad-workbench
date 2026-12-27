// What the window says of the kept versions and the variants of a project
// (F-114, F-209): the core keeps them, and this words it.
import type { VariantView, VersionView } from './core';
import type { CoreState } from './core-state.svelte';
import { dayOf, timeOf } from './history';
import { t } from './i18n/index.svelte';
import { tidied } from './names.svelte';

/** What the list calls a version: by its name, or by why the app kept it. */
export function versionName({ name, reason, printed, error }: VersionView): string {
  if (name !== null) return name;
  if (error !== null) return t('versions.unreadable');
  if (reason === 'printed') return printed.length > 0 ? t('versions.printed', { parts: printed.join(', ') }) : t('versions.printedGone');
  return t(reason === 'left' ? 'versions.left' : 'versions.replaced');
}

/** The day and the time a version was kept; its id when nobody can tell. */
export function keptAt({ id, at }: VersionView): string {
  return at === null ? id : `${dayOf(at)} ${timeOf(at)}`;
}

/** What a variant is called. */
export function variantName({ name }: Pick<VariantView, 'name'>): string {
  return name ?? t('versions.original');
}

/** The variant that is open, in a project that has any. */
export function openVariant(core: CoreState): VariantView | null {
  return core.versions.variants.find((variant) => variant.open) ?? null;
}

/** Whether a variant other than `id` is called `name`. No variant takes the original's name, in either language. */
export function variantTaken(core: CoreState, id: string | null, name: string): boolean {
  const wanted = tidied(name).toLowerCase();
  return wanted === 'original' || core.versions.variants.some((variant) => variant.id !== id && variantName(variant).toLowerCase() === wanted);
}
