// How the window names a component and says which of its sizes nobody has
// confirmed (F-402), wherever it shows one.
import type { ComponentDraft, Unmeasured } from './core';
import { locale, t } from './i18n/index.svelte';

/** A component's name: its maker and model. */
export function componentTitle(spec: Pick<ComponentDraft, 'maker' | 'model'>): string {
  return `${spec.maker ?? ''} ${spec.model}`.trim();
}

/** Which sizes nobody has measured, and which are not known at all. Empty for a component whose sizes are all measured. */
export function unmeasuredText(open: readonly Unmeasured[]): string {
  const names = (of: readonly Unmeasured[]) =>
    new Intl.ListFormat(locale(), { type: 'conjunction' }).format(of.map((u) => t(`components.size.${u.size}`)));
  const measurable = open.filter((u) => u.basis !== 'unknown');
  const unknown = open.filter((u) => u.basis === 'unknown');
  return [
    ...(measurable.length > 0 ? [t('components.unmeasured', { sizes: names(measurable) })] : []),
    ...(unknown.length > 0 ? [t('components.unknown', { sizes: names(unknown) })] : []),
  ].join(' ');
}
