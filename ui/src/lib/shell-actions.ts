// The shell's own actions: modes, panels, theme, undo and redo.
import type { Actions } from './actions';
import { availableModes } from './modes';
import type { PanelId, View } from './view.svelte';

const PANELS: readonly PanelId[] = ['project', 'checks', 'assistant'];

/** Registers the shell's actions on `actions`. */
export function registerShellActions(actions: Actions, view: View): void {
  for (const mode of availableModes()) {
    actions.register({
      id: `mode.${mode.id}`,
      label: () => mode.label,
      run: () => (view.mode = mode.id),
      pressed: () => view.mode === mode.id,
    });
  }
  for (const panel of PANELS) {
    actions.register({
      id: `panel.${panel}.toggle`,
      label: () => `panel.${panel}.toggle`,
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
    run: () => (view.bottomTab = 'checks'),
    pressed: () => view.bottomTab === 'checks',
  });
  actions.register({
    id: 'checks.showHistory',
    label: () => 'history.tab',
    run: () => (view.bottomTab = 'history'),
    pressed: () => view.bottomTab === 'history',
  });
  actions.register({
    id: 'view.toggleTheme',
    label: () => (view.theme === 'dark' ? 'theme.toLight' : 'theme.toDark'),
    run: () => view.toggleTheme(),
  });
  // Undo and redo go to the core's transaction manager (F-205). They wait
  // for an open project, which the shell does not have yet.
  actions.register({ id: 'edit.undo', label: () => 'action.undo', run: () => {}, enabled: () => false });
  actions.register({ id: 'edit.redo', label: () => 'action.redo', run: () => {}, enabled: () => false });
}
