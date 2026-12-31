// The library's list (F-400): the components by category, and the ones a
// search finds.
import { CATEGORIES } from './component-form';
import { componentTitle } from './component-text';
import type { ComponentCategory, ComponentView } from './core';
import { t } from './i18n/index.svelte';
import { fold, spellings } from './palette';

/** What the window calls the component `c`: its maker and model, or its id while its row cannot be read. */
export const nameOf = (c: ComponentView): string => (c.spec ? componentTitle(c.spec) : c.id);

/** The category `c` is listed under. */
export const categoryOf = (c: ComponentView): ComponentCategory => c.spec?.category ?? 'other';

/**
 * The components that hold every word of `query` in their name, their id or
 * their category, by category in the form's order. Categories with none are
 * left out.
 */
export function byCategory(list: readonly ComponentView[], query: string): { category: ComponentCategory; members: ComponentView[] }[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const found = list.filter((c) => {
    const text = spellings(`${nameOf(c)} ${c.id} ${t(`components.category.${categoryOf(c)}`)}`);
    return words.every((word) => text.includes(word));
  });
  return CATEGORIES.map((category) => ({ category, members: found.filter((c) => categoryOf(c) === category) })).filter(
    ({ members }) => members.length > 0,
  );
}
