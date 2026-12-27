// The shell's own actions: modes, panels, dialogs, theme and language.
import type { Actions } from './actions';
import { LOCALES, locale, setLocale } from './i18n/index.svelte';
import { availableModes } from './modes';
import { SETTINGS_SECTIONS, THEMES, type PanelId, type View } from './view.svelte';

/** Each panel's toggle and its shortcut. */
const PANELS: readonly (readonly [PanelId, string])[] = [
  ['project', 'Ctrl+B'],
  ['checks', 'Ctrl+J'],
  ['assistant', 'Ctrl+I'],
];

/** Registers the shell's actions on `actions`. */
export function registerShellActions(actions: Actions, view: View): void {
  availableModes().forEach((mode, index) => {
    actions.register({
      id: `mode.${mode.id}`,
      label: () => mode.label,
      title: () => mode.title,
      // Numbered by the tab's place on screen, as browsers number tabs.
      shortcut: `Ctrl+${index + 1}`,
      // A mode shows the model, so the project plan gives way to it (F-901).
      run: () => {
        view.mode = mode.id;
        view.planOpen = false;
      },
      pressed: () => view.mode === mode.id && !view.planOpen,
    });
  });
  for (const [panel, shortcut] of PANELS) {
    actions.register({
      id: `panel.${panel}.toggle`,
      label: () => `panel.${panel}.toggle`,
      shortcut,
      run: () => view.togglePanel(panel),
      pressed: () => view.shows(panel) !== 'hidden',
    });
    actions.register({
      id: `panel.${panel}.minimize`,
      label: () => `panel.${panel}.minimize`,
      run: () => view.minimize(panel),
      enabled: () => view.shows(panel) === 'open',
    });
    actions.register({
      id: `panel.${panel}.expand`,
      label: () => `panel.${panel}.expand`,
      run: () => view.expand(panel),
      enabled: () => view.shows(panel) !== 'open',
    });
  }
  // The panels are resized by dragging their edge; the palette puts them
  // back (NF-20).
  actions.register({
    id: 'panel.resetSizes',
    label: () => 'panel.resetSizes',
    title: () => 'panel.resetSizes.title',
    run: () => view.resetSizes(),
  });
  actions.register({
    id: 'checks.showChecks',
    label: () => 'checks.tab',
    title: () => 'checks.show',
    run: () => {
      view.bottomTab = 'checks';
      view.planOpen = false;
    },
    pressed: () => view.shownTab === 'checks',
  });
  actions.register({
    id: 'checks.showHistory',
    label: () => 'history.tab',
    title: () => 'history.show',
    run: () => {
      view.bottomTab = 'history';
      view.planOpen = false;
    },
    pressed: () => view.shownTab === 'history',
  });
  actions.register({
    id: 'checks.showVersions',
    label: () => 'versions.tab',
    title: () => 'versions.show',
    run: () => {
      view.bottomTab = 'versions';
      view.planOpen = false;
    },
    pressed: () => view.shownTab === 'versions',
  });
  // F-706: what to print and what to buy, also from the project panel.
  actions.register({
    id: 'checks.showShopping',
    label: () => 'shopping.tab',
    title: () => 'shopping.show',
    run: () => view.showShopping(),
    pressed: () => view.shownTab === 'shopping',
  });
  // The language button in the status bar switches between the two
  // languages. The palette lists each language by its own name instead of
  // the toggle, so it shows no entry twice (NF-19).
  actions.register({
    id: 'language.toggle',
    label: () => 'status.language',
    title: () => (locale() === 'de' ? 'language.toggle.toEn' : 'language.toggle.toDe'),
    run: () => setLocale(locale() === 'de' ? 'en' : 'de'),
    palette: false,
  });
  for (const lang of LOCALES) {
    actions.register({
      id: `language.${lang}`,
      label: () => `language.${lang}`,
      title: () => `language.${lang}.title`,
      run: () => setLocale(lang),
      pressed: () => locale() === lang,
    });
  }
  for (const theme of THEMES) {
    actions.register({
      id: `theme.${theme}`,
      label: () => `theme.${theme}`,
      title: () => `theme.${theme}.title`,
      run: () => view.setTheme(theme),
      pressed: () => view.theme === theme,
    });
  }
  // The palette lists every other action (NF-20). It does not list itself,
  // and it does not open over the settings dialog.
  actions.register({
    id: 'palette.toggle',
    label: () => 'palette.open',
    title: () => 'palette.openTitle',
    shortcut: 'Ctrl+K',
    palette: false,
    run: () => view.togglePalette(),
    enabled: () => view.dialog !== 'settings',
  });
  actions.register({
    id: 'settings.open',
    label: () => 'settings.open',
    shortcut: 'Ctrl+,',
    run: () => view.openSettings(),
    enabled: () => view.dialog !== 'settings',
  });
  for (const section of SETTINGS_SECTIONS) {
    actions.register({
      id: `settings.section.${section}`,
      label: () => `settings.${section}`,
      title: () => `settings.${section}.open`,
      run: () => view.openSettings(section),
      pressed: () => view.dialog === 'settings' && view.settingsSection === section,
    });
  }
  // F-400: the bought parts to design around, from the header and the palette.
  actions.register({
    id: 'library.open',
    label: () => 'library.open',
    title: () => 'library.openTitle',
    run: () => view.openLibrary(),
    enabled: () => view.dialog !== 'library',
  });
  // NF-16: from the palette, from Settings and from every error message.
  actions.register({
    id: 'problem.open',
    label: () => 'problem.open',
    title: () => 'problem.openTitle',
    run: () => (view.problem = true),
    enabled: () => !view.problem,
  });
  actions.register({
    id: 'settings.close',
    label: () => 'settings.close',
    palette: false,
    run: () => view.closeDialog(),
    enabled: () => view.dialog === 'settings',
  });
}
