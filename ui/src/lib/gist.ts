// The project panel's one line for a feature, such as "Hole Ø13", and the
// names of the bought parts, such as "M3 × 5.7 heat insert" (F-107, F-401,
// F-407). The core works out the kinds, the sizes and the counts from the
// feature graph (AD-04); this file only puts them into words. A component's
// names come from the project's files and show as text (F-810).
import type { Bought, BoughtItem, FeatureView, Gist } from './core';
import { locale, t } from './i18n/index.svelte';
import { partName, readable } from './names.svelte';

/** A number as a line shows it: to 0.01, without zeros at its end (NF-21). */
function short(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 2, useGrouping: false }).format(value);
}

/** A size of the tables as people write it: `M3x5.7` is "M3 × 5.7". */
const written = (size: string) => size.replace('x', ' × ');

/** What kind of feature it is, such as "Insert hole". One this version cannot read has the words of its type. */
export function kindName({ gist, kind }: Pick<FeatureView, 'gist' | 'kind'>): string {
  return gist ? t(`gist.${gist.what}`) : readable(kind);
}

/** A feature in one line: its kind, its main size and how many of it there are. */
export function gistText({ what, main, count }: Gist): string {
  if (main !== null && typeof main === 'object' && 'bought' in main) {
    const { bought } = main;
    // Its name is the feature's, or long: the line says what kind of thing it is.
    const name = bought.component ? t(`gist.category.${bought.component.category ?? 'other'}`) : boughtName(bought);
    return times(name, count);
  }
  const kind = t(`gist.${what}`);
  // A slot's length and width are its sketch's: the line counts the slots.
  if (main === null || what === 'slot') return times(kind, count);
  if (main === 'through') return times(t('gist.through', { what: kind }), count);
  if ('size' in main) return times(t('gist.withSize', { what: kind, size: written(main.size) }), count);
  if ('diameter_mm' in main) return times(t('gist.withDiameter', { what: kind, value: short(main.diameter_mm) }), count);
  if ('radius_mm' in main) return times(t('gist.withRadius', { what: kind, value: short(main.radius_mm) }), count);
  if ('angle_deg' in main) return times(t('gist.withAngle', { what: kind, value: short(main.angle_deg) }), count);
  return times(t('gist.withLength', { what: kind, value: short(main.length_mm) }), count);
}

function times(what: string, count: number | null): string {
  return count === null || count === 1 ? what : t('gist.times', { what, count });
}

/** What a bought part is called: a standard part by its size and shape, a component by its maker and model, a part of the project by its own name. */
export function boughtName({ kind, size, style, length_mm, component, part }: BoughtItem): string {
  if (kind === 'part') return part?.name ?? '';
  if (kind === 'component') return `${component?.maker ?? ''} ${component?.model ?? ''}`.trim();
  const length = length_mm === null ? '' : ` × ${short(length_mm)}`;
  return t(`bought.${style ?? kind}`, { size: `${written(size ?? '')}${length}` });
}

/** The parts that hold it, each with how many where there are more, such as "Hub × 4, Nose". */
export function boughtWhere({ at }: Pick<Bought, 'at'>): string {
  const parts = new Map<string, number>();
  for (const { part, count } of at) parts.set(part, (parts.get(part) ?? 0) + count);
  return [...parts].map(([part, count]) => times(partName(part), count)).join(', ');
}

/** Tells one kind of bought part from the others. */
export function boughtKey({ kind, size, style, length_mm, component, part }: BoughtItem): string {
  if (part) return `part.${part.id}`;
  return component ? `${kind}.${component.id}` : [kind, size, style, length_mm].filter((v) => v !== null).join('.');
}
