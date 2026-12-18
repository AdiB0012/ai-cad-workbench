// The shell's own actions: modes, panels, dialogs, theme, undo and redo.
import type { Actions } from './actions';
import { availableModes } from './modes';
import { SETTINGS_SECTIONS, type PanelId, type View } from './view.svelte';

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
      run: () => (view.mode = mode.id),
      pressed: () => view.mode === mode.id,
    });
  });
  for (const [panel, shortcut] of PANELS) {
    actions.register({
      id: `panel.${panel}.toggle`,
      label: () => `panel.${panel}.toggle`,
      shortcut,
      run: () => view.togglePanel(panel),
      pressed: () => view.panels[panel] !== 'hidden',
    });
    actions.register({
      id: `panel.${panel}.minimize`,
      label: () => `panel.${panel}.minimize`,
      run: () => view.minimize(panel),
      enabled: () => view.panels[panel] === 'open',
    });
    actions.register({
      id: `panel.${panel}.expand`,
      label: () => `panel.${panel}.expand`,
      run: () => view.expand(panel),
      enabled: () => view.panels[panel] !== 'open',
    });
  }
  actions.register({
    id: 'checks.showChecks',
    label: () => 'checks.tab',
    title: () => 'checks.show',
    run: () => (view.bottomTab = 'checks'),
    pressed: () => view.bottomTab === 'checks',
  });
  actions.register({
    id: 'checks.showHistory',
    label: () => 'history.tab',
    title: () => 'history.show',
    run: () => (view.bottomTab = 'history'),
    pressed: () => view.bottomTab === 'history',
  });
  actions.register({
    id: 'view.toggleTheme',
    label: () => (view.theme === 'dark' ? 'theme.toLight' : 'theme.toDark'),
    run: () => view.toggleTheme(),
  });
  // The palette lists every other action (NF-20). It does not list itself,
  // and it does not open over the settings dialog.
  actions.register({
    id: 'palette.toggle',
    label: () => 'palette.open',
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
  actions.register({
    id: 'settings.close',
    label: () => 'settings.close',
    palette: false,
    run: () => view.closeDialog(),
    enabled: () => view.dialog === 'settings',
  });
  // Undo and redo go to the core's transaction manager (F-205). They wait
  // for an open project, which the shell does not have yet.
  actions.register({
    id: 'edit.undo',
    label: () => 'action.undo',
    shortcut: 'Ctrl+Z',
    run: () => {},
    enabled: () => false,
  });
  actions.register({
    id: 'edit.redo',
    label: () => 'action.redo',
    shortcut: 'Ctrl+Shift+Z',
    run: () => {},
    enabled: () => false,
  });
}
