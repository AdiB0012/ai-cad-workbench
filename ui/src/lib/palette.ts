// What the Ctrl+K command palette lists for a query (NF-20). The palette
// lists every registered action, so a user can reach each one by keyboard.
import type { Actions } from './actions';
import type { MessageKey } from './i18n/index.svelte';

export interface PaletteEntry {
  id: string;
  title: string;
  shortcut?: string;
  enabled: boolean;
}

/**
 * Lower case without accents, so "ansicht" finds "Ansicht", "a" finds "ä"
 * and "schliessen" finds "schließen".
 */
export function fold(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/ß/g, 'ss');
}

/**
 * What a word of a query is looked for in: the folded text, and after it the
 * other spelling of a word German writes both ways. So "Differenzial" is found
 * from "different" on as well as from "differenz".
 */
export function spellings(text: string): string {
  const folded = fold(text);
  const other = folded.replace(/[tz]ial/g, (end) => (end === 'tial' ? 'zial' : 'tial'));
  return other === folded ? folded : `${folded} ${other}`;
}

/**
 * The actions that match `query`, best first. Every word of the query must
 * occur in the action's title or id. Runnable actions come before disabled
 * ones, then titles that start with the query, then the rest by title.
 */
export function paletteEntries(
  actions: Actions,
  query: string,
  t: (key: MessageKey, params?: Record<string, string>) => string,
  locale: string,
): PaletteEntry[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const start = words.join(' ');
  const entries = actions
    .all()
    .filter((action) => action.palette ?? true)
    .map((action) => {
      const title = t((action.title ?? action.label)(), action.params?.());
      const enabled = action.enabled?.() ?? true;
      return { id: action.id, title, shortcut: action.shortcut, enabled, folded: fold(title) };
    })
    .filter((entry) => words.every((w) => spellings(entry.title).includes(w) || fold(entry.id).includes(w)));
  entries.sort(
    (a, b) =>
      Number(b.enabled) - Number(a.enabled) ||
      Number(b.folded.startsWith(start)) - Number(a.folded.startsWith(start)) ||
      a.title.localeCompare(b.title, locale),
  );
  return entries.map(({ id, title, shortcut, enabled }) => ({ id, title, shortcut, enabled }));
}
