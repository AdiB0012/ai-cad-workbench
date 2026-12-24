// How the window names a component and says which of its sizes nobody has
// confirmed (F-402), wherever it shows one.
import type { ComponentDraft, ComponentHoles, Unmeasured } from './core';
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

/** The mounting holes in words, those of one kind together, such as "6 × M3, threaded 6.8 mm deep". */
export function holesText(holes: readonly ComponentHoles[]): string {
  const kinds = new Map<string, number>();
  for (const group of holes) {
    const what =
      group.depth_mm === undefined
        ? t('component.holesPlain', { thread: group.thread })
        : t('component.holesThreaded', { thread: group.thread, depth: group.depth_mm });
    const count = group.count ?? (group.spacing_x_mm === undefined ? 1 : 2) * (group.spacing_y_mm === undefined ? 1 : 2);
    kinds.set(what, (kinds.get(what) ?? 0) + count);
  }
  return [...kinds].map(([what, count]) => t('component.holes', { count, what })).join('; ');
}
