import { describe, expect, it } from 'vitest';
import { Actions } from './actions';
import en from './i18n/en.json';
import type { MessageKey } from './i18n/index.svelte';
import { paletteEntries } from './palette';
import { registerShellActions } from './shell-actions';
import { View } from './view.svelte';

const t = (key: MessageKey, params: Record<string, string> = {}) =>
  en[key].replace(/\{(\w+)\}/g, (whole, name: string) => params[name] ?? whole);

function shell(): { actions: Actions; view: View } {
  const actions = new Actions();
  const view = new View();
  registerShellActions(actions, view);
  return { actions, view };
}

describe('command palette', () => {
  it('lists every action except those that opt out (NF-20)', () => {
    const { actions } = shell();
    const listed = paletteEntries(actions, '', t, 'en').map((e) => e.id);
    const expected = actions
      .all()
      .filter((a) => a.palette ?? true)
      .map((a) => a.id);
    expect([...listed].sort()).toEqual(expected);
    expect(listed).not.toContain('palette.toggle');
    expect(listed).not.toContain('settings.close');
  });

  it('fills in the values of an action, such as the part it selects', () => {
    const { actions } = shell();
    actions.register({
      id: 'selection.part.gear',
      label: () => 'selection.selectPart',
      params: () => ({ part: 'gear' }),
      run: () => {},
    });
    expect(paletteEntries(actions, 'select gear', t, 'en').map((e) => e.title)).toEqual(['Select gear']);
  });

  it('shows titles, not short labels, with the shortcut', () => {
    const { actions } = shell();
    const entries = paletteEntries(actions, '', t, 'en');
    expect(entries.find((e) => e.id === 'mode.print')).toEqual({
      id: 'mode.print',
      title: 'Switch to Print prep mode',
      shortcut: 'Ctrl+3',
      enabled: true,
    });
    expect(entries.find((e) => e.id === 'checks.showHistory')?.title).toBe('Show history');
  });

  it('matches every word of the query, in any order, by title or id', () => {
    const { actions } = shell();
    const ids = (query: string) => paletteEntries(actions, query, t, 'en').map((e) => e.id);
    expect(ids('mode print')).toEqual(['mode.print']);
    expect(ids('PRINT mode')).toEqual(['mode.print']);
    expect(ids('showHistory')).toEqual(['checks.showHistory']);
    // Each language once, by its own name; the status bar's toggle is not listed.
    expect(ids('language')).toEqual(['language.de', 'language.en']);
    expect(ids('no such command')).toEqual([]);
  });

  it('puts runnable actions first, then titles that start with the query', () => {
    const { actions } = shell();
    const entries = paletteEntries(actions, '', t, 'en');
    const firstDisabled = entries.findIndex((e) => !e.enabled);
    expect(firstDisabled).toBeGreaterThan(0);
    expect(entries.slice(firstDisabled).every((e) => !e.enabled)).toBe(true);
    // "Show history" starts with "show h"; "Show or hide ..." does not.
    expect(paletteEntries(actions, 'show h', t, 'en')[0]?.id).toBe('checks.showHistory');
  });

  it('matches without accents and case', () => {
    const actions = new Actions();
    actions.register({ id: 'x', label: () => 'settings.close', run: () => {} });
    const german = (key: MessageKey) => (key === 'settings.close' ? 'Einstellungen schließen' : en[key]);
    expect(paletteEntries(actions, 'SCHLIESSEN', german, 'de')).toHaveLength(1);
    expect(paletteEntries(actions, 'schließen', german, 'de')).toHaveLength(1);
    expect(paletteEntries(actions, 'öffnen', german, 'de')).toHaveLength(0);
    const accented = (key: MessageKey) => (key === 'settings.close' ? 'Ansicht ändern' : en[key]);
    expect(paletteEntries(actions, 'andern', accented, 'de')).toHaveLength(1);
  });

  it('finds a word that German writes with t or z, while it is typed and either way', () => {
    const actions = new Actions();
    actions.register({ id: 'x', label: () => 'settings.close', run: () => {} });
    for (const title of ['Differenzialgehäuse einfügen', 'Differential housing']) {
      const named = (key: MessageKey) => (key === 'settings.close' ? title : en[key]);
      for (const typed of ['differ', 'different', 'differential', 'differenz', 'Differenzial']) {
        expect(paletteEntries(actions, typed, named, 'de'), `${typed} in ${title}`).toHaveLength(1);
      }
    }
  });

  it('reflects the state at the time it is asked', () => {
    const { actions, view } = shell();
    const enabled = () => paletteEntries(actions, 'minimize project', t, 'en')[0]?.enabled;
    expect(enabled()).toBe(true);
    view.minimize('project');
    expect(enabled()).toBe(false);
  });
});
